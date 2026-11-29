//! Plan 10 S2 third slice — the weakref + dict-watcher runtime face (the
//! WeakrefFn seam dispatch installed by ce_bridge).
//!
//! Model (the capsule pattern, NEXT-S2-CAPSULE): the C-API symbols in
//! exports_weakdict.rs read/write runtime state through ONE registered
//! fn pointer; the runtime answers every op totally.
//! - weakref: PyWeakref_NewRef routes through gcsupport::weakref_ref (the
//!   SAME token Python's weakref.ref mints — the driver can call it from
//!   Python after the C mint); RefCall routes through weakref_call;
//!   ClearRefs marks every entry watching the target dead WITHOUT firing
//!   callbacks (CPython's dealloc-path contract — and its
//!   PyErr_BadInternalCall dialect for live objects is reproduced ce-side
//!   by the direct SystemError path over a weakrefable-target check).
//! - dict-watchers: the runtime keeps a watched-dict table
//!   (dict-addr -> set of watcher ids); the ce PyDict_Watch/Unwatch
//!   symbols maintain it, and the runtime's own dict mutators consult
//!   dict_has_watchers before firing (zero-watcher fast path untouched).

use crate::Flow;
use ap_obj::value::Value;
use std::collections::HashMap;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// The watched-dict table (dict payload address -> watcher ids)
// ---------------------------------------------------------------------------

static WATCHED_DICTS: std::sync::LazyLock<Mutex<HashMap<usize, Vec<i32>>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

fn dict_addr(v: &Value) -> usize {
    match v {
        Value::Dict(d) => ap_obj::int::Gc::as_ptr(d) as *const u8 as usize,
        _ => 0,
    }
}

/// Does this dict carry any watch bits? (the mutator fast-path probe)
pub fn dict_has_watchers(v: &Value) -> bool {
    let a = dict_addr(v);
    a != 0 && {
        let wd = WATCHED_DICTS.lock().unwrap_or_else(|p| p.into_inner());
        wd.get(&a).is_some_and(|ids| !ids.is_empty())
    }
}

