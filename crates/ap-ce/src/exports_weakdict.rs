//! Plan 10 S2 third slice — the weakref + dict-watcher + arena tier (the
//! final S2-core slice).
//!
//! The S2-core C-API surface torch/comfyui demand
//! (tests/t5-probe/torch_symbol_delta.json buckets S2-weakref (3),
//! S2-dict-watchers (3), S2S4-arena (1)):
//! - PyWeakref_NewRef / PyWeakref_GetRef / PyObject_ClearWeakRefs,
//! - PyDict_AddWatcher / PyDict_Watch / PyDict_Unwatch,
//! - PyObject_GetArenaAllocator (+ in-family PyObject_SetArenaAllocator —
//!   the probed CPython 3.14.7 face is a void pair over one
//!   PyObjectArenaAllocator struct {ctx, alloc(ctx,size), free(ctx,ptr,size)};
//!   the demand json names only the Get).
//!
//! Style contract (mirrors exports_capsule.rs): CPython-spelled UNPREFIXED
//! `#[no_mangle]` symbols, thin wrappers over handles, err_set with the
//! CPython 3.14 dialect (probed first-hand with a compiled C driver +
//! ctypes.pythonapi on 3.14.7 — every message byte-pinned from that probe).
//!
//! Object models:
//! - weakref: the runtime-side `_weakref_token` Opaque (ap-run
//!   gcsupport::weakref_ref) — the same object Python's weakref.ref mints;
//!   the C face mints it through the WeakrefFn seam and reads liveness
//!   back through weakref_call. GetRef over a NON-ref raises
//!   `TypeError: expected a weakref` (probed).
//! - dict-watchers: a ce-side WATCHER table (watcher_id -> callback
//!   handle) plus the runtime DictWatchFn seam so the runtime's own dict
//!   mutations (`d[k]=v`, pop, clear, dealloc) fire the registered
//!   callbacks with the CPython event ids (ADDED=0 MODIFIED=1 DELETED=2
//!   CLONED=3 CLEARED=4 DEALLOCATED=5 — probed order from dictobject.h).
//! - arena: a process-global PyObjectArenaAllocator slot (get/set); the
//!   default install mirrors CPython's pymalloc shape (ctx=NULL,
//!   libc-backed alloc/free).

use std::ffi::{c_char, c_int, c_void};

use crate::ffi_types::PyObjPtr;
use crate::state::{err_set, from_value, CeHandle, CePayload};
use crate::value_conv::to_value;
use ap_obj::value::Value;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Is this handle a live weakref token (the `_weakref_token` /
/// `_weakref_proxy` Opaque the runtime mints, or a Python-created ref
/// round-tripped through the ce value map — both are that Opaque)?
fn weakref_value(h: CeHandle) -> Option<Value> {
    if h.is_null() {
        return None;
    }
    let v = to_value(h)?;
    let is_ref = matches!(
        &v,
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && (o.name == "_weakref_token" || o.name == "_weakref_proxy")
    );
    if is_ref {
        Some(v)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// The S2-weakref trio
// ---------------------------------------------------------------------------

/// PyWeakref_NewRef(ob, callback) -> a runtime `_weakref_token` minted
/// through the WeakrefFn seam (the SAME object weakref.ref(ob, callback)
/// returns — the driver can call() it from Python). Non-weakrefable
/// targets raise CPython's TypeError dialect through the runtime's own
/// weakrefable gate (probed: `cannot create weak reference to 'int'
/// object`). The seam install rides ce_bridge's ensure_pycall path; the
/// exported symbols force it via the weakref_ctx installer's
/// ensure hook (weakref_ctx::ensure_installed) so a first call before
/// any PyObject_Call still reaches the runtime.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyWeakref_NewRef`
/// must uphold the CPython contract this symbol implements.
/// ob, callback: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyWeakref_NewRef(ob: PyObjPtr, callback: PyObjPtr) -> PyObjPtr {
    crate::weakref_ctx::ensure_installed();
    let Some(v) = (if ob.is_null() {
        None
    } else {
        to_value(ob as CeHandle)
    }) else {
        err_set(
            "SystemError",
            "Objects/weakrefobject.c:940: bad argument to internal function",
        );
        return std::ptr::null_mut();
    };
    let cb = if callback.is_null() {
        None
    } else {
        to_value(callback as CeHandle)
    };
    match crate::weakref_ctx::weakref_new_ref(&v, cb) {
        Some(tok) => from_value(&tok) as PyObjPtr,
        None => std::ptr::null_mut(), // error set runtime-side (TypeError dialect)
    }
}

/// PyWeakref_GetRef(ref, out) — 1 live (strong ref out), 0 dead
/// (*out = NULL), -1 error (`TypeError: expected a weakref` for
/// non-weakrefs — probed 3.14.7; also accepts proxy tokens). NULL out is
/// a caller contract violation on CPython (assert/crash); we return -1 +
/// SystemError (strictly safer, unobservable in correct programs).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyWeakref_GetRef`
/// must uphold the CPython contract this symbol implements.
/// reference, out: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// out: caller-allocated PyObjPtr with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyWeakref_GetRef(reference: PyObjPtr, out: *mut PyObjPtr) -> c_int {
    crate::weakref_ctx::ensure_installed();
    if out.is_null() {
        err_set(
            "SystemError",
            "Objects/weakrefobject.c:1015: bad argument to internal function",
        );
        return -1;
    }
    *out = std::ptr::null_mut();
    let Some(v) = weakref_value(reference as CeHandle) else {
        err_set("TypeError", "expected a weakref");
        return -1;
    };
    match crate::weakref_ctx::weakref_ref_call(&v) {
        Some(target) => {
            let h = from_value(&target);
            crate::state::ce_newref(h);
            *out = h as PyObjPtr;
            1
        }
        None => 0, // dead: *out stays NULL
    }
}

/// PyObject_ClearWeakRefs(ob) — the probed CPython contract
/// (weakrefobject.c:1004): the helper is ONLY valid at dealloc time
/// (refcnt == 0); on any LIVE object it answers PyErr_BadInternalCall —
/// SystemError `Objects/weakrefobject.c:1015: bad argument to internal
/// function` (probed 3.14.7 via ctypes AND the compiled driver, both
/// arms). The runtime's own dealloc path does not call this symbol (its
/// weakref clearing rides gcsupport's weakref bridge), so the
/// unconditional dialect IS the complete byte-exact surface here.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_ClearWeakRefs`
/// must uphold the CPython contract this symbol implements.
/// _object: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_ClearWeakRefs(_object: PyObjPtr) {
    err_set(
        "SystemError",
        "Objects/weakrefobject.c:1015: bad argument to internal function",
    );
}

