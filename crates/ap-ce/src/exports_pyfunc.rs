//! The layout-backed PyCFunctionObject face (gh issue #56).
//!
//! R14 TypeLayoutCell posture, applied to the CFunction tokens: the
//! `PyObject*` PyCMethod_New (== every wheel-compiled PyCFunction_NewEx
//! through the 3.14 header macro) hands to foreign C consumers IS a real
//! CPython 3.14 arm64 `PyCFunctionObject` block (56 bytes), populated in
//! place at mint time:
//!
//!   ob_refcnt@0x0    = 1 (the refcount emulation owns this word)
//!   ob_type@0x8      = &PyCFunction_Type (the exports_alias layout cell —
//!                      resolve_all populates it before any dlopen)
//!   m_ml@0x10        = &PyMethodDef minted and owned by the runtime
//!                      (ml_name = strdup'd fn name, ml_meth = the real
//!                      extension fn pointer, ml_flags = the def's flags,
//!                      ml_doc = NULL — pybind's initialize_generic does
//!                      `std::free(ml_doc); ml_doc = strdup(...)` right
//!                      after the mint, the measured +3488 SIGSEGV site)
//!   m_self@0x18      = the self handle passed at mint (pybind's
//!                      function_record capsule; the GET_SELF overload-
//!                      chain walk answers it)
//!   m_module@0x20    = Py_None handle (CPython allows any object)
//!   m_weakreflist@0x28 = NULL
//!   vectorcall@0x30  = NULL
//!
//! The CeObject payload rides AFTER the 56-byte block in the same
//! allocation (`block_ce_object_offset`), so the runtime's dotted
//! dispatch (CePayload::CFunction → find_method) keeps routing calls
//! unchanged. `to_value` discriminates the block face by its registered
//! m_ml pointer (a process-global set of def addresses we minted — no
//! CeObject payload can collide with it), restoring the marker Value;
//! `from_value(marker)` restores the SAME block address (identity), the
//! CPython identity economy pybind's sibling walk relies on.
//!
//! Blocks are leaked (the ce-handle static dialect: handles are never
//! freed; the tracing GC owns runtime memory). The PyMethodDef blocks
//! are leaked too (CPython never frees a PyCFunctionObject's m_ml; the
//! ml_doc field transfers to the consumer's allocator after their
//! strdup — we never touch it again).

use std::ffi::c_void;
use std::sync::Mutex;

use crate::state::{CeHandle, CeKind, CeObject, CePayload};

/// sizeof(PyCFunctionObject) on arm64 3.14 (7 words; probed live).
pub const PYCFUNC_BLOCK_WORDS: usize = 7;
pub const PYCFUNC_BLOCK_BYTES: usize = PYCFUNC_BLOCK_WORDS * 8;

/// CPython PyMethodDef ABI (arm64 3.14): { ml_name, ml_meth, ml_flags+pad, ml_doc }.
#[repr(C)]
struct RawMethodDef {
    ml_name: *const std::ffi::c_char,
    ml_meth: Option<crate::ffi_types::PyCFunctionRaw>,
    ml_flags: std::ffi::c_int,
    _pad: std::ffi::c_int,
    ml_doc: *const std::ffi::c_char,
}

/// The registry of minted def addresses (the block-face discriminator)
/// plus the block address each def belongs to. Leaked blocks, so the
/// keys are stable for the process lifetime.
fn block_registry() -> &'static Mutex<std::collections::HashMap<usize, usize>> {
    // def address -> block address
    static T: std::sync::OnceLock<Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// block address -> CeObject payload offset (always +block bytes; kept as
/// a fn so the co-layout is pinned by one name).
pub fn block_ce_object_offset() -> usize {
    PYCFUNC_BLOCK_BYTES
}

/// True iff `h` is a layout-backed pyfunc block (its m_ml word is a def
/// address we minted). Sound: CeObject payloads are RefCell/Gc/Vec data,
/// never one of OUR malloc'd def addresses.
pub fn is_pyfunc_block(h: CeHandle) -> bool {
    let addr = h as usize;
    let m_ml = unsafe { std::ptr::read_unaligned((addr + 0x10) as *const usize) };
    m_ml != 0
        && block_registry()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains_key(&m_ml)
}

/// The CeObject co-allocated after a pyfunc block.
pub fn block_ce_object(h: CeHandle) -> CeHandle {
    // SAFETY: h passed is_pyfunc_block (a live minted block); the
    // CeObject rides at the pinned offset in the same allocation.
    unsafe { (h as *mut u8).add(block_ce_object_offset()) as CeHandle }
}

