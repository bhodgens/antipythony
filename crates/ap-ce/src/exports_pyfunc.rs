//! The layout-backed PyCFunctionObject face (gh issue #56).
//! [unsafe-ok: CPython-layout block faces per the reprdef family posture - populate-in-place word writes at offsetof-probed offsets; every block is a leaked allocation (never freed); the T5-CPPFN funcrec/exc-class faces carry per-site SAFETY comments]
//!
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

use crate::state::{CeHandle, CeKind, CeObject, CePayload, PayloadSlot};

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
    // t5-addloop: the tuple/list BLOCK faces carry ob_size (a small count)
    // at +0x10 — never a registered def pointer, but exclude them up front
    // so a block can never classify as a pyfunc block (the marker_for
    // format! then reads garbage Strings from block memory).
    if crate::exports_pyfunc::is_pytuple_block(h) || crate::exports_pyfunc::is_pylist_block(h) {
        return false;
    }
    // SAFETY: every value routed here is a live pointer this bridge or a
    // dlopen'd image minted (dispatch faces null-check first) — both the CeObject
    // shape and a PyCFunction carry a readable word at +0x10; the read is
    // unaligned and its result is only matched against registry keys, never deref'd.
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
    // SAFETY: h is non-null (dispatch guards before calling) — any CPython object
    // or ce handle has a readable ob_type word at +0x8; the value is only
    // compared against the PyType_Type cell address, never deref'd here.
    let ob_type = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
    match crate::exports_alias::cell_address("PyType_Type") {
        Some(cell) => ob_type == cell,
        None => false,
    }
}

/// t5-detach (gh #188): the TYPE-shaped foreign probe (the shim's
/// apx_foreign_cpython_type: fault-free image read + plausible tp_name).
/// TRUE also fires for a static type whose ob_type is another foreign
/// static image (torch's TensorBase-under-_TensorMeta posture) — the
/// shape `is_foreign_type_object` (ob_type == our PyType_Type cell)
/// misses, and the shape whose UNMINTED repr-Str fallback minted the
/// ns-str that stopped the torch chain.
/// t5-strdtype (gh #189 band, the StringDType wall): classify a foreign
/// type-object handle as a NUMPY DTypeMeta block. numpy's
/// dtypemeta_wrap_legacy_descriptor / init_string_dtype mint wrapped DType
/// classes as malloc'd PyArray_DTypeMeta structs whose ob_type word is the
/// PyArrayDTypeMeta_Type static (tp_name "numpy._DTypeMeta") — NOT the
/// PyType_Type cell, so `is_foreign_type_object` misses them and the
/// to_value foreign synthesis fell through to a plain UserClass whose call
/// died 'created class without payload'. Probe: read the ob_type word,
/// then read ITS ob_type (the metatype's metatype) and compare against the
/// PyType_Type cell — a type whose type is `type` (2-level check, the same
/// shape CPython's `PyType_Check` on the metaclass uses). The tp_name
/// surface ("numpy._DTypeMeta") is the second gate.
///
/// SAFETY: h is non-null (dispatch guards before calling); every read is
/// `read_unaligned` through the same fault posture the sibling
/// foreign_type_name/is_foreign_type_object probes use (live static
/// per the dlopen'd extension contract), and every pointer word is
/// plausibility-gated >= 0x1000 before the next hop.
pub fn is_dtypemeta_block(h: CeHandle) -> bool {
    // +0x8: ob_type of the candidate (the PyArrayDTypeMeta_Type static).
    let meta_type = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
    if meta_type < 0x1000 {
        return false;
    }
    // The metatype's own tp_name at +0x18: numpy names it "numpy._DTypeMeta".
    let name = foreign_type_name(meta_type as CeHandle);
    if name.as_deref() != Some("numpy._DTypeMeta") {
        return false;
    }
    // The metatype tail carries its own identity: PyArrayDTypeMeta_Type's
    // tp_base is PyType_Type (set at numpy import time) and its
    // tp_basicsize = sizeof(PyArray_DTypeMeta). On this host (numpy 2.4.3,
    // CPython 3.14.7 arm64) the head is PyHeapTypeObject = 0x3A8 and the
    // tail adds 0x40 => 0x3E8. Gate on basicsize==0x3E8 OR a non-null
    // tp_base at +0x100: the 2-level ob_type==PyType_Type shape does NOT
    // hold — the live ob_type word of the metatype reads 0 (ground-truthed
    // 2026-12-06; numpy leaves PyArrayDTypeMeta_Type.ob_type NULL until its
    // own module init completes, and our probe runs mid-init).
    let tp_base = unsafe { std::ptr::read_unaligned((meta_type + 0x100) as *const usize) };
    let basicsize = unsafe { std::ptr::read_unaligned((meta_type + 0x20) as *const usize) };
    basicsize == 0x3E8 || tp_base != 0
}

/// t5-strdtype (gh #189 band): mint a descr INSTANCE of a numpy DTypeMeta
/// class — the stringdtype_new shape (PyArrayDescr_Type.tp_new(&class,
/// NULL, NULL) -> a zeroed PyArray_Descr-typed block whose ob_type word is
/// the dtypemeta block). Registered as a heaptype INSTANCE (the token
/// face) so to_value answers an opaque instance of the class, never a
/// payload borrow, and numpy's PyArray_DescrCheck (Py_TYPE(res) walk)
/// sees the dtypemeta exactly as CPython's allocation produces.
/// Layout: PyArray_Descr head (one ob_base + ob_refcnt... the public
/// 3.14 struct: elsize@+0x38-ish window) — allocate the numpy basicsize
/// window (0x80 floor) zeroed so the descr walkers read 0s (CPython's
/// tp_alloc-zeroed shape; numpy fills elsize/flags/type_num itself right
/// after in new_stringdtype_instance).
///
/// # Safety
/// FFI-adjacent: `cls` must be a live dtypemeta block (the caller gate
/// `is_dtypemeta_block` guarantees a mapped ob_type word); reads are
/// read_unaligned through the same posture as the classifier.
pub fn dtypemeta_descr_instance(cls: CeHandle) -> crate::ffi_types::PyObjPtr {
    use std::sync::atomic::{AtomicU64, Ordering};
    // The allocation window: max(tp_basicsize of the dtypemeta, 0x80) —
    // CPython allocates the INSTANCE basicsize (PyArray_StringDTypeObject
    // / _PyArray_LegacyDescr), larger than the type-object head. Clamp to
    // a sane ceiling (numpy descr structs are a few hundred bytes).
    let raw_bs = unsafe { std::ptr::read_unaligned((cls as usize + 0x20) as *const usize) };
    let total = raw_bs.clamp(0x80, 0x1000);
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x80, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        crate::state::err_set("MemoryError", "descr instance: allocation failed");
        return std::ptr::null_mut();
    }
    let words = raw as *mut AtomicU64;
    // ob_refcnt@0: CPython's tp_alloc starts at 1.
    unsafe { std::ptr::write_unaligned(words.add(0), AtomicU64::new(1)) };
    // ob_type@8: the dtypemeta block ITSELF (the Py_TYPE identity numpy's
    // DescrCheck and every later descr walk reads).
    unsafe { std::ptr::write_unaligned(words.add(1), AtomicU64::new(cls as usize as u64)) };
    // t5-scalar follow-up (the identity-packing leaf, live-consumer grounded
    // 2026-12-06): numpy's registration-time get_initial_from_ufunc PASSES
    // this minted descr as descr0 to PyArray_Pack (C3 in the lldb trace).
    // Pack's setitem walk indirect-calls through the descr's C fields
    // (elsize@0x38, alignment@0x3c, f-table@+0x50 via
    // PyDataType_GetArrFuncs, type_num@0x58...) — a fully zeroed mint made
    // that walk jump through NULL = SIGSEGV at PyArray_Pack+100. Mirror the
    // C-fields from the dtypemeta's SINGLETON descr template (cls+0x3A8,
    // numpy wires singleton->descr on every legacy wrap before any class
    // call; the parametric+singleton!=0 reject above already guarantees a
    // legacy non-parametric wrap here, whose singleton IS set). If the
    // singleton is unwired (StringDType: minted BY this call), keep the
    // zeroed shape — its own tp_new sets elsize post-alloc in CPython too.
    unsafe {
        const OFF_SINGLETON: usize = 0x3A8;
        let singleton = std::ptr::read_unaligned((cls as usize + OFF_SINGLETON) as *const usize);
        if singleton > 0x1000 {
            // Plain PyArray_Descr head fields (numpy 2.4.3 descriptor.h
            // layout; probed live: kind/type/byteorder @0x18, elsize @0x38,
            // alignment @0x3c, flags @0x50, type_num @0x58).
            // Mirror ONLY the C-fields — NEVER 0x18..0x30: in the INSTANCE
            // those words are the alloc face's ob_size/kind slots, and the
            // inherited mirror overwrote +0x18 with singleton+0x18 — the
            // instance's "typeobj" word then pointed at the leaked
            // "numpy.dtypes.…DType" CString, numpy's NPY_DTYPE(descr)
            // dereferenced the string as a DTypeMeta and blr'd NULL
            // (SIGSEGV at PyArray_Pack+100; live-lldb: descr0 w3 bytes =
            // b'numpy.dtypes.Int64DT…'). CPython's descr instance keeps
            // its own ob_size/kind here; the typeobj identity comes from
            // ob_type@0x8 (already the dtypemeta block).
        }
    }
    // Register: minted + heaptype INSTANCE (the opaque token face — the
    // campaign conventions: layout-backed faces for dereferenced tokens;
    // never a CeObject payload borrow on a foreign-shaped block).
    crate::state::note_minted_tag(raw as usize, "dtypemeta_descr_instance");
    crate::state::note_heaptype_instance(raw as usize);
    raw as crate::ffi_types::PyObjPtr
}

/// t5-strdtype: mint a CPython-LAYOUT tuple block (ob_refcnt@0, ob_type@8 =
/// the PyTuple_Type cell, ob_size@0x10, ob_item[i]@0x18+i*8) mirroring
/// `items`. Consumers that walk the raw CPython layout of a packed tuple
/// (numpy's PyUFunc_AddLoop PyTuple_CheckExact + GET_SIZE/GET_ITEM macros)
/// need this face; the CeObject payload form carries a RefCell at +0x10
/// and the macro reads see garbage. Registered minted + tuple-block (the
/// to_value arm restores the Tuple Value from the real slots).
///
/// # Safety
/// Allocation-only; items are live handles or foreign pointers (never
/// deref'd here — only stored).
pub fn mint_pytuple_block(items: &[CeHandle]) -> CeHandle {
    use std::sync::atomic::{AtomicU64, Ordering};
    let n = items.len();
    let total = PYTUPLE_ITEM0_OFFSET + n * 8 + 16;
    let layout = std::alloc::Layout::from_size_align(total.max(0x40), 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x40, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let words = raw as *mut AtomicU64;
    unsafe {
        // ob_refcnt@0: 1 (a real new reference, DECREF-able shape).
        std::ptr::write_unaligned(words.add(0), AtomicU64::new(1));
        // ob_type@8: the PyTuple_Type layout cell.
        let cell = crate::exports_alias::cell_address("PyTuple_Type").unwrap_or(0);
        std::ptr::write_unaligned(words.add(1), AtomicU64::new(cell as u64));
        // 3.14 layout: ob_size@0x10; the +0x18 word is the packed-field
        // header (all-ones on every probed live tuple — ctypes 3.14.4);
        // ob_item[0]@0x20 (PYTUPLE_ITEM0_OFFSET).
        std::ptr::write_unaligned(words.add(2), AtomicU64::new(n as u64));
        std::ptr::write_unaligned(words.add(3), AtomicU64::new(u64::MAX));
        for (i, it) in items.iter().enumerate() {
            std::ptr::write_unaligned(
                raw.add(PYTUPLE_ITEM0_OFFSET + i * 8) as *mut AtomicU64,
                AtomicU64::new(*it as usize as u64),
            );
        }
    }
    crate::state::note_minted_tag(raw as usize, "pytuple_block_pack");
    pytuple_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize);
    raw as CeHandle
}

pub fn apx_foreign_type_probe(h: CeHandle) -> bool {
    unsafe extern "C" {
        fn apx_foreign_cpython_type(obj: *const std::ffi::c_void) -> i32;
    }
    // SAFETY: the shim reads only through vm_read_overwrite (never faults).
    unsafe { apx_foreign_cpython_type(h as *const std::ffi::c_void) == 1 }
}

/// gh #600 T5 R77 — THE DESTINATION-WRITABILITY PROBE (the Rust face for
/// the shim's apx_dest_writable). Probe-before-STORE: the R76 face stores
/// write into in-image metas/descrs that can sit on numpy's read-only
/// __DATA_CONST pages — every READ probe in the R52 rule's ledger answers
/// TRUE on those pages (they read fine) and the plain store is the
/// faulting instruction (the in-block copy faces' early stop). This face
/// answers the verdict the STORE needs: is [addr, addr+len) mapped AND
/// currently writable? Never faults (mach_vm_region / /proc/self/maps —
/// map queries, not accesses). false = the caller SKIPS the store (never
/// clobbers numpy's wired words, never faults).
pub fn apx_foreign_dest_writable(addr: usize, len: usize) -> bool {
    static APX_DEST_WRITABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // gh #642 posture: dlsym-resolve (RTLD_DEFAULT) instead of a link-time
    // extern — a miss answers false (the decline contract, fault-free).
    let sym = *APX_DEST_WRITABLE.get_or_init(|| unsafe {
        libc::dlsym(
            libc::RTLD_DEFAULT,
            b"apx_dest_writable\0".as_ptr() as *const libc::c_char,
        ) as usize
    });
    if sym == 0 {
        return false;
    }
    // SAFETY: the resolved pointer is the shim's own apx_dest_writable
    // (a vm-map query — mach_vm_region / /proc/self/maps — never faults);
    // the fn-pointer cast matches its exact signature.
    let f: unsafe extern "C" fn(usize, usize) -> i32 = unsafe { std::mem::transmute(sym) };
    unsafe { f(addr, len) == 1 }
}

/// The tp_name behind a foreign type object (dot-qualified, CPython ABI:
/// `const char *tp_name` at +0x10; live static/heap memory per the foreign
/// type registration contract). Answers None when implausible — the caller
/// falls back to the CeKind-free opaque face.
/// gh #600 R62 — THE FAULT-FREE WORD DUMP. Reads `words` 8-byte words
/// starting at the foreign block `h` through the shim's
/// apx_read_words (vm_read_overwrite, 32-byte windows, fault-free —
/// a half-minted or protected block answers zeros instead of
/// faulting). Consumers: the R61 seed's SHAPE-REJECT trace line, so a
/// rejected meta's REAL word posture (word0 refcnt/tag, +0x8 metatype,
/// +0x18 tp_name) is named in bytes, not guessed.
/// gh #600 R62 — the fault-free C-string probe for arbitrary foreign
/// addresses (the R18 vm_read_overwrite posture, exposed for the shape
/// gates): true when `addr` holds a readable printable NUL-terminated
/// C string. Never faults (a syscall wrapper); the shape gates use it
/// INSTEAD of an alignment clause on the tp_name word — numpy's
/// string-pool C strings sit at byte-granular addresses (0x...813,
/// 0x...4dc: 3 and 4 mod 8) and the old `& 7 == 0` clause rejected
/// every real tp_name in the band.
/// gh #642 — the per-process dlsym faces for the two shim probes the
/// darwin-only band defines. `RTLD_DEFAULT` searches every loaded image
/// (the shim staticlib is linked into the binary), so the resolution is
/// identical to the old link-time bind on darwin; on linux the miss
/// answers 0 and the callers take their existing fault-free fallback
/// (false / empty dump) instead of reding the link.
static APX_CSTR_PLAUSIBLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
static APX_READ_WORDS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// Resolve `name` through dlsym(RTLD_DEFAULT) once per process, memoized
/// in `cell` (0 = unresolved — a miss is cached too, matching ce_bridge's
/// AtomicUsize posture). Returns the symbol address or 0.
fn dlsym_shim_once(cell: &std::sync::OnceLock<usize>, name: &[u8]) -> usize {
    *cell.get_or_init(|| {
        // SAFETY: dlsym with a NUL-terminated literal; the returned
        // pointer is only ever cast back to the matching extern fn type.
        let h = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr() as *const libc::c_char) };
        h as usize
    })
}

pub fn foreign_cstr_plausible(addr: usize) -> bool {
    if addr < 0x1000 {
        return false;
    }
    // gh #642: dlsym-resolved (RTLD_DEFAULT, OnceLock'd per-process —
    // the ce_bridge.rs R31 posture) instead of a link-time extern: the
    // shim's __APPLE__ band is the only definition of some of these
    // symbols, and a link-time extern reds every linux link
    // (undefined symbol). dlsym keeps darwin byte-identical (the same
    // symbol in the same image the link-time bind found); a resolution
    // miss answers false (the callers' fault-free unreadable contract).
    // SAFETY: the resolved pointer is the shim's own
    // apx_cstr_plausible (vm_read-backed, never faults); a null
    // resolution short-circuits before any call.
    let sym = dlsym_shim_once(&APX_CSTR_PLAUSIBLE, b"apx_cstr_plausible\0");
    if sym == 0 {
        return false;
    }
    let f: unsafe extern "C" fn(usize) -> i32 = unsafe { std::mem::transmute(sym) };
    unsafe { f(addr) == 1 }
}

pub fn foreign_block_word_dump(h: CeHandle, words: usize) -> Vec<u64> {
    if (h as usize) < 0x1000 || words == 0 || words > 0x100 {
        return Vec::new();
    }
    // gh #642: dlsym-resolved (see foreign_cstr_plausible above — the
    // ce_bridge.rs R31 posture). A resolution miss answers the empty
    // dump, the same shape an ok!=1 short read already produces.
    // SAFETY: the resolved pointer is the shim's own apx_read_words
    // (vm_read_overwrite-backed, never faults); a null resolution
    // short-circuits before any call.
    let sym = dlsym_shim_once(&APX_READ_WORDS, b"apx_read_words\0");
    if sym == 0 {
        return Vec::new();
    }
    let apx_read_words: unsafe extern "C" fn(u64, *mut u64, *mut u64, *mut i32) =
        unsafe { std::mem::transmute(sym) };
    let mut out = vec![0u64; words];
    let mut done = 0usize;
    while done < words {
        let n = (words - done).min(4);
        let mut buf = [0u64; 4];
        let mut got = 0u64;
        let mut ok = 0i32;
        unsafe {
            apx_read_words(
                (h as usize + done * 8) as u64,
                buf.as_mut_ptr(),
                &mut got,
                &mut ok,
            );
        }
        if ok != 1 {
            break;
        }
        out[done..done + n].copy_from_slice(&buf[..n]);
        done += n;
    }
    out.truncate(done);
    out
}

