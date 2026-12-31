//! PyModule_Create + PyType_FromSpec entry points, and the registries the
//! ap-run bridge reads. These are the Rust functions the exported `#[no_mangle]`
//! C symbols in `exports.rs` thin-wrap.

use crate::ffi_types::{GetterRaw, InitRaw, PyCFunctionRaw, PyObjPtr, SetterRaw};
use crate::slots::{from_spec, SlotFn, SpecSnapshot};
use crate::state::{err_set, new_handle, slot_registry, CeHandle, CeKind, CePayload};
use ap_obj::dict::PyDict;
use std::ffi::CStr;
use std::sync::{Mutex, OnceLock};

/// One PyMethodDef normalized.
#[derive(Clone)]
pub struct MethodRecord {
    pub module: String,
    pub name: String,
    pub flags: i32,
    pub f: PyCFunctionRaw,
    /// t5-detach (gh #188): TRUE when `f` is a FOREIGN fn (registered by the
    /// extension's own PyCMethod_New / a foreign tp_methods image row — the
    /// pybind cpp_function dispatcher class). Such fns read `m_self` at the
    /// CPython ABI offsets as THEIR pybind function_record capsule; the
    /// dotted dispatch's synthetic module-self (a plain CeObject mint whose
    /// +0x10 word is the payload RefCell borrow flag — 0 unborrowed) made
    /// libtorch's dispatcher read rec->flags at NULL+0x59: the
    /// KERN_INVALID_ADDRESS 0x59 atexit-drain crash. Foreign rows stay
    /// find_method-addressable (the attr FACE — `TensorBase.detach` returns
    /// a callable marker) but call time must never blr them through the
    /// synthetic self (call_ce_module_fn answers a python-visible
    /// TypeError).
    pub foreign: bool,
    /// t5-detach (gh #188): the m_self the extension PASSED to PyCMethod_New
    /// (its pybind function_record capsule / module handle). 0 = none — the
    /// row was registered by our own spec code and call time mints the
    /// synthetic module-self. NON-zero: call time passes THIS pointer as
    /// self (the CPython PyCFunctionObject contract: f is called with the
    /// object's OWN m_self — never a fabricated one).
    pub self_word: usize,
    /// T5-R71: the DEFINING TYPE BLOCK address for foreign tp_methods
    /// rows (the identity key the ndarray method-surface face reads —
    /// `module` alone is ambiguous: every numpy type's rows carry the
    /// same prefix). 0 = not block-keyed (own rows / pre-R71 shapes).
    pub base_block: usize,
}

impl MethodRecord {
    /// The our-own-fn constructor (every ap_ce module spec registration).
    pub fn own(module: String, name: String, flags: i32, f: PyCFunctionRaw) -> Self {
        Self {
            module,
            name,
            flags,
            f,
            foreign: false,
            self_word: 0,
            base_block: 0,
        }
    }
}

/// One registered module (handle stored as usize to stay Send).
pub struct ModuleRecord {
    pub name: String,
    /// The module handle PyModule_Create returned (ns lives in the payload).
    pub handle: usize,
}

/// API-method flags we honor (subset; METH_VARARGS | METH_KEYWORDS collapse
/// to the tuple form on S0 — kwargs-bearing PyCFunctions are S1).
pub const METH_VARARGS: i32 = 0x0001;
pub const METH_NOARGS: i32 = 0x0004;
pub const METH_O: i32 = 0x0008;
pub const METH_KEYWORDS: i32 = 0x0002;
pub const METH_STATIC: i32 = 0x0010;
pub const METH_CLASS: i32 = 0x0020;

/// (module, name) -> C fn pointer + flags. Filled by PyModule_Create /
/// the header shim's table walk; read by ap-run's ce_bridge.
pub fn method_registry() -> &'static Mutex<Vec<MethodRecord>> {
    static R: OnceLock<Mutex<Vec<MethodRecord>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

/// name -> module record. Read by the import seam (bridge::native_ce_module).
pub fn module_registry() -> &'static Mutex<Vec<ModuleRecord>> {
    static R: OnceLock<Mutex<Vec<ModuleRecord>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

