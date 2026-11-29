//! Leaf 03-capi-conversion — unit pins for G1 / G3 / G9 / G11 (2026-11-28).
//!
//! These gate the ap-ce-side contracts the C probes cannot isolate:
//!
//!   G1  a vectorcall entry point takes an ARRAY of object handles; the seam that
//!       takes a minted tuple object is PyObject_Call (the shim used to forward a
//!       tuple HANDLE into the array slot, which read ob_refcnt `2` as an object
//!       and aborted on the misaligned deref).
//!   G3  converting the same CeInstance handle twice must resolve BOTH times
//!       (the value map is a mapping, not a one-shot handoff).
//!   G9  PyExc_* tokens are identity-stable (fixed at cd57fd0; pinned here).
//!   G11 a NULL / misaligned handle is an exception, never a deref abort.
//!
//! The end-to-end .so proofs live in tests/ce-s1/g{1_vectorcall,3_doubleconv,
//! 11_nullargs,9_excidentity}.c + their drivers.

use ap_ce::state::{
    err_clear, err_is_set, err_take, new_ce_instance, new_handle, CeHandle, CeKind, CePayload,
};
use ap_ce::value_conv::{as_i64, instance_state, to_value};
use ap_obj::value::Value;

/// A handle no allocator can return: NULL and the `0x2` that G1 read out of a
/// tuple handle's header.
const BAD_HANDLES: [usize; 2] = [0, 2];

#[test]
fn g3_ce_instance_handle_converts_twice() {
    let key = 0x6311_0001usize;
    let inst = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, "Box".to_string());
    ap_ce::value_map::set_runtime_value(key, Value::Obj(inst.clone()));
    let h = new_ce_instance(0, key);

    let first = to_value(h).expect("first conversion resolves");
    let second = to_value(h).expect("second conversion resolves (G3: no take)");
    let third = to_value(h).expect("third conversion resolves");
    for (n, v) in [first, second, third].iter().enumerate() {
        match v {
            Value::Obj(o) => assert_eq!(o.name, "Box", "conversion {n} keeps the instance"),
            other => panic!("conversion {n}: expected Obj, got {other:?}"),
        }
    }
}

#[test]
fn g3_attached_value_survives_handle_round_trips() {
    // The bug removed the mapping on the first read, so a handle that travelled
    // through C twice came back empty.
    let key = 0x6311_0002usize;
    ap_ce::value_map::set_runtime_value(key, Value::Int(ap_obj::int::Int::from_i64(11)));
    let h = new_ce_instance(0, key);
    assert!(to_value(h).is_some());
    assert!(to_value(h).is_some());
    // The mapping is still there for the bridge's own lookups.
    assert!(ap_ce::value_map::get_runtime_value(key).is_some());
}

#[test]
fn g1_g11_bad_handles_are_none_not_deref() {
    for raw in BAD_HANDLES {
        let h = raw as CeHandle;
        assert!(to_value(h).is_none(), "to_value({raw}) must answer None");
        assert!(as_i64(h).is_none(), "as_i64({raw}) must answer None");
        assert!(
            instance_state(h).is_none(),
            "instance_state({raw}) must answer None"
        );
    }
}

#[test]
fn g11_null_arguments_set_system_error() {
    // Each entry point below aborted with "null pointer dereference" before the
    // guards; each must now answer its API error value with the error set.
    err_clear();
    // SAFETY: the guards under test reject the NULL before any deref; the
    // receivers are NULL on purpose (test FFI, issue #27 SAFETY wave).
    unsafe {
        assert_eq!(ap_ce::exports::PyFloat_AsDouble(std::ptr::null_mut()), -1.0);
        assert_eq!(err_take().map(|(c, _)| c).as_deref(), Some("SystemError"));

        let mut sz: isize = -99;
        assert!(ap_ce::exports::PyUnicode_AsUTF8AndSize(std::ptr::null_mut(), &mut sz).is_null());
        assert_eq!(err_take().map(|(c, _)| c).as_deref(), Some("SystemError"));

        assert_eq!(ap_ce::exports::PyTuple_Size(std::ptr::null_mut()), -1);
        assert_eq!(err_take().map(|(c, _)| c).as_deref(), Some("SystemError"));

        let k = b"k\0".as_ptr() as *const std::ffi::c_char;
        assert_eq!(
            ap_ce::exports::PyDict_SetItemString(std::ptr::null_mut(), k, std::ptr::null_mut()),
            -1
        );
        assert_eq!(err_take().map(|(c, _)| c).as_deref(), Some("SystemError"));

        assert_eq!(
            ap_ce::exports::PyModule_AddObject(std::ptr::null_mut(), k, std::ptr::null_mut()),
            -1
        );
        assert_eq!(err_take().map(|(c, _)| c).as_deref(), Some("SystemError"));

        assert!(ap_ce::exports_pydantic::PyType_GetName(std::ptr::null_mut()).is_null());
        assert_eq!(err_take().map(|(c, _)| c).as_deref(), Some("SystemError"));

        assert_eq!(ap_ce::exports::PyLong_AsLong(std::ptr::null_mut()), -1);
        assert_eq!(err_take().map(|(c, _)| c).as_deref(), Some("TypeError"));
    }
    assert!(!err_is_set(), "every probe consumes its error");
}

#[test]
fn g9_exception_tokens_are_identity_stable() {
    let a = ap_ce::exports::apx_PyExc_ValueError();
    let b = ap_ce::exports::apx_PyExc_ValueError();
    assert_eq!(
        a as usize, b as usize,
        "ValueError token must be a singleton"
    );
    let t1 = ap_ce::exports::apx_PyExc_TypeError();
    let t2 = ap_ce::exports::apx_PyExc_TypeError();
    assert_eq!(
        t1 as usize, t2 as usize,
        "TypeError token must be a singleton"
    );
    assert_ne!(a as usize, t1 as usize, "distinct classes, distinct tokens");
}

#[test]
fn g1_vectorcall_takes_an_array_and_call_takes_a_tuple() {
    // Install a pycall seam that reports the argument tuple's arity, so the two
    // seams can be told apart: 2 handles in the vector must arrive as a 2-tuple
    // (never as the vector handle's header word).
    static SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
    unsafe extern "C" fn probe_fn(
        _callable: ap_ce::ffi_types::PyObjPtr,
        args: ap_ce::ffi_types::PyObjPtr,
        _kwds: ap_ce::ffi_types::PyObjPtr,
    ) -> ap_ce::ffi_types::PyObjPtr {
        let n = match to_value(args as CeHandle) {
            Some(Value::Tuple(t)) => t.0.len(),
            _ => usize::MAX,
        };
        SEEN.store(n, std::sync::atomic::Ordering::SeqCst);
        ap_ce::state::py_none() as ap_ce::ffi_types::PyObjPtr
    }
    ap_ce::runtime_ctx::install_pycall(probe_fn);

    let a = new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(1)));
    let b = new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(2)));
    let vec: [ap_ce::ffi_types::PyObjPtr; 2] = [a as _, b as _];
    let callable = new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(0)));
    // SAFETY: `vec` is a real 2-element array of live handles and the callable is
    // a live handle — the exact contract the C entry point documents (issue #27).
    unsafe {
        let r = ap_ce::exports::PyObject_Vectorcall(
            callable as _,
            vec.as_ptr(),
            2,
            std::ptr::null_mut(),
        );
        assert!(!r.is_null());
    }
    assert_eq!(
        SEEN.load(std::sync::atomic::Ordering::SeqCst),
        2,
        "the vector's 2 handles must arrive as a 2-tuple"
    );
}