/// PyWeakref_GetObject(ref) — the LEGACY accessor (deprecated 3.13,
/// still exported on 3.14). --- leaf slice-C (gh #439 residual) --- the
/// probed 3.14.7 contract (nd.c oracle arm + weakrefobject.c:981):
/// live weakref -> the referent (BORROWED; the C wrapper INCREFs for the
/// Python-visible new ref), dead weakref -> Py_None (the immortal
/// singleton), NULL / non-weakref input -> PyErr_BadInternalCall, i.e.
/// SystemError `Objects/weakrefobject.c:972: bad argument to internal
/// function` (line 972 = the function's check site in the 3.14.7 tree —
/// probed byte-exact, NOT the 1015 ClearWeakRefs row).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyWeakref_GetObject`
/// must uphold the CPython contract this symbol implements.
/// reference: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value; the borrowed-ref posture is
/// documented (callers must not stash it across collections).
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyWeakref_GetObject(reference: PyObjPtr) -> PyObjPtr {
    crate::weakref_ctx::ensure_installed();
    let Some(v) = weakref_value(reference as CeHandle) else {
        err_set(
            "SystemError",
            "Objects/weakrefobject.c:972: bad argument to internal function",
        );
        return std::ptr::null_mut();
    };
    match crate::weakref_ctx::weakref_ref_call(&v) {
        Some(target) => from_value(&target) as PyObjPtr,
        None => crate::state::py_none() as PyObjPtr,
    }
}

// ---------------------------------------------------------------------------
// The S2-dict-watchers trio
// ---------------------------------------------------------------------------

/// The CPython 3.14 PyDict_WatchEvent enum (cpython/dictobject.h — probed
/// event ids from the live interpreter: SetItemString after watch fired
/// event=0, DelItem event=2, Clear event=4).
pub const PYDICT_EVENT_ADDED: c_int = 0;
pub const PYDICT_EVENT_MODIFIED: c_int = 1;
pub const PYDICT_EVENT_DELETED: c_int = 2;
pub const PYDICT_EVENT_CLONED: c_int = 3;
pub const PYDICT_EVENT_CLEARED: c_int = 4;
pub const PYDICT_EVENT_DEALLOCATED: c_int = 5;