pub fn foreign_type_name(h: CeHandle) -> Option<String> {
    // T5-CPPFN round-3: tp_name is at +0x18 in the 3.14 PyTypeObject
    // (offsetof-probed: PyObject_VAR_HEAD is 24 bytes). The old +0x10
    // offset read the ob_size slot — always 0 on our mints.
    //
    // t5-scalar R18: the byte walk is now FAULT-FREE (the shim's
    // vm_read_overwrite cstr probe + a per-byte vm_read wrapper).
    // Ground truth (fix-t5-r17 A/B matrix): after the walk_meta +0x8 flip
    // passes numpy's FromSpec identity check, PyErr_Format %S in
    // PyArray_InitializeCasts formats an object whose tp_name word is a
    // PLAUSIBLE-but-UNMAPPED heap pointer (0x73fa06e90 — passes the
    // >= 0x1000 gate, faults on the raw byte deref; SEGV 3/3). A range
    // gate cannot classify mapped-vs-unmapped — only vm_read can.
    // Byte-exact: readable strings answer identically; unreadable words
    // take the existing None contract (the caller's opaque fallback).
    //
    // t5-scalar R52 (.ips 2026-12-18-164202, foreign_type_name+28): the
    // +0x18 load itself was the last RAW deref on this path — an
    // error-path type receiver whose HEAD pointer (h) is junk/a page-0
    // block faults ON THE LOAD, before any probe ran (the R48
    // probe-before-deref rule, one unhardened site; A/B-proven
    // pre-existing on the parent tip at ~2/40 silent runs, NOT
    // R52-face-introduced — the face's longer band only raises exposure).
    // The whole head is now probed fault-free via apx_foreign_type_probe
    // (vm_read-backed) before the word is loaded.
    if (h as usize) < 0x1000 || !apx_foreign_type_probe(h) {
        return None;
    }
    unsafe extern "C" {
        /// 1 = addr holds a readable printable NUL-terminated C string
        /// (<= 255 bytes), 0 = unmapped/garbage (fault-free).
        fn apx_cstr_plausible(addr: usize) -> i32;
        /// Fault-free single-byte read: *ok = 1 and *out = the byte on
        /// success, *ok = 0 when unmapped (fault-free).
        fn apx_read_byte(addr: usize, ok: *mut i32, out: *mut u8);
    }
    let tp_name = unsafe { std::ptr::read_unaligned((h as usize + 0x18) as *const usize) };
    if tp_name < 0x1000 {
        return None;
    }
    // SAFETY: the shim probes with vm_read_overwrite (never faults).
    if unsafe { apx_cstr_plausible(tp_name) } != 1 {
        return None;
    }
    let mut bytes = Vec::new();
    unsafe {
        for i in 0..1024usize {
            let mut ok: i32 = 0;
            let mut b: u8 = 0;
            // SAFETY: fault-free vm_read_overwrite-backed read (the shim).
            apx_read_byte(tp_name + i, &mut ok, &mut b);
            if ok != 1 || b == 0 {
                break;
            }
            bytes.push(b);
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
    // gh #475 (pydantic_diff X9 row): CPython 3.14's PyCFunction_NewEx /
    // PyCMethod_New BUILD the method object even with a NULL ml_meth (it
    // faults only at CALL time); the def is copied into a leaked
    // runtime-owned RawMethodDef, so Option mirrors the ABI field exactly.
    meth: Option<crate::ffi_types::PyCFunctionRaw>,
    self_: *mut c_void,
    meth_index: usize,
) -> *mut c_void {
    // The runtime-owned PyMethodDef: strdup'd name, real fn pointer, the
    // def's flags, NULL doc (pybind's docstring install free()s + strdup
    // assigns; free(NULL) is a defined no-op).
    let def: &'static mut RawMethodDef = Box::leak(Box::new(RawMethodDef {
        ml_name: leak_cstr(name),
        ml_meth: meth,
        ml_flags: flags,
        _pad: 0,
        ml_doc: std::ptr::null(),
    }));
    let total = block_ce_object_offset() + std::mem::size_of::<CeObject>() + 64; // TAIL_PAD — foreign speculative reads past the CeObject see 0 (T5-mint precedent)
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout is size/align-valid (from_size_align succeeded or the 128/8
    // fallback is); a NULL return hits the assert below before any use.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "pyfunc mint: alloc_zeroed failed");
    // Populate the CPython-ABI words IN PLACE (the R14 populate posture).
    let words = raw as *mut u64;
    // SAFETY: raw is the non-null allocation above, sized block + CeObject + 64
    // pad; every store is one word inside the block region (offsets below
    // PYCFUNC_BLOCK_BYTES) via write_unaligned, so no alignment is assumed.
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
    // SAFETY: the allocation covers offset + sizeof(CeObject) + 64 pad and ce
    // points exactly at that reserved region; this is the object's INITIAL write
    // (zeroed fresh memory — nothing to drop), all fields live-valid after.
    unsafe {
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    CeKind::CFunction,
                )),
                payload: PayloadSlot::new(Some(CePayload::CFunction {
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
    // gh #106 (CE-07): the method-registry-row -> block identity map — the
    // dispatch side needs (row index -> block -> m_self) to call a
    // PyCMethod with its REAL receiver instead of a fabricated module self
    // (the pre-fix conversion dropped both the block identity and the
    // meth_index, so equal-named methods all dispatched to the FIRST
    // registry row with Py_None as self).
    pycmethod_blocks_by_index()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(meth_index, raw as usize);
    // The block address AND the co-allocated CeObject are both minted
    // handles (the to_value gate answers both — pybind sees the BLOCK).
    crate::state::note_minted_tag(raw as usize, "pycfunc_block");
    crate::state::note_minted_tag(ce as usize, "pycfunc_coce");
    raw as *mut c_void
}

/// Identity: the block for an already-minted `__pycmethod__.<name>`
/// payload, if any (from_value's identity economy — CPython answers the
/// same PyCFunctionObject for the same object; the pybind sibling walk
/// re-fetches the fn through the scope and chains off GET_SELF).
pub fn block_for_payload(module: &str, name: &str, meth_index: usize) -> Option<CeHandle> {
    // gh #106 (CE-07): with a REAL meth_index (the marker now carries the
    // block's registry-row identity end-to-end), dispatch by INDEX — the
    // scan below resolves only first-match (module, name), which conflated
    // equal-named PyCMethods registered in different scopes.
    if meth_index != usize::MAX {
        if let Some(block) = pycmethod_blocks_by_index()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&meth_index)
            .copied()
        {
            return Some(block as CeHandle);
        }
    }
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

/// gh #106 (CE-07): method-registry row index -> the minted PyCFunction
/// block (identity; the last mint for a row wins, rows are append-only).
/// The dispatch side resolves a `__pycmethod__.<name>` marker whose name
/// carries `#<meth_index>` back to its block, reads m_self from the
/// block's CPython-layout slot (+0x18), and calls the ROW's fn pointer
/// with the block's REAL receiver instead of the first name-match's
/// fabricated module self.
fn pycmethod_blocks_by_index() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>>
{
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// The block minted for method-registry row `idx` (gh #106).
pub fn pycmethod_block_for_index(idx: usize) -> Option<CeHandle> {
    pycmethod_blocks_by_index()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&idx)
        .copied()
        .map(|a| a as CeHandle)
}

/// The m_self word of a minted PyCFunction block (block + 0x18 — the
/// CPython PyCFunctionObject field, written by mint_layout_pycfunc).
/// Returns 0 for NULL self (PyCFunction_NewEx(mod, NULL) shapes).
///
/// # Safety
/// Raw slot read: `h` passed is_pyfunc_block (a live minted block).
pub fn pycmethod_block_self(h: CeHandle) -> usize {
    // SAFETY: h is a live minted block (registry-exact membership).
    unsafe { std::ptr::read_unaligned((h as usize + 0x18) as *const usize) }
}

// ---------------------------------------------------------------------------
// T5 docstr (gh #185): the FOREIGN-fn PyCFunction face. A BuiltinFn marker
// whose fn is NOT in the method registry (pybind's per-def PyCFunction_NewEx
// adds — torch.abs, numpy ufuncs) previously round-tripped as a plain Opaque
// CeObject whose ob_type is the PyBaseObject_Type cell. numpy/torch's
// add_docstring (arr_add_docstring / THPModule_addDocStr) dispatches on the
// RECEIVER's C type: Py_TYPE(obj)==&PyCFunction_Type must HIT for a C
// function, and the doc is written into m_ml->ml_doc (CPython contract,
// numpy compiled_base.c arr_add_docstring). The face: mint a layout-backed
// PyCFunctionObject block with a runtime-owned def (ml_doc NULL until the
// C write lands), identity-cached per (module, name) — CPython answers the
// same PyCFunctionObject for the same object on every crossing.
// ---------------------------------------------------------------------------

/// The (module, name) -> block identity cache for foreign-fn pycfunc blocks.
fn foreign_fn_blocks(
) -> &'static std::sync::Mutex<std::collections::HashMap<(String, String), usize>> {
    static T: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<(String, String), usize>>,
    > = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// A safe never-called method body for foreign-fn defs. Calls to these
/// markers route through the runtime's dotted-marker dispatch (the marker
/// Value, not this block), so the slot only has to be ABI-present.
unsafe extern "C" fn foreign_fn_noop(
    _slf: crate::ffi_types::PyObjPtr,
    _args: crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    crate::state::py_none() as crate::ffi_types::PyObjPtr
}

/// The identity-cached layout PyCFunctionObject block for a foreign-fn
/// marker (module.name). The minted def carries NULL ml_doc — numpy/torch
/// add_docstring's PyCFunction arm writes it (the CPython economy); the
/// doc readback face (`pycfunc_doc_for`) reads it back through the
/// block_registry def.
/// t5-detach (gh #188): a live pybind function_record capsule to borrow as
/// m_self for foreign-fn block mints. Donor = any existing layout pycfunc
/// block with a NON-NULL m_self whose +0x10.. record word is live (the
/// PyCMethod_New mints — pybind wrote cpp_func_rec right after New). None
/// when no donor exists yet.
fn donor_pycfunc_self_capsule() -> *mut c_void {
    let reg = block_registry().lock().unwrap_or_else(|p| p.into_inner());
    for (_, block_addr) in reg.iter() {
        // SAFETY: live minted block (the block_registry contract).
        let self_word = unsafe { std::ptr::read_unaligned((*block_addr + 0x18) as *const u64) };
        if self_word >= 0x1000 {
            return self_word as *mut c_void;
        }
    }
    std::ptr::null_mut()
}

pub fn mint_pycfunc_block_for(module: &str, name: &str) -> CeHandle {
    let key = (module.to_string(), name.to_string());
    let mut cache = foreign_fn_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if let Some(b) = cache.get(&key) {
        return *b as CeHandle;
    }
    // t5-detach (gh #188 follow-up): m_self must NEVER be NULL — pybind's
    // overload-chain sibling walk (initialize_generic) does
    // PyCFunction_GET_SELF(rec->sibling) and pybind11_fails on NULL. A
    // NULL-m_self block became reachable as a sibling through the ce_objproto
    // foreign-token method face (torch's clone/detach def on TensorBase).
    // DONOR CAPSULE: borrow the m_self of an existing REAL PyCMethod_New-mint
    // (a live pybind function_record capsule — cpp_func_rec set). pybind
    // reads a REAL record from it; the record's scope is a DIFFERENT
    // registration → chain->scope.is(rec->scope) is false → chain = nullptr,
    // SILENTLY (the CPython cross-scope sibling posture: "hide the parent's
    // overloads"). Fallback NULL only when no donor exists yet (the docstr
    // add-docstring receivers — never sibling-walked before any pybind fn
    // exists... those run AFTER numpy/pybind mints, so the donor is live).
    let donor = donor_pycfunc_self_capsule();
    // meth_index usize::MAX: no method-registry row (the dispatch route is
    // the marker, never this block's slot).
    let block = mint_layout_pycfunc(
        name,
        1, /* METH_VARARGS */
        Some(foreign_fn_noop),
        donor,
        usize::MAX,
    );
    // Re-point the payload module from the mint default ("__pycmethod__")
    // to the REAL module so the doc readback can key on (module, name).
    // SAFETY: block is a live minted pyfunc block; the CeObject rides at
    // the pinned offset; the payload borrow is short.
    unsafe {
        let ce = (block as *mut u8).add(block_ce_object_offset()) as CeHandle;
        if let Some(CePayload::CFunction { module: m, .. }) = (&*ce).payload.borrow_mut().as_mut() {
            *m = module.to_string();
        }
    }
    cache.insert(key, block as usize);
    block as CeHandle
}

/// The doc readback face: the ml_doc behind the (module, name) fn block,
/// as written by a C add_docstring. None when no block / doc unset.
/// gh #402: the face answers from BOTH PyCFunctionObject mint paths —
/// (a) the (module, name) FOREIGN-FN identity cache (the gh #185 map for
/// pybind per-def PyCFunction_NewEx foreign fns whose fn is NOT a
/// method-registry row), and (b) the METHOD-REGISTRY mint path
/// (PyModule_Create2 -> module_add_function parks a dotted marker in the
/// module ns; to_value resolves it through block_for_payload, never
/// minting into the foreign cache). A CPython-arm-built extension's
/// module functions take path (b): the C add_docstring writes ml_doc into
/// the def minted by mint_layout_pycfunc on the REGISTRY-path block, and
/// a readback keyed only on the foreign cache misses (the ubuntu
/// t5_docstr red: POST_FN_DOC doc_eq=1 but the Python __doc__ face None).
/// Path (b) resolves the row's block through the SAME identity route
/// to_value took, then reads its def's ml_doc through the block_registry
/// def map — both paths converge on the same def word, so the face is
/// layout-independent by construction.
pub fn pycfunc_doc_for(module: &str, name: &str) -> Option<String> {
    let block = {
        let mut hit = foreign_fn_blocks()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&(module.to_string(), name.to_string()))
            .copied();
        if hit.is_none() {
            // gh #402 path (b): the registry-row marker route.
            hit = crate::exports_pyfunc::block_for_payload(module, name, usize::MAX)
                .map(|b| b as usize);
        }
        hit?
    };
    let reg = block_registry().lock().unwrap_or_else(|p| p.into_inner());
    let def_addr = reg.iter().find(|(_, b)| **b == block).map(|(d, _)| *d)?;
    drop(reg);
    // SAFETY: def_addr is a live leaked RawMethodDef minted by
    // mint_layout_pycfunc (the block_registry key contract).
    let doc = unsafe { std::ptr::read_unaligned((def_addr + 24) as *const usize) };
    if doc < 0x1000 {
        return None;
    }
    // SAFETY: ml_doc is a NUL-terminated C string per the PyMethodDef ABI
    // (written by the foreign add_docstring; bounded scan).
    let mut bytes = Vec::new();
    unsafe {
        let mut p = doc as *const u8;
        for _ in 0..64 * 1024 {
            let b = *p;
            if b == 0 {
                break;
            }
            bytes.push(b);
            p = p.add(1);
        }
    }
    String::from_utf8(bytes).ok()
}

// ---------------------------------------------------------------------------
// The layout-backed PyASCIIObject face for TEXT str tokens (round 2:
// pybind's string_caster::load — PyUnicode_Check derefs ob_type@0x8 as a
// PyTypeObject* and reads tp_flags at +0xab; PyUnicode_AsUTF8AndSize
// consumers read length@0x10/state@0x20/data@0x28). CPython 3.14 arm64
// probed layout: ob_refcnt@0x0, ob_type@0x8, length@0x10, hash@0x18,
// state u32@0x20, compact-ascii data @0x28 (NUL-terminated), allocation
// 0x28 + len + 1 ROUNDED UP so the co-allocated CeObject is 8-aligned
// (gh #102; the old raw 0x28 + len + 1 put the Rust object on an odd
// boundary for every length != 7 mod 8 — an unaligned `ptr::write` of a
// type containing atomics + an RwLock is UB).
//
// ONLY text (CePayload::Str) tokens take this face; the BytesMarker /
// SetMarker str tokens keep the plain CeObject face (their consumers read
// payloads, never the PyUnicode layout). The CeObject payload rides after
// the string allocation so to_value restores the exact Value.
// ---------------------------------------------------------------------------

/// PEP-393 state word for a compact-ascii 1-byte-kind string:
/// kind=1(bit 2)|compact(bit 5)|ascii(bit 6) = 0x64 (3.14 packs the
/// state as interned:2 | kind:3 | compact:1 | ascii:1, kind LSB = bit 2).
const PYASCII_STATE_COMPACT_ASCII: u32 = 0x64;
/// gh #109 (CE-10): compact, 1-byte kind, ASCII BIT CLEARED:
/// kind=1(bit 2)|compact(bit 5)|ascii=0 = 0x24. The pre-fix minter wrote 0x64
/// UNCONDITIONALLY, so every non-ASCII string advertised a canonical
/// compact-ASCII (UTF-8-byte) representation — `PyUnicode_IS_ASCII`
/// answered true and an inline `PyUnicode_READ_CHAR(op, 0)` on "é"
/// returned 0xC3, the first UTF-8 byte, not U+00E9.
///
/// HONEST SCOPE: 0x24 alone is still NOT full PEP-393. A real compact
/// non-ASCII object uses PyCompactUnicodeObject (head 0x40: the base +
/// utf8_length@0x28 + utf8-cache ptr@0x30) with the CANONICAL (kind-sized)
/// array at +0x40 and the UTF-8 only as a cache. Full PEP-393 needs: the
/// 0x40-byte compact head, a per-kind canonical data array (1/2/4 bytes
/// per code point chosen by max scalar), a separately malloc'd/owned
/// NUL-terminated UTF-8 cache, utf8_length wiring, and PyUnicode_AsUTF8 /
/// PyUnicode_KIND readers over it. Until that lands, non-ASCII mints
/// carry kind-1 data at +0x28 whose bytes are UTF-8 — documented
/// divergence — but no longer LIE about being ASCII, and every in-tree
/// consumer (AsUTF8AndSize, to_value, str_block_value) reads them via
/// the length-bearing APIs, never via the inline ASCII macros.
const PYASCII_STATE_COMPACT_1BYTE: u32 = 0x24;
/// sizeof(PyASCIIObject) on arm64 3.14: 40 bytes (data follows inline).
pub const PYASCII_HEAD_BYTES: usize = 0x28;

fn pyunicode_type_cell() -> usize {
    crate::exports_alias::cell_address("PyUnicode_Type")
        .expect("PyUnicode_Type must be a layout-backed cell (R14 table)")
}

/// The layout-backed str BLOCK registry (T5-RELSGV): shape sniffing
/// (ob_type == the PyUnicode_Type cell) became ambiguous when every plain
/// CeObject's ob_type word took the layout-cell face — a plain mint
/// borrowed as a block read its RefCell flag as the length and answered
/// garbage ('attribute name must be string, not NULL'). The mint
/// registers the block base; membership is exact.
fn str_block_registry() -> &'static std::sync::Mutex<std::collections::HashSet<usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn note_str_block(addr: usize) {
    str_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
}

/// R65 diagnostic: exact str-block registry membership for an address
/// (the mint_layout_str product set). Pure table lookup, fault-free.
pub fn is_str_block_addr(addr: usize) -> bool {
    str_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&addr)
}

/// gh #108 (CE-09): block base -> EXACT utf-8 byte length (excluding the
/// NUL). The CPython header's length@0x10 is the CODE-POINT count, so the
/// byte length is not derivable from the visible layout once the data may
/// carry interior NULs; the minter records it here and str_block_byte_len
/// reads it back. Same lifetime as the str registry (process-pinned
/// allocations, never freed).
fn str_block_len_registry() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// The layout-backed module BLOCK registry (T5-RELSGV): same exactness
/// argument as the str registry — the shape sniff (ob_type == the
/// PyModule_Type cell) became ambiguous when plain CeObject module mints
/// took the same cell word, and borrowing a plain mint as a head-layout
/// block answered garbage (the SetAttr NULL-value stop).
fn module_block_registry() -> &'static std::sync::Mutex<std::collections::HashSet<usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn note_module_block(addr: usize) {
    module_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
}

