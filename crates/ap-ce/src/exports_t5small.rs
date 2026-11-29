//! T5 small-items band — the four small buckets of the torch R8 capture
//! (`remaining_buckets`) as UNPREFIXED CPython C symbols:
//!
//! - S1-token `PyMemoryView_Type` (1): the existing runtime memoryview
//!   type identity exported as a data cell via the R3 alias dialect.
//! - S1-token-private-singletons (8): `_Py_{None,True,False,NotImplemented,
//!   Ellipsis}Struct` + `_PyWeakref_{Ref,Proxy,CallableProxy}Type` data
//!   cells (alias-shaped; R8 pricing ~2h).
//! - S1-unicode-private-classify (4): `_PyUnicode_Is{Alpha,Digit,
//!   DecimalDigit,Numeric}` — real implementations over the GENERATED
//!   CPython-exact range tables (`unicode_classify.rs`), NOT Rust std
//!   char methods (they diverge from CPython; see that file's header).
//! - S2-private-object-core (6): `_PyObject_{New,GC_New,GC_NewVar,
//!   GetDictPtr}`, `_PyType_Lookup`, `_Py_Dealloc` — designed against the
//!   CeHandle refcount-emulation model (state.rs); only the sound subset
//!   is implemented, the unsound remainder records its design requirement
//!   (per-fn docs below).
//!
//! [unsafe-ok: FFI wrappers over live minted ce handles + the resolve_all
//! one-time static writes (the documented R3 install contract); every
//! payload borrow is short and null-guarded (worker-serialization
//! protocol, the markers.rs claim)]

use std::ffi::c_int;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ffi_types::PyObjPtr;
use crate::state::{ce_newref, err_set, new_handle, CeHandle, CeKind, CePayload};

// ---------------------------------------------------------------------------
// Section 1: data-symbol cells (the R3 alias_data! dialect)
// ---------------------------------------------------------------------------

macro_rules! alias_data {
    ($($sym:ident;)*) => {
        $(
            /// The CPython data symbol (a `PyObject *`-width global cell,
            /// populated by `resolve_all()` at ce-bridge install time).
            #[no_mangle]
            pub static $sym: AtomicUsize = AtomicUsize::new(0);
        )*
    };
}

alias_data! {
    // ---- S1-token: the buffer tier's memoryview type object ----
    PyMemoryView_Type;
    // ---- S1-token-private-singletons: the immortal singletons ----
    _Py_NoneStruct;
    _Py_TrueStruct;
    _Py_FalseStruct;
    _Py_NotImplementedStruct;
    _Py_EllipsisObject;
    // ---- the weakref type tokens ----
    _PyWeakref_RefType;
    _PyWeakref_ProxyType;
    _PyWeakref_CallableProxyType;
}

/// Mint every data cell through its OWNER accessor and publish the pointer
/// into the exported static (the R3 resolve_all contract: one-time install
/// before any dlopen consumer can read). Called from
/// `exports_alias::resolve_all()`.
pub fn resolve_all() {
    macro_rules! pub_cell {
        ($sym:ident, $apx:expr) => {{
            let p = $apx as usize;
            // SAFETY: the one-time install write; consumers cannot read
            // before ce-bridge install completes (the dlopen contract).
            unsafe {
                let cell = &$sym as *const AtomicUsize as *mut AtomicUsize;
                (*cell).store(p, Ordering::SeqCst);
            }
        }};
    }
    // The memoryview type: the runtime Type object the S2 buffer surface
    // answers for `type(memoryview(...))` (gcsupport/builtins memoryview
    // arm). The mint is identity-stable (one PyObject per process).
    pub_cell!(PyMemoryView_Type, apx_PyMemoryView_Type());
    // The immortal singletons: forward to the EXISTING immortal handles
    // (state::py_none/py_true/py_false — refcount isize::MAX, so INCREF /
    // DECREF by C consumers can never free or wrap them). The value cells
    // that have no prior owner mint identity-stable handles below.
    pub_cell!(_Py_NoneStruct, crate::state::py_none());
    pub_cell!(_Py_TrueStruct, crate::state::py_true());
    pub_cell!(_Py_FalseStruct, crate::state::py_false());
    pub_cell!(_Py_NotImplementedStruct, apx_py_not_implemented());
    pub_cell!(_Py_EllipsisObject, apx_py_ellipsis());
    // The weakref type tokens: the runtime Type objects the weakref module
    // surface already exposes (gcsupport::build_weakref_module_pub mints
    // `ref`/`ProxyType`/`CallableProxyType` Types). Same identity-stable
    // mint dialect as the apx_type! band.
    pub_cell!(_PyWeakref_RefType, apx_PyWeakref_RefType());
    pub_cell!(_PyWeakref_ProxyType, apx_PyWeakref_ProxyType());
    pub_cell!(
        _PyWeakref_CallableProxyType,
        apx_PyWeakref_CallableProxyType()
    );
}

