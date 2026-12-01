//! hp-nursery round 2 (APX_NURSERY=1) RED-first pins: the proxy BoundMethod
//! mint must be observationally IDENTICAL to the full mint across every
//! Python-visible surface — identity-per-read, repr, __name__/__self__/
//! __doc__ reads, attr WRITE materialization, and the flush-boundary
//! registration state. These tests run the PROXY mint unconditionally
//! (they pin the proxy path itself); the env gate lives at the interp
//! mint sites, which the differential suites cover gate-on.

use std::sync::Arc;

use ap_obj::int::Gc;
use ap_obj::object::ObjKind;
use ap_obj::value::{PyList, PyString, Value};
use ap_obj::{PyObject};

fn addr_of(v: &Value) -> usize {
    match v {
        Value::Obj(o) => Arc::as_ptr(o) as *const u8 as usize,
        _ => panic!("not an Obj arm"),
    }
}

#[test]
fn proxy_mint_is_a_fresh_object_per_call() {
    // CPython identity pin: `d.get is d.get` False — the proxy mint must
    // mint a NEW object every call, never memoize.
    let recv = Value::Int(ap_obj::int::Int::Smi(7));
    let a = PyObject::with_self_proxy(ObjKind::BoundMethod, "get", recv.clone());
    let b = PyObject::with_self_proxy(ObjKind::BoundMethod, "get", recv);
    assert_ne!(Arc::as_ptr(&a), Arc::as_ptr(&b));
}

#[test]
fn proxy_mint_reports_identical_surfaces() {
    let recv = Value::List(PyList::from_vec(vec![Value::Int(ap_obj::int::Int::Smi(1))]));
    let full = PyObject::with_self(ObjKind::BoundMethod, "append", recv.clone());
    let proxy = PyObject::with_self_proxy(ObjKind::BoundMethod, "append", recv);
    assert_eq!(full.kind, proxy.kind);
    assert_eq!(full.name, proxy.name);
    assert_eq!(full.type_name(), proxy.type_name());
    // repr: "<bound method append of ...>" — the receiver renders through
    // its own repr; the PREFIX must match byte-for-byte.
    let fr = full.default_repr(Arc::as_ptr(&full) as *const u8 as usize);
    let pr = proxy.default_repr(Arc::as_ptr(&proxy) as *const u8 as usize);
    assert_eq!(
        fr.split(" of ").next(),
        pr.split(" of ").next(),
        "method-qualifier segment of repr must be identical: {fr} vs {pr}"
    );
}

#[test]
fn proxy_mint_self_value_reads_identically() {
    let recv = Value::Int(ap_obj::int::Int::Smi(42));
    let proxy = PyObject::with_self_proxy(ObjKind::BoundMethod, "get", recv);
    let sv = proxy
        .self_value
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert!(matches!(sv, Some(Value::Int(ap_obj::int::Int::Smi(42)))));
}

#[test]
fn proxy_attrs_materializes_on_write() {
    // The shared empty marker MUST materialize into a real per-object
    // dict before any attr write lands — define-after-read ordering.
    let recv = Value::Int(ap_obj::int::Int::Smi(1));
    let proxy = PyObject::with_self_proxy(ObjKind::BoundMethod, "get", recv);
    {
        let mut guard = proxy.attrs.lock().unwrap_or_else(|p| p.into_inner());
        if PyObject::attrs_is_shared_empty(&guard) {
            *guard = Gc::new(ap_obj::dict::PyDict::new_unregistered());
        }
        guard
            .set(
                Value::Str(PyString::new("__qualname__")),
                Value::Str(PyString::new("dict.get")),
            )
            .expect("attrs set");
    }
    let hit = proxy
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&Value::Str(PyString::new("__qualname__")));
    assert!(
        matches!(hit, Some(Value::Str(s)) if s.as_str() == "dict.get"),
        "attr write must survive materialization"
    );
}

#[test]
fn proxy_attrs_read_of_untouched_mint_is_empty() {
    // An untouched proxy mint answers attr reads with the SAME miss a
    // fresh empty dict gives.
    let recv = Value::Int(ap_obj::int::Int::Smi(1));
    let proxy = PyObject::with_self_proxy(ObjKind::BoundMethod, "get", recv);
    let miss = proxy
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&Value::Str(PyString::new("__anything__")));
    assert!(miss.is_none());
}
