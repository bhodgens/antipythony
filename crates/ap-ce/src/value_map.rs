//! Leaf 10.04: the ce->runtime value map — where ap-run's ce_bridge
//! attaches the RUNTIME-side instance Value for a CePayload::CeInstance
//! (keyed by the payload address). C handles stay in ap-ce; the runtime
//! Value pointer crosses only here.
//!
//! G12 (bughunt 2026-11-28): the map parks `Value::Obj` entries as WEAK
//! references. Until cluster 03 the entry was consumed by `take_runtime_value`
//! on every handle->Value conversion, which is why a strong park was harmless;
//! after G3 made `value_conv` READ the entry (the identity of a C handle across
//! repeated conversions), a strong entry kept every extension instance alive
//! forever — RSS grew with the instance count even after the GC swept the
//! object (measured: ~6.3 KB/instance on a tp_basicsize-0 type, 355 MB at
//! N=20000 with tp_basicsize 4096). A weak park keeps the conversion working
//! for the object's whole life and releases the retention the moment it dies
//! (ap-obj's PyObject drop hook calls [`forget`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use ap_obj::object::PyObject;
use ap_obj::value::Value;

/// One parked entry. Runtime objects are parked weakly (see module doc); every
/// other Value shape (ints, strings, ...) is a plain, small, bounded park and
/// stays strong.
enum Parked {
    Weak(Weak<PyObject>),
    Strong(Value),
}

static MAP: Mutex<Option<HashMap<usize, Parked>>> = Mutex::new(None);

/// Attach the runtime Value for a ce instance payload key (called by ap-run's
/// ce_bridge right after alloc).
pub fn set_runtime_value(key: usize, v: Value) {
    // The free hook must be live BEFORE the first instance can die, or its
    // payload block and this entry outlive it (G12).
    crate::payloads::install_free_hook();
    let parked = match v {
        Value::Obj(o) => Parked::Weak(Arc::downgrade(&o)),
        other => Parked::Strong(other),
    };
    // The replaced entry is dropped OUTSIDE the lock: dropping a Value can run
    // ap-obj's free hook, which re-enters this module via forget().
    let replaced = {
        let mut g = MAP.lock().unwrap_or_else(|p| p.into_inner());
        g.get_or_insert_with(HashMap::new).insert(key, parked)
    };
    drop(replaced);
}

/// Resolve the runtime Value for a ce instance payload key (None when the
/// bridge never attached one — e.g. a handle minted by C alone — or when the
/// object has already died). CLONES/upgrades out of the map, so the entry
/// survives: a CeInstance handle converted twice resolves to the SAME runtime
/// object (G3, bughunt fixwave — the old CeInstance arm used
/// take_runtime_value and lost the entry on the first conversion).
pub fn get_runtime_value(key: usize) -> Option<Value> {
    let g = MAP.lock().unwrap_or_else(|p| p.into_inner());
    match g.as_ref().and_then(|m| m.get(&key)) {
        Some(Parked::Weak(w)) => w.upgrade().map(Value::Obj),
        Some(Parked::Strong(v)) => Some(v.clone()),
        None => None,
    }
}

/// Drop the entry for a payload key without resolving it (the instance
/// teardown path; also the overwrite path in set_runtime_value).
pub fn forget(key: usize) {
    let removed = {
        let mut g = MAP.lock().unwrap_or_else(|p| p.into_inner());
        g.as_mut().and_then(|m| m.remove(&key))
    };
    drop(removed);
}

/// gh #84 round-3: payload-exact resolution for a minted CeKind::Type token
/// whose side-registry (type_tokens) entry went missing — the intermittent
/// t5_entries pin failure. The payload word is IN the block: when it reads
/// as CePayload::Type{spec_index}, the registered class Value IS the answer
/// (identity with what the module ns holds), no foreign-type synthesis.
/// Peek semantics (no take): the token stays live for its owner.
pub fn take_or_get_type_payload(h: crate::state::CeHandle) -> Option<Value> {
    // SAFETY: caller precondition — h passed is_minted (a genuine CeObject
    // pointer), so the payload borrow is a live short read.
    let borrowed = unsafe { (*(h as *mut crate::state::CeObject)).payload.borrow() };
    match borrowed.as_ref() {
        Some(crate::state::CePayload::Type { spec_index }) => {
            let idx = *spec_index;
            drop(borrowed);
            crate::slots::class_value_for_spec(idx)
        }
        _ => None,
    }
}

/// to_value arm: resolve + REMOVE the entry. Kept for the one-shot hand-off
/// shape (PyErr_NewException's class value — exports_errtb parks a class under
/// a callback key and the C side consumes it exactly once); instance identity
/// reads go through [`get_runtime_value`] (peek) instead — G3.
pub fn take_runtime_value(key: usize) -> Option<Value> {
    let removed = {
        let mut g = MAP.lock().unwrap_or_else(|p| p.into_inner());
        g.as_mut().and_then(|m| m.remove(&key))
    };
    match removed {
        Some(Parked::Weak(w)) => w.upgrade().map(Value::Obj),
        Some(Parked::Strong(v)) => Some(v),
        None => None,
    }
}

/// How many entries are parked (test/diagnostic surface: proves teardown
/// releases them).
pub fn parked_len() -> usize {
    let g = MAP.lock().unwrap_or_else(|p| p.into_inner());
    g.as_ref().map(|m| m.len()).unwrap_or(0)
}
