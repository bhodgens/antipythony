//! Handle -> Value reconstruction. The forward direction (Value -> handle)
//! lives in state::from_value; this module owns the reverse, including the
//! Instance arm that rebuilds a real UserInstance against the registered
//! heap type (so isinstance/attr protocol see the real class).

use crate::state::{CeKind, CePayload};
use ap_obj::dict::PyDict;
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Tuple, Value};

/// Handle -> Value (borrowing: payloads clone out, Arcs bump).
/// Returns None for a NULL handle (caller decides what that means; C
/// convention is "error already set" or an explicit API contract).
pub fn to_value(h: crate::state::CeHandle) -> Option<Value> {
    to_value_impl(h)
}

/// The deref lives in a private helper: `clippy::not_unsafe_ptr_arg_deref`
/// (deny-by-default) rejects raw-pointer derefs in `pub` safe fn bodies (issue #27).
fn to_value_impl(h: crate::state::CeHandle) -> Option<Value> {
    if h.is_null() {
        return None;
    }
    // Plan 10 S2 slice 3 (weakref tier): a CE handle keeps its payload
    // Value alive for the process lifetime (handles are never freed), and
    // for Opaque payloads that Value is a strong Gc clone. Holding one
    // across a C call must NOT pin the runtime object against the
    // collector: CPython's PyObject* borrowing convention treats a
    // borrowed handle as a weak observation. The runtime bridge therefore
    // pins handle payloads in ap-gc's HANDLE_PINS at from_value time and
    // releases them when the handle's emulated refcount hits 0 — the
    // weakref machinery never sees a phantom strong edge from a dead
    // handle. (Handles C keeps for real keep ob_refcnt >= 1 and stay
    // pinned — the correct semantics.)
    crate::state::note_transient_payload(h as usize, opaque_payload_addr(h));
    // SAFETY: h is non-null and a live minted ce handle (Box::into_raw'd,
    // never freed), so the deref is valid; the payload RefCell borrow is
    // short (worker-serialization protocol, the markers.rs claim).
    // T5 pyfunc band (gh #56): CFunction tokens minted by PyCMethod_New
    // are LAYOUT-BACKED blocks — the m_ml word is a def address the
    // runtime owns, and the payload rides after the 56-byte block.
    if crate::exports_pyfunc::is_pyfunc_block(h) {
        return crate::exports_pyfunc::block_payload(h)
            .map(|(module, name, _idx)| crate::state::marker_for(&module, &name));
    }
    // T5 pyfunc round-2: layout-backed str blocks restore the text Value.
    if crate::exports_pyfunc::is_pystr_block(h) {
        return crate::exports_pyfunc::str_block_value(h).map(|s| Value::Str(PyString::new(s)));
    }
    // T5 pyfunc round-2b: layout-backed module blocks restore the Module.
    if crate::exports_pyfunc::is_pymodule_block(h) {
        return crate::exports_pyfunc::module_block_ns(h).map(|(name, ns)| {
            let m = ap_obj::PyObject::new(ap_obj::ObjKind::Module, name);
            *m.module_ns.lock().unwrap_or_else(|p| p.into_inner()) = Some(ns);
            Value::Obj(m)
        });
    }
    unsafe {
        let o = &*h;
        let p = o.payload.borrow();
        match p.as_ref()? {
            CePayload::Int(i) => Some(Value::Int(i.clone())),
            CePayload::Float(x) => Some(Value::Float(*x)),
            CePayload::Bool(b) => {
                if o.ob_type == CeKind::None {
                    Some(Value::None)
                } else {
                    Some(Value::Bool(*b))
                }
            }
            CePayload::Str(s) => Some(Value::Str(PyString::new(s.clone()))),
            CePayload::BytesMarker(b) => Some(Value::Bytes(b.clone())),
            CePayload::SetMarker(st, frozen) => {
                if *frozen {
                    Some(Value::Frozen(st.clone()))
                } else {
                    Some(Value::Set(st.clone()))
                }
            }
            CePayload::Tuple(items) => {
                let vals: Vec<Value> = items.iter().filter_map(|h| to_value(*h)).collect();
                Some(Value::Tuple(Gc::new(Tuple(vals))))
            }
            CePayload::List(items) => {
                let vals: Vec<Value> = items.iter().filter_map(|h| to_value(*h)).collect();
                Some(Value::List(PyList::from_vec(vals)))
            }
            CePayload::Dict(d) => Some(Value::Dict(d.clone())),
            CePayload::Module { name, ns } => {
                let m = ap_obj::PyObject::new(ap_obj::ObjKind::Module, name.clone());
                *m.module_ns.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(std::sync::Arc::new((**ns).clone()));
                Some(Value::Obj(m))
            }
            CePayload::CFunction { module, name, .. } => {
                // Round-trips as the dotted marker the runtime dispatches
                // (spike.add_two etc.) — equality by marker name.
                Some(crate::state::marker_for(module, name))
            }
            CePayload::Type { spec_index } => {
                let v = crate::slots::class_value_for_spec(*spec_index)?;
                Some(v)
            }
            CePayload::Instance { class_spec, state } => {
                let t = crate::slots::type_ref_for_spec(*class_spec)?;
                let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
                *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
                    Some(std::sync::Arc::downgrade(&t));
                *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                for (k, v) in state.items() {
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(k.clone(), v.clone());
                }
                Some(Value::Obj(io))
            }
            CePayload::CeInstance { payload_key, .. } => {
                // Leaf 10.04: OUR tp_new-route instance — the runtime-side
                // UserInstance lives in the ce->runtime value map under the
                // payload key (attached by ap-run's ce_bridge at alloc time).
                Some(crate::value_map::take_runtime_value(*payload_key)?)
            }
            CePayload::Opaque(v) => Some(Value::Obj(v.clone())),
        }
    }
}

/// The runtime-object address behind a handle's Opaque payload (0 when
/// the payload is not an Opaque) — the transient-note key.
fn opaque_payload_addr(h: crate::state::CeHandle) -> usize {
    // SAFETY: caller precondition — h is a live minted ce handle.
    unsafe {
        let o = &*h;
        match o.payload.borrow().as_ref() {
            Some(CePayload::Opaque(v)) => std::sync::Arc::as_ptr(v) as *const u8 as usize,
            _ => 0,
        }
    }
}

/// The instance dict of a CeHandle::Instance (bridges setattr from the
/// runtime side into C-visible state when needed later).
pub fn instance_state(h: crate::state::CeHandle) -> Option<Gc<PyDict>> {
    instance_state_impl(h)
}

/// The deref lives in a private helper (issue #27, same shape as to_value_impl).
fn instance_state_impl(h: crate::state::CeHandle) -> Option<Gc<PyDict>> {
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        let o = &*h;
        match o.payload.borrow().as_ref()? {
            CePayload::Instance { state, .. } => Some(state.clone()),
            _ => None,
        }
    }
}

/// int payload read (PyLong_AsSsize_t route in the dispatcher).
pub fn as_i64(h: crate::state::CeHandle) -> Option<i64> {
    as_i64_impl(h)
}

/// The deref lives in a private helper (issue #27, same shape as to_value_impl).
fn as_i64_impl(h: crate::state::CeHandle) -> Option<i64> {
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        let o = &*h;
        match o.payload.borrow().as_ref()? {
            CePayload::Int(i) => i.to_i64(),
            CePayload::Bool(b) => Some(if *b { 1 } else { 0 }),
            _ => None,
        }
    }
}

/// Int::from_i64 shorthand re-export for the FFI layer.
pub fn int_from_i64(n: i64) -> Int {
    Int::from_i64(n)
}