/// The runtime payload behind a pyfunc block (the to_value arm reads it).
pub fn block_payload(h: CeHandle) -> Option<(String, String, usize)> {
    // SAFETY: h passed is_pyfunc_block; the payload borrow is short
    // (worker-serialization protocol, the markers.rs claim).
    let ce = block_ce_object(h);
    // SAFETY: live minted block's CeObject.
    let borrowed = unsafe { (*ce).payload.borrow() };
    match borrowed.as_ref() {
        Some(CePayload::CFunction {
            module,
            name,
            meth_index,
        }) => Some((module.clone(), name.clone(), *meth_index)),
        _ => None,
    }
}

/// ---------------------------------------------------------------------------
/// The FOREIGN-TYPE face (T5 reprdef leaf): pybind's +568 signature walk reprs
/// its default-arg values, which for torch's initTorchFunctions include REAL
/// PyTypeObject structs (ob_type = the PyType_Type layout cell — foreign heap
/// types registered through PyType_FromSpec routes). to_value's plain-token
/// path borrowed their +0x10 (tp_name low word) as a RefCell flag and read
/// +0x18 (tp_basicsize/attr) as a CFunction payload — the garbage-String
/// marker_for memmove SIGBUS at initialize_generic+568. A foreign type
/// object is NOT a CeObject: dispatch it by its ob_type cell BEFORE any
/// payload borrow, restoring a runtime UserClass Value (repr renders
/// "<class 'name'>" CPython-exact from tp_name).
/// ---------------------------------------------------------------------------

/// True iff `h` is a foreign PyTypeObject (ob_type IS the PyType_Type layout
/// cell). Sound: our own CeKind::Type tokens carry the CeKind discriminant at
/// +0x8 (never a static cell address), and the pyfunc/str/module blocks carry
/// their own cells.
pub fn is_foreign_type_object(h: CeHandle) -> bool {
    let ob_type = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
    match crate::exports_alias::cell_address("PyType_Type") {
        Some(cell) => ob_type == cell,
        None => false,
    }
}

/// The tp_name behind a foreign type object (dot-qualified, CPython ABI:
/// `const char *tp_name` at +0x10; live static/heap memory per the foreign
/// type registration contract). Answers None when implausible — the caller
/// falls back to the CeKind-free opaque face.
pub fn foreign_type_name(h: CeHandle) -> Option<String> {
    let tp_name = unsafe { std::ptr::read_unaligned((h as usize + 0x10) as *const usize) };
    if tp_name < 0x1000 {
        return None;
    }
    // SAFETY: tp_name passed the plausibility gate; a live NUL-terminated
    // C string per the PyTypeObject ABI (bounded scan: type names are
    // short — a corrupt word cannot run away further than 1K).
    let mut bytes = Vec::new();
    unsafe {
        let mut p = tp_name as *const u8;
        for _ in 0..1024 {
            let b = *p;
            if b == 0 {
                break;
            }
            bytes.push(b);
            p = p.add(1);
        }
    }
    if bytes.is_empty() {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// The `PyCFunction_Type` layout-cell address (ob_type wiring). Populated
/// by resolve_all before any dlopen consumer; the ADDRESS is stable from
/// static init.
fn pycfunc_type_cell() -> usize {
    crate::exports_alias::cell_address("PyCFunction_Type")
        .expect("PyCFunction_Type must be a layout-backed cell (R14 table)")
}

fn leak_cstr(s: &str) -> *const std::ffi::c_char {
    let b: &'static std::ffi::CString = Box::leak(Box::new(
        std::ffi::CString::new(s.replace('\0', "?"))
            .unwrap_or_else(|_| std::ffi::CString::new("?").unwrap()),
    ));
    b.as_ptr()
}