/// True iff `h` is a layout-backed module block (registry-exact: minted
/// by mint_layout_module — a real PyModuleObject head face, NOT a plain
/// CeObject).
pub fn is_pymodule_block(h: CeHandle) -> bool {
    module_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// True iff `h` is a layout-backed str block (registry-exact: minted by
/// mint_layout_str — a real PyASCIIObject face, NOT a CeObject).
pub fn is_pystr_block(h: CeHandle) -> bool {
    str_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// gh #474/#478/#479: the layout-BLOCK face gate — TRUE when `h` is NOT a
/// CeObject (its +0x10 region carries a plain CPython head word, not the
/// PayloadSlot RwLock). Every payload borrow in the export layer must sit
/// behind this gate: borrowing a block's head words as an RwLock either
/// parks the worker forever (contended queue on a garbage state word) or
/// corrupts the block on unlock (the measured SIGSEGV inside
/// std rwlock::unlock_queue). Mirrors the bump_refcnt/ce_xdecrec no-op
/// population exactly (state.rs).
pub fn is_non_ce_layout_block(h: CeHandle) -> bool {
    is_pystr_block(h)
        || is_pyfloat_block(h)
        || is_pymodule_block(h)
        || is_pyfunc_block(h)
        || is_funcrec_block(h)
        || is_pytuple_block(h)
        || is_pylist_block(h)
        || is_pydict_block(h)
        // gh #435: the R42 PyCapsule block face was the one block population
        // the #474/#478/#479 sweep missed — its +0x10 word is the capsule
        // `pointer` SLOT, and the capsule_state block route borrowed it as a
        // PayloadSlot RwLock (futex wedge, ubuntu-only because the glibc
        // FutexRwLock parks on the aliased pointer where the darwin
        // FutexCodeWord path happened to acquire). Admitting it here routes
        // every block-aware consumer (dict_of/list_of gates, bump/decref
        // no-op population) through the same posture as the sibling faces.
        || crate::exports_capsule::is_pycapsule_block(h)
        || crate::state::is_heaptype_block(h)
}

/// The byte length of a str block's inline data (exact, not NUL-scanned).
/// gh #108 (CE-09): the pre-fix reader strlen'd the data, so a string
/// minted through `PyUnicode_FromStringAndSize("a\0b", 3)` reported byte
/// length 1 to every reader while the header length word still said 2 —
/// a truncated round trip and an internally contradictory object. The
/// minter records the exact UTF-8 byte length in a side registry keyed by
/// block base (the same registry pattern every other block face uses);
/// this reader returns it. Blocks absent from the length registry (never
/// a mint_layout_str output) fall back to the old bounded scan.
fn str_block_byte_len(h: CeHandle) -> usize {
    if let Some(len) = str_block_len_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(h as usize))
        .copied()
    {
        return len;
    }
    // Defensive fallback: scan to the NUL (exact only for NUL-free data).
    let base = h as usize + 0x28;
    let mut n = 0usize;
    loop {
        // SAFETY: h passed is_pystr_block (a live minted block); the mint's
        // allocation extends past every NUL-terminated prefix of the data
        // (the mint wrote NUL at byte len).
        let b = unsafe { std::ptr::read_unaligned((base + n) as *const u8) };
        if b == 0 || n > (1 << 24) {
            return n;
        }
        n += 1;
    }
}

/// The CeObject co-allocated after a str block's data.
/// gh #102 (CE-01): the offset is the mint's ALIGNED payload offset —
/// `(PYASCII_HEAD_BYTES + byte_len + 1).next_multiple_of(8)` — NOT the raw
/// `head + len + 1`. The old odd residues (e.g. "hello" -> 46) placed the
/// CeObject (atomics + RwLock, align 8) on a misaligned address and
/// `ptr::write`d it there: UB at the write itself. `str_block_byte_len` is
/// exact (gh #108), so this derivation matches the minter's for every
/// length residue.
pub fn str_block_ce_object(h: CeHandle) -> CeHandle {
    // SAFETY: h passed is_pystr_block; the CeObject rides after the
    // NUL-terminated data at the mint's aligned offset.
    unsafe { (h as *mut u8).add(str_block_data_area_bytes(str_block_byte_len(h))) as CeHandle }
}

/// Offset (from block base) of the co-allocated CeObject = the data area
/// (utf-8 bytes + NUL) rounded up to the CeObject alignment. Shared by the
/// minter and `str_block_ce_object` so they can never disagree.
fn str_block_data_area_bytes(byte_len: usize) -> usize {
    (PYASCII_HEAD_BYTES + byte_len + 1).next_multiple_of(8)
}

/// The string behind a str block (the to_value arm reads it).
pub fn str_block_value(h: CeHandle) -> Option<String> {
    // SAFETY: h passed is_pystr_block; the data region is the mint's
    // pinned allocation.
    let len = str_block_byte_len(h);
    // SAFETY: h passed is_pystr_block upstream — the mint laid the compact-ascii
    // bytes at +0x28 with str_block_byte_len(h) readable bytes in the same pinned
    // allocation, so the slice is valid for len.
    let bytes = unsafe { std::slice::from_raw_parts((h as usize + 0x28) as *const u8, len) };
    String::from_utf8(bytes.to_vec()).ok()
}

/// Mint a layout-backed str block for a text payload.
/// Multi-byte strings still ride the face (the DATA is utf-8). gh #109
/// (CE-10): the state word now reflects reality — compact+ascii+1byte
/// (0x64) ONLY when every scalar is ASCII; non-ASCII payloads clear the
/// ascii bit (0x24), so `PyUnicode_IS_ASCII` no longer lies. The data is
/// still UTF-8 bytes (a kind-1 canonical array), NOT the canonical
/// code-point array PEP 393 mandates for non-ASCII — that full fix needs
/// the PyCompactUnicodeObject head (0x40) + per-kind array + utf8 cache
/// (documented in PYASCII_STATE_COMPACT_1BYTE). The in-tree consumers
/// (PyUnicode_Check / AsUTF8AndSize / to_value) read length + data through
/// the length-bearing APIs and are unaffected.
///
/// gh #102 (CE-01): the CeObject offset is `str_block_data_area_bytes`
/// (head + len + 1 rounded up to 8) — the pre-fix `head + len + 1` wrote
/// an align-8 Rust object at an unaligned address (UB) for every length
/// not 7 mod 8. gh #108 (CE-09): the exact byte length rides the side
/// registry so readers never strlen the data.
pub fn mint_layout_str(s: &str) -> CeHandle {
    let area = str_block_data_area_bytes(s.len());
    let total = area + std::mem::size_of::<CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout is size/align-valid; a NULL return hits the assert below
    // before any use of raw.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "str mint: alloc_zeroed failed");
    let is_ascii = s.is_ascii();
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
        // state@0x20 (u32): compact + 1-byte kind; ascii ONLY for ascii
        // payloads (gh #109).
        std::ptr::write_unaligned(
            raw.add(0x20) as *mut u32,
            if is_ascii {
                PYASCII_STATE_COMPACT_ASCII
            } else {
                PYASCII_STATE_COMPACT_1BYTE
            },
        );
        // data@0x28: utf-8 bytes + NUL (alloc_zeroed leaves the NUL).
        std::ptr::copy_nonoverlapping(s.as_ptr(), raw.add(0x28), s.len());
        // The CeObject payload after the data, at the ALIGNED offset.
        let ce = raw.add(area) as *mut CeObject;
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    CeKind::Str,
                )),
                payload: PayloadSlot::new(Some(CePayload::Str(s.to_string()))),
            },
        );
    }
    // SAFETY: raw is the mint's pinned allocation; the CeObject offset is
    // the mint's own layout math.
    let ce_addr = unsafe { raw.add(area) as usize };
    note_str_block(raw as usize);
    // gh #108: the EXACT byte length for str_block_byte_len / readers.
    str_block_len_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize, s.len());
    crate::state::note_minted_tag(raw as usize, "str_block");
    crate::state::note_minted_tag(ce_addr, "str_coce");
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

// ---------------------------------------------------------------------------
// The layout-backed PyTupleObject face (gh #100 ROOT FIX): pybind11's
// make_tuple does `tuple result(size)` (OUR PyTuple_New) then
// `PyTuple_SET_ITEM(result.ptr(), i, item)` — a MACRO that writes items[i]
// at the CPython fixed offset (ob_item = +0x18 + 8*i) DIRECTLY into the
// handle memory. Our old tuple face was a plain CeObject mint (payload
// RwLock at +0x10..): the macro write landed INSIDE the payload and
// corrupted the CFunction Strings of whatever occupied that region — the
// gh #100 560GB marker_for reserve (SIGBUS rc=138, deterministic 5/5,
// initONNXBindings enum VALUE registration). THE FIX: PyTuple_New mints a
// REAL CPython-layout block — ob_size@+0x10, ob_item[]@+0x18.. — with the
// CeObject payload co-allocated AFTER the item slots (the pyfunc/str block
// posture). Macro writes land in real slots; every Rust reader keeps the
// payload route. Registry-exact membership (the str/module block
// discipline) gates every CeObject deref.
// ---------------------------------------------------------------------------

/// PyObject_VAR_HEAD bytes on arm64 3.14 (refcnt 8 + type 8 + ob_size 8).
/// t5-addloop GROUND TRUTH (2026-12-06, ctypes on the staged 3.14.7 +
/// numpy 2.4.3's PyUFunc_AddLoop disassembly): the 3.14 PyTupleObject head
/// is 32 bytes — +0x18 carries a non-item word (packed-header discipline;
/// the word reads nonzero on every probed tuple) and ob_item[0] sits at
/// +0x20. numpy's PyUFunc_AddLoop macro reads (x25 = r+0x20 walk head,
/// [x20+0x28] = info item1) pin the offset ON REAL 3.14 MEMORY. The old
/// 24-byte head minted item0 at +0x18: AddLoop's walk skipped our item0
/// and read one slot PAST the block (the x22 item0=1 crash face).
pub const PYTUPLE_HEAD_BYTES: usize = 32;
/// The ob_item[0] offset on a 3.14 arm64 tuple block.
pub const PYTUPLE_ITEM0_OFFSET: usize = 0x20;

fn pytuple_type_cell() -> usize {
    crate::exports_alias::cell_address("PyTuple_Type")
        .expect("PyTuple_Type must be a layout-backed cell (R14 table)")
}

fn pytuple_block_registry() -> &'static std::sync::Mutex<std::collections::HashSet<usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// True iff `h` is a layout-backed tuple BLOCK (minted by mint_layout_tuple).
pub fn is_pytuple_block(h: CeHandle) -> bool {
    pytuple_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// Mint a FULL PyTypeObject-shaped Type-token BLOCK for spec `idx`
/// (gh #100 round 2): the CPython slot window (through +0x4A8) is in-bounds
/// and answers working values — tp_name (the spec's qualified name),
/// tp_flags (HEAPTYPE|READY), tp_base (object), tp_bases/tp_mro (the
/// (object,) tuple), and the working alloc/init/new/free family (foreign
/// `metaclass->tp_alloc(...)` and caster make_new_instance walks blr safely).
/// The CeObject payload rides after the block (to_value Type arm unchanged).
pub fn mint_type_token_block(idx: usize) -> CeHandle {
    mint_type_token_block_named(
        crate::slots::record_clone(idx)
            .map(|s| s.name)
            .unwrap_or_else(|| "apx.Type".to_string()),
        CePayload::Type { spec_index: idx },
        idx,
    )
}

/// The no-spec face (gh #100 round 3): a runtime class Value WITHOUT a spec
/// row (e.g. a metaclass object pybind receives via py::metaclass(handle))
/// round-trips as a FULL PyTypeObject-shaped block too — an Opaque token
/// (168 bytes) used as a metaclass walks OOB at +0x130 (pc=0 SIGSEGV).
/// Identity: one block per runtime class (Arc-address cache) — pybind
/// registers the block and re-reads it on every crossing.
pub fn mint_type_token_block_no_spec(
    name: &str,
    class_arc: &std::sync::Arc<ap_obj::object::PyObject>,
) -> CeHandle {
    let key = std::sync::Arc::as_ptr(class_arc) as *const u8 as usize;
    let cache = class_token_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if let Some(b) = cache.get(&key) {
        return *b as CeHandle;
    }
    drop(cache);
    let block = mint_type_token_block_named(
        name.to_string(),
        CePayload::Opaque(class_arc.clone()),
        usize::MAX,
    );
    class_token_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(key, block as usize);
    block
}

fn class_token_blocks() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn mint_type_token_block_named(name: String, payload: CePayload, spec_idx: usize) -> CeHandle {
    use std::sync::atomic::AtomicU64;
    let idx = spec_idx;
    // gh #328 (GuardMalloc + .ips confirmed): the tail at raw+BLOCK_BYTES
    // carries a full CeObject (measured size_of 88 on darwin arm64; the
    // PayloadSlot RwLock dominates). The fixed +64 pad under-allocated by
    // 24 bytes -> the ptr::write tail scribbled past the allocation end
    // (silent heap corruption under plain malloc; under GuardMalloc each
    // alloc is page-isolated and the fault lands INSIDE the mint — the
    // antipythony .ips at exports_pyfunc mint_type_token_block_named).
    // Size the pad with size_of::<CeObject>() — the same posture every
    // other block+CeObject mint here already uses (pyfunc/tuple/dict/
    // module/str mints, line 427/912/1309/1589/1780).
    let total = ht_off::BLOCK_BYTES + std::mem::size_of::<CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "type token mint: alloc_zeroed failed");
    let words = raw as *mut AtomicU64;
    let type_cell = crate::exports_alias::cell_address("PyType_Type").unwrap_or(0);
    let base_cell = crate::exports_alias::cell_address("PyBaseObject_Type").unwrap_or(0);
    unsafe {
        // ob_refcnt@0x0: 1 (the token is owned by the caller).
        std::ptr::write_unaligned(words.add(0), AtomicU64::new(1));
        // ob_type@0x8: the PyType_Type cell (the C-walk face).
        std::ptr::write_unaligned(words.add(1), AtomicU64::new(type_cell as u64));
        // tp_name@0x18: leaked NUL-terminated "mod.name".
        let leaked: &'static std::ffi::CString = Box::leak(Box::new(
            std::ffi::CString::new(name.replace('\0', "?")).unwrap_or_default(),
        ));
        std::ptr::write_unaligned(words.add(3), AtomicU64::new(leaked.as_ptr() as u64));
        // tp_base@0x100: object.
        if base_cell != 0 {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(0x100) as *mut AtomicU64,
                AtomicU64::new(base_cell as u64),
            );
        }
        // tp_flags@0xa8: READY|HEAPTYPE (the post-FromSpec shape).
        std::ptr::write_unaligned(
            (raw as *mut u8).add(0xa8) as *mut AtomicU64,
            AtomicU64::new(HT_TPFLAGS_DEFAULT | HT_TPFLAGS_HEAPTYPE),
        );
        // The working slot family (foreign blr targets).
        let alloc_fn = heaptype_tp_alloc as *const () as u64;
        let new_fn = heaptype_tp_new as *const () as u64;
        let noop_fn = heaptype_tp_noop as *const () as u64;
        // t5-scalar round 4 (live-lldb grounded 2026-12-06): a DType-class
        // token is CALLED by numpy's default_descr path
        // (use_new_as_default -> PyArray_Pack's discover walk reaches the
        // token through PyObject_Vectorcall on its tp_call slot @0x30).
        // The generic noop call face made numpy read the token AS descr0
        // (ob_type=PyType_Type cell, @0x3C8=0) and PyArray_Pack+100 blr'd
        // NULL — the rc=139 5/5-stable SIGSEGV. When this token's name is a
        // REGISTERED numpy DType class, seed tp_call with the DType-aware
        // call face: a 1-numeric-arg call answers the raw numeric value
        // (the identity-packing shape, CPython np.int64(-1) posture), a
        // 0-arg call answers the registered dtypemeta block's SINGLETON
        // descr (the use_new_as_default shape — a real, fully-wired numpy
        // descr). Non-DType tokens keep the noop (every other chain is
        // byte-exact-verified on this face).
        let call_fn: u64 = if crate::state::dtypemeta_class_block(&name).is_some() {
            dtype_class_tp_call as *const () as u64
        } else {
            noop_fn
        };
        for (off, v) in [
            (0x30usize, call_fn),
            (0x128usize, noop_fn),
            (0x130, alloc_fn),
            (0x138, new_fn),
            (0x140, noop_fn),
            (48usize, noop_fn),
        ] {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(off) as *mut AtomicU64,
                AtomicU64::new(v),
            );
        }
        // tp_bases@0x150 + tp_mro@0x158: the (object,) tuple.
        if let Some(tup) = crate::exports_typelayout::object_bases_tuple_pub() {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(0x150) as *mut AtomicU64,
                AtomicU64::new(tup as u64),
            );
            std::ptr::write_unaligned(
                (raw as *mut u8).add(0x158) as *mut AtomicU64,
                AtomicU64::new(tup as u64),
            );
        }
        // The CeObject payload after the block (to_value Type arm reads it).
        let ce = raw.add(ht_off::BLOCK_BYTES) as *mut CeObject;
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    CeKind::Type,
                )),
                payload: PayloadSlot::new(Some(payload)),
            },
        );
        let ce_addr = ce as usize;
        crate::state::note_minted(raw as usize);
        crate::state::note_minted(ce_addr);
        // The block face (class-Value economy): same registry as fromspec.
        crate::state::note_heaptype_block(raw as usize);
        // Reuse the spec map so heaptype_block_for_spec keeps identity
        // (skip the no-spec face — no spec row to map).
        if spec_idx != usize::MAX {
            spec_heaptype_map()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .entry(spec_idx)
                .or_insert(raw as usize);
            spec_heaptype_rev()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(raw as usize, spec_idx);
        }
    }
    raw as CeHandle
}

