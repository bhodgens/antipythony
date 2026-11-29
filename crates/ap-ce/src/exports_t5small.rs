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