/// Module handle -> (state ptr, state bytes). Filled by module_create when
/// the def declares m_size >= 0; read by PyModule_GetState (issue #42 —
/// torch/_C's initModule stores its per-module dict through GetState).
pub fn module_states() -> &'static Mutex<std::collections::HashMap<usize, (usize, usize)>> {
    static R: OnceLock<Mutex<std::collections::HashMap<usize, (usize, usize)>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// The raw C PyMethodDef layout (mirror of apx_python.h).
#[repr(C)]
pub struct ApxCMethodDef {
    pub ml_name: *const std::ffi::c_char,
    pub ml_meth: Option<PyCFunctionRaw>,
    pub ml_flags: std::ffi::c_int,
    pub ml_doc: *const std::ffi::c_char,
}

/// CStr -> &str (lossy on non-UTF8; extension names are ASCII).
// SAFETY: p is caller-supplied per the CPython ABI: NULL (handled below) or a valid
// NUL-terminated C string whose storage outlives the returned borrow (module/method names
// live in static or GC-heap memory for at least the call duration; AUDIT: verify).
unsafe fn cstr<'a>(p: *const std::ffi::c_char) -> &'a str {
    if p.is_null() {
        return "";
    }
    std::str::from_utf8(CStr::from_ptr(p).to_bytes()).unwrap_or("")
}

// ---------------------------------------------------------------------------
// PyModule_Create2
// ---------------------------------------------------------------------------

extern "C" {
    /// The C shim probe (apx_shim.c): fault-free vm_read_overwrite-backed
    /// printable-C-string test — the module-def dialect discriminator's
    /// read face (a plain load on a bogus candidate faults the process).
    fn apx_cstr_plausible(addr: usize) -> i32;
}