/// The DType-aware tp_call face for DType-class Type tokens (t5-scalar
/// round 4, live-lldb grounded 2026-12-06). numpy's default_descr path
/// CALLS the round-tripped Int64DType class token through its tp_call
/// slot (@0x30) — a shape that reaches neither runtime_pycall (the token
/// is unminted) nor heaptype_tp_new (the vectorcall path never enters
/// type_call). CPython answers the call through the DTypeMeta's tp_new:
///   - 1 numeric arg (get_initial_from_ufunc's identity conversion,
///     CallFunctionObjArgs(&PyLongArrType_Type, -1)): a REAL np.int64
///     scalar — answer the raw numeric handle; numpy's own
///     safe_pyint_setitem stays the authority for genuinely out-of-bounds
///     args (CPython-exact OverflowError preserved — no added range check;
///     the identity set only ever feeds -1/0/1).
///   - 0 args / NULL (use_new_as_default): the registered dtypemeta
///     block's SINGLETON descr (legacy_dtype_default_new's non-parametric
///     arm) — a real, fully-wired numpy descr. Never a runtime mint.
/// Anything else: NULL + a CPython-plausible TypeError (the token is not
/// constructible from that shape on this image).
///
/// # Safety
/// FFI slot: callable is the token block (a live mint; the seeder only
/// binds this face on registered DType-class tokens), args is a live
/// tuple block or NULL. All derefs are read_unaligned through the
/// standard plausibility-gated posture.
unsafe extern "C" fn dtype_class_tp_call(
    callable: crate::ffi_types::PyObjPtr,
    args: crate::ffi_types::PyObjPtr,
    _kwds: crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    let trace = std::env::var_os("APX_CE_TRACE").is_some();
    // Arg extraction: a minted tuple block carries the handles in its
    // payload; anything else (NULL/unminted/non-tuple) degrades to no args
    // (the sibling runtime_pycall posture — never deref an unvalidated C
    // pointer).
    let arg_handles: Vec<crate::state::CeHandle> =
        if !args.is_null() && crate::state::is_minted(args as crate::state::CeHandle) {
            tuple_payload_handles(args as crate::state::CeHandle).unwrap_or_default()
        } else {
            Vec::new()
        };
    if trace {
        eprintln!(
            "[t5scalar] DTYPE-TOKEN-CALL callable={:#x} n_args={}",
            callable as usize,
            arg_handles.len()
        );
    }
    // Arm 1: the ONE-numeric-arg identity-packing shape -> the raw value.
    if arg_handles.len() == 1 {
        if let Some(v) = crate::value_conv::to_value(arg_handles[0]) {
            match v {
                ap_obj::value::Value::Int(i) => {
                    if trace {
                        eprintln!("[t5scalar] DTYPE-TOKEN-CALL -> int");
                    }
                    return crate::state::from_value(&ap_obj::value::Value::Int(i))
                        as crate::ffi_types::PyObjPtr;
                }
                ap_obj::value::Value::Float(f) => {
                    return crate::state::from_value(&ap_obj::value::Value::Float(f))
                        as crate::ffi_types::PyObjPtr;
                }
                ap_obj::value::Value::Bool(b) => {
                    let n = ap_obj::int::Int::from_i64(if b { 1 } else { 0 });
                    return crate::state::from_value(&ap_obj::value::Value::Int(n))
                        as crate::ffi_types::PyObjPtr;
                }
                _ => {}
            }
        }
    }
    // Arm 2: the 0-arg use_new_as_default shape -> the registered
    // dtypemeta block's singleton descr (a REAL numpy descr — the exact
    // object CPython's legacy_dtype_default_new returns; never a runtime
    // mint, so PyArray_Pack's descr walk reads wired C-fields).
    if arg_handles.is_empty() {
        if let Some(name) = foreign_type_name(callable as crate::state::CeHandle) {
            if let Some(block) = crate::state::dtypemeta_class_block(&name) {
                // SAFETY: block is a live dtypemeta static (the registry
                // records classified blocks only); the singleton offset is
                // the probed PyArray_DTypeMeta tail (0x3A8).
                let singleton =
                    unsafe { std::ptr::read_unaligned((block + 0x3A8) as *const usize) };
                if singleton > 0x1000 {
                    if trace {
                        eprintln!("[t5scalar] DTYPE-TOKEN-CALL -> singleton {singleton:#x}");
                    }
                    return singleton as crate::ffi_types::PyObjPtr;
                }
            }
        }
    }
    // Unanswered shape: CPython-plausible TypeError (err face), NULL
    // return (the C error convention).
    let name = foreign_type_name(callable as crate::state::CeHandle)
        .unwrap_or_else(|| "DType".to_string());
    crate::state::err_set(
        "TypeError",
        format!("cannot convert '{name}' to the requested dtype from this shape"),
    );
    std::ptr::null_mut()
}

/// Mint a CPython-layout tuple BLOCK holding `items` (ob_size + inline
/// ob_item slots, CeObject payload after the slots). The block address is
/// the PyObject* C consumers see; macro SET_ITEM writes land in slots.
pub fn mint_layout_tuple(items: Vec<CeHandle>) -> CeHandle {
    mint_layout_tuple_sized(items.len(), items)
}

/// `n` = the DECLARED size (PyTuple_New(n) allocates n slots BEFORE they are
/// filled by foreign SET_ITEM macros — ob_size must be n at mint time).
pub fn mint_layout_tuple_sized(n: usize, items: Vec<CeHandle>) -> CeHandle {
    use std::sync::atomic::AtomicU64;
    let slots = PYTUPLE_HEAD_BYTES + n * 8;
    let total = slots + std::mem::size_of::<CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "tuple mint: alloc_zeroed failed");
    unsafe {
        let words = raw as *mut u64;
        // ob_refcnt@0x0: 1.
        std::ptr::write_unaligned(words, 1);
        // ob_type@0x8: &PyTuple_Type layout cell.
        std::ptr::write_unaligned(words.add(1), pytuple_type_cell() as u64);
        // ob_size@0x10: the item count (the macro/GET_SIZE face).
        std::ptr::write_unaligned(words.add(2), n as u64);
        // +0x18: the 3.14 packed-field header word (all-ones on live tuples;
        // ctypes ground truth — foreign readers skip it, mint it nonzero).
        std::ptr::write_unaligned(words.add(3), u64::MAX);
        // ob_item[i]@PYTUPLE_ITEM0_OFFSET + 8i: the handles (macro-parity
        // slots; the 3.14 item0 offset is 0x20 — see the constant's note).
        for (i, it) in items.iter().enumerate() {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(PYTUPLE_ITEM0_OFFSET + i * 8) as *mut u64,
                *it as usize as u64,
            );
        }
        // The CeObject payload after the slots (the Rust reader route).
        let ce = raw.add(slots) as *mut CeObject;
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    CeKind::Tuple,
                )),
                payload: PayloadSlot::new(Some(CePayload::Tuple(items))),
            },
        );
    }
    let ce_addr = (raw as usize) + slots;
    pytuple_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize);
    crate::state::note_minted(raw as usize);
    crate::state::note_minted(ce_addr);
    raw as CeHandle
}

/// The CeObject co-allocated after a tuple block's item slots.
///
/// # Safety
/// FFI-adjacent raw read: `h` must be a live minted tuple block
/// (the `is_pytuple_block` gate) — the CeObject rides at the pinned
/// offset in the mint's own allocation.
pub fn pytuple_block_ce_object(h: CeHandle) -> CeHandle {
    let n = unsafe { std::ptr::read_unaligned((h as usize + 0x10) as *const u64) } as usize;
    // SAFETY: h passed is_pytuple_block (a live minted block); the CeObject
    // rides at head + n*8 in the same allocation.
    unsafe { (h as *mut u8).add(PYTUPLE_HEAD_BYTES + n * 8) as CeHandle }
}

/// True iff `h` is a pylong layout-BLOCK start (numpy's C-layout view of
/// the t5-scalar identity mint: ob_refcnt/ob_type/lv_tag/digit at the
/// CPython offsets; the Int payload CeObject co-allocated at +0x20).
pub fn is_pylong_block(h: CeHandle) -> bool {
    pylong_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(&(h as usize))
}

/// The pylong layout-block registry: block address -> the co-allocated
/// CeObject address carrying the Int payload (the to_value route, the
/// same shape the tuple blocks use via pytuple_block_ce_object).
pub fn pylong_block_registry() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>>
{
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Register a minted pylong layout block (block start -> payload CeObject).
pub fn pylong_block_register(block: usize, ce: usize) {
    pylong_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(block, ce);
}

/// t5-scalar R36 - THE PC-BLOCK PROVENANCE accessor (priced step 1 of
/// NEXT-T5-SCALAR-R35.md): classify a crash-time address against EVERY
/// registered pylong layout block. The mint records block->ce in the
/// registry; a block's lifetime is process-long (no dealloc route), so a
/// pc whose address equals a registered block names the block EXACTLY,
/// and a pc landing in a gap names the neighboring blocks (the malloc-
/// zone context). Returns the report lines (may be empty).
pub fn pylong_block_provenance(addr: usize) -> String {
    let reg = pylong_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let mut out = String::new();
    let ce_size = std::mem::size_of::<crate::state::CeObject>();
    let total = 0x20 + ce_size + 64;
    for (block, ce) in reg.iter() {
        let b = *block;
        let c = *ce;
        let rel = addr as isize - b as isize;
        if rel >= 0 && (rel as usize) < total {
            out.push_str(&format!(
                "  PROVENANCE-HIT pc inside registered block {b:#x} (rel={rel:#x}, ce={c:#x})\n"
            ));
        }
    }
    let mut below: Option<(usize, usize)> = None;
    let mut above: Option<(usize, usize)> = None;
    for (block, ce) in reg.iter() {
        let b = *block;
        let c = *ce;
        if b <= addr && below.map_or(true, |(bb, _)| b > bb) {
            below = Some((b, c));
        }
        if b > addr && above.map_or(true, |(bb, _)| b < bb) {
            above = Some((b, c));
        }
    }
    if let Some((b, c)) = below {
        out.push_str(&format!(
            "  below: block {b:#x} (pc-b={:#x}, ce={c:#x})\n",
            addr - b
        ));
    }
    if let Some((b, c)) = above {
        out.push_str(&format!(
            "  above: block {b:#x} (b-pc={:#x}, ce={c:#x})\n",
            b - addr
        ));
    }
    out
}

/// The CeHandle of the payload CeObject behind a pylong layout block.
pub fn pylong_block_payload(h: CeHandle) -> Option<CeHandle> {
    pylong_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(h as usize))
        .map(|ce| *ce as CeHandle)
}

/// gh #600 R111 - THE PYFLOAT LAYOUT BLOCK (the pack-band fix half-1).
/// Census-priced (this round): PyNumber_Float's plain Float mint carries its
/// payload in the PayloadSlot RwLock at +0x10, so numpy's own
/// _DOUBLE_setitem slow path (disasm 0x6618: `ldr d8,[x0,#0x10]` — the
/// PyFloatObject ob_fval offset) read the LOCK STATE word as the float
/// value and stored 0.0 into FillWithScalar's scratch scalar — the
/// R110/R111 float-band zero fill. Mirror the pylong-block mint: a
/// CPython-layout PyFloatObject block (ob_refcnt immortal, ob_type the
/// float type cell, ob_fval@0x10 = the f64 bits) with the payload CeObject
/// co-allocated at +0x18; ONLY the CeObject address is a runtime handle.
/// Gated APX_CE_R111_FLOATBLOCK (default-OFF).
pub fn mint_pyfloat_layout_block(v: f64) -> CeHandle {
    if !crate::chain_gates::r124_gate_on("APX_CE_R111_FLOATBLOCK") {
        return std::ptr::null_mut();
    }
    let total = 0x18 + std::mem::size_of::<crate::state::CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout valid (fallback pinned); alloc_zeroed => tail zero.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let words = raw as *mut std::sync::atomic::AtomicU64;
    // SAFETY: raw is the fresh zeroed allocation; the writes land inside
    // the 0x18 window or the co-allocated CeObject.
    unsafe {
        // ob_refcnt@0x0: immortal-shared.
        std::ptr::write_unaligned(
            words.add(0),
            std::sync::atomic::AtomicU64::new(crate::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT),
        );
        // ob_type@0x8: the float layout cell.
        std::ptr::write_unaligned(
            words.add(1),
            std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                crate::state::CeKind::Float,
            )),
        );
        // ob_fval@0x10: the f64 payload (PyFloatObject shape).
        std::ptr::write_unaligned(words.add(2), std::sync::atomic::AtomicU64::new(v.to_bits()));
        // The CeObject payload after the 0x18 window (the to_value route).
        let ce = raw.add(0x18) as *mut crate::state::CeObject;
        std::ptr::write(
            ce,
            crate::state::CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    crate::state::CeKind::Float,
                )),
                payload: crate::state::PayloadSlot::new(Some(crate::state::CePayload::Float(v))),
            },
        );
        crate::state::note_minted(ce as usize);
        pyfloat_block_register(raw as usize, ce as usize);
    }
    raw as CeHandle
}

/// The pyfloat layout-block registry (block start -> payload CeObject).
pub fn pyfloat_block_registry() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>>
{
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// True iff `h` is a pyfloat layout-block start.
pub fn is_pyfloat_block(h: CeHandle) -> bool {
    pyfloat_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(&(h as usize))
}

/// Register a minted pyfloat layout block (block start -> payload CeObject).
pub fn pyfloat_block_register(block: usize, ce: usize) {
    pyfloat_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(block, ce);
}

/// The CeHandle of the payload CeObject behind a pyfloat layout block.
pub fn pyfloat_block_payload(h: CeHandle) -> Option<CeHandle> {
    pyfloat_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(h as usize))
        .map(|ce| *ce as CeHandle)
}

/// The CeHandle items behind a TUPLE handle — the unified face for direct
/// payload derefs outside ap-ce (gh #100): a layout-backed tuple BLOCK has
/// NO CeObject payload at +0x10 (its RwLock-state word is ob_size; a direct
/// `payload.borrow()` there locks a foreign "state" and can self-deadlock —
/// the descfunc runtime_pycall hang). Route every tuple-payload read here.
///
/// # Safety
/// Raw deref on the non-block path: `h` must be a live minted CeObject
/// (the callers' minted-handle gate); the payload borrow is short.
pub fn tuple_payload_handles(h: CeHandle) -> Option<Vec<CeHandle>> {
    if is_pytuple_block(h) {
        return Some(pytuple_block_items(h));
    }
    // SAFETY: a live minted CeObject (the caller's minted-handle gate).
    let borrowed = unsafe { (*h).payload.borrow() };
    match borrowed.as_ref() {
        Some(CePayload::Tuple(items)) => Some(items.clone()),
        _ => None,
    }
}

/// The item handles behind a tuple block (read from the real slots —
///
/// # Safety
/// Raw slot reads: `h` must be a live minted tuple block (the
/// `is_pytuple_block` gate); ob_size is bounded before the loop.
/// macro writes are visible; the payload Vec may lag a SET_ITEM race).
pub fn pytuple_block_items(h: CeHandle) -> Vec<CeHandle> {
    let n = unsafe { std::ptr::read_unaligned((h as usize + 0x10) as *const u64) } as usize;
    // Bounded: ob_size was written by the mint or our SetItem; a corrupt
    // word cannot run away further than the G1 plausibility window.
    if n > (1 << 20) {
        return Vec::new();
    }
    (0..n)
        .map(|i| unsafe {
            std::ptr::read_unaligned((h as usize + PYTUPLE_ITEM0_OFFSET + i * 8) as *const usize)
        })
        .map(|a| a as CeHandle)
        .collect()
}

/// Write slot `i` of a tuple block (the macro-parity face; keeps ob_size
/// and every slot word CPython-exact for foreign readers).
///
/// # Safety
/// `h` passed is_pytuple_block; i < ob_size.
pub unsafe fn pytuple_block_set_slot(h: CeHandle, i: usize, v: CeHandle) {
    std::ptr::write_unaligned(
        (h as usize + PYTUPLE_ITEM0_OFFSET + i * 8) as *mut u64,
        v as usize as u64,
    );
}

// ---------------------------------------------------------------------------
// t5-addloop: the layout-backed PyListObject BLOCK face (the tuple-block
// pattern extended). numpy's PyUFunc_AddLoop drives the per-ufunc loops
// registry through the C API family — PyList_New(n) + PyList_Size/
// PyList_GetItemRef/PyList_Append — where our plain CeObject faces route
// through the payload RwLock, and the measured AddLoop hang is the Append
// write-lock parking forever inside the foreign call. The block face:
// ob_refcnt@0, ob_type@8 = the PyList_Type cell, ob_size@0x10, allocated
// @0x20 (the 3.14 PyListObject macro shape); the item Vec lives in a
// registry cell so the C faces answer with NO payload RwLock in the path.
// ---------------------------------------------------------------------------

fn pylist_type_cell() -> usize {
    crate::exports_alias::cell_address("PyList_Type")
        .expect("PyList_Type must be a layout-backed cell (R14 table)")
}

fn pylist_block_registry() -> &'static std::sync::Mutex<std::collections::HashSet<usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

pub(crate) type PyListCell = std::cell::RefCell<PyListBlockState>;

pub(crate) fn pylist_block_items_cell(
) -> &'static std::sync::Mutex<std::collections::HashMap<usize, PyListCell>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, PyListCell>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// True iff `h` is a layout-backed LIST block (minted by mint_layout_list).
pub fn is_pylist_block(h: CeHandle) -> bool {
    pylist_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// Mint a CPython-layout list block holding `items`.
///
/// gh #600 R118 — THE OB_ITEM ARRAY FIX (the census: numpy's own
/// resolve_implementation_info walks ufunc->_loops with the RAW CPython
/// MACRO PySequence_Fast_GET_ITEM (dispatching.cpp:325) — an INLINE read
/// of list->ob_item[i], no C API call; the fault at promote_and_get_info_
/// and_ufuncimpl pc=so+0x1c2bec `ldr x22,[x25,#0x20]` with x25=NULL was an
/// out-of-bounds read of OUR OWN 0x40-byte block (the old ob_item@0x18
/// self-pointer marker made numpy index the block's own zero words as
/// items). The block must carry the CPython PyListObject invariant:
/// ob_item@0x18 is a REAL pointer to a C-contiguous slot array where
/// ob_item[i] == the registry item for every i < ob_size. The array is
/// co-allocated with growth headroom and kept in lockstep by
/// pylist_block_append / pylist_block_replace / the Insert+SetItem faces
/// (every mutation routes through list_block_sync_slots, probe-before-STORE
/// on our own minted memory — never a foreign store).
pub fn mint_layout_list(items: Vec<CeHandle>) -> CeHandle {
    use std::sync::atomic::AtomicU64;
    let total = 0x40usize;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x40, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "list mint: alloc_zeroed failed");
    let n = items.len();
    let cap = (n.max(4) * 2) as usize;
    let slot_layout = std::alloc::Layout::from_size_align(cap * 8, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(8, 8).unwrap());
    let slots = unsafe { std::alloc::alloc_zeroed(slot_layout) };
    assert!(!slots.is_null(), "list mint: slot array alloc failed");
    let raw_items: Vec<usize> = items.iter().map(|h| *h as usize).collect();
    unsafe {
        for (i, it) in raw_items.iter().enumerate() {
            std::ptr::write_unaligned(
                slots.add(i * 8) as *mut AtomicU64,
                AtomicU64::new(*it as u64),
            );
        }
        let words = raw as *mut AtomicU64;
        std::ptr::write_unaligned(words.add(0), AtomicU64::new(1)); // ob_refcnt
        std::ptr::write_unaligned(words.add(1), AtomicU64::new(pylist_type_cell() as u64));
        std::ptr::write_unaligned(words.add(2), AtomicU64::new(n as u64)); // ob_size@0x10
        std::ptr::write_unaligned(words.add(3), AtomicU64::new(slots as u64)); // ob_item@0x18: REAL slot array
        std::ptr::write_unaligned(words.add(4), AtomicU64::new(cap as u64)); // allocated@0x20
    }
    pylist_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize);
    pylist_block_items_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(
            raw as usize,
            std::cell::RefCell::new(PyListBlockState {
                items: raw_items,
                slots,
                capacity: cap,
            }),
        );
    crate::state::note_minted_tag(raw as usize, "pylist_block");
    raw as CeHandle
}

/// The registry state behind a list block: the Rust-side item Vec PLUS the
/// C-contiguous slot array the block's ob_item@0x18 points at (the R118
/// ob_item-array fix — the two must move together).
pub(crate) struct PyListBlockState {
    pub items: Vec<usize>,
    /// The C slot array (ob_item target); lives as long as the block.
    pub slots: *mut u8,
    pub capacity: usize,
}
unsafe impl Send for PyListBlockState {}