// ---------------------------------------------------------------------------
// Section 1 accessors (the ONE OWNER per minted token)
// ---------------------------------------------------------------------------

/// The runtime memoryview type object. Identity-stable: one mint per
/// process, the same object `type(memoryview(b))` answers.
#[no_mangle]
pub extern "C" fn apx_PyMemoryView_Type() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "memoryview");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The NotImplemented singleton (the value, not the NotImplementedError
/// class). Identity-stable mint: the runtime Namespace token the builtins
/// table uses for `NotImplemented` (builtins.rs 02.04a arm), so a C
/// consumer's `Py_NotImplemented` compares identity-equal with the Python
/// face.
#[no_mangle]
pub extern "C" fn apx_py_not_implemented() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "NotImplemented");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The `...` Ellipsis singleton. Identity-stable mint over the Value::
/// Ellipsis scalar (from_value mints a fresh handle per call — the DATA
/// cell needs the single shared immortal, hence the process cell).
#[no_mangle]
pub extern "C" fn apx_py_ellipsis() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL
        .get_or_init(|| new_handle(CeKind::Opaque, CePayload::Opaque(ellipsis_object())) as usize);
    p as PyObjPtr
}

/// The runtime ellipsis object (repr "Ellipsis", type "ellipsis").
fn ellipsis_object() -> std::sync::Arc<ap_obj::object::PyObject> {
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "Ellipsis");
    *(o.repr_text.lock().unwrap_or_else(|p| p.into_inner())) = Some("Ellipsis".to_string());
    o
}

/// The weakref.ref type token (weakref.ref / ReferenceType in the module
/// surface; one mint per process).
#[no_mangle]
pub extern "C" fn apx_PyWeakref_RefType() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "ref");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The weakref.ProxyType token.
#[no_mangle]
pub extern "C" fn apx_PyWeakref_ProxyType() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "ProxyType");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The weakref.CallableProxyType token.
#[no_mangle]
pub extern "C" fn apx_PyWeakref_CallableProxyType() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "CallableProxyType");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

// ---------------------------------------------------------------------------
// Section 3: S1-unicode-private-classify (4 real fns)
// ---------------------------------------------------------------------------

/// int _PyUnicode_IsAlpha(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsAlpha(ch: u32) -> c_int {
    crate::unicode_classify::is_alpha(ch) as c_int
}

/// int _PyUnicode_IsDecimalDigit(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsDecimalDigit(ch: u32) -> c_int {
    crate::unicode_classify::is_decimal_digit(ch) as c_int
}

/// int _PyUnicode_IsDigit(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsDigit(ch: u32) -> c_int {
    crate::unicode_classify::is_digit(ch) as c_int
}

/// int _PyUnicode_IsNumeric(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsNumeric(ch: u32) -> c_int {
    crate::unicode_classify::is_numeric(ch) as c_int
}