/// Register a module def. `def_base` points at a `PyModuleDef` in ONE of
/// two dialects (issue #42):
///   (a) OUR header shim layout: m_name at offset 0, m_methods at 24
///       (extensions built via `antipythony build-ext`);
///   (b) the CPython 3.14 FULL layout: PyModuleDef_Base (40 bytes: ob_refcnt,
///       ob_type, ob_size, m_init, m_index, m_copy) first, so m_name sits at
///       +40 and m_methods at +64 (binary wheels compiled against real
///       CPython headers — torch/_C).
/// Discriminator: dialect (a) offset 0 IS the m_name char* — a plausible
/// pointer (>= 4096, page-guarded reads fail loudly otherwise). Dialect
/// (b) offset 0 is the ob_refcnt word (1 for a static def) — a value a
/// real string constant never has. Read (a) first; on an implausible
/// pointer, probe (b).
/// Returns the module handle (new ref).
///
/// # Safety
///
/// Callers (this crate's exports band) pass the pointer args as live
/// minted ce handles (Box::into_raw'd, never freed) or null where guarded;
/// payload borrows stay short (worker-serialization protocol).
pub unsafe fn module_create(def_base: PyObjPtr) -> CeHandle {
    // PyModuleDef layout (our header, CPython source shape):
    // m_name at offset 0, then m_doc, m_size, m_methods.
    let fields = def_base as *const [*const std::ffi::c_char; 4];
    let mut name_ptr = (*fields)[0];
    let mut methods_ptr = (*fields)[3] as *const ApxCMethodDef;
    // Dialect pick by m_name PLAUSIBILITY: a real m_name is a readable
    // static C string whose first byte is printable. The CPython-layout
    // offset-0 word is the PyModuleDef_Base ob_refcnt (1 or the immortal
    // sentinel — never a printable string); the OUR-layout offset-0 word
    // IS the string. Probe the first BYTE at each candidate address
    // before trusting either (a bogus address faults the process — that
    // is the pre-fix crash shape — so the byte-reads themselves need the
    // plausible-pointer pre-filter).
    let cand_a = name_ptr as usize;
    // SAFETY: def_base is a PyModuleDef pointer from a dlopen'd image (mapped
    // for process lifetime); reading the 9-slot header as *const c_char words is
    // in-bounds — cand_b is only range/probe-checked below, never deref'd here.
    let cand_b = unsafe { (*(def_base as *const [*const std::ffi::c_char; 9]))[5] } as usize;
    // SAFETY: the shim probes with vm_read_overwrite (never faults).
    let plausible_a = unsafe { apx_cstr_plausible(cand_a) == 1 };
    // SAFETY: apx_cstr_plausible probes with vm_read_overwrite (never faults),
    // so the unvalidated cand_b address is safe to test.
    let plausible_b = unsafe { apx_cstr_plausible(cand_b) == 1 };
    if !plausible_a && plausible_b {
        // Dialect (b): CPython full PyModuleDef — m_name at +40 (after
        // the 40-byte PyModuleDef_Base), m_methods at +64.
        name_ptr = cand_b as *const std::ffi::c_char;
        // SAFETY: reached only when plausible_b says cand_b is a readable string —
        // def_base is the mapped image's full PyModuleDef, slot [8] (m_methods) lies
        // inside the header; the pointer is installed only after this dialect check.
        methods_ptr = unsafe { (*(def_base as *const [*const std::ffi::c_char; 9]))[8] }
            as *const ApxCMethodDef;
    }
    let name = cstr(name_ptr).to_string();
    let ns = PyDict::new();
    let _ = ns.set(
        ap_obj::value::Value::Str(ap_obj::value::PyString::new("__name__")),
        ap_obj::value::Value::Str(ap_obj::value::PyString::new(name.clone())),
    );
    let _ = ns.set(
        ap_obj::value::Value::Str(ap_obj::value::PyString::new("__doc__")),
        ap_obj::value::Value::None,
    );
    // T5 pyfunc round-2b: the C-face module token IS a PyModuleObject
    // block (pybind's module_ ctor PyModule_Check walks ob_type as a
    // pointer); the CeObject payload rides after the head.
    let h = crate::exports_pyfunc::mint_layout_module(&name, ns);
    module_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(ModuleRecord {
            name: name.clone(),
            handle: h as usize,
        });
    // Issue #42: per-module C state (PyModule_GetState). Dialect (b) defs
    // carry m_size at CPython offset +56; m_size >= 0 means the module owns
    // a state buffer (torch/_C's initModule writes through GetState
    // unconditionally). Dialect (a) (the 4-field build-ext header) has no
    // m_size field — stateless by construction.
    let is_dialect_b = std::ptr::eq(name_ptr, cand_b as *const std::ffi::c_char);
    let m_size: isize = if is_dialect_b {
        // SAFETY: the def passed the dialect probe (m_name at +40 read as
        // a live static string), so +56 is in-bounds static memory.
        unsafe { *((def_base as *const u8).add(56) as *const isize) }
    } else {
        -1
    };
    if m_size >= 0 {
        // SAFETY: zeroed allocation of the def's declared size, leaked for
        // process lifetime (CPython frees module state only at module
        // dealloc; our ce handles are never freed). Registered under the
        // module handle so PyModule_GetState resolves exactly.
        let buf = unsafe {
            std::alloc::alloc_zeroed(
                std::alloc::Layout::from_size_align(m_size as usize, 8)
                    .unwrap_or_else(|_| std::alloc::Layout::from_size_align(8, 8).unwrap()),
            )
        };
        module_states()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(h as usize, (buf as usize, m_size as usize));
    }
    // CPython's PyModule_Create walks m_methods and installs the functions
    // (PyModule_AddFunctions semantics); the registry push is what the
    // bridge's dotted dispatch reads.
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[ap-ce] module_create({name}) methods_ptr={:p}",
            methods_ptr
        );
    }
    if !methods_ptr.is_null() {
        let mut md = methods_ptr;
        while !(*md).ml_name.is_null() {
            let mn = std::ffi::CStr::from_ptr((*md).ml_name)
                .to_string_lossy()
                .into_owned();
            if let Some(meth) = (*md).ml_meth {
                if std::env::var_os("APX_CE_TRACE").is_some() {
                    eprintln!("[ap-ce]   + fn {mn}");
                }
                module_add_function(h, &mn, (*md).ml_flags, meth);
            }
            md = md.add(1);
        }
    }
    h
}

