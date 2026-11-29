//! Cluster 04 lifecycle pins (bughunt 2026-11-28): G4 extension-controlled
//! lengths, G8 uninitialised frame-row writes (bridge side pinned by the
//! ce-s1 probe), G10/G12 payload + parked-value lifetime.
//!
//! These are the same contracts the tests/ce-s1 probes exercise end to end;
//! here they run without a runtime so the allocator/hook behaviour is pinned
//! directly.

use std::ffi::c_void;

use ap_obj::value::Value;

fn take_err() -> Option<(String, String)> {
    ap_ce::state::err_take()
}

// ---------------------------------------------------------------------------
// G4: an extension-controlled length is an exception, never an abort.
// ---------------------------------------------------------------------------

#[test]
fn g4_pytuple_new_rejects_negative() {
    let _ = take_err();
    let r = unsafe { ap_ce::exports::PyTuple_New(-1) };
    assert!(r.is_null(), "negative n must answer NULL");
    let (class, msg) = take_err().expect("SystemError must be set");
    assert_eq!(class, "SystemError");
    assert_eq!(
        msg, "Objects/tupleobject.c:40: bad argument to internal function",
        "CPython 3.14.7's measured message"
    );
}

#[test]
fn g4_pylist_new_rejects_negative() {
    let _ = take_err();
    let r = unsafe { ap_ce::exports::PyList_New(-1) };
    assert!(r.is_null());
    let (class, msg) = take_err().expect("SystemError must be set");
    assert_eq!(class, "SystemError");
    assert_eq!(
        msg,
        "Objects/listobject.c:238: bad argument to internal function"
    );
}

#[test]
fn g4_pyunicode_from_string_and_size_rejects_negative() {
    let _ = take_err();
    let s = b"hello\0";
    let r = unsafe { ap_ce::exports::PyUnicode_FromStringAndSize(s.as_ptr() as *const _, -1) };
    assert!(r.is_null());
    let (class, msg) = take_err().expect("SystemError must be set");
    assert_eq!(class, "SystemError");
    assert_eq!(msg, "Negative size passed to PyUnicode_FromStringAndSize");
}

#[test]
fn g4_huge_lengths_are_memory_errors_not_panics() {
    // 1<<62 elements: every site must answer NULL + MemoryError (CPython does
    // the same) instead of panicking "capacity overflow" and aborting.
    let huge: isize = 1 << 62;
    let _ = take_err();
    assert!(unsafe { ap_ce::exports::PyTuple_New(huge) }.is_null());
    assert_eq!(take_err().map(|(c, _)| c).as_deref(), Some("MemoryError"));

    assert!(unsafe { ap_ce::exports::PyList_New(huge) }.is_null());
    assert_eq!(take_err().map(|(c, _)| c).as_deref(), Some("MemoryError"));

    let s = b"hello\0";
    assert!(
        unsafe { ap_ce::exports::PyUnicode_FromStringAndSize(s.as_ptr() as *const _, huge) }
            .is_null()
    );
    assert_eq!(take_err().map(|(c, _)| c).as_deref(), Some("MemoryError"));
}

#[test]
fn g4_lone_writer_digit_ceiling_is_overflow_error() {
    // CPython's ceiling is PY_SSIZE_T_MAX / PyLong_SHIFT (30).
    let mut digits: *mut c_void = std::ptr::null_mut();
    let _ = take_err();
    let w = unsafe { ap_ce::exports_long_gc::PyLongWriter_Create(0, 1 << 62, &mut digits) };
    assert_eq!(w, 0, "no writer on the overflow arm");
    assert!(digits.is_null());
    let (class, msg) = take_err().expect("OverflowError must be set");
    assert_eq!(class, "OverflowError");
    assert_eq!(msg, "too many digits in integer");
}

// ---------------------------------------------------------------------------
// G12: payload block + parked Value lifetime is tied to the object.
// ---------------------------------------------------------------------------

#[test]
fn g12_payload_block_is_freed_when_the_object_dies() {
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, "Big");
    let addr = ap_obj::Gc::as_ptr(&o) as *const c_void as usize;
    ap_ce::payloads::install_free_hook();
    let block = ap_ce::payloads::payload_alloc(addr, 0, 64);
    assert!(!block.is_null());
    assert_eq!(ap_ce::payloads::payload_of(addr), block);

    // Park the runtime Value the bridge parks at tp_new.
    ap_ce::value_map::set_runtime_value(addr, Value::Obj(o.clone()));
    assert!(ap_ce::value_map::get_runtime_value(addr).is_some());

    drop(o); // last strong reference -> PyObject::drop -> free hook
    assert!(
        ap_ce::payloads::payload_of(addr).is_null(),
        "the C block must be released with the object"
    );
    assert!(
        ap_ce::value_map::get_runtime_value(addr).is_none(),
        "the parked Value must not outlive the object"
    );
}

#[test]
fn g12_parked_value_does_not_retain_the_object() {
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, "Big");
    let addr = ap_obj::Gc::as_ptr(&o) as *const c_void as usize;
    ap_ce::value_map::set_runtime_value(addr, Value::Obj(o.clone()));
    // The park must not be a second strong reference: dropping the mutator's
    // handle has to end the object's life (G12's unbounded-retention half).
    drop(o);
    assert!(ap_ce::value_map::get_runtime_value(addr).is_none());
}

#[test]
fn g12_payload_rekey_moves_the_block() {
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, "B");
    let addr = ap_obj::Gc::as_ptr(&o) as *const c_void as usize;
    let old_key = addr + 0x1000; // a PyType_GenericAlloc counter stand-in
    let block = ap_ce::payloads::payload_alloc(old_key, 0, 32);
    assert!(!block.is_null());
    assert!(ap_ce::payloads::payload_rekey(old_key, addr));
    assert!(ap_ce::payloads::payload_of(old_key).is_null());
    assert_eq!(ap_ce::payloads::payload_of(addr), block);
    ap_ce::payloads::payload_take(addr);
    assert!(ap_ce::payloads::payload_of(addr).is_null());
}