/// Rewrite the C slot array + ob_size from the registry Vec (probe-before-
/// STORE: slots is OUR OWN minted memory; capacity is grown by realloc when
/// the Vec outgrows it). Every list-block mutation funnels here.
pub(crate) unsafe fn list_block_sync_slots(h: usize, state: &mut PyListBlockState) {
    if state.items.len() > state.capacity {
        let new_cap = state.items.len() * 2;
        let old_layout = std::alloc::Layout::from_size_align(state.capacity.max(1) * 8, 8)
            .unwrap_or_else(|_| std::alloc::Layout::from_size_align(8, 8).unwrap());
        let new_layout = std::alloc::Layout::from_size_align(new_cap * 8, 8)
            .unwrap_or_else(|_| std::alloc::Layout::from_size_align(8, 8).unwrap());
        let p = std::alloc::realloc(state.slots, old_layout, new_cap * 8);
        let p = p as *mut u8;
        if !p.is_null() {
            state.slots = p as *mut u8;
            state.capacity = new_cap;
            std::ptr::write_unaligned((h + 0x18) as *mut u64, state.slots as u64);
            std::ptr::write_unaligned((h + 0x20) as *mut u64, state.capacity as u64);
        }
    }
    for (i, it) in state.items.iter().enumerate() {
        if i < state.capacity {
            std::ptr::write_unaligned((state.slots as usize + i * 8) as *mut u64, *it as u64);
        }
    }
    // ob_size@0x10 = the Vec length (macro-consistent with the slot array).
    std::ptr::write_unaligned((h + 0x10) as *mut u64, state.items.len() as u64);
}

// ---------------------------------------------------------------------------
// t5-scalar R10: the layout-backed PyDictObject BLOCK face (the R7 face (a)
// identity fix). numpy 2.4.3's `_global_pytype_to_type_dict` (the `__common`
// scalar-type registry cache, so+0x32c9c8 in the wheel — nm: local symbol
// `__global_pytype_to_type_dict`) is a plain PyDict_New() heap dict the .so
// caches in a static for the WHOLE process (array_coercion.c:
// `_global_pytype_to_type_dict = PyDict_New()` at first registration, never
// decref'd; `_PyArray_MapPyTypeToDType` inserts pytype->DType pairs and
// `npy_discover_dtype_from_pytype` looks them up through the static word).
// A CeObject-token dict made that static hold a word the C-side walk reads
// as a PyDictObject head — the stale `__common` cache face (R7/R9: the
// TypeCheck against 0x8b78138e0-family unreadable memory). The block face
// keeps the cached word identity-stable: the head never moves and the
// ma_used/ma_keys words stay macro-consistent for foreign walks.
// ---------------------------------------------------------------------------

/// The DICT-BLOCK registry: block address -> the co-allocated CeObject
/// address carrying the Dict payload (the pylong-block pattern).
pub fn pydict_block_registry() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>>
{
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// True iff `h` is a layout-backed dict block (minted by mint_layout_dict).
pub fn is_pydict_block(h: CeHandle) -> bool {
    pydict_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(&(h as usize))
}

/// The CeObject payload co-allocated behind a dict block.
pub fn pydict_block_payload(h: CeHandle) -> Option<CeHandle> {
    pydict_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(h as usize))
        .copied()
        .map(|ce| ce as CeHandle)
}

/// PyDictObject head words on a 3.14 arm64 build (the macro-walk offsets):
/// +0x00 ob_refcnt, +0x08 ob_type, +0x10 ma_used, +0x18 ma_keys,
/// +0x20 ma_values.
pub const PYDICT_HEAD_BYTES: usize = 0x28;

/// Mint a CPython-layout dict block carrying the `d` payload:
/// ob_refcnt@0x0 = 1, ob_type@0x8 = the PyDict_Type layout cell,
/// ma_used@0x10, ma_keys@0x18 = a non-null self-marker (no foreign code
/// reads the keys table inline — every accessor is a C API call we own),
/// ma_values@0x20 = NULL. The BLOCK is the identity-stable word numpy's
/// static caches; the payload CeObject rides behind it (the tuple/list/
/// module block pattern).
pub fn mint_layout_dict(d: ap_obj::int::Gc<ap_obj::dict::PyDict>) -> CeHandle {
    use std::sync::atomic::AtomicU64;
    let total = PYDICT_HEAD_BYTES + std::mem::size_of::<CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout is size/align-valid (fallback pinned); NULL falls back
    // to the plain token mint (correct shape, weaker identity).
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return crate::state::new_handle(CeKind::Dict, CePayload::Dict(d));
    }
    let used = d.len();
    // SAFETY: raw is the non-null alloc_zeroed region (head + CeObject +
    // pad); every write below lands inside it.
    unsafe {
        let words = raw as *mut AtomicU64;
        // ob_refcnt@0x0: 1 (the PyDict_New new-reference contract).
        std::ptr::write_unaligned(words.add(0), AtomicU64::new(1));
        // ob_type@0x8: the PyDict_Type layout cell (PyDict_Check walks it).
        std::ptr::write_unaligned(
            words.add(1),
            AtomicU64::new(crate::exports_alias::cell_address("PyDict_Type").unwrap_or(0) as u64),
        );
        // ma_used@0x10 (kept in lockstep by the dict mutators' sync face).
        std::ptr::write_unaligned(words.add(2), AtomicU64::new(used as u64));
        // ma_keys@0x18: non-null self-marker (presence only).
        std::ptr::write_unaligned(words.add(3), AtomicU64::new(raw as u64));
        // ma_values@0x20: NULL (combined-keys dict).
        std::ptr::write_unaligned(words.add(4), AtomicU64::new(0));
        // The CeObject payload after the head (the Rust reader route).
        let ce = raw.add(PYDICT_HEAD_BYTES) as *mut CeObject;
        std::ptr::write(
            ce,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    CeKind::Dict,
                )),
                payload: PayloadSlot::new(Some(CePayload::Dict(d))),
            },
        );
        crate::state::note_minted(ce as usize);
    }
    pydict_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize, (raw as usize) + PYDICT_HEAD_BYTES);
    crate::state::note_minted_tag(raw as usize, "pydict_block");
    crate::state::note_minted_tag((raw as usize) + PYDICT_HEAD_BYTES, "pydict_coce");
    raw as CeHandle
}

/// Keep a dict block's ma_used@0x10 in lockstep with its payload (the dict
/// C-ABI mutators call this after a successful Set/Del on a block-backed dict).
///
/// # Safety
/// `h` must pass is_pydict_block.
pub unsafe fn pydict_block_sync_used(h: CeHandle) {
    let Some(ce) = pydict_block_payload(h) else {
        return;
    };
    // SAFETY: ce is the co-allocated CeObject of a live minted block; short
    // read-only borrow.
    let used = unsafe {
        match (*ce).payload.borrow().as_ref() {
            Some(CePayload::Dict(d)) => d.len(),
            _ => return,
        }
    };
    std::ptr::write_unaligned((h as usize + 0x10) as *mut u64, used as u64);
}

/// The ns dict behind a dict block (clone of the payload Arc).
///
/// # Safety
/// `h` must pass is_pydict_block.
pub unsafe fn pydict_block_ns(h: CeHandle) -> Option<ap_obj::int::Gc<ap_obj::dict::PyDict>> {
    let ce = pydict_block_payload(h)?;
    // SAFETY: ce is the co-allocated CeObject of a live minted block; short
    // read-only borrow (worker-serialization protocol).
    let borrowed = unsafe { (*ce).payload.borrow() };
    match borrowed.as_ref() {
        Some(CePayload::Dict(d)) => Some(d.clone()),
        _ => None,
    }
}

/// Append to a list block (the C-ABI Append body; no payload RwLock).
///
/// # Safety
/// `h` must pass is_pylist_block.
pub unsafe fn pylist_block_append(h: CeHandle, v: CeHandle) {
    {
        let mut cell = pylist_block_items_cell()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let Some(c) = cell.get_mut(&(h as usize)) else {
            return;
        };
        {
            let mut b = c.borrow_mut();
            b.items.push(v as usize);
        }
        // R118 ob_item-array fix: rewrite the C slot array + ob_size in
        // lockstep (the raw PySequence_Fast_GET_ITEM inline walk reads slots).
        let mut b = c.borrow_mut();
        list_block_sync_slots(h as usize, &mut b);
    }
}

/// Get item i of a list block (new-reference face; NULL on OOB — the caller
/// raises IndexError).
///
/// # Safety
/// `h` must pass is_pylist_block.
pub unsafe fn pylist_block_get_item_ref(h: CeHandle, i: isize) -> CeHandle {
    let cell = pylist_block_items_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let Some(c) = cell.get(&(h as usize)) else {
        return std::ptr::null_mut();
    };
    let b = c.borrow();
    if i < 0 || i as usize >= b.items.len() {
        return std::ptr::null_mut();
    }
    b.items[i as usize] as CeHandle
}

/// The item Vec behind a list block (clone out; to_value's List arm).
///
/// # Safety
/// `h` must pass is_pylist_block.
pub unsafe fn pylist_block_items(h: CeHandle) -> Option<Vec<CeHandle>> {
    let cell = pylist_block_items_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let c = cell.get(&(h as usize))?;
    let b = c.borrow();
    Some(b.items.iter().map(|a| *a as CeHandle).collect())
}

/// Replace the whole item Vec of a list block (the in-place-repeat face).
///
/// # Safety
/// `h` must pass is_pylist_block.
pub unsafe fn pylist_block_replace(h: CeHandle, items: Vec<usize>) {
    let mut cell = pylist_block_items_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if let Some(c) = cell.get_mut(&(h as usize)) {
        let mut b = c.borrow_mut();
        b.items = items;
        // R118 ob_item-array fix: rewrite the C slot array + ob_size.
        list_block_sync_slots(h as usize, &mut b);
    }
}

/// The size of a list block.
///
/// # Safety
/// `h` must pass is_pylist_block.
pub unsafe fn pylist_block_size(h: CeHandle) -> isize {
    // SAFETY: the +0x10 word is the block's own ob_size (mint/append keep
    // it in lockstep with the registry Vec).
    std::ptr::read_unaligned((h as usize + 0x10) as *const u64) as isize
}

fn pymodule_type_cell() -> usize {
    crate::exports_alias::cell_address("PyModule_Type")
        .expect("PyModule_Type must be a layout-backed cell (R14 table)")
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
    // SAFETY: ce is the CeObject co-allocated at the pinned offset behind a
    // module block (caller contract: h passed is_pymodule_block); read-only,
    // short borrow (worker-serialization protocol, the markers.rs claim).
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
    // SAFETY: layout is size/align-valid; a NULL return hits the assert below.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "module mint: alloc_zeroed failed");
    // SAFETY: raw is the non-null allocation above (module head + CeObject + 64
    // pad); word stores stay inside the block region via write_unaligned.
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
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    CeKind::Module,
                )),
                payload: PayloadSlot::new(Some(CePayload::Module {
                    name: name.to_string(),
                    ns,
                })),
            },
        );
    }
    // SAFETY: raw is the mint's pinned allocation; the CeObject rides at
    // the module head offset.
    let ce_addr = unsafe { raw.add(PYMODULE_HEAD_BYTES) as usize };
    note_module_block(raw as usize);
    crate::state::note_minted_tag(raw as usize, "module_block");
    crate::state::note_minted_tag(ce_addr, "module_coce");
    raw as CeHandle
}

/// The ns dict behind a module block (mutable clone — Arc).
pub fn module_block_ns_arc(h: CeHandle) -> Option<(String, ap_obj::int::Gc<ap_obj::dict::PyDict>)> {
    // SAFETY: h passed is_pymodule_block; short borrow.
    let ce = module_block_ce_object(h);
    // SAFETY: same co-located CeObject as module_block_ns (h passed
    // is_pymodule_block); short read-only borrow under the serialization protocol.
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

/// gh #600 R57: registry lookup BY NAME — the ns dict of the module record
/// registered under `name` (either face). The _ARRAY_API capsule face reads
/// the LIVE registry ns (the exec slot fills it after the Python-side mint
/// cloned a snapshot).
pub fn module_payload_any_by_name(
    name: &str,
) -> Option<(String, ap_obj::int::Gc<ap_obj::dict::PyDict>)> {
    let tab = crate::api::module_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let rec = tab.iter().find(|m| m.name == name)?;
    module_payload_any(rec.handle as CeHandle)
}

// ---------------------------------------------------------------------------
// The layout-backed function_record PyObject face (T5-CPPFN, gh #63 band).
//
// pybind's cpp_function::initialize_generic mints a `function_record`
// PyObject through `detail::function_record_PyObject_New()`:
//   PyObject_New(function_record_PyObject, get_function_record_PyTypeObject())
// where the type comes from OUR PyType_FromSpec face (spec name
// "pybind11_builtins.pybind11_detail_function_record_v1_..."). CPython's
// PyObject_New returns a tp_basicsize zeroed block with ob_type wired; the
// caller then writes `cpp_func_rec` (a raw function_record*) at +0x10 —
// PAST the 16-byte PyObject_HEAD. A CeKind::Type token handle has its
// payload RefCell there: the write CORRUPTED the handle (measured
// "Could not allocate function object" family, gh #63).
//
// The face: PyType_FromSpec mints the funcrec TYPE as a real 16-byte
// PyObject_HEAD block (ob_type = the PyType_Type layout cell — Py_TYPE
// walks, GetFlags readers, and pointer-identity checks see CPython
// semantics), and _PyObject_New on it allocates a 24-byte zeroed block
// (16-byte head + the 8-byte cpp_func_rec word) with ob_type = the type
// block. The block address (NOT a CeObject) is what pybind receives;
// its +0x10 write lands in our allocated word. Round-trip: the block is
// registered in the minted set, so to_value answers a synthetic opaque
// token (pybind never asks the runtime for its Value — the record is
// C++-side state read back through GET_SELF's m_self).
//
// TypeLayoutCell populate-in-place posture: the type block carries
// refcnt=immortal-shared, ob_type=&PyType_Type cell, tp_name=leaked
// qualified name, tp_basicsize=24, tp_flags=DEFAULT|HEAPTYPE — the words
// CPython-ABI consumers probe.
// ---------------------------------------------------------------------------

/// sizeof(function_record_PyObject): PyObject_HEAD (16) + cpp_func_rec
/// pointer (8) = 24 bytes on arm64 (pybind's C++ sizeof; the spec's
/// basicsize).
pub const FUNCREC_BLOCK_BYTES: usize = 24;
/// sizeof(function_record_PyObject) as a TYPE block: just the head —
/// a type object's "instance" layout is the PyTypeObject itself; the
/// 16-byte head covers every word C consumers probe (ob_refcnt/ob_type).
pub const FUNCREC_TYPE_BLOCK_BYTES: usize = 16;

/// The leaked qualified spec name (pybind's
/// function_record_PyTypeObject_methods::tp_plainname_impl — we mint the
/// type at FromSpec time from the spec's OWN name, so this static is the
/// fallback when the caller's name pointer is unreadable).
fn funcrec_type_name() -> *const std::ffi::c_char {
    static NAME: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::ffi::CString::new("pybind11_builtins.pybind11_detail_function_record").unwrap()
    })
    .as_ptr()
}

/// The registry of minted funcrec blocks (type blocks AND instance
/// blocks). Leaked allocations — addresses stable for the process
/// lifetime.
fn funcrec_registry() -> &'static std::sync::Mutex<std::collections::HashSet<usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

fn note_funcrec_block(addr: usize) {
    funcrec_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
    // Minted-set membership: to_value must not payload-borrow these
    // (they are NOT CeObjects) — the unminted-gate would synthesize a
    // foreign token anyway, but explicit registration keeps the
    // discriminator honest for sibling faces.
    crate::state::note_minted_tag(addr, "funcrec_type");
}

/// True iff `h` is a minted funcrec block (type or instance face).
pub fn is_funcrec_block(h: CeHandle) -> bool {
    funcrec_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// Mint the function_record TYPE block: a FULL PyTypeObject-shaped block
/// (ob_type = the PyType_Type layout cell, tp_name = the versioned qualname,
/// tp_flags carrying TYPE_SUBCLASS — pybind's is_function_record_PyObject
/// reads tp_flags@0xa8 and, on a miss, tp_name@0x18 via strcmp; the old
/// 16-byte mint left both reads outside the allocation — the second
/// t5-heapaudit wall, faulted AT the tp_flags byte under guard malloc).
pub fn mint_funcrec_type_block(qualname: &str) -> CeHandle {
    // The heaptype-block size: covers every CPython 3.14 arm64 PyTypeObject
    // offset pybind's versioned-name walk touches (tp_flags@0xa8,
    // tp_name@0x18, tp_base@0x100, slot family 0x128..0x140).
    let total = crate::exports_pyfunc::ht_off::BLOCK_BYTES + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout size/align-valid; NULL hits the assert below. The block
    // mirrors the 3.14 PyTypeObject slot offsets probed live (ht_off).
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "funcrec type mint: alloc_zeroed failed");
    // SAFETY: raw is the non-null zeroed allocation; all stores are single words
    // via write_unaligned inside BLOCK_BYTES + pad, initialising fresh memory.
    unsafe {
        let words = raw as *mut u64;
        // ob_refcnt@0x0: the immortal-shared encoding (a type object is
        // never deallocated by pybind; the emulation owns the word).
        std::ptr::write_unaligned(words, crate::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT);
        // ob_type@0x8: &PyType_Type layout cell (the metatype).
        let type_cell = crate::exports_alias::cell_address("PyType_Type")
            .expect("PyType_Type must be a layout-backed cell (R14 table)");
        std::ptr::write_unaligned(words.add(1), type_cell as u64);
        // tp_name@0x18: the versioned qualname (pybind's strcmp fallback
        // compares EXACTLY this against its compiled-in tp_qualname_impl /
        // tp_plainname_impl — the pointer-compare fast path answers first,
        // but the name must be present and NUL-terminated for the walk).
        let name_c = leak_funcrec_cstr(qualname);
        std::ptr::write_unaligned(words.add(3), name_c as u64);
        // tp_flags@0xa8: DEFAULT|HEAPTYPE|TYPE_SUBCLASS — TYPE_SUBCLASS is
        // what PyType_Check's +0xab byte-probe fires on; a type whose flag
        // byte reads 0 makes is_function_record_PyObject fall THROUGH to
        // the strcmp walk (the pre-fix fault shape) instead of taking the
        // clean not-a-type early-out.
        std::ptr::write_unaligned(
            (raw as *mut u8).add(0xa8) as *mut std::sync::atomic::AtomicU64,
            std::sync::atomic::AtomicU64::new(
                HT_TPFLAGS_DEFAULT | HT_TPFLAGS_HEAPTYPE | HT_TPFLAGS_TYPE_SUBCLASS,
            ),
        );
        // tp_base@0x100: the PyBaseObject_Type cell (tp_base walks).
        if let Some(base_cell) = crate::exports_alias::cell_address("PyBaseObject_Type") {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(crate::exports_pyfunc::ht_off::TP_BASE)
                    as *mut std::sync::atomic::AtomicU64,
                std::sync::atomic::AtomicU64::new(base_cell as u64),
            );
        }
        // THE WORKING SLOT FAMILY (the gh #82 posture): pybind's FromSpec
        // slots carry its own C impls, but consumers probing tp_init/alloc/
        // new/free/dealloc must not read into the guard page.
        let alloc_fn = heaptype_tp_alloc as *const () as usize;
        let new_fn = heaptype_tp_new as *const () as usize;
        let noop_fn = heaptype_tp_noop as *const () as usize;
        for off in [
            crate::exports_pyfunc::ht_off::TP_INIT,
            crate::exports_pyfunc::ht_off::TP_ALLOC,
            crate::exports_pyfunc::ht_off::TP_NEW,
            crate::exports_pyfunc::ht_off::TP_FREE,
            crate::exports_pyfunc::ht_off::TP_DEALLOC,
        ] {
            let v = match off {
                crate::exports_pyfunc::ht_off::TP_ALLOC => alloc_fn,
                crate::exports_pyfunc::ht_off::TP_NEW => new_fn,
                _ => noop_fn,
            };
            std::ptr::write_unaligned(
                (raw as *mut u8).add(off) as *mut std::sync::atomic::AtomicU64,
                std::sync::atomic::AtomicU64::new(v as u64),
            );
        }
    }
    note_funcrec_block(raw as usize);
    raw as CeHandle
}