/// The callback ABI (CPython dictobject.h:97): int (*)(PyDict_WatchEvent,
/// PyObject *dict, PyObject *key, PyObject *new_value). key/new_value are
/// NULL on clear/dealloc; new_value NULL on delete.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — the dict version-tag watcher callback shape.
pub type PyDictWatchCallback = unsafe extern "C" fn(c_int, PyObjPtr, PyObjPtr, PyObjPtr) -> c_int;

/// The ce-side watcher table: watcher_id -> callback. Ids start at 1 and
/// grow (probed: the first user AddWatcher on a fresh interpreter got
/// id=2 — CPython reserves ids internally; we mirror by starting at 1 and
/// never reusing).
struct Watcher {
    id: c_int,
    callback: PyDictWatchCallback,
}

static WATCHERS: std::sync::Mutex<Vec<Watcher>> = std::sync::Mutex::new(Vec::new());
static NEXT_WATCHER_ID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1);

fn watcher_for(id: c_int) -> Option<PyDictWatchCallback> {
    WATCHERS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find(|w| w.id == id)
        .map(|w| w.callback)
}

/// The watched-dict fire entry (ap-run's dict mutators call this through
/// the runtime seam when a dict carries watcher bits). Never raises.
pub fn fire_dict_watchers(
    dict: CeHandle,
    key: *const c_char,
    key_handle: usize,
    new_value: usize,
    event: c_int,
) {
    let watchers = WATCHERS.lock().unwrap_or_else(|p| p.into_inner());
    if watchers.is_empty() {
        return;
    }
    for w in watchers.iter() {
        // SAFETY: the callback was supplied by the C extension at
        // AddWatcher time per the CPython watcher contract; dict is the
        // live minted handle ap-run passed in; key/new_value ride as the
        // CPython-spelled NULL-or-PyObject* pair.
        unsafe {
            let _ = (w.callback)(
                event,
                dict as PyObjPtr,
                if key.is_null() && key_handle == 0 {
                    std::ptr::null_mut()
                } else if key_handle != 0 {
                    key_handle as PyObjPtr
                } else {
                    // a raw C-string key (the C-side SetItemString route):
                    // wrap it as a str handle so the callback sees a real
                    // PyObject* like CPython hands over.
                    crate::state::new_handle(
                        crate::state::CeKind::Str,
                        CePayload::Str(
                            std::ffi::CStr::from_ptr(key).to_string_lossy().into_owned(),
                        ),
                    ) as PyObjPtr
                },
                new_value as PyObjPtr,
            );
        }
    }
}

/// PyDict_AddWatcher(callback) -> a new watcher id (>= 0); -1 + ValueError
/// on a NULL callback (CPython asserts; we fail loudly per the -1
/// contract — the probed live interpreter never returns -1 for a real
/// callback).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_AddWatcher`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_AddWatcher(callback: PyDictWatchCallback) -> c_int {
    crate::weakref_ctx::ensure_installed();
    if callback as usize == 0 {
        err_set("ValueError", "callback must not be NULL");
        return -1;
    }
    let id = NEXT_WATCHER_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    WATCHERS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(Watcher { id, callback });
    // Register the table runtime-side so the runtime's own dict mutators
    // can fire watchers (best-effort: the seam install may not have run
    // yet — the ce-side table stays authoritative either way).
    crate::weakref_ctx::dict_watcher_added(id);
    id
}

/// PyDict_Watch(watcher_id, dict) — 0; -1 + ValueError `Invalid dict
/// watcher ID <id>` for unknown ids (probed). Marks the dict watched in
/// the runtime (its own mutators then fire the callbacks).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Watch`
/// must uphold the CPython contract this symbol implements.
/// dict: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Watch(watcher_id: c_int, dict: PyObjPtr) -> c_int {
    crate::weakref_ctx::ensure_installed();
    if watcher_for(watcher_id).is_none() {
        err_set(
            "ValueError",
            format!("Invalid dict watcher ID {watcher_id}"),
        );
        return -1;
    }
    let Some(d) = dict_value_of(dict as CeHandle) else {
        err_set(
            "SystemError",
            "Objects/dictobject.c:678: bad argument to internal function",
        );
        return -1;
    };
    crate::weakref_ctx::dict_watch(watcher_id, &d);
    0
}

/// PyDict_Unwatch(watcher_id, dict) — void; -1 + the same ValueError
/// dialect for unknown ids (probed: Unwatch(-3) -> -1 + `Invalid dict
/// watcher ID -3`); un-watching a dict that was never watched is SILENT
/// (probed).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_Unwatch`
/// must uphold the CPython contract this symbol implements.
/// dict: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through dict_value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_Unwatch(watcher_id: c_int, dict: PyObjPtr) -> c_int {
    crate::weakref_ctx::ensure_installed();
    if watcher_for(watcher_id).is_none() {
        err_set(
            "ValueError",
            format!("Invalid dict watcher ID {watcher_id}"),
        );
        return -1;
    }
    if let Some(d) = dict_value_of(dict as CeHandle) {
        crate::weakref_ctx::dict_unwatch(watcher_id, &d);
    }
    0
}