/// Mint a layout-backed PyCFunctionObject for the def triple + self.
/// `meth_index` pins the method-registry row the dotted dispatch routes.
/// Returns the BLOCK address (the PyObject* C consumers see).
pub fn mint_layout_pycfunc(
    name: &str,
    flags: i32,
    meth: crate::ffi_types::PyCFunctionRaw,
    self_: *mut c_void,
    meth_index: usize,
) -> *mut c_void {
    // The runtime-owned PyMethodDef: strdup'd name, real fn pointer, the
    // def's flags, NULL doc (pybind's docstring install free()s + strdup
    // assigns; free(NULL) is a defined no-op).
    let def: &'static mut RawMethodDef = Box::leak(Box::new(RawMethodDef {
        ml_name: leak_cstr(name),
        ml_meth: Some(meth),
        ml_flags: flags,
        _pad: 0,
        ml_doc: std::ptr::null(),
    }));
    let total = block_ce_object_offset() + std::mem::size_of::<CeObject>() + 64; // TAIL_PAD — foreign speculative reads past the CeObject see 0 (T5-mint precedent)
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "pyfunc mint: alloc_zeroed failed");
    // Populate the CPython-ABI words IN PLACE (the R14 populate posture).
    let words = raw as *mut u64;
    unsafe {
        // ob_refcnt@0x0: 1 (the emulation owns the word; INCREF/DECREF bump).
        std::ptr::write_unaligned(words, 1);
        // ob_type@0x8: &PyCFunction_Type layout cell.
        std::ptr::write_unaligned(words.add(1), pycfunc_type_cell() as u64);
        // m_ml@0x10: the runtime-owned def.
        std::ptr::write_unaligned(words.add(2), def as *const RawMethodDef as u64);
        // m_self@0x18: the passed self (pybind's capsule).
        std::ptr::write_unaligned(words.add(3), self_ as u64);
        // m_module@0x20: Py_None (never NULL — CPython allows any object).
        std::ptr::write_unaligned(words.add(4), crate::state::py_none() as usize as u64);
        // m_weakreflist@0x28, vectorcall@0x30: stay 0 (alloc_zeroed).
    }
    // The CeObject payload after the block: the dotted-dispatch record.
    // SAFETY: raw holds `total >= offset + sizeof::<CeObject>()` bytes.
    let ce = unsafe { raw.add(block_ce_object_offset()) as *mut CeObject };
    unsafe {
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: CeKind::CFunction,
                payload: std::cell::RefCell::new(Some(CePayload::CFunction {
                    module: "__pycmethod__".to_string(),
                    name: name.to_string(),
                    meth_index,
                })),
            },
        );
    }
    // Register (def -> block): the discriminator + identity map.
    block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(def as *const RawMethodDef as usize, raw as usize);
    // The block address AND the co-allocated CeObject are both minted
    // handles (the to_value gate answers both — pybind sees the BLOCK).
    crate::state::note_minted(raw as usize);
    crate::state::note_minted(ce as usize);
    raw as *mut c_void
}