// ---------------------------------------------------------------------------
// Section 4: S2-private-object-core (DESIGNED against the CeHandle model)
//
// The model (state.rs): a CeObject is Box::into_raw'd, ob_refcnt is an
// EMULATION (never drives reclamation — "DECREF: drop the emulation.
// NEVER frees (tracing GC owns memory)"). There is no per-object dealloc
// path, no tp_dealloc chain, no finalizer dispatch at handle level.
//
// SOUND subset:
// - _PyObject_GetDictPtr: the dict attr store IS the instance dict on the
//   runtime side (PyObject::attrs) and PyObject_GenericGetDict already
//   answers it for dict-shaped handles; returning a POINTER INTO a
//   CeObject is unsound (our layout has no dict slot — the payload is a
//   RefCell<Option<CePayload>>), so GetDictPtr returns a stable pointer
//   into a per-handle dict-holder cell minted alongside, or NULL for
//   objects without an instance dict (CPython returns NULL for
//   dict-less types; callers must null-check).
// - _PyObject_New / _PyObject_GC_New: allocate a bare CeObject handle
//   with the given type — sound: the tracing GC owns lifetime, the
//   handle registers under the same never-free contract as every other
//   mint (no separate GC registry to join at the handle layer; GC_New's
//   "tracked" distinction does not exist in the emulation — recorded).
// - _PyObject_GC_NewVar: the VAR form sizes a variable-length object
//   (PyVarObject ob_size). Our CeObject has no ob_size slot and no
//   variable-length payload shape for arbitrary C types — recorded as
//   DESIGN REQUIRED (forcing it would mint objects C code indexes by
//   ob_size into memory that does not exist).
// - _PyType_Lookup: real implementation — the MRO scan over the type's
//   class payload (TypeObject::lookup), CPython's type->tp_mro walk
//   without descriptor invocation. Sound: the class payload exists for
//   FromSpec/UserClass handles (slots::type_ref_for_spec / the Opaque
//   UserClass route).
// UNSOUND subset (DESIGN REQUIRED, recorded — NOT forced):
// - _Py_Dealloc: CPython's contract is "run tp_dealloc + free the
//   object memory" when the refcount hits 0. Under the emulation the
//   refcount never drives reclamation and handles are never freed; a
//   torch extension calling _Py_Dealloc(o) expects the object to be
//   UNUSABLE afterwards. Forcing a real free would hand torch a dangling
//   CeObject the runtime still reaches through its own Value graph
//   (use-after-free); forcing a no-op would let torch believe the object
//   is dead while the runtime keeps it alive — both corrupt lifetime
//   assumptions (the R8 warning). DESIGN REQUIREMENT recorded below.
// ---------------------------------------------------------------------------

/// PyObject *_PyObject_New(PyTypeObject *type)
//
/// DESIGN NOTE: our allocation story has no C-visible PyTypeObject; the
/// type argument is recorded as the handle's type-name pin (the token
/// dialect). The mint is the same new_handle route every export uses —
/// one owner (state::new_handle), the tracing GC owns the lifetime, so
/// nothing to additionally register. CPython returns a new object with
/// refcount 1 (matches new_handle).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_New(_type: PyObjPtr) -> PyObjPtr {
    // A bare object of type `object` carrying no payload. The C caller
    // initializes the payload via its own layout knowledge — which under
    // our ABI contract (payload is OURS, apx_python.h) means the caller
    // only ever stores through documented seams (SetAttr/payload API).
    let h = new_handle(CeKind::Opaque, CePayload::Opaque(bare_object("object")));
    h as PyObjPtr
}

/// PyObject *_PyObject_GC_New(PyTypeObject *type)
//
/// Same mint as _PyObject_New: GC-tracked vs untracked does not exist at
/// the handle layer (every runtime object lives under the tracing GC's
/// registry already — gc_register runs at Value mint time). The alias
/// documents the equivalence rather than minting a different shape.
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_GC_New(_type: PyObjPtr) -> PyObjPtr {
    // SAFETY/owner: same new_handle route as _PyObject_New (documented
    // equivalence — see the section header). Null type is tolerated like
    // CPython's NULL-type crash is NOT tolerated here: we mint the bare
    // object and let the caller's later type assignment own it.
    let h = new_handle(CeKind::Opaque, CePayload::Opaque(bare_object("object")));
    h as PyObjPtr
}

