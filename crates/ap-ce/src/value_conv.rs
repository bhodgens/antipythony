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
///
/// G11 (2026-11-28): every one of these helpers starts with
/// [`is_plausible_handle`]. A C caller can hand any bit pattern in; CPython
/// dereferences it and dies, we answer None (the "no value" answer each
/// caller already turns into a Python exception). See the divergence list in
/// tests/ce-s1/ce03-conversion-probes.md.
fn to_value_impl(h: crate::state::CeHandle) -> Option<Value> {
    if !is_plausible_handle(h) {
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
                // G3: a NULL slot is skipped rather than dereferenced (CPython
                // aborts on a NULL vector/tuple slot — recorded divergence);
                // a resolvable slot always survives, so the callee's argc is
                // the one C marshalled.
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
            CePayload::CeInstance {
                class_spec,
                payload_key,
            } => {
                // Leaf 10.04: OUR tp_new-route instance — the runtime-side
                // UserInstance lives in the ce->runtime value map under the
                // payload key (attached by ap-run's ce_bridge at alloc time).
                //
                // G3 (2026-11-28): READ the entry, never remove it. This arm
                // used to call `take_runtime_value`, which REMOVED the
                // mapping, so the SECOND conversion of the same C handle
                // resolved to None: `to_value` answered None, the marshalling
                // arms above dropped the element, and the runtime saw
                // `SystemError: PyObject_GetAttr: NULL object` (or a call with
                // nargs=0 instead of 1). The entry is the instance's identity
                // for the handle's whole lifetime, so `get_runtime_value`
                // (which clones) is the right accessor; identity is preserved
                // because the clone keeps the same Value::Obj.
                if let Some(v) = crate::value_map::get_runtime_value(*payload_key) {
                    return Some(v);
                }
                // No attached value: a handle C minted itself (PyType_GenericAlloc
                // keys a counter, not a live instance Arc). Rebuild against the
                // spec's registered type so the argument still arrives as an
                // object of the right class instead of vanishing from the
                // argument tuple (the G3 arity guarantee).
                let t = crate::slots::type_ref_for_spec(*class_spec)?;
                let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
                *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
                    Some(std::sync::Arc::downgrade(&t));
                *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                Some(Value::Obj(io))
            }
            CePayload::Opaque(v) => Some(Value::Obj(v.clone())),
        }
    }
}

/// Is `h` a bit pattern that can be one of our handles at all?
///
/// G11 (2026-11-28): a C extension may pass any pointer, including NULL and
/// small integers that leaked out of a header field (the G1 abort was a
/// `0x2` handle read out of a tuple handle's ob_refcnt). Every real handle is
/// `Box::into_raw`'d, hence non-null and `align_of::<CeObject>()`-aligned
/// (8); rejecting everything else turns a deref abort into the "no value"
/// answer the callers already map to a Python exception.
///
/// DIVERGENCE: CPython dereferences the pointer and dies (SIGSEGV/SIGBUS).
/// We cannot tell a garbage-but-aligned pointer from a real one (that would
/// need a live-handle registry), so aligned garbage still faults exactly as
/// CPython does — the guarantee here is NULL + misaligned, which is what the
/// C-API surfaces in the tree actually produced.
fn is_plausible_handle(h: crate::state::CeHandle) -> bool {
    let a = h as usize;
    // Power-of-two alignment: the mask form is exact for align_of() and keeps
    // the predicate branch-free for every C entry point that calls it.
    let align_mask = std::mem::align_of::<crate::state::CeObject>() - 1;
    a != 0 && (a & align_mask) == 0
}

/// The runtime-object address behind a handle's Opaque payload (0 when
/// the payload is not an Opaque) — the transient-note key.
fn opaque_payload_addr(h: crate::state::CeHandle) -> usize {
    if !is_plausible_handle(h) {
        return 0;
    }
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
    if !is_plausible_handle(h) {
        return None;
    }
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
    if !is_plausible_handle(h) {
        return None;
    }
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
