//! Leaf 10.04: the ce->runtime value map — where ap-run's ce_bridge
//! attaches the RUNTIME-side instance Value for a CePayload::CeInstance
//! (keyed by the payload address). C handles stay in ap-ce; the runtime
//! Value pointer crosses only here.

use std::collections::HashMap;
use std::sync::Mutex;

static MAP: Mutex<Option<HashMap<usize, ap_obj::value::Value>>> = Mutex::new(None);

/// Attach the runtime Value for a ce instance payload key (called by
/// ap-run's ce_bridge right after alloc).
pub fn set_runtime_value(key: usize, v: ap_obj::value::Value) {
    let mut g = MAP.lock().unwrap_or_else(|p| p.into_inner());
    g.get_or_insert_with(HashMap::new).insert(key, v);
}

/// Resolve the runtime Value for a ce instance payload key (None when the
/// bridge never attached one — e.g. a handle minted by C alone). CLONES the
/// Arc out, so the entry survives: a CeInstance handle converted twice
/// resolves to the SAME runtime object (G3, bughunt fixwave — the old
/// CeInstance arm used take_runtime_value and lost the entry on the first
/// conversion).
pub fn get_runtime_value(key: usize) -> Option<ap_obj::value::Value> {
    let g = MAP.lock().unwrap_or_else(|p| p.into_inner());
    g.as_ref().and_then(|m| m.get(&key)).cloned()
}

/// REMOVE + return the entry (a one-shot handoff, NOT a store). Used by the
/// PyErr_NewException bridge seam (exports_errtb.rs), where the runtime parks
/// a freshly-built class under a callback key and the C-side NewException
/// consumes it exactly once to mint the class handle. The CeInstance
/// conversion arm uses get_runtime_value (peek) instead — G3.
pub fn take_runtime_value(key: usize) -> Option<ap_obj::value::Value> {
    let mut g = MAP.lock().unwrap_or_else(|p| p.into_inner());
    g.as_mut().and_then(|m| m.remove(&key))
}