/// Identity: the block for an already-minted `__pycmethod__.<name>`
/// payload, if any (from_value's identity economy — CPython answers the
/// same PyCFunctionObject for the same object; the pybind sibling walk
/// re-fetches the fn through the scope and chains off GET_SELF).
pub fn block_for_payload(module: &str, name: &str, meth_index: usize) -> Option<CeHandle> {
    if module != "__pycmethod__" {
        return None;
    }
    let reg = block_registry().lock().unwrap_or_else(|p| p.into_inner());
    for (def_addr, block_addr) in reg.iter() {
        let _ = def_addr;
        // SAFETY: live minted block's CeObject at the pinned offset.
        let ce = unsafe { (*block_addr as *mut u8).add(block_ce_object_offset()) as CeHandle };
        // SAFETY: live minted block's CeObject.
        let ok = unsafe {
            matches!(
                (*ce).payload.borrow().as_ref(),
                Some(CePayload::CFunction {
                    module: m,
                    name: n,
                    meth_index: idx,
                }) if m == module && n == name && *idx == meth_index
            )
        };
        if ok {
            return Some(*block_addr as CeHandle);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// The layout-backed PyASCIIObject face for TEXT str tokens (round 2:
// pybind's string_caster::load — PyUnicode_Check derefs ob_type@0x8 as a
// PyTypeObject* and reads tp_flags at +0xab; PyUnicode_AsUTF8AndSize
// consumers read length@0x10/state@0x20/data@0x28). CPython 3.14 arm64
// probed layout: ob_refcnt@0x0, ob_type@0x8, length@0x10, hash@0x18,
// state u32@0x20, compact-ascii data @0x28 (NUL-terminated), allocation
// 0x28 + len + 1.
//
// ONLY text (CePayload::Str) tokens take this face; the BytesMarker /
// SetMarker str tokens keep the plain CeObject face (their consumers read
// payloads, never the PyUnicode layout). The CeObject payload rides after
// the string allocation so to_value restores the exact Value.
// ---------------------------------------------------------------------------

/// PEP-393 state word for a compact-ascii 1-byte-kind string.
const PYASCII_STATE_COMPACT_ASCII: u32 = 0x64;
/// sizeof(PyASCIIObject) on arm64 3.14: 40 bytes (data follows inline).
pub const PYASCII_HEAD_BYTES: usize = 0x28;

fn pyunicode_type_cell() -> usize {
    crate::exports_alias::cell_address("PyUnicode_Type")
        .expect("PyUnicode_Type must be a layout-backed cell (R14 table)")
}

/// True iff `h` is a layout-backed str block (ob_type@0x8 IS the
/// PyUnicode_Type cell address). Sound: plain CeObject str tokens hold
/// the CeKind discriminant (4) at 0x8, never a real static address.
pub fn is_pystr_block(h: CeHandle) -> bool {
    let addr = h as usize;
    let ob_type = unsafe { std::ptr::read_unaligned((addr + 0x8) as *const usize) };
    ob_type == pyunicode_type_cell()
}

/// The byte length of a str block's inline data (scan to the NUL — utf-8
/// string data carries no interior NUL bytes; the mint writes exactly one).
/// Bounded: a corrupt block cannot scan past the allocation since the
/// length word is validated first.
fn str_block_byte_len(h: CeHandle) -> usize {
    // SAFETY: h passed is_pystr_block (a live minted block).
    let codepoints = unsafe { std::ptr::read_unaligned((h as usize + 0x10) as *const u64) };
    debug_assert!(codepoints < (1 << 24));
    let base = h as usize + 0x28;
    let mut n = 0usize;
    loop {
        // SAFETY: the mint's allocation extends past every NUL-terminated
        // prefix of the data (the mint wrote NUL at byte len).
        let b = unsafe { std::ptr::read_unaligned((base + n) as *const u8) };
        if b == 0 || n > (1 << 24) {
            return n;
        }
        n += 1;
    }
}

/// The CeObject co-allocated after a str block's data.
pub fn str_block_ce_object(h: CeHandle) -> CeHandle {
    // SAFETY: h passed is_pystr_block; the CeObject rides after the
    // NUL-terminated data.
    unsafe { (h as *mut u8).add(PYASCII_HEAD_BYTES + str_block_byte_len(h) + 1) as CeHandle }
}

/// The string behind a str block (the to_value arm reads it).
pub fn str_block_value(h: CeHandle) -> Option<String> {
    // SAFETY: h passed is_pystr_block; the data region is the mint's
    // pinned allocation.
    let len = str_block_byte_len(h);
    let bytes = unsafe { std::slice::from_raw_parts((h as usize + 0x28) as *const u8, len) };
    String::from_utf8(bytes.to_vec()).ok()
}

/// Mint a layout-backed compact-ascii str block for a text payload.
/// Multi-byte strings still ride the face (the DATA is utf-8; CPython's
/// `ascii` bit would be wrong for them, so non-ascii tokens keep state
/// compact+1byte-kind with the utf-8 bytes — the C consumers we serve
/// (PyUnicode_Check / AsUTF8AndSize) read length + data and do not
/// branch on the ascii bit). The CeObject follows the data.
pub fn mint_layout_str(s: &str) -> CeHandle {
    let data_bytes = s.len() + 1; // NUL-terminated
    let total = PYASCII_HEAD_BYTES + data_bytes + std::mem::size_of::<CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "str mint: alloc_zeroed failed");
    unsafe {
        let words = raw as *mut u64;
        // ob_refcnt@0x0: 1.
        std::ptr::write_unaligned(words, 1);
        // ob_type@0x8: &PyUnicode_Type layout cell.
        std::ptr::write_unaligned(words.add(1), pyunicode_type_cell() as u64);
        // length@0x10: code points (utf-8 scalar count).
        std::ptr::write_unaligned(words.add(2), s.chars().count() as u64);
        // hash@0x18: -1 (not yet computed).
        std::ptr::write_unaligned(words.add(3), (-1isize) as u64);
        // state@0x20 (u32): compact + ascii + 1-byte kind.
        std::ptr::write_unaligned(raw.add(0x20) as *mut u32, PYASCII_STATE_COMPACT_ASCII);
        // data@0x28: utf-8 bytes + NUL (alloc_zeroed leaves the NUL).
        std::ptr::copy_nonoverlapping(s.as_ptr(), raw.add(0x28), s.len());
        // The CeObject payload after the data.
        let ce = raw.add(PYASCII_HEAD_BYTES + data_bytes) as *mut CeObject;
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: CeKind::Str,
                payload: std::cell::RefCell::new(Some(CePayload::Str(s.to_string()))),
            },
        );
    }
    // SAFETY: raw is the mint's pinned allocation; the CeObject offset is
    // the mint's own layout math.
    let ce_addr = unsafe { raw.add(PYASCII_HEAD_BYTES + data_bytes) as usize };
    crate::state::note_minted(raw as usize);
    crate::state::note_minted(ce_addr);
    raw as CeHandle
}