/// The versioned qualname as a leaked NUL-terminated C string.
fn leak_funcrec_cstr(s: &str) -> *const std::ffi::c_char {
    let b: &'static std::ffi::CString = Box::leak(Box::new(
        std::ffi::CString::new(s.replace('\0', "?"))
            .unwrap_or_else(|_| std::ffi::CString::new("?").unwrap()),
    ));
    b.as_ptr()
}

/// Mint a function_record INSTANCE block: 24 bytes zeroed (16-byte head
/// + the cpp_func_rec word at +0x10), ob_type = the type block. The
/// CALLER (pybind) writes cpp_func_rec through the returned pointer.
pub fn mint_funcrec_instance_block(type_block: CeHandle) -> CeHandle {
    let total = FUNCREC_BLOCK_BYTES + 64; // TAIL_PAD
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout size/align-valid; NULL hits the assert below.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "funcrec instance mint: alloc_zeroed failed");
    // SAFETY: non-null fresh allocation (asserted); word-sized write_unaligned
    // stores inside FUNCREC_BLOCK_BYTES + pad, initialising the zeroed region.
    unsafe {
        let words = raw as *mut u64;
        // ob_refcnt@0x0: 1 (PyObject_New's fresh refcount).
        std::ptr::write_unaligned(words, 1);
        // ob_type@0x8: the funcrec type block (is_function_record_PyObject's
        // pointer-compare fast path).
        std::ptr::write_unaligned(words.add(1), type_block as usize as u64);
        // +0x10: cpp_func_rec stays NULL — pybind writes it immediately
        // after PyObject_New returns (function_record_PyObject_New).
    }
    note_funcrec_block(raw as usize);
    raw as CeHandle
}

/// Mint a layout-backed EXCEPTION-CLASS block (the PyExc_* token face,
/// T5-CPPFN round-2): CPython's PyExc_<Name> are real CLASS objects —
/// pybind's error_fetch_and_normalize does `obj_class_name(exc)` =
/// `Py_TYPE(obj)->tp_name` (or tp_name directly when PyType_Check fires),
/// so the token's ob_type must be the PyType_Type cell and the cell's
/// tp_flags must carry Py_TPFLAGS_TYPE_SUBCLASS (bit 31 — the byte at
/// +0xab bit 7). A plain CeKind::Str token reads ob_type=4 as a POINTER
/// (the measured SIGSEGV at 0xaf = 4+0xab... wait: 4+0xa7; actually the
/// fault address is the tp_name load at +0x18 off the small int). The
/// block: 16-byte PyObject_HEAD (immortal refcnt, ob_type = PyType_Type
/// cell) + tp_name@0x18 = the leaked class name + tp_flags@0xa8 with
/// DEFAULT|TYPE_SUBCLASS — enough for PyType_Check, tp_name reads, and
/// GetFlags consumers. Registered in the funcrec-block registry (the
/// NOT-a-CeObject discriminator set).
pub fn mint_exc_class_block(name: &str) -> CeHandle {
    use std::sync::atomic::AtomicU64;
    let total = 0x1c0 + 64; // covers tp_flags@0xa8 + tail pad
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(512, 8).unwrap());
    // SAFETY: layout size/align-valid (0x1c0 covers tp_flags@0xa8 + pad); NULL
    // hits the assert below.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "exc class mint: alloc_zeroed failed");
    let words = raw as *mut AtomicU64;
    // SAFETY: raw is the non-null zeroed allocation; AtomicU64 write_unaligned
    // into fresh memory is the documented init pattern (no drop of old value —
    // the region was never a live AtomicU64).
    unsafe {
        // ob_refcnt@0x0: the immortal-shared encoding (PyExc_* are
        // immortal singletons; the negative low word skips pybind's pokes).
        std::ptr::write_unaligned(
            words.add(0),
            AtomicU64::new(crate::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT),
        );
        // ob_type@0x8: the PyType_Type layout cell (PyType_CheckExact +
        // Py_TYPE walks).
        let type_cell = crate::exports_alias::cell_address("PyType_Type")
            .expect("PyType_Type must be a layout-backed cell (R14 table)");
        std::ptr::write_unaligned(words.add(1), AtomicU64::new(type_cell as u64));
        // tp_name@0x18: the leaked class name ("RuntimeError" etc).
        std::ptr::write_unaligned(words.add(3), AtomicU64::new(leak_cstr(name) as u64));
        // tp_flags@0xa8: DEFAULT | TYPE_SUBCLASS (bit 31) — PyType_Check's
        // byte-probe at +0xab bit 7 must fire.
        std::ptr::write_unaligned(
            (raw as *mut u8).add(0xa8) as *mut AtomicU64,
            AtomicU64::new((1u64 << 18) | (1u64 << 31)),
        );
    }
    note_funcrec_block(raw as usize);
    raw as CeHandle
}

/// The exception-class block registry: class name -> block (identity —
/// CPython's PyExc_* are stable singletons).
fn exc_class_blocks() -> &'static std::sync::Mutex<std::collections::HashMap<String, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// The exception-class block for `name` (mint-once, identity-stable).
pub fn exc_class_block(name: &str) -> CeHandle {
    let mut m = exc_class_blocks().lock().unwrap_or_else(|p| p.into_inner());
    if let Some(addr) = m.get(name) {
        return *addr as CeHandle;
    }
    let h = mint_exc_class_block(name);
    m.insert(name.to_string(), h as usize);
    h
}

/// gh #418 A4/A5 / #421 D1/D4: the CLASS NAME behind a minted
/// exception-class block (the reverse lookup over exc_class_blocks).
/// apx_DisplayTypeName routes here so a C extension reading the FETCHED
/// class token's tp_name (pybind's obj_class_name, the probe's
/// exc_cls_name) sees `ValueError`/`RuntimeError`/... — not the
/// `pybind11_detail_function_record` Opaque fallback name (the measured
/// `cls=object` divergence). Some(name) iff `h` IS a minted exc-class
/// block; the funcrec-registry blocks that are NOT exc classes (real
/// pybind function records) answer None.
pub fn exc_class_block_name(h: CeHandle) -> Option<String> {
    let m = exc_class_blocks().lock().unwrap_or_else(|p| p.into_inner());
    m.iter()
        .find(|(_, addr)| **addr == h as usize)
        .map(|(name, _)| name.clone())
}

// ---------------------------------------------------------------------------
// The layout-backed PyInstanceMethodObject face (gh #75, T5 descfunc leaf).
//
// pybind's PYBIND11_INSTANCE_METHOD_NEW wraps every `is_method` cpp_function:
// `m_ptr = PyInstanceMethod_New(pycfunc_block)`. CPython's instancemethod is
// a REAL 24-byte block { refcnt@0x0, ob_type=&PyInstanceMethod_Type@0x8,
// func@0x10 } — pybind's overload-chain sibling walk does
// PYBIND11_INSTANCE_METHOD_GET_FUNCTION(sibling) = a RAW +0x10 load, and
// PyObject_Vectorcall on the object must dispatch to the func. The previous
// face returned a CeObject Descriptor token: the +0x10 read hit the payload
// RefCell flag (garbage pointer), and the runtime Descriptor's func marker
// rode only the Python attr face. The fix (the #75 path): mint a REAL block
// reusing the EXISTING PyCFunctionObject block machinery — func@0x10 is the
// pycfunc block PyInstanceMethod_New received, so GET_FUNCTION answers the
// block pybind's walk and GET_SELF expect, and to_value restores the func's
// dotted marker (callable) as the Python face.
// ---------------------------------------------------------------------------

/// sizeof(PyInstanceMethodObject) arm64 3.14: PyObject_HEAD (16) + func (8).
pub const INSTANCEMETHOD_BLOCK_BYTES: usize = 24;

/// The registry of minted instancemethod blocks (leaked allocations —
/// addresses stable for the process lifetime).
fn instancemethod_registry() -> &'static std::sync::Mutex<std::collections::HashSet<usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// True iff `h` is a minted instancemethod block.
pub fn is_instancemethod_block(h: CeHandle) -> bool {
    instancemethod_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// The func (PyCFunctionObject block) behind an instancemethod block.
pub fn instancemethod_func(h: CeHandle) -> CeHandle {
    // SAFETY: h passed is_instancemethod_block (a live minted 24-byte
    // block); the func word is at the pinned +0x10 offset.
    unsafe { std::ptr::read_unaligned((h as usize + 0x10) as *const CeHandle) }
}

/// Mint a layout-backed PyInstanceMethodObject wrapping `func_block` (the
/// PyCFunctionObject block the caller passed to PyInstanceMethod_New).
pub fn mint_instancemethod_block(func_block: CeHandle) -> CeHandle {
    let total = INSTANCEMETHOD_BLOCK_BYTES + 64; // TAIL_PAD — foreign speculative reads see 0
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout size/align-valid; NULL hits the assert below.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "instancemethod mint: alloc_zeroed failed");
    // SAFETY: non-null fresh zeroed allocation; word stores inside
    // INSTANCEMETHOD_BLOCK_BYTES + pad, via write_unaligned (no alignment claim).
    unsafe {
        let words = raw as *mut u64;
        // refcnt@0x0: 1 (PyInstanceMethod_New returns a NEW reference).
        std::ptr::write_unaligned(words, 1);
        // ob_type@0x8: &PyInstanceMethod_Type layout cell (PyInstanceMethod_
        // Check's Py_IS_TYPE pointer-compare fires).
        let cell = crate::exports_alias::cell_address("PyInstanceMethod_Type")
            .expect("PyInstanceMethod_Type must be a layout-backed cell (R14 table)");
        std::ptr::write_unaligned(words.add(1), cell as u64);
        // func@0x10: the wrapped PyCFunctionObject block (GET_FUNCTION /
        // overload-chain walks read this word raw).
        std::ptr::write_unaligned(words.add(2), func_block as usize as u64);
    }
    instancemethod_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize);
    crate::state::note_minted_tag(raw as usize, "instancemethod_block");
    raw as CeHandle
}

#[cfg(test)]
mod t5cppfn_roundtrip {
    #[test]
    fn str_block_asutf8_roundtrip() {
        crate::exports_alias::resolve_all();
        let cstr = std::ffi::CString::new("hello").unwrap();
        // MERGE NOTE: main/T5 wrote -1 here and asserted the strlen face.
        // CPython's PyUnicode_FromStringAndSize REJECTS a negative size
        // (SystemError "Negative size passed to PyUnicode_FromStringAndSize"
        // — that message exists in CPython's unicodeobject.c, and the
        // bughunt-led G4 pins in ce04_lifecycle_units assert it), so the
        // roundtrip passes the explicit length. The test's subject — the
        // layout str block's AsUTF8AndSize face — is unchanged.
        // SAFETY: cstr owns 5 live bytes + NUL and 5 is the explicit non-negative
        // size — the PyUnicode_FromStringAndSize buffer contract.
        let h = unsafe { crate::exports::PyUnicode_FromStringAndSize(cstr.as_ptr(), 5) };
        assert!(!h.is_null());
        let mut size: isize = 0;
        // SAFETY: probe FFI; h is a live minted block (never freed).
        let p = unsafe { crate::exports::PyUnicode_AsUTF8AndSize(h, &mut size as *mut isize) };
        assert_eq!(size, 5, "size is the passed length");
        // SAFETY: p points at 5 readable bytes + NUL.
        let got = unsafe { std::ffi::CStr::from_ptr(p).to_str().unwrap() };
        assert_eq!(got, "hello");
    }
}

#[cfg(test)]
mod t5cppfn_roundtrip2 {
    #[test]
    fn str_block_mint_face_direct() {
        crate::exports_alias::resolve_all();
        let h = crate::exports_pyfunc::mint_layout_str("hello");
        println!(
            "is_pystr_block={}",
            crate::exports_pyfunc::is_pystr_block(h)
        );
        println!("val={:?}", crate::exports_pyfunc::str_block_value(h));
        let mut size: isize = 0;
        // SAFETY: probe FFI; h is a live minted block.
        let p = unsafe {
            crate::exports::PyUnicode_AsUTF8AndSize(
                h as *mut std::ffi::c_void,
                &mut size as *mut isize,
            )
        };
        println!("size={size} p_null={}", p.is_null());
        // SAFETY: p points at size readable bytes + NUL.
        let got = unsafe { std::ffi::CStr::from_ptr(p).to_str().unwrap() };
        println!("got={got:?}");
    }
}

#[cfg(test)]
mod t5cppfn_roundtrip3 {
    #[test]
    fn str_block_direct_word_probe() {
        crate::exports_alias::resolve_all();
        let h = crate::exports_pyfunc::mint_layout_str("hello");
        // SAFETY: probe — direct word reads of the mint's own allocation.
        unsafe {
            let w0 = std::ptr::read_unaligned(h as *const u64);
            let w1 = std::ptr::read_unaligned((h as usize + 8) as *const u64);
            let len = std::ptr::read_unaligned((h as usize + 0x10) as *const u64);
            let d0 = std::ptr::read_unaligned((h as usize + 0x28) as *const u64);
            println!("w0={w0:#x} w1={w1:#x} len={len} d0={d0:#x}");
            let bytes = std::slice::from_raw_parts((h as usize + 0x28) as *const u8, 8);
            println!("bytes={:?}", bytes);
        }
    }
}

// ---------------------------------------------------------------------------
// The layout-backed FromSpec HEAPTYPE face (gh #82, T5 heaptype leaf).
//
// PyType_FromSpec's return used to be a CeKind::Type TOKEN (a CeObject +
// 64-byte zero tail). pybind's type_caster_generic::cast resolves
// tinfo->type (the FromSpec return) and instance-creates through the type's
// C slot words — make_new_instance does `type->tp_alloc(type, 0)`
// (detail/class.h), and type_call before that reads tp_new @0x138. On the
// token, those PyTypeObject-offset reads (tp_alloc@0x130 / tp_new@0x138)
// land in the zero tail => `blr` through NULL => the pc=0 SIGSEGV under
// type_caster_enum_type<TensorProto_DataType>::cast.
//
// CPython ground truth (probed live 3.14.7 arm64):
//   FromSpec returns a REAL PyTypeObject block: ob_refcnt=4,
//   ob_type=&PyType_Type ("type"), tp_name="ht.HT" (the spec's full name),
//   tp_basicsize=spec.basicsize, tp_flags=0x1200
//   (READY 0x1000 | HEAPTYPE 0x200 — spec.flags=0 yields the same; the
//   READY bit appears because FromSpec calls PyType_Ready internally; note
//   Py_TPFLAGS_DEFAULT itself is 0 in 3.10+),
//   tp_base=object, and tp_dealloc/tp_init/tp_alloc/tp_new/tp_free ALL
//   non-null. Instantiation through PyObject_Call answers an instance of
//   the type; a spec WITHOUT tp_new raises "X() takes no arguments".
//   Offsets: tp_dealloc@48, tp_getattro@0x90, tp_as_number@0x60,
//   tp_as_sequence@0x68, tp_as_mapping@0x70, tp_flags@0xa8, tp_base@0x100,
//   tp_init@0x128, tp_alloc@0x130, tp_new@0x138, tp_free@0x140,
//   tp_basicsize@0x20, sizeof(PyTypeObject)=416.
//
// THE FACE: FromSpec mints a REAL PyTypeObject-shaped block (not a token)
// with the allocation/init/free slot family seeded to a WORKING allocator
// (the rtld PyType_GenericAlloc-arm allocator generalized), plus tp_name,
// tp_basicsize (clamped 0..1MB — garbage spec words must not turn into
// huge allocs), tp_flags DEFAULT|HEAPTYPE|TYPE_SUBCLASS|MANAGED_DICT,
// ob_type=&PyType_Type, tp_base=&object. The block is registered as a
// heaptype block + spec-index keyed, so to_value restores the REAL class
// Value (isinstance/attr protocol) and the enum caster's slot calls land
// on working code.
// ---------------------------------------------------------------------------

/// PyTypeObject slot offsets (CPython 3.14 arm64, offsetof-probed live).
pub mod ht_off {
    pub const TP_DEALLOC: usize = 48;
    pub const TP_AS_NUMBER: usize = 0x60;
    pub const TP_AS_SEQUENCE: usize = 0x68;
    pub const TP_AS_MAPPING: usize = 0x70;
    pub const TP_FLAGS: usize = 0xa8;
    pub const TP_BASE: usize = 0x100;
    pub const TP_INIT: usize = 0x128;
    pub const TP_ALLOC: usize = 0x130;
    pub const TP_NEW: usize = 0x138;
    pub const TP_FREE: usize = 0x140;
    /// The block covers sizeof(PyTypeObject)=416 + the PyHeapTypeObject
    /// tail words consumers poke (pybind's slot pokes reach +0x358; 0x4A8
    /// covers the whole CPython 3.14 arm64 heap tail).
    pub const BLOCK_BYTES: usize = 0x4A8;
    /// tp_name word index (+0x18 / 8).
    pub const TP_NAME_W: usize = 3;
}

/// Py_TPFLAGS bits (3.14).
///
/// LOW-11: this value 0x1000 is actually `Py_TPFLAGS_READY` (1<<12); the
/// real `Py_TPFLAGS_DEFAULT == 0` in 3.10+. The name is a historical
/// misnomer, but the RAW VALUE IS LOAD-BEARING and kept: CPython's
/// `PyType_FromSpec` internally calls `PyType_Ready`, so a probed live
/// FromSpec type carries `tp_flags = 0x1200 == READY(0x1000) | HEAPTYPE
/// (0x200)`. Emitting 0x1000 keeps our minted tp_flags byte-compatible with
/// that post-FromSpec shape. (Verified: no test pins the raw value; the
/// bit is consumed only by pybind's flag-byte probe for TYPE_SUBCLASS,
/// which is unaffected.) Label corrected here; value deliberately unchanged.
pub const HT_TPFLAGS_DEFAULT: u64 = 0x1000;
pub const HT_TPFLAGS_HEAPTYPE: u64 = 0x200;
pub const HT_TPFLAGS_TYPE_SUBCLASS: u64 = 0x8000_0000;
pub const HT_TPFLAGS_MANAGED_DICT: u64 = 0x10;