/// Add a function to a registered module (the PyModule_AddFunctions route;
/// the header shim walks the C method table and calls this per entry).
///
/// # Safety
///
/// Callers (this crate's exports band) pass the pointer args as live
/// minted ce handles (Box::into_raw'd, never freed) or null where guarded;
/// payload borrows stay short (worker-serialization protocol).
pub unsafe fn module_add_function(module: CeHandle, name: &str, flags: i32, f: PyCFunctionRaw) {
    // Find the module name from the handle.
    let mod_name = {
        // T5 pyfunc round-2b: layout-backed module blocks ride the face.
        if crate::exports_pyfunc::is_pymodule_block(module) {
            match crate::exports_pyfunc::module_block_ns_arc(module) {
                Some((n, ns)) => {
                    let _ = ns.set(
                        ap_obj::value::Value::Str(ap_obj::value::PyString::new(name.to_string())),
                        crate::state::marker_for(&n, name),
                    );
                    n
                }
                None => {
                    err_set("SystemError", "PyModule_AddFunctions: not a module");
                    return;
                }
            }
        } else {
            let o = &*module;
            match o.payload.borrow().as_ref() {
                Some(CePayload::Module {
                    name: mod_name_payload,
                    ns,
                }) => {
                    let n = mod_name_payload.clone();
                    // Install the dotted marker callable in the ns under the
                    // METHOD name (the fn's `name` param — the payload's
                    // `name` field is the module name; the earlier shadowing
                    // bug installed every fn under the module name).
                    let _ = ns.set(
                        ap_obj::value::Value::Str(ap_obj::value::PyString::new(name.to_string())),
                        crate::state::marker_for(&n, name),
                    );
                    n
                }
                _ => {
                    err_set("SystemError", "PyModule_AddFunctions: not a module");
                    return;
                }
            }
        }
    };
    method_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(MethodRecord::own(mod_name, name.to_string(), flags, f));
}

/// Lookup restricted to FOREIGN-image rows (the tp_methods walk's
/// `foreign: true` registrations), scoped to a TYPE BLOCK ADDRESS.
/// T5-R71: the ndarray method-surface face keys rows on the type block
/// (the instance's ob_type) rather than the module prefix — multiple
/// numpy types register `module=numpy` rows and the dotted prefix lookup
/// would answer the FIRST matching row of any type.
pub fn find_method_foreign_for_block(block: usize, name: &str) -> Option<(i32, PyCFunctionRaw)> {
    let tab = method_registry().lock().unwrap_or_else(|p| p.into_inner());
    tab.iter()
        .find(|m| m.foreign && m.base_block == block && m.name == name)
        .map(|m| (m.flags, m.f))
}

/// gh #600 R120 — foreign-row lookup scoped to the DEFINING TYPE'S PUBLIC
/// NAME (the R120 ufunc-instance call face; the ufunc token's ob_type word
/// is OUR R46 layout cell, not numpy's own PyUFunc_Type block, so the
/// block-keyed lookup misses by construction). Resolves the row by the
/// defining block's tp_name via foreign_type_name — the same identity the
/// R71 walk recorded (base_block) — never by name alone (module=numpy rows
/// are shared across every numpy type).
pub fn find_method_foreign_for_typename(
    type_name: &str,
    name: &str,
) -> Option<(i32, PyCFunctionRaw)> {
    let tab = method_registry().lock().unwrap_or_else(|p| p.into_inner());
    tab.iter()
        .find(|m| {
            m.foreign
                && m.name == name
                && m.base_block > 0x1000
                && crate::exports_pyfunc::foreign_type_name(m.base_block as CeHandle).as_deref()
                    == Some(type_name)
        })
        .map(|m| (m.flags, m.f))
}

/// gh #600 R125 — the PyUFunc_Type IMAGE BLOCK address (the walked rows'
/// base_block whose readable tp_name is "numpy.ufunc"). None = no row
/// walked yet (the caller keeps its standing posture).
pub fn ufunc_type_image_block() -> Option<usize> {
    let tab = method_registry().lock().unwrap_or_else(|p| p.into_inner());
    tab.iter()
        .find(|m| {
            m.foreign
                && m.base_block > 0x1000
                && crate::exports_pyfunc::foreign_type_name(m.base_block as CeHandle).as_deref()
                    == Some("numpy.ufunc")
        })
        .map(|m| m.base_block)
}

/// T5-R71 (the heaptype-class face): FIRST foreign row named `name`,
/// regardless of defining block — the heaptype class token carries no
/// block identity on the Python side, so the fetch gate answers on
/// row existence (the walked ndarray surface). The CALL face re-resolves
/// the row by (block, name) with the instance's parked identity.
pub fn find_method_foreign_module_first(name: &str) -> Option<(i32, PyCFunctionRaw)> {
    let tab = method_registry().lock().unwrap_or_else(|p| p.into_inner());
    tab.iter()
        .find(|m| m.foreign && m.name == name)
        .map(|m| (m.flags, m.f))
}