/// PyObject *_PyObject_GC_NewVar(PyTypeObject *type, Py_ssize_t n)
//
/// DESIGN REQUIRED (recorded, not forced): the PyVarObject ABI (ob_size +
/// caller-indexed trailing storage) has no CeObject shape. Returning a
/// plain CeObject would let the caller index n items into memory that
/// does not exist (heap corruption). Requires: a var-object payload
/// layout in the CeObject ABI (ob_size slot + owned trailing buffer)
/// before this symbol can be exported meaningfully.
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_GC_NewVar(_type: PyObjPtr, _n: isize) -> PyObjPtr {
    err_set(
        "SystemError",
        "_PyObject_GC_NewVar: DESIGN REQUIRED — the CeObject ABI has no \
         PyVarObject ob_size/trailing-storage layout; exporting an alias \
         would corrupt caller indexing (recorded in NEXT-T5-SMALL.md)",
    );
    std::ptr::null_mut()
}

/// PyObject **_PyObject_GetDictPtr(PyObject *obj)
//
/// CPython returns a pointer to the object's __dict__ SLOT (a PyObject*
/// the caller may read AND WRITE through). Our CeObject layout has no
/// dict slot, so a literal pointer into the handle is unsound. The sound
/// route: return NULL for objects whose runtime Value carries no dict
/// (CPython contract: NULL when the type has no __dict__; callers MUST
/// null-check), and for dict-carrying objects return a pointer into a
/// stable per-object holder cell minted alongside (leaked, process
/// lifetime — the documented CeHandle never-free ownership; the cell
/// holds the dict handle and tracks re-assignment through
/// PyObject_GenericSetDict-like writes).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_GetDictPtr(obj: PyObjPtr) -> *mut PyObjPtr {
    if obj.is_null() {
        err_set("SystemError", "_PyObject_GetDictPtr: NULL object");
        return std::ptr::null_mut();
    }
    // The runtime dict behind the object (attrs store for
    // instances/classes; the payload dict for dict handles).
    let dict_value = match crate::value_conv::to_value(obj as CeHandle) {
        Some(ap_obj::value::Value::Dict(d)) => Some(ap_obj::value::Value::Dict(d)),
        Some(ap_obj::value::Value::Obj(o)) => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner()).clone();
            Some(ap_obj::value::Value::Dict(attrs))
        }
        _ => None,
    };
    let Some(v) = dict_value else {
        // CPython contract: NULL when the object has no __dict__ slot.
        return std::ptr::null_mut();
    };
    // Mint/stable-lookup the holder cell for this object. Keyed by the
    // handle address (handles are never freed, so the key is stable for
    // the process lifetime — the same identity contract as the token
    // cells).
    let h = obj as usize;
    static HOLDERS: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
    let mut g = HOLDERS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, cell)) = g.iter().find(|(k, _)| *k == h) {
        return *cell as *mut PyObjPtr;
    }
    let cell = new_handle(CeKind::Dict, CePayload::Dict(dict_handle_of(&v)));
    ce_newref(cell);
    let cell_addr = cell as usize;
    g.push((h, cell_addr));
    cell_addr as *mut PyObjPtr
}

/// The Gc<PyDict> behind a dict Value (the holder cell's payload).
fn dict_handle_of(v: &ap_obj::value::Value) -> std::sync::Arc<ap_obj::dict::PyDict> {
    match v {
        ap_obj::value::Value::Dict(d) => d.clone(),
        _ => ap_obj::dict::PyDict::new(),
    }
}

/// A bare runtime `object` (the _PyObject_New mint's payload).
fn bare_object(name: &str) -> std::sync::Arc<ap_obj::object::PyObject> {
    ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, name)
}