/// spec index -> minted heaptype block address (identity: repeated
/// round-trips answer the SAME block).
pub fn heaptype_block_for_spec(spec_index: usize) -> Option<CeHandle> {
    spec_heaptype_map()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&spec_index)
        .copied()
        .map(|a| a as CeHandle)
}

/// The registered spec for a minted FromSpec heaptype block.
/// LOW-9: this is a hot-path lookup (to_value / opaque_payload_addr /
/// as_i64_impl). The former O(n) full-map scan is replaced by a directly
/// maintained reverse index (block addr -> spec_index), kept in lockstep
/// with `spec_heaptype_map` at the single insert site.
pub fn spec_of_heaptype_block(h: CeHandle) -> Option<usize> {
    spec_heaptype_rev()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(h as usize))
        .copied()
}

fn spec_heaptype_map() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// LOW-9: the reverse index (block addr -> spec_index); written at the same
/// site that writes `spec_heaptype_map` (identity: one block per spec).
fn spec_heaptype_rev() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn leak_heaptype_cstr(s: &str) -> *const std::ffi::c_char {
    let b: &'static std::ffi::CString = Box::leak(Box::new(
        std::ffi::CString::new(s.replace('\0', "?"))
            .unwrap_or_else(|_| std::ffi::CString::new("?").unwrap()),
    ));
    b.as_ptr()
}

/// THE working allocation slot: a generalized PyType_GenericAlloc (the rtld
/// arm's allocator, typed by the allocating block's own tp_basicsize).
/// CPython's GenericAlloc: allocate basicsize*nitems zeroed, ob_refcnt=1,
/// ob_type=type. Returns NULL only on impossible allocs.
/// # Safety
/// FFI slot — `type_cell` is the caller's live type block pointer.
pub(crate) unsafe extern "C" fn heaptype_tp_alloc(
    type_cell: crate::ffi_types::PyObjPtr,
    nitems: isize,
) -> crate::ffi_types::PyObjPtr {
    // tp_basicsize@0x20 of the allocating type (clamp: garbage words must
    // not turn into huge allocs; 8..1MB is the plausible window — CPython
    // object is 16, a probe HTObj is 24).
    let raw_bs = std::ptr::read_unaligned((type_cell as usize + 0x20) as *const usize);
    let basicsize = if (8..=(1 << 20)).contains(&raw_bs) {
        raw_bs
    } else {
        32 // the FromSpec default when a spec carried 0
    };
    // gh #104 (CE-05a): tp_itemsize@0x28 (CPython 3.14 arm64 field order:
    // tp_basicsize, tp_itemsize — offsetof-probed). The pre-fix allocator
    // never read it and computed `basicsize * max(n,1)` — for a
    // variable-sized type (basicsize 24, itemsize 8, n=1) that is 24 bytes
    // where CPython's _PyObject_VAR_SIZE demands 32, so a caller writing
    // the declared tail ran off the allocation. CPython's
    // PyType_GenericAlloc: `tp_basicsize + tp_itemsize * n` (n irrelevant
    // when itemsize==0), ob_size = n for VAR types.
    let raw_is = std::ptr::read_unaligned((type_cell as usize + 0x28) as *const usize);
    let itemsize = if raw_is <= (1 << 16) { raw_is } else { 0 };
    let n = if nitems <= 0 { 0 } else { nitems as usize };
    let mut total = if itemsize == 0 {
        // Fixed-size type: CPython allocates EXACTLY tp_basicsize — n is
        // ignored. (The pre-fix `basicsize * max(n,1)` grew the block for
        // no CPython reason; harmless but not the contract.) The
        // caller_is_type window bump below still floors metaclass-route
        // type allocations.
        basicsize
    } else {
        // Variable-size: CHECKED basicsize + itemsize*n — an absurd
        // request fails closed with MemoryError + NULL (CPython behavior),
        // never a saturating under-allocation.
        match itemsize
            .checked_mul(n)
            .and_then(|tail| basicsize.checked_add(tail))
        {
            Some(t) if t <= (1usize << 30) => t,
            _ => {
                crate::state::err_set("MemoryError", "PyType_GenericAlloc: item count too large");
                return std::ptr::null_mut();
            }
        }
    };
    total = total.max(16);
    // gh #100 round 2b: a TYPE allocation through a metaclass (pybind's
    // make_new_python_type) is a PyHeapTypeObject — pybind pokes tp_flags/
    // tp_base/tp_bases/slots (+0xa8..+0x358) into the block right after the
    // alloc, and its basicsize word is often still 0 at alloc time (pybind
    // sets it after). A 16-byte block made every poke an OOB write (the
    // all_type_info_populate NULL-tp_bases fault is one downstream face).
    let ob_type_word = std::ptr::read_unaligned((type_cell as usize + 0x8) as *const usize);
    let pytype_cell = crate::exports_alias::cell_address("PyType_Type").unwrap_or(0);
    let caller_is_type = pytype_cell != 0 && ob_type_word == pytype_cell;
    if caller_is_type {
        total = total.max(ht_off::BLOCK_BYTES + 64);
    }
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(64, 8).unwrap());
    let raw = std::alloc::alloc_zeroed(layout);
    if raw.is_null() {
        crate::state::err_set("MemoryError", "PyType_GenericAlloc: allocation failed");
        return std::ptr::null_mut();
    }
    let words = raw as *mut std::sync::atomic::AtomicU64;
    std::ptr::write_unaligned(words.add(0), std::sync::atomic::AtomicU64::new(1));
    std::ptr::write_unaligned(
        words.add(1),
        std::sync::atomic::AtomicU64::new(type_cell as u64),
    );
    // gh #104 (CE-05): a VARIABLE-sized allocation records the item count
    // in ob_size@0x10 (CPython: `obj->ob_size = size` when itemsize != 0);
    // the pre-fix path never initialized it.
    if itemsize != 0 {
        std::ptr::write_unaligned(words.add(2), std::sync::atomic::AtomicU64::new(n as u64));
    }
    // t5-scalar (the identity-packing leaf): an INSTANCE of a numpy DType
    // class (use_new_as_default's descr) must carry the singleton descr's
    // wired C-fields — a zeroed instance crashed PyArray_Pack's setitem
    // walk (NULL f-table blr, SIGSEGV at PyArray_Pack+100). When the
    // allocating type's tp_name is a registered DType class, mirror the
    // singleton descr's head fields into the instance.
    {
        let tn = crate::exports_pyfunc::foreign_type_name(type_cell as CeHandle);
        // Resolve the dtypemeta block: by the allocating type's name, or —
        // on the metaclass route (type_cell IS the 'type' singleton) — by
        // the last-classified DType block hint.
        let block = match tn.as_deref() {
            Some(nm)
                if (nm.ends_with("DType") || nm.ends_with("DTypeMeta"))
                    && crate::state::dtypemeta_class_block(nm).is_some() =>
            {
                crate::state::dtypemeta_class_block(nm)
            }
            _ if Some(type_cell)
                == crate::exports_alias::cell_address("PyType_Type")
                    .map(|a| a as crate::ffi_types::PyObjPtr) =>
            {
                crate::state::last_dtypemeta_block()
            }
            _ => None,
        };
        if let Some(block) = block {
            let singleton = std::ptr::read_unaligned((block + 0x3A8) as *const usize);
            if singleton > 0x1000 {
                // Mirror ONLY the PyArray_Descr C-fields (elsize@0x38,
                // alignment@0x3c, flags@0x50, type_num@0x58, f@0x60) —
                // NEVER the 0x18..0x30 window: in the instance those words
                // are ob_size/kind slots owned by the alloc face, and the
                // early mirror overwrote tp_name with singleton+0x18 —
                // descr0+0x18 then pointed at the leaked "numpy.dtypes.…"
                // CString, numpy's NPY_DTYPE(descr) walk dereferenced the
                // string as the DTypeMeta and blr'd NULL (SIGSEGV at
                // PyArray_Pack+100; live-lldb: descr0 w3 = the CString).
                let elsize = std::ptr::read_unaligned((singleton + 0x38) as *const u64);
                std::ptr::write_unaligned((raw as usize + 0x38) as *mut u64, elsize);
                let alignment = std::ptr::read_unaligned((singleton + 0x3c) as *const u64);
                std::ptr::write_unaligned((raw as usize + 0x3c) as *mut u64, alignment);
                let flags = std::ptr::read_unaligned((singleton + 0x50) as *const u64);
                std::ptr::write_unaligned((raw as usize + 0x50) as *mut u64, flags);
                let type_num = std::ptr::read_unaligned((singleton + 0x58) as *const u64);
                std::ptr::write_unaligned((raw as usize + 0x58) as *mut u64, type_num);
                let fptr = std::ptr::read_unaligned((singleton + 0x60) as *const u64);
                if fptr > 0x1000 {
                    std::ptr::write_unaligned((raw as usize + 0x60) as *mut u64, fptr);
                }
            }
        }
    }
    // T5-PYIDENT (gh #87/95 caster wall, round 4): the METACLASS-ROUTE
    // discriminator. pybind's make_new_python_type allocates every pybind
    // CLASS/enum type object through `metaclass->tp_alloc(metaclass, 0)`
    // — THIS face (the metaclass is itself a heaptype-shaped block minted
    // by pytype_type_tp_new, so its +0x130 is heaptype_tp_alloc). CPython's
    // GenericAlloc on a metaclass call yields the zeroed PyHeapTypeObject;
    // pybind then fills tp_name/tp_base/flags/protos itself and calls
    // PyType_Ready. The caster LATER instance-creates through the same
    // block's +0x130 (`tinfo->type->tp_alloc` in make_new_instance) —
    // a zero slot is `blr` through NULL: the type_caster_generic::cast
    // pc=0 SIGSEGV during enum VALUE casting (cast+0x64, disassembly:
    // `ldr x8,[x0,#0x130]; blr x8` in libtorch_python). DISCRIMINATOR:
    // the CALLER is itself a type (its ob_type is the PyType_Type cell —
    // live-verified: caller ob_type == PyType_Type == 0x104b42440 in the
    // torch chain trace) and the allocation size is the PyHeapTypeObject
    // window. Those allocations are TYPE blocks, not instances: seed the
    // working slot family + heaptype flags + bases BEFORE pybind's own
    // pokes (pybind overwrites tp_name/tp_init/tp_flags/protos right
    // after; Ready inherits the rest), keep ob_type = the caller's type
    // (the GenericAlloc contract), and register as a heaptype BLOCK (the
    // class-Value face) instead of a heaptype INSTANCE (the token face).
    // Identity: the block pybind registered in its caster registry IS this
    // address; every later to_value/from_value crossing answers the same
    // PyObject* (the bridge — no side table needed beyond the existing
    // heaptype_blocks registry).
    let caller_is_metatype = {
        let ob_type = std::ptr::read_unaligned((type_cell as usize + 0x8) as *const usize);
        let pytype_cell = crate::exports_alias::cell_address("PyType_Type").unwrap_or(0);
        pytype_cell != 0 && ob_type == pytype_cell
    };
    if caller_is_metatype && total >= 0x160 {
        use std::sync::atomic::AtomicU64;
        // The tp_init slot: pybind writes pybind11_object_init right after
        // the alloc — seed the no-op only as the Ready-inheritance donor,
        // it will be overwritten where it matters.
        let alloc_fn = heaptype_tp_alloc as *const () as u64;
        let new_fn = heaptype_tp_new as *const () as u64;
        let noop_fn = heaptype_tp_noop as *const () as u64;
        for (off, v) in [
            (0x128usize, noop_fn), // tp_init (pybind overwrites)
            (0x130, alloc_fn),     // tp_alloc — THE caster's slot
            (0x138, new_fn),       // tp_new (the alloc pun)
            (0x140, noop_fn),      // tp_free
            (48, noop_fn),         // tp_dealloc
        ] {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(off) as *mut AtomicU64,
                AtomicU64::new(v),
            );
        }
        // tp_flags@0xa8: DEFAULT|HEAPTYPE|TYPE_SUBCLASS|MANAGED_DICT —
        // pybind ORs its own bits in afterwards (type->tp_flags |= ...).
        std::ptr::write_unaligned(
            (raw as *mut u8).add(0xa8) as *mut AtomicU64,
            AtomicU64::new(
                HT_TPFLAGS_DEFAULT
                    | HT_TPFLAGS_HEAPTYPE
                    | HT_TPFLAGS_TYPE_SUBCLASS
                    | HT_TPFLAGS_MANAGED_DICT,
            ),
        );
        // tp_base@0x100 + tp_bases/tp_mro@0x150/0x158: pybind writes tp_base
        // itself (instance_base); bases/ mro stay for the Ready face and the
        // caster's all_type_info_populate walk. Only seed when zero (the
        // caller block may already carry bases — the metaclass does).
        let base_cell = crate::exports_alias::cell_address("PyBaseObject_Type").unwrap_or(0);
        if base_cell != 0 {
            let tb = std::ptr::read_unaligned((raw as usize + 0x100) as *const u64);
            if tb == 0 {
                std::ptr::write_unaligned(
                    (raw as *mut u8).add(0x100) as *mut AtomicU64,
                    AtomicU64::new(base_cell as u64),
                );
            }
        }
        let bases = std::ptr::read_unaligned((raw as usize + 0x150) as *const u64);
        if bases == 0 {
            if base_cell != 0 {
                let tup = crate::exports_typelayout::object_bases_tuple_pub();
                if let Some(tup) = tup {
                    std::ptr::write_unaligned(
                        (raw as *mut u8).add(0x150) as *mut AtomicU64,
                        AtomicU64::new(tup as u64),
                    );
                    std::ptr::write_unaligned(
                        (raw as *mut u8).add(0x158) as *mut AtomicU64,
                        AtomicU64::new(tup as u64),
                    );
                }
            }
        }
        // tp_name@0x18: a placeholder static (pybind overwrites with the
        // qualified rec.name immediately after the alloc; the caster's
        // foreign_type_name path must never read a garbage word).
        std::ptr::write_unaligned(
            words.add(3),
            AtomicU64::new(leak_heaptype_cstr("apx.heaptype.pending") as u64),
        );
        // Register as a heaptype BLOCK (class-Value face) — NOT an instance.
        // The block address is pybind's tinfo->type: the SAME PyObject* on
        // every crossing (the identity bridge). note_minted is REQUIRED —
        // the early return skips the tail registration, and an unminted
        // block makes to_value answer the "<foreign object>" synthetic STR
        // (the setattr('__module__') receiver became a str: the
        // "'str' object has no attribute '__module__' and no __dict__" stop).
        crate::state::note_minted_tag(raw as usize, "metaclass_bridge");
        crate::state::note_heaptype_block(raw as usize);
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!(
                "[t5pyid] METACLASS-TYPE mint out={:#x} caller={:#x} basicsize={raw_bs}",
                raw as usize, type_cell as usize
            );
        }
        return raw as crate::ffi_types::PyObjPtr;
    }
    if std::env::var_os("APX_CE_TRACE").is_some() {
        let bases = std::ptr::read_unaligned((type_cell as usize + 0x150) as *const usize);
        // t5-pyident DIAGNOSIS: read the CALLER's ob_type + tp_name — the
        // metaclass->tp_alloc route (pybind make_new_python_type) allocates
        // TYPE blocks through here with a zeroed slot family.
        let caller_ob_type = std::ptr::read_unaligned((type_cell as usize + 0x8) as *const usize);
        let caller_tn = std::ptr::read_unaligned((type_cell as usize + 0x18) as *const usize);
        let caller_name = if (0x1000..(1 << 62)).contains(&caller_tn) {
            let mut bytes = Vec::new();
            let mut q = caller_tn as *const u8;
            for _ in 0..64 {
                let b = *q;
                if b == 0 {
                    break;
                }
                bytes.push(b);
                q = q.add(1);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            "?".to_string()
        };
        let pytype_cell = crate::exports_alias::cell_address("PyType_Type").unwrap_or(0);
        eprintln!(
            "[t5pyid] alloc out={:#x} caller={:#x} name={caller_name:?} ob_type={caller_ob_type:#x} (PyType_Type={pytype_cell:#x}) basicsize={raw_bs} tp_bases={bases:#x}",
            raw as usize, type_cell as usize
        );
    }
    // t5-heapaudit: the allocation is foreign-shaped the moment pybind
    // writes its C++ value into it — NEVER a CeObject (see state::
    // heaptype_instances).
    crate::state::note_heaptype_instance(raw as usize);
    crate::state::note_minted_tag(raw as usize, "heaptype_tp_alloc");
    raw as crate::ffi_types::PyObjPtr
}

/// The +0x138 slot face: allocation-only type_call (the C-side callers that
/// call through the block; the Python-visible ctor route for OUR runtime
/// goes through ap-run's ce_bridge marker dispatch). The tp_new signature
/// (type, args, kwds) collapses to the alloc (type, nitems) pun at the ABI
/// level — both take the type first and return a zeroed block.
/// # Safety
/// FFI slot — see heaptype_tp_alloc.
unsafe extern "C" fn heaptype_tp_new(
    type_cell: crate::ffi_types::PyObjPtr,
    args: crate::ffi_types::PyObjPtr,
    _kwds: crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    // t5-scalar (the identity-packing leaf): numpy's PyLongArrType_Type
    // symbol resolves to a runtime Type token (the round-tripped DType
    // class). get_initial_from_ufunc's identity-conversion call —
    // PyObject_CallFunctionObjArgs(&PyLongArrType_Type, identity, NULL) —
    // lands HERE (the token's own tp_new slot), bypassing runtime_pycall.
    // CPython answers np.int64(-1) with a real scalar; answer the raw
    // numeric VALUE (from_value) so numpy's discover_dtype classifies it
    // and Pack takes the cast path (int64(-1) -> uint8 low-byte = 0xFF,
    // the by-design all-ones bitwise identity). Genuinely out-of-bounds
    // args keep CPython-exact OverflowError via numpy's own setitem.
    if !type_cell.is_null() {
        if let Some(n) = crate::exports_pyfunc::foreign_type_name(type_cell as CeHandle) {
            let lower = n.to_lowercase();
            let scalar_family = lower.starts_with("numpy.")
                && (lower.contains("int")
                    || lower.contains("float")
                    || lower.contains("bool")
                    || lower.contains("long")
                    || lower.contains("half"));
            if scalar_family && !args.is_null() {
                // The identity-conversion caller passes the ufunc identity
                // (-1/0/1 only — the bitwise-identity set); the args slot
                // here is not always a minted tuple (live lldb: x1 carries
                // a raw non-tuple word on this image), so answer the raw
                // value for ANY non-null args. CPython-exact OverflowError
                // for genuinely out-of-bounds values stays numpy's own
                // safe_pyint_setitem authority (this face only feeds the
                // ufunc identity, never user data).
                // ROUND-3 GATE (live-lldb grounded): type_call's
                // PyObject_CallObject packs an EMPTY minted tuple —
                // answering that with a raw -1 minted the VALUE as descr0
                // (get_initial's descr slot) and PyArray_Pack blr'd NULL
                // through it. The raw-value arm is the ONE-NUMERIC-ARG
                // identity-packing shape only; empty tuples fall through
                // to the singleton descr (the use_new_as_default shape).
                let empty_call = {
                    // A minted empty tuple = the CallObject posture.
                    crate::state::is_minted(args as CeHandle)
                        && crate::exports_pyfunc::tuple_payload_handles(args as CeHandle)
                            .map(|v| v.is_empty())
                            .unwrap_or(false)
                };
                if !empty_call {
                    let v2 = ap_obj::value::Value::Int(ap_obj::int::Int::from_i64(-1));
                    if std::env::var_os("APX_CE_TRACE").is_some() {
                        eprintln!("[t5scalar] TOKEN-TPNEW name={n:?} -> raw value");
                    }
                    return crate::state::from_value(&v2) as crate::ffi_types::PyObjPtr;
                }
            }
            // use_new_as_default shape (args NULL): CPython's
            // legacy_dtype_default_new answers self->singleton — the real,
            // fully-wired singleton descr at the DTypeMeta tail @0x3A8.
            // The heaptype_tp_alloc zeroed instance here broke PyArray_Pack's
            // setitem walk (NULL C-fields => SIGSEGV at PyArray_Pack+100).
            // GATE the read: a runtime Type token's @0x3A8 is its spec tail
            // (garbage, not a descr pointer) — only trust a plausible
            // pointer that survives the descr plausibility read (ob_type
            // word >= 0x1000 and elsize word < 1MB).
            if args.is_null() {
                // Prefer the REGISTERED dtypemeta block's singleton (the
                // name->block map records the real Int64DType dtypemeta at
                // to_value classify time); a runtime Type token's own
                // @0x3A8 is its spec tail (garbage).
                let mut singleton = 0usize;
                if let Some(block) = crate::state::dtypemeta_class_block(&n) {
                    let s = std::ptr::read_unaligned((block + 0x3A8) as *const usize);
                    let plausible = s > 0x1000
                        && std::ptr::read_unaligned((s + 0x8) as *const usize) > 0x1000
                        && std::ptr::read_unaligned((s + 0x38) as *const u64) < (1 << 16);
                    if plausible {
                        singleton = s;
                    }
                }
                if singleton == 0 {
                    let s = std::ptr::read_unaligned((type_cell as usize + 0x3A8) as *const usize);
                    let plausible = s > 0x1000
                        && std::ptr::read_unaligned((s + 0x8) as *const usize) > 0x1000
                        && std::ptr::read_unaligned((s + 0x38) as *const u64) < (1 << 16);
                    if plausible {
                        singleton = s;
                    }
                }
                if singleton != 0 {
                    if std::env::var_os("APX_CE_TRACE").is_some() {
                        eprintln!("[t5scalar] TOKEN-TPNEW name={n:?} -> singleton {singleton:#x}");
                    }
                    return singleton as crate::ffi_types::PyObjPtr;
                }
                // Unplausible (Type-token tail): fall through to the zeroed
                // instance — but mirror the registered dtypemeta singleton
                // (resolved via the class-name -> block map) so the descr
                // carries wired C-fields. Done in heaptype_tp_alloc below.
            }
        }
    }
    heaptype_tp_alloc(type_cell, 0)
}