/// T5-R71: how many foreign rows were registered FROM one type block
/// (the walk dedupe gate: rows from OTHER blocks sharing the module
/// prefix must not suppress a fresh walk).
pub fn foreign_tp_method_row_count_for_block(block: usize) -> usize {
    let tab = method_registry().lock().unwrap_or_else(|p| p.into_inner());
    tab.iter()
        .filter(|m| m.foreign && m.base_block == block)
        .count()
}

/// Lookup: the dotted dispatch target for `mod.name` markers.
pub fn find_method(module: &str, name: &str) -> Option<(i32, PyCFunctionRaw)> {
    let tab = method_registry().lock().unwrap_or_else(|p| p.into_inner());
    tab.iter()
        .find(|m| m.module == module && m.name == name)
        .map(|m| (m.flags, m.f))
}

/// T5-R42: lookup restricted to FOREIGN-image rows (the tp_methods walk's
/// `foreign: true` registrations). The ce_objproto class-token dunder face
/// consults THIS: a foreign row's `f` is the extension's own dispatcher —
/// it never routes through the dotted dispatch's synthetic module-self (the
/// NULL-m_self pybind hazard the blanket dunder exclusion guarded), so
/// serving a dunder marker for it is safe (numpy's
/// GetAttrString(ndarray, "__array_finalize__") is exactly this shape).
pub fn find_method_foreign(module: &str, name: &str) -> Option<(i32, PyCFunctionRaw)> {
    let tab = method_registry().lock().unwrap_or_else(|p| p.into_inner());
    tab.iter()
        .find(|m| m.foreign && m.module == module && m.name == name)
        .map(|m| (m.flags, m.f))
}