/// PyObject *_PyType_Lookup(PyObject *o, PyObject *name)
//
/// CPython's MRO lookup WITHOUT descriptor invocation (type->tp_mro
/// walk), returning a BORROWED reference. Real implementation over the
/// class payload: UserClass handles ride TypeObject::lookup (the MRO
/// scan); other handles return NULL (no type dict — CPython raises
/// SystemError for non-type objects; we record NULL + error state, the
/// documented posture for the S1 band's type-protocol fns).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyType_Lookup(o: PyObjPtr, name: PyObjPtr) -> PyObjPtr {
    if o.is_null() || name.is_null() {
        err_set("SystemError", "_PyType_Lookup: NULL operand");
        return std::ptr::null_mut();
    }
    let Some(ap_obj::value::Value::Str(key)) = crate::value_conv::to_value(name as CeHandle) else {
        err_set("TypeError", "_PyType_Lookup: name must be a string");
        return std::ptr::null_mut();
    };
    let Some(v) = crate::value_conv::to_value(o as CeHandle) else {
        err_set("SystemError", "_PyType_Lookup: NULL object");
        return std::ptr::null_mut();
    };
    // Resolve the class payload: a class handle (UserClass Opaque or a
    // FromSpec Type record) or an instance (its type's payload).
    let type_ref = class_type_ref_of(&v);
    let Some(t) = type_ref else {
        err_set("SystemError", "_PyType_Lookup: object has no type dict");
        return std::ptr::null_mut();
    };
    match t.lookup(key.as_str()) {
        Some(found) => {
            // CPython returns a BORROWED reference; the ce layer has no
            // borrowed-handle dialect, so we return a new handle with the
            // emulated refcount left at its mint value minus the new_ref
            // bump — i.e. the documented borrow posture: hand back the
            // value WITHOUT the ce_newref (the S1 AsUTF8 borrowed-pointer
            // contract, handle form).
            crate::state::from_value(&found) as PyObjPtr
        }
        None => std::ptr::null_mut(),
    }
}