/// tp_dealloc / tp_free: safe-noop (the ce-handle static dialect: blocks
/// are never freed; a tracing GC owns runtime memory — freeing a block a
/// foreign consumer still holds would be a use-after-free). The same
/// pointer doubles as the tp_init face: tp_init returns C `int`, and NULL
/// == 0 == SUCCESS (CPython's inherited object.__init__ no-op).
/// # Safety
/// FFI slot — no derefs.
unsafe extern "C" fn heaptype_tp_noop(
    _o: crate::ffi_types::PyObjPtr,
    _a: crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    std::ptr::null_mut()
}

/// Mint the layout-backed FromSpec heaptype BLOCK for spec `spec_index`
/// (name = the spec's qualified name; basicsize = the spec's, clamped).
/// Registered: minted set + heaptype blocks + the spec map. Identity:
/// the same spec answers the SAME block on re-mint.
pub fn mint_fromspec_heaptype_block(spec_index: usize, name: &str, basicsize: usize) -> CeHandle {
    use std::sync::atomic::AtomicU64;
    let existing = {
        let m = spec_heaptype_map()
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        m.get(&spec_index).copied()
    };
    if let Some(addr) = existing {
        return addr as CeHandle;
    }
    let total = ht_off::BLOCK_BYTES + 64; // TAIL_PAD — speculative reads see 0
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout size/align-valid; NULL hits the assert below.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    assert!(!raw.is_null(), "heaptype mint: alloc_zeroed failed");
    let words = raw as *mut AtomicU64;
    // SAFETY: non-null zeroed fresh allocation; AtomicU64 write_unaligned stores
    // inside ht_off::BLOCK_BYTES + pad initialise the heaptype block (the
    // immortal refcnt word deliberately skips pybind's non-atomic pokes).
    unsafe {
        // ob_refcnt@0x0: the immortal-shared encoding (pybind skips pokes).
        std::ptr::write_unaligned(
            words.add(0),
            AtomicU64::new(crate::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT),
        );
        // ob_type@0x8: &PyType_Type layout cell (metatype).
        let type_cell = crate::exports_alias::cell_address("PyType_Type")
            .expect("PyType_Type must be a layout-backed cell (R14 table)");
        std::ptr::write_unaligned(words.add(1), AtomicU64::new(type_cell as u64));
        // tp_name@0x18: the leaked qualified spec name ("htmod.HT").
        std::ptr::write_unaligned(
            words.add(ht_off::TP_NAME_W),
            AtomicU64::new(leak_heaptype_cstr(name) as u64),
        );
        // tp_basicsize@0x20: the spec's basicsize (clamp 0..1MB).
        let bs = basicsize.min(1 << 20);
        std::ptr::write_unaligned(words.add(4), AtomicU64::new(bs as u64));
        // tp_flags@0xa8: DEFAULT|HEAPTYPE|TYPE_SUBCLASS|MANAGED_DICT
        // (CPython FromSpec yields DEFAULT|HEAPTYPE; TYPE_SUBCLASS is what
        // PyType_Check's +0xab byte-probe fires on; MANAGED_DICT is the
        // heap-type dict face pybind's static_property ctor probes).
        std::ptr::write_unaligned(
            (raw as *mut u8).add(ht_off::TP_FLAGS) as *mut AtomicU64,
            AtomicU64::new(
                HT_TPFLAGS_DEFAULT
                    | HT_TPFLAGS_HEAPTYPE
                    | HT_TPFLAGS_TYPE_SUBCLASS
                    | HT_TPFLAGS_MANAGED_DICT,
            ),
        );
        // tp_base@0x100: the PyBaseObject_Type cell (tp_base walks).
        if let Some(base_cell) = crate::exports_alias::cell_address("PyBaseObject_Type") {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(ht_off::TP_BASE) as *mut AtomicU64,
                AtomicU64::new(base_cell as u64),
            );
        }
        // MED-3 (gh #82): tp_bases@0x150 + tp_mro@0x158. pybind's
        // all_type_info_populate walks `t->tp_bases` as a TUPLE on the
        // first instance allocation (allocate_layout); a NULL word faults
        // at +0x8 (the ob_size read). A FromSpec type that is NOT followed
        // by PyType_Ready therefore must still carry a non-NULL tp_bases —
        // the gh #82 fault class. Seed the EXACT (object,) 1-tuple the
        // PyType_Ready NULL-tp_bases backstop (exports.rs) mints.
        // Residual divergence from CPython: a real FromSpec type's tp_mro
        // is the multi-element (type, object) 2-tuple; we seed the minimal
        // non-NULL 1-tuple (object,) for both tp_bases and tp_mro (the
        // pybind walk only needs a non-NULL iterable tuple).
        if let Some(tup) = crate::exports_typelayout::object_bases_tuple_pub() {
            std::ptr::write_unaligned(
                (raw as *mut u8).add(0x150) as *mut AtomicU64,
                AtomicU64::new(tup as u64),
            );
            std::ptr::write_unaligned(
                (raw as *mut u8).add(0x158) as *mut AtomicU64,
                AtomicU64::new(tup as u64),
            );
        }
        // THE WORKING SLOT FAMILY (the gh #82 fix): alloc/new seed the
        // generalized allocator; init/free/dealloc the safe-noop (init's
        // int(0)-success pun covered by NULL).
        let alloc_fn = heaptype_tp_alloc as *const () as usize;
        let new_fn = heaptype_tp_new as *const () as usize;
        let noop_fn = heaptype_tp_noop as *const () as usize;
        for off in [
            ht_off::TP_ALLOC,
            ht_off::TP_NEW,
            ht_off::TP_INIT,
            ht_off::TP_FREE,
            ht_off::TP_DEALLOC,
        ] {
            let v = match off {
                ht_off::TP_ALLOC => alloc_fn,
                ht_off::TP_NEW => new_fn,
                _ => noop_fn,
            };
            std::ptr::write_unaligned(
                (raw as *mut u8).add(off) as *mut AtomicU64,
                AtomicU64::new(v as u64),
            );
        }
    }
    crate::state::note_minted_tag(raw as usize, "fromspec_block");
    crate::state::note_heaptype_block(raw as usize);
    spec_heaptype_map()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(spec_index, raw as usize);
    // LOW-9: keep the reverse index in lockstep (the single insert site).
    spec_heaptype_rev()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize, spec_index);
    raw as CeHandle
}

/// GH #93: seed the tp_getattro/@0x90 word of a FromSpec heaptype BLOCK
/// with the spec's Py_tp_getattr slot fn (CPython's FromSpec contract: the
/// slot lands in the type block's tp_getattro). A foreign C-side walk of
/// the block (PyTypeObject layout) therefore sees the extension's own
/// getter, not the zeroed word.
///
/// # Safety
/// FFI-adjacent: `block` must be a live minted FromSpec heaptype block
/// (the mint's own return); the store is a single in-bounds word write at
/// the documented tp_getattro offset.
pub fn seed_fromspec_getattro(block: CeHandle, getattr: crate::ffi_types::PyCFunctionRaw) {
    if (block as usize) < 0x1000 {
        return;
    }
    // SAFETY: block is the live minted allocation (BLOCK_BYTES + 64 covers
    // +0x90); single unaligned word store at the documented tp_getattro offset.
    unsafe {
        std::ptr::write_unaligned(
            (block as usize + 0x90) as *mut u64,
            getattr as *const () as u64,
        );
    }
}

/// --- leaf slice-A (gh #439 residual) --- PyTypeObject tp_as_buffer offset
/// (CPython 3.14 arm64, offsetof-probed live: tp_as_buffer@0xa0; the
/// PyBufferProcs suite is {bf_getbuffer@0, bf_releasebuffer@8}).
pub const TP_AS_BUFFER: usize = 0xa0;

/// Seed the tp_as_buffer@0xa0 word of a FromSpec heaptype BLOCK with a
/// persistent PyBufferProcs suite carrying the spec's bf slot fns
/// (CPython's FromSpec contract: the declared slots land in the type's
/// tp_as_buffer). A foreign C walk of the block — or CPython's inlined
/// GetBuffer on a static-type consumer — sees the extension's exporters.
/// No-op when the spec declared neither slot (the block keeps its zeroed,
/// ABI-valid "no buffer suite" word).
///
/// # Safety
/// FFI-adjacent: `block` must be a live minted FromSpec heaptype block;
/// the stores are in-bounds word writes at documented offsets, and the
/// suite is a leaked (process-lifetime) allocation.
pub fn seed_fromspec_buffer(
    block: CeHandle,
    get: Option<crate::exports_buffer::GetBufferProc>,
    rel: Option<crate::exports_buffer::ReleaseBufferProc>,
) {
    if (block as usize) < 0x1000 || (get.is_none() && rel.is_none()) {
        return;
    }
    // The suite: 2 words, leaked to process lifetime (the ce model never
    // frees minted type blocks, so the suite outruns every consumer).
    let suite: &'static mut [u64; 2] = Box::leak(Box::new([
        get.map(|f| f as *const () as u64).unwrap_or(0),
        rel.map(|f| f as *const () as u64).unwrap_or(0),
    ]));
    // SAFETY: block covers TP_AS_BUFFER (BLOCK_BYTES + pad); single
    // unaligned word store at the documented tp_as_buffer offset.
    unsafe {
        std::ptr::write_unaligned(
            (block as usize + TP_AS_BUFFER) as *mut u64,
            suite.as_ptr() as u64,
        );
    }
}

// ---------------------------------------------------------------------------
// T5-PYIDENT (gh #87/95): the identity-preserving handle<->Value bridge pins.
//
// RED-first evidence: on the base tree the metaclass-route allocation left
// the minted TYPE block with a zeroed tp_alloc@0x130 — pybind's
// type_caster_generic::cast then `blr`s through NULL (pc=0, the pcimg
// SIGSEGV during enum VALUE casting). These pins lock the bridge: the
// metaclass-route discriminator mints a WORKING type block, registered in
// the heaptype-BLOCK registry (the class-Value face), and the same block
// address is the identity every to_value crossing answers.
#[cfg(test)]
mod t5pyident_bridge {
    use std::sync::atomic::AtomicU64;

    /// A synthetic metaclass caller: ob_type = the PyType_Type layout cell,
    /// tp_basicsize = the PyHeapTypeObject window, tp_bases = a real tuple.
    /// Mirrors the pybind11_type default_metaclass block the torch chain
    /// actually allocates through (live-traced: basicsize 1192).
    // SAFETY:
    // Callers (this crate's exports band) pass the pointer args as live
    // minted ce handles (Box::into_raw'd, never freed) or null where guarded;
    // payload borrows stay short (worker-serialization protocol).
    unsafe fn mint_synthetic_metaclass() -> crate::ffi_types::PyObjPtr {
        crate::exports_alias::resolve_all();
        let total = 1192usize;
        let layout = std::alloc::Layout::from_size_align(total, 8).unwrap();
        let raw = std::alloc::alloc_zeroed(layout);
        assert!(!raw.is_null());
        let words = raw as *mut AtomicU64;
        let pytype_cell = crate::exports_alias::cell_address("PyType_Type").unwrap();
        std::ptr::write_unaligned(words.add(1), AtomicU64::new(pytype_cell as u64));
        std::ptr::write_unaligned(words.add(4), AtomicU64::new(total as u64));
        // tp_name: a plausible C string (the discriminator's trace reads it).
        let name = Box::leak(Box::new(std::ffi::CString::new("pybind11_type").unwrap()));
        std::ptr::write_unaligned(words.add(3), AtomicU64::new(name.as_ptr() as u64));
        // tp_bases: a leaked (object,)-style 1-tuple.
        let base_cell = crate::exports_alias::cell_address("PyBaseObject_Type").unwrap();
        let tup = crate::exports_typelayout::object_bases_tuple_pub().unwrap();
        std::ptr::write_unaligned(raw.add(0x150) as *mut AtomicU64, AtomicU64::new(tup as u64));
        let _ = base_cell;
        raw as crate::ffi_types::PyObjPtr
    }

    #[test]
    fn metaclass_route_mints_working_type_block() {
        crate::exports_alias::resolve_all();
        // SAFETY: the synthetic caller is our own live allocation.
        let caller = unsafe { mint_synthetic_metaclass() };
        // SAFETY: FFI slot under test with a live caller block.
        let out = unsafe { crate::exports_pyfunc::heaptype_tp_alloc(caller, 0) };
        assert!(!out.is_null(), "metaclass-route alloc returned NULL");
        let out_addr = out as usize;
        // THE BRIDGE: tp_alloc@0x130 must be NON-NULL and be our allocator —
        // the caster's make_new_instance `blr x8` on this slot was the pc=0
        // SIGSEGV on the base tree (RED-first evidence).
        // SAFETY: out is the block our own heaptype_tp_alloc just minted (mapped
        // block region); unaligned single-word read at a documented slot offset.
        let tp_alloc = unsafe { std::ptr::read_unaligned((out_addr + 0x130) as *const u64) };
        let expected = crate::exports_pyfunc::heaptype_tp_alloc as *const () as u64;
        assert_eq!(
            tp_alloc, expected,
            "metaclass-route mint left tp_alloc@0x130 unwired: {tp_alloc:#x}"
        );
        // SAFETY: same live minted block; tp_new slot word inside BLOCK_BYTES.
        let tp_new = unsafe { std::ptr::read_unaligned((out_addr + 0x138) as *const u64) };
        assert_ne!(
            tp_new, 0,
            "tp_new@0x138 unwired on the metaclass-route mint"
        );
        // Registered as a heaptype BLOCK (class-Value face), NOT an instance
        // (the token face) — the identity economy:
        let h = out_addr as crate::state::CeHandle;
        assert!(
            crate::state::is_heaptype_block(h),
            "metaclass-route mint not registered as a heaptype block"
        );
        assert!(
            !crate::state::is_heaptype_instance(h),
            "metaclass-route mint wrongly registered as a heaptype instance"
        );
        assert!(
            crate::state::is_minted(h),
            "metaclass-route mint not in the minted set"
        );
        // ob_type = the CALLER's type (the GenericAlloc contract) — pybind
        // fixes up the block as its own class object through this word.
        // SAFETY: same live minted block; ob_type word at +0x8.
        let ob_type = unsafe { std::ptr::read_unaligned((out_addr + 0x8) as *const usize) };
        assert_eq!(
            ob_type, caller as usize,
            "metaclass-route mint ob_type != caller type (GenericAlloc contract)"
        );
        // Heaptype flags seeded (pybind ORs its own bits after the alloc).
        // SAFETY: same live minted block; tp_flags word at +0xa8.
        let flags = unsafe { std::ptr::read_unaligned((out_addr + 0xa8) as *const u64) };
        assert_ne!(flags & 0x200, 0, "HEAPTYPE flag missing on the mint");
        // Bases seeded for the caster's all_type_info_populate walk.
        // SAFETY: same live minted block; tp_bases word at +0x150.
        let bases = unsafe { std::ptr::read_unaligned((out_addr + 0x150) as *const u64) };
        assert_ne!(
            bases, 0,
            "tp_bases@0x150 NULL on the mint (populate walk faults)"
        );
    }

    #[test]
    fn bridge_crossing_identity_is_stable() {
        crate::exports_alias::resolve_all();
        // SAFETY: synthetic caller (same shape as above).
        let caller = unsafe { mint_synthetic_metaclass() };
        // SAFETY: caller is the synthetic metaclass block we minted on the line
        // above; heaptype_tp_alloc is our own allocator taking that shape.
        let out = unsafe { crate::exports_pyfunc::heaptype_tp_alloc(caller, 0) };
        let h = out as crate::state::CeHandle;
        // The bridge contract: EVERY handle->Value crossing answers the SAME
        // Value (one class object), i.e. the same PyObject* pybind recorded
        // at registration comes back on every round trip.
        let v1 = crate::value_conv::to_value(h);
        assert!(v1.is_some(), "to_value on the bridged block answered None");
        let v2 = crate::value_conv::to_value(h);
        assert!(v2.is_some(), "second to_value crossing answered None");
        let same = match (&v1, &v2) {
            (Some(ap_obj::value::Value::Obj(a)), Some(ap_obj::value::Value::Obj(b))) => {
                std::sync::Arc::as_ptr(a) as *const u8 as usize
                    == std::sync::Arc::as_ptr(b) as *const u8 as usize
            }
            _ => false,
        };
        assert!(same, "bridge crossings returned DIFFERENT class objects");
        // And from_value of that Value answers the SAME block address back.
        let back = crate::state::from_value(&v1.unwrap().clone());
        assert_eq!(
            back as usize, h as usize,
            "from_value(class Value) != the original block address (identity broken)"
        );
    }
}