/// Fire the watchers on a dict mutation (the runtime mutators call this:
/// AFTER the mutation for ADDED/MODIFIED/DELETED, BEFORE for CLEARED —
/// CPython fires clear events with key=NULL). key/new_value None == the
/// C NULL. Never raises.
pub fn fire_dict_watch(v: &Value, key: Option<&Value>, new_value: Option<&Value>, event: i32) {
    let a = dict_addr(v);
    if a == 0 {
        return;
    }
    let ids = {
        let wd = WATCHED_DICTS.lock().unwrap_or_else(|p| p.into_inner());
        match wd.get(&a) {
            Some(ids) if !ids.is_empty() => ids.clone(),
            _ => return,
        }
    };
    // The handles for the callback (handles are never freed; the callback
    // contract treats them as borrowed PyObject* for the call's duration).
    let dh = ap_ce::state::from_value(v);
    let kh = key.map(ap_ce::state::from_value);
    let vh = new_value.map(ap_ce::state::from_value);
    for _id in ids {
        // SAFETY: fire_dict_watchers is the ce-side entry over the ce-side
        // WATCHERS table (fn pointers installed via PyDict_AddWatcher per
        // the CPython contract); the handles are live mints valid for the
        // call; the raw-key path is unused from here (key_handle carries
        // the minted handle).
        unsafe {
            ap_ce::exports_weakdict::fire_dict_watchers(
                dh,
                std::ptr::null(),
                kh.unwrap_or(std::ptr::null_mut()) as usize,
                vh.unwrap_or(std::ptr::null_mut()) as usize,
                event,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The ap-ce WeakrefFn dispatch (ce_bridge installs)
// ---------------------------------------------------------------------------

/// # Safety
/// The C-ABI seam entry ap-ce's WeakrefFn typedef requires (raw pointer
/// params, the runtime_capsule_dispatch twin). Its body is a total match
/// over typed ops with no raw deref beyond op.as_ref()/out.as_mut().
pub unsafe extern "C" fn runtime_weakref_dispatch(
    op: *const ap_ce::weakref_ctx::WeakrefOp,
    out: *mut ap_ce::runtime_ctx::ErrTbOut,
) -> std::ffi::c_int {
    let Some(op) = op.as_ref() else {
        return -1;
    };
    let Some(out) = out.as_mut() else {
        return -1;
    };
    *out = match op {
        ap_ce::weakref_ctx::WeakrefOp::NewRef(target, callback) => {
            // weakref_ref(args, kwargs) — the Python-visible ref() ctor;
            // arg 2 may carry the callback, arg 3 is the internal token
            // kind (unset here -> "_weakref_token").
            let mut args: Vec<Value> = vec![target.clone()];
            if let Some(cb) = callback {
                args.push(cb.clone());
            }
            match crate::gcsupport::weakref_ref(&args, &[]) {
                Ok(tok) => ap_ce::runtime_ctx::ErrTbOut::Value(tok),
                Err(Flow::Raise(e)) => {
                    let msg = e
                        .args
                        .first()
                        .map(|a| match a {
                            Value::Str(s) => s.as_str().to_string(),
                            other => ap_obj::ops::repr(other).unwrap_or_default(),
                        })
                        .unwrap_or_default();
                    ap_ce::runtime_ctx::ErrTbOut::ErrText(e.class, msg)
                }
                Err(_) => ap_ce::runtime_ctx::ErrTbOut::ErrText(
                    "TypeError".to_string(),
                    "cannot create weak reference".to_string(),
                ),
            }
        }
        ap_ce::weakref_ctx::WeakrefOp::RefCall(token) => match token {
            Value::Obj(t) => {
                let v = crate::gcsupport::weakref_call(t);
                ap_ce::runtime_ctx::ErrTbOut::Value(v)
            }
            _ => ap_ce::runtime_ctx::ErrTbOut::None_,
        },
        ap_ce::weakref_ctx::WeakrefOp::ClearRefs(target) => {
            match clear_weakrefs_no_callbacks(target) {
                Ok(()) => ap_ce::runtime_ctx::ErrTbOut::Unit,
                Err(cls) => ap_ce::runtime_ctx::ErrTbOut::ErrText(
                    cls.to_string(),
                    "Objects/weakrefobject.c:1015: bad argument to internal function".to_string(),
                ),
            }
        }
        ap_ce::weakref_ctx::WeakrefOp::DictWatch(watcher_id, dict) => {
            let a = dict_addr(dict);
            if a != 0 {
                WATCHED_DICTS
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .entry(a)
                    .or_default()
                    .push(*watcher_id);
            }
            ap_ce::runtime_ctx::ErrTbOut::Unit
        }
        ap_ce::weakref_ctx::WeakrefOp::DictUnwatch(watcher_id, dict) => {
            let a = dict_addr(dict);
            if a != 0 {
                let mut wd = WATCHED_DICTS.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(ids) = wd.get_mut(&a) {
                    ids.retain(|x| x != watcher_id);
                }
                // Un-watching a never-watched dict is silent (probed).
            }
            ap_ce::runtime_ctx::ErrTbOut::Unit
        }
        ap_ce::weakref_ctx::WeakrefOp::WatcherAdded(_id) => {
            // The ce-side table is authoritative; the runtime keeps only
            // per-dict bits. Nothing to do.
            ap_ce::runtime_ctx::ErrTbOut::Unit
        }
    };
    0
}

/// Mark every weakref entry watching `target` dead WITHOUT firing its
/// callback (PyObject_ClearWeakRefs: the CPython dealloc path). The
/// token the driver holds then reads dead (call -> None). The target
/// must be weakrefable — the caller's BadInternalCall dialect rides the
/// Err class crossing (SystemError over non-weakrefables, probed).
fn clear_weakrefs_no_callbacks(target: &Value) -> Result<(), &'static str> {
    let addr = match target {
        Value::Str(x) => std::sync::Arc::as_ptr(x) as *const u8 as usize,
        Value::Bytes(x) => std::sync::Arc::as_ptr(x) as *const u8 as usize,
        Value::List(x) => std::sync::Arc::as_ptr(x) as *const u8 as usize,
        Value::Tuple(x) => std::sync::Arc::as_ptr(x) as *const u8 as usize,
        Value::Dict(x) => std::sync::Arc::as_ptr(x) as *const u8 as usize,
        Value::Set(x) | Value::Frozen(x) => std::sync::Arc::as_ptr(x) as *const u8 as usize,
        Value::Obj(x) => std::sync::Arc::as_ptr(x) as *const u8 as usize,
        // ints/floats/bool/None are NOT weakrefable: CPython answers
        // BadInternalCall (probed SystemError) — mirror it.
        _ => return Err("SystemError"),
    };
    if addr == 0 {
        return Err("SystemError");
    }
    ap_gc::weakref_mark_dead(addr);
    Ok(())
}