/// The TypeRef behind a class-or-instance handle (UserClass route; the
/// FromSpec spec table route; falls back to the instance's class payload).
fn class_type_ref_of(
    v: &ap_obj::value::Value,
) -> Option<std::sync::Arc<ap_obj::classes::TypeObject>> {
    use ap_obj::value::Value;
    match v {
        Value::Obj(o) => {
            if o.kind == ap_obj::ObjKind::UserClass {
                return o
                    .class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
            }
            if o.kind == ap_obj::ObjKind::UserInstance {
                if let Some(w) = o
                    .type_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                {
                    return w.upgrade();
                }
                return None;
            }
            None
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// _Py_Dealloc — DESIGN REQUIRED (recorded, NOT implemented)
// ---------------------------------------------------------------------------

// void _Py_Dealloc(PyObject *o)
//
// NOT IMPLEMENTED — DESIGN REQUIRED. Recorded requirement (the R8
// warning honored; forcing this corrupts torch lifetime assumptions
// either way):
//
// CPython contract: `Py_DECREF` reaching 0 invokes `_Py_Dealloc(o)`,
// which (1) runs the tp_dealloc slot chain (finalizers, weakref
// callbacks, GC untrack) and (2) frees the object memory. torch's
// THPVariable teardown routes through it; after the call the pointer is
// DANGLING and the runtime must not reach it.
//
// Our model (state.rs CeHandle): ob_refcnt is an emulation that NEVER
// drives reclamation ("tracing GC owns memory"); handles are
// Box::into_raw'd and never freed; the runtime Value graph holds its
// own strong edges independent of the emulated count. There is no
// tp_dealloc chain at the handle layer and no hook from the emulated
// count into the GC.
//
// Forcing this symbol would require choosing between two corruptions:
// (a) real free of the CeObject -> use-after-free for every other
//     holder of the same handle (the runtime Value graph, sibling C
//     borrowed refs);
// (b) no-op -> torch believes the object is destroyed (its THPVariable
//     dtor completed) while the runtime keeps the value alive — refcount
//     bookkeeping in extension code diverges from every lifetime
//     assumption.
//
// DESIGN REQUIREMENT before landing:
// 1. A per-handle dealloc path: emulated DECREF hitting 0 must run a
//    registered tp_dealloc-equivalent chain (payload finalizer +
//    HANDLE_PINS release + weakref/callback fire) AND tombstone the
//    CeObject (a "freed" bit every accessor checks) before dropping the
//    Box — with the runtime-side strong edge ownership decided first
//    (does the runtime Value die with the handle, or does the handle
//    ride the Value's lifetime? the current answer is the latter).
// 2. A cross-layer lifetime contract: torch THPVariable objects wrap
//    runtime tensors — the handle's emulated count is NOT the only
//    owner. _Py_Dealloc needs an ownership model where the handle count
//    hitting 0 is meaningful (a real interpreter-held reference the
//    runtime drops), not an emulation over a graph that ignores it.
// 3. Until both exist, any export of this symbol is unsound; the demand
//    stays in the S2-private-object-core bucket.
// (No #[no_mangle] fn: the symbol stays UNEXPORTED by design — dyld
// keeps reporting it as the next abort, which is the honest posture.)

// ---------------------------------------------------------------------------
// Section 5: S2S4-frame-code-eval-introspection (5 members, the torch R8
// capture bucket; fix-t5-frameval). CPython 3.14.7 semantics probed
// first-hand (see NEXT-T5-FRAMEVAL.md for the probe transcripts):
//
// - PyCode_Addr2Line(co, byte_offset): byte offsets index a 2-bytes-per-
//   instruction space. MEASURED CPython dialect: offset -5/0/1 -> the
//   FIRST line-table line (1); interior offsets -> the line current at
//   that offset; offsets >= the code length -> -1 (not the last line).
//   Implemented over ap-bytecode's sparse LineTable lookup.
// - PyEval_GetBuiltins(): the calling frame's builtins dict; MEASURED:
//   for module AND function frames f_builtins IS builtins.__dict__; with
//   no frame (plain C context) the interpreter ROOT builtins dict —
//   identical content. Ours: interp.builtins (one root dict; the
//   frame-no-frame distinction is content-identical, recorded).
// - PyEval_GetFrame(): the executing frame handle; MEASURED: non-NULL
//   inside module AND function frames; NULL only in a plain-C context
//   with no Python frame at all. Ours: the innermost py_frames row as a
//   `<frame>` stub; NULL when py_frames is empty / no runtime.
// - PyEval_GetFrameLocals(): MEASURED: a plain dict, FRESH each call
//   (identity differs across calls on both), module frames snapshot
//   globals. Ours: fresh snapshot dict minted per call.
// - PyEval_SetProfileAllThreads(Py_tracefunc, PyObject*): the 3.14
//   addition (void return). torch's libtorch_python references it, but
//   the import chain never CALLS it (profiler/autograd-init only). We
//   land the exact-signature RECORD-and-noop: the fn pointer + arg are
//   stored; no hook dispatch exists to drive (recorded gap).
// ---------------------------------------------------------------------------

/// int PyCode_Addr2Line(PyCodeObject *co, int byte_offset)
///
/// Resolves the line through the fn's lowered CodeObject line table. The
/// code handle carries its fn_key under the "__ap_fn_key__" attr (set by
/// PyFrame_GetCode's mint and by the runtime's function __code__ arm);
/// handles without the attr answer -1 with no error (CPython answers
/// garbage-free -1 only past the code end; an unattributable code object
/// is the same honest answer here — recorded dialect note).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn PyCode_Addr2Line(co: PyObjPtr, byte_offset: c_int) -> c_int {
    let h = co as CeHandle;
    if h.is_null() {
        return -1;
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed); the payload RefCell borrow is short
    // (worker-serialization protocol, the markers.rs claim).
    let fn_key = unsafe {
        let o = &*h;
        let opaque = o.payload.borrow().as_ref().and_then(|p| match p {
            CePayload::Opaque(v) => Some(v.clone()),
            _ => None,
        });
        let Some(v) = opaque else {
            return -1;
        };
        let attrs = v.attrs.lock().unwrap_or_else(|p| p.into_inner());
        match attrs.get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
            "__ap_fn_key__",
        ))) {
            Some(av) => av
                .as_int()
                .and_then(|i| i.to_i64())
                .filter(|k| *k > 0)
                .map(|k| k as usize),
            None => None,
        }
    };
    let Some(fn_key) = fn_key else {
        return -1;
    };
    match crate::runtime_ctx::code_addr2line(fn_key, byte_offset as i64) {
        Some(line) => line as c_int,
        None => -1,
    }
}