/// The module ns dict for the import seam (builds the native module Value).
pub fn module_ns(name: &str) -> Option<ap_obj::dict::PyDict> {
    let tab = module_registry().lock().unwrap_or_else(|p| p.into_inner());
    let rec = tab.iter().find(|m| m.name == name)?;
    // T5 pyfunc round-2b: module_create now mints LAYOUT-BACKED module
    // blocks (the CeObject rides after the PyModuleObject head) — read
    // the ns through the block face; plain tokens keep the CeObject deref.
    if crate::exports_pyfunc::is_pymodule_block(rec.handle as CeHandle) {
        return crate::exports_pyfunc::module_block_ns(rec.handle as CeHandle)
            .map(|(_, ns)| (*ns).clone());
    }
    // SAFETY: rec.handle was minted by module_create (a Box::into_raw'd
    // CeObject that the ce layer never frees), so the deref is valid; the
    // payload borrow is short with no re-entrant borrow on this path.
    unsafe {
        match (*(rec.handle as CeHandle)).payload.borrow().as_ref() {
            Some(CePayload::Module { ns, .. }) => Some(ns.as_ref().clone()),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// PyType_FromSpec
// ---------------------------------------------------------------------------

/// `spec` points at the C `PyType_Spec`; the header shim has already walked
/// it into normalized Rust forms (name/slots/methods/getsets/bases) — this
/// is the entry the shim's walker calls.
#[allow(clippy::too_many_arguments)]
pub fn type_from_spec_normalized(
    name: &str,
    tp_new: Option<PyCFunctionRaw>,
    tp_init: Option<InitRaw>,
    tp_dealloc: Option<PyCFunctionRaw>,
    methods: Vec<(String, i32, PyCFunctionRaw)>,
    getsets: Vec<(String, Option<GetterRaw>, Option<SetterRaw>)>,
    bases: Vec<ap_obj::value::Value>,
    basicsize: usize,
    tp_doc: Option<&'static str>,
) -> Result<usize, String> {
    // tp_new is PyCFunction-shaped on S0 (PyType_Slot stores void*; the
    // generic new signature reduces to (cls, args) with kwds NULL — the
    // caller's C code was written against our headers).
    from_spec(
        name,
        tp_new.map(SlotFn),
        // SAFETY: tp_init came from the extension's PyType_Slot table compiled
        // against OUR apx headers; on S0 the InitRaw (self, args, kwds) signature
        // collapses to the PyCFunctionRaw (self, args) shape, preserving the ABI.
        tp_init.map(|f| SlotFn(unsafe { std::mem::transmute::<InitRaw, PyCFunctionRaw>(f) })),
        tp_dealloc.map(SlotFn),
        methods
            .into_iter()
            .map(|(n, fl, f)| (n, fl, SlotFn(f)))
            .collect(),
        getsets
            .into_iter()
            .map(|(n, g, s)| {
                (
                    n,
                    g.map(|f| {
                        // SAFETY: GetterRaw (self, closure) collapses to the PyCFunctionRaw
                        // (self, args) shape on S0 per type_from_spec_normalized; the pointer came
                        // from the extension's PyType_Slot table compiled against our headers.
                        SlotFn(unsafe { std::mem::transmute::<GetterRaw, PyCFunctionRaw>(f) })
                    }),
                    s.map(|f| {
                        // SAFETY: SetterRaw (self, value, closure) collapses to the PyCFunctionRaw
                        // (self, args) shape on S0 per type_from_spec_normalized; the pointer came
                        // from the extension's PyType_Slot table compiled against our headers.
                        SlotFn(unsafe { std::mem::transmute::<SetterRaw, PyCFunctionRaw>(f) })
                    }),
                )
            })
            .collect(),
        bases,
        basicsize,
        tp_doc,
    )
}

pub fn spec_snapshot(spec_index: usize) -> Option<SpecSnapshot> {
    crate::slots::record_clone(spec_index)
}

/// Call a registered slot fn: (self_or_cls, args tuple handle) -> handle.
/// NULL return + err_is_set => Python exception in flight.
///
/// # Safety
///
/// Callers (this crate's exports band) pass the pointer args as live
/// minted ce handles (Box::into_raw'd, never freed) or null where guarded;
/// payload borrows stay short (worker-serialization protocol).
pub unsafe fn call_slot(
    f: SlotFn,
    slf: PyObjPtr,
    args: PyObjPtr,
) -> Result<CeHandle, (String, String)> {
    let r = (f.0)(slf, args);
    if r.is_null() {
        Err(crate::state::err_take().unwrap_or_else(|| {
            (
                "SystemError".to_string(),
                "<C function returned NULL without setting an error>".to_string(),
            )
        }))
    } else {
        Ok(r as CeHandle)
    }
}

/// Registry stats for the bridge/tests.
pub fn registry_stats() -> (usize, usize, usize) {
    (
        method_registry()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len(),
        slot_registry()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len(),
        module_registry()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len(),
    )
}

/// Test helper: is `name` a registered module?
pub fn module_registered(name: &str) -> bool {
    module_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|m| m.name == name)
}

/// Install a FromSpec-built class into a registered module's ns under the
/// bare type name (the PyModule_AddObject(m, "Type", Type) contract,
/// automated for dotted spec names).
pub fn module_install_class(mod_name: &str, bare: &str, class_value: &ap_obj::value::Value) {
    let tab = module_registry().lock().unwrap_or_else(|p| p.into_inner());
    let rec = match tab.iter().find(|m| m.name == mod_name) {
        Some(r) => r,
        None => return,
    };
    let h = rec.handle as CeHandle;
    // T5 pyfunc round-2b: layout-backed module blocks ride the face.
    if crate::exports_pyfunc::is_pymodule_block(h) {
        if let Some((_, ns)) = crate::exports_pyfunc::module_block_ns_arc(h) {
            let _ = ns.set(
                ap_obj::value::Value::Str(ap_obj::value::PyString::new(bare.to_string())),
                class_value.clone(),
            );
        }
        return;
    }
    // SAFETY: rec.handle was minted by module_create (Box::into_raw'd and
    // never freed), so the deref is valid; borrow_mut has no concurrent or
    // re-entrant borrow on this path (worker-serialization protocol).
    unsafe {
        if let Some(CePayload::Module { ns, .. }) = (*h).payload.borrow_mut().as_mut() {
            let _ = ns.set(
                ap_obj::value::Value::Str(ap_obj::value::PyString::new(bare.to_string())),
                class_value.clone(),
            );
        }
    }
}