/// The runtime dict Value behind a handle (dict handles AND the runtime
/// Value::Dict round-trip).
fn dict_value_of(h: CeHandle) -> Option<Value> {
    if h.is_null() {
        return None;
    }
    match to_value(h) {
        Some(v @ Value::Dict(_)) => Some(v),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// The S2S4-arena member
// ---------------------------------------------------------------------------

/// PyObjectArenaAllocator (cpython/objimpl.h:63): ctx + alloc + free
/// (NO realloc member on 3.14 — the earlier internal guess was wrong;
/// probed against the real header).
#[repr(C)]
pub struct PyObjectArenaAllocator {
    pub ctx: *mut c_void,
    pub alloc: Option<unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void>,
    pub free: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, usize)>,
}

static ARENA_ALLOC: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static ARENA_FREE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static ARENA_CTX: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

extern "C" fn default_arena_alloc(_ctx: *mut c_void, size: usize) -> *mut c_void {
    // SAFETY: libc malloc with a non-zero size guard (PyMem_Malloc's shape);
    // NULL handed back lets the caller treat it as the OOM path.
    unsafe { libc::malloc(size.max(1)) }
}

extern "C" fn default_arena_free(_ctx: *mut c_void, ptr: *mut c_void, _size: usize) {
    // SAFETY: ptr came from default_arena_alloc (or a caller that installed
    // this default pair); libc::free accepts NULL.
    unsafe { libc::free(ptr) }
}

/// PyObject_GetArenaAllocator(void *allocator) — void on CPython (probed
/// against objimpl.h:71); fills {ctx, alloc, free}.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GetArenaAllocator`
/// must uphold the CPython contract this symbol implements.
/// allocator: caller-allocated PyObjectArenaAllocator with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
/// In-body prototype transmutes are the flags-selected casts CPython
/// itself applies (METH_/slot prototypes; see ffi_types.rs notes).
#[no_mangle]
pub unsafe extern "C" fn PyObject_GetArenaAllocator(allocator: *mut PyObjectArenaAllocator) {
    if allocator.is_null() {
        return;
    }
    let alloc = ARENA_ALLOC.load(std::sync::atomic::Ordering::Relaxed);
    let free = ARENA_FREE.load(std::sync::atomic::Ordering::Relaxed);
    let ctx = ARENA_CTX.load(std::sync::atomic::Ordering::Relaxed);
    (*allocator) = PyObjectArenaAllocator {
        ctx: ctx as *mut c_void,
        alloc: if alloc == 0 {
            Some(default_arena_alloc)
        } else {
            // SAFETY: the fn pointer was installed by SetArenaAllocator per
            // the CPython allocator contract (a valid extern "C" alloc fn).
            Some(std::mem::transmute::<
                usize,
                unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void,
            >(alloc))
        },
        free: if free == 0 {
            Some(default_arena_free)
        } else {
            // SAFETY: as above — the SetArenaAllocator caller's contract.
            Some(std::mem::transmute::<
                usize,
                unsafe extern "C" fn(*mut c_void, *mut c_void, usize),
            >(free))
        },
    };
}

/// PyObject_SetArenaAllocator — the in-family setter (same struct; void).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_SetArenaAllocator`
/// must uphold the CPython contract this symbol implements.
/// allocator: caller-allocated PyObjectArenaAllocator with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
#[no_mangle]
pub unsafe extern "C" fn PyObject_SetArenaAllocator(allocator: *mut PyObjectArenaAllocator) {
    if allocator.is_null() {
        return;
    }
    // SAFETY: the caller passes a live PyObjectArenaAllocator per the
    // CPython contract (objimpl.h:74); we copy the fn pointers out.
    let a = &*allocator;
    ARENA_ALLOC.store(
        a.alloc.map(|f| f as usize).unwrap_or(0),
        std::sync::atomic::Ordering::Relaxed,
    );
    ARENA_FREE.store(
        a.free.map(|f| f as usize).unwrap_or(0),
        std::sync::atomic::Ordering::Relaxed,
    );
    ARENA_CTX.store(a.ctx as usize, std::sync::atomic::Ordering::Relaxed);
}