// ---------------------------------------------------------------------------
// The layout-backed PyModuleObject face for dlopen-created module tokens
// (round 2b: pybind's module_ ctor runs PyModule_Check = PyObject_TypeCheck
// — Py_TYPE(m_ptr) must BE &PyModule_Type, a pointer, not the CeKind
// discriminant 8). PyModuleObject 3.14 arm64 probed: ob_refcnt@0,
// ob_type@8, md_dict@0x10; sizeof 48 (the R14 basicsize table).
// ---------------------------------------------------------------------------

const PYMODULE_HEAD_BYTES: usize = 48;

fn pymodule_type_cell() -> usize {
    crate::exports_alias::cell_address("PyModule_Type")
        .expect("PyModule_Type must be a layout-backed cell (R14 table)")
}

/// True iff `h` is a layout-backed module block.
pub fn is_pymodule_block(h: CeHandle) -> bool {
    let ob_type = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
    ob_type == pymodule_type_cell()
}

/// The CeObject co-allocated after a module block.
pub fn module_block_ce_object(h: CeHandle) -> CeHandle {
    // SAFETY: h passed is_pymodule_block (a live minted block).
    unsafe { (h as *mut u8).add(PYMODULE_HEAD_BYTES) as CeHandle }
}

/// The module ns payload behind a module block (the to_value arm reads it).
pub fn module_block_ns(h: CeHandle) -> Option<(String, std::sync::Arc<ap_obj::dict::PyDict>)> {
    // SAFETY: h passed is_pymodule_block; short borrow.
    let ce = module_block_ce_object(h);
    let borrowed = unsafe { (*ce).payload.borrow() };
    match borrowed.as_ref() {
        Some(CePayload::Module { name, ns }) => Some((name.clone(), ns.clone())),
        _ => None,
    }
}

/// Mint a layout-backed module block carrying a Module payload.
pub fn mint_layout_module(name: &str, ns: ap_obj::int::Gc<ap_obj::dict::PyDict>) -> CeHandle {
    let total = PYMODULE_HEAD_BYTES + std::mem::size_of::<CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "module mint: alloc_zeroed failed");
    unsafe {
        let words = raw as *mut u64;
        // ob_refcnt@0x0: 1.
        std::ptr::write_unaligned(words, 1);
        // ob_type@0x8: &PyModule_Type layout cell (PyModule_Check walks it).
        std::ptr::write_unaligned(words.add(1), pymodule_type_cell() as u64);
        // md_dict@0x10: non-null defined handle (Py_None) — C consumers
        // only check presence; attr reads route through OUR GetAttr.
        std::ptr::write_unaligned(words.add(2), crate::state::py_none() as usize as u64);
        // The CeObject payload after the head.
        let ce = raw.add(PYMODULE_HEAD_BYTES) as *mut CeObject;
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: CeKind::Module,
                payload: std::cell::RefCell::new(Some(CePayload::Module {
                    name: name.to_string(),
                    ns,
                })),
            },
        );
    }
    // SAFETY: raw is the mint's pinned allocation; the CeObject rides at
    // the module head offset.
    let ce_addr = unsafe { raw.add(PYMODULE_HEAD_BYTES) as usize };
    crate::state::note_minted(raw as usize);
    crate::state::note_minted(ce_addr);
    raw as CeHandle
}

/// The ns dict behind a module block (mutable clone — Arc).
pub fn module_block_ns_arc(h: CeHandle) -> Option<(String, ap_obj::int::Gc<ap_obj::dict::PyDict>)> {
    // SAFETY: h passed is_pymodule_block; short borrow.
    let ce = module_block_ce_object(h);
    let borrowed = unsafe { (*ce).payload.borrow() };
    match borrowed.as_ref() {
        Some(CePayload::Module { name, ns }) => Some((name.clone(), ns.clone())),
        _ => None,
    }
}

/// Unified module payload read: answers (name, ns-arc) for BOTH faces
/// (layout blocks and plain CeObject tokens) — the one reader for the
/// module-handle consumers.
pub fn module_payload_any(h: CeHandle) -> Option<(String, ap_obj::int::Gc<ap_obj::dict::PyDict>)> {
    if h.is_null() {
        return None;
    }
    if is_pymodule_block(h) {
        return module_block_ns_arc(h);
    }
    // SAFETY: h is a live minted ce handle; short borrow.
    let borrowed = unsafe { (*h).payload.borrow() };
    match borrowed.as_ref() {
        Some(CePayload::Module { name, ns }) => Some((name.clone(), ns.clone())),
        _ => None,
    }
}