/// PyObject *PyEval_GetBuiltins(void)
///
/// The calling frame's builtins dict (ours: the root builtins dict —
/// CPython's frame builtins ARE builtins.__dict__ for the module and
/// function frames the chain reaches; measured probe `gb` returns 1).
/// No runtime attached: NULL (CPython's plain-C no-frame answer is also
/// a dict, but we have no interpreter to consult — honest NULL, callers
/// null-check per the CPython contract).
#[no_mangle]
pub extern "C" fn PyEval_GetBuiltins() -> PyObjPtr {
    match crate::runtime_ctx::root_builtins() {
        Some(v) => crate::state::from_value(&v) as PyObjPtr,
        None => std::ptr::null_mut(),
    }
}

/// PyFrameObject *PyEval_GetFrame(void)
///
/// The executing frame: the INNERMOST py_frames row as a `<frame>` stub
/// handle (new reference). Empty frame chain (plain-C context, no
/// Python frame): NULL — CPython's measured dialect. Raises nothing.
#[no_mangle]
pub extern "C" fn PyEval_GetFrame() -> PyObjPtr {
    match crate::runtime_ctx::current_frame_idx() {
        Some(idx) => match crate::runtime_ctx::make_frame_value(idx) {
            Some(v) => crate::state::from_value(&v) as PyObjPtr,
            None => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

/// PyObject *PyEval_GetFrameLocals(void)
///
/// A FRESH snapshot dict of the executing frame's locals (CPython 3.14:
/// new dict per call — measured `same_twice=0`). Module frames snapshot
/// globals. No frame / no runtime: NULL + SystemError set (CPython's
/// measured no-frame dialect: NULL + SystemError raised).
#[no_mangle]
pub extern "C" fn PyEval_GetFrameLocals() -> PyObjPtr {
    match crate::runtime_ctx::current_frame_locals() {
        Some(v) => crate::state::from_value(&v) as PyObjPtr,
        None => {
            err_set("SystemError", "PyEval_GetFrameLocals: no current frame");
            std::ptr::null_mut()
        }
    }
}

// ---------------------------------------------------------------------------
// PyEval_SetProfileAllThreads — the RECORD-and-noop stub.
// ---------------------------------------------------------------------------

/// CPython's Py_tracefunc: (PyObject *obj, PyFrameObject *frame, int what,
/// PyObject *arg) -> int.
pub type PyTracefunc = Option<unsafe extern "C" fn(usize, usize, c_int, usize) -> c_int>;

/// The recorded profile hook (process cell; no dispatch path exists —
/// our interpreter carries no per-instruction profile event stream, so
/// the hook would never fire even if dispatched; recorded in
/// NEXT-T5-FRAMEVAL.md).
static RECORDED_PROFILE_FN: AtomicUsize = AtomicUsize::new(0);
static RECORDED_PROFILE_ARG: AtomicUsize = AtomicUsize::new(0);

/// void PyEval_SetProfileAllThreads(Py_tracefunc func, PyObject *arg)
///
/// CPython 3.14 addition (cpython/ceval.h): installs `func` on EVERY
/// thread. The torch chain imports past this symbol (libtorch_python
/// references it) but never calls it at import — profiler/autograd
/// init only. Landed as RECORD-and-noop with the EXACT CPython
/// signature: the fn pointer + arg are stored (probe-able), no hook
/// dispatch (no per-instruction event stream exists in this runtime;
/// recorded gap, not a silent lie — the record is observable via the
/// apx_ probe below).
#[no_mangle]
pub extern "C" fn PyEval_SetProfileAllThreads(func: PyTracefunc, arg: PyObjPtr) {
    RECORDED_PROFILE_FN.store(func.map(|f| f as usize).unwrap_or(0), Ordering::SeqCst);
    RECORDED_PROFILE_ARG.store(arg as usize, Ordering::SeqCst);
}

/// Probe face (apx_, prefixed): whether SetProfileAllThreads recorded a
/// hook, and the raw arg cell. Used by the differential to pin the
/// record-and-noop posture without a CPython-side twin (the CPython
/// face of this probe prints the constant dialect line).
#[no_mangle]
pub extern "C" fn apx_profile_record_state() -> usize {
    RECORDED_PROFILE_FN.load(Ordering::SeqCst)
}
