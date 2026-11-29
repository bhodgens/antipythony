//! T5 chain R4 wave-1 unit gates (in-process): the bytes/complex/error/
//! long-numeric slice of the S1-wrapper band.
//!
//! The FULL byte-exact differential lives in tests/ce-s1/t5r4w1.c +
//! t5r4w1_driver.py (built via `antipythony build-ext`, run under the
//! binary AND CPython 3.14.7; expected output pinned in
//! tests/ce-s1/expected/t5r4w1_cpython314_stdout.txt).

use ap_ce::exports_t5r4::Py_complex;
use ap_ce::ffi_types::PyObjPtr;
use ap_ce::state::{err_clear, err_is_set, new_handle, CeKind, CePayload};

fn int_handle(v: i64) -> PyObjPtr {
    new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(v))) as PyObjPtr
}

#[test]
fn w1_long_clamping_overflow_contracts() {
    // Big beyond i64: build via FromDouble(1e30) (the exact big route).
    let big = unsafe { ap_ce::exports_t5r4::PyLong_FromDouble(1e30) };
    let mut ov: i32 = 9;
    let v = unsafe { ap_ce::exports_t5r4::PyLong_AsLongAndOverflow(big, &mut ov) };
    assert_eq!(v, -1);
    assert_eq!(ov, 1);
    let negbig = unsafe { ap_ce::exports_t5r4::PyLong_FromDouble(-1e30) };
    let mut ov2: i32 = 9;
    let v2 = unsafe { ap_ce::exports_t5r4::PyLong_AsLongAndOverflow(negbig, &mut ov2) };
    assert_eq!(v2, -1);
    assert_eq!(ov2, -1);
    let mut ov3: i32 = 9;
    let v3 = unsafe { ap_ce::exports_t5r4::PyLong_AsLongLongAndOverflow(big, &mut ov3) };
    assert_eq!(v3, -1);
    assert_eq!(ov3, 1);
    // In range: flag 0, value exact.
    let mut ov4: i32 = 9;
    let v4 = unsafe { ap_ce::exports_t5r4::PyLong_AsLongAndOverflow(int_handle(42), &mut ov4) };
    assert_eq!(v4, 42);
    assert_eq!(ov4, 0);
    err_clear();
}

#[test]
fn w1_long_as_double_and_error_dialects() {
    let d = unsafe { ap_ce::exports_t5r4::PyLong_AsDouble(int_handle(7)) };
    assert_eq!(d, 7.0);
    let big = unsafe { ap_ce::exports_t5r4::PyLong_FromDouble(1e30) };
    let _ = unsafe { ap_ce::exports_t5r4::PyLong_AsDouble(big) };
    assert!(!err_is_set(), "in-f64-range ints convert exactly");
    // Negative: OverflowError + sentinel return.
    let n = unsafe { ap_ce::exports_t5r4::PyLong_AsSize_t(int_handle(-5)) };
    assert!(err_is_set());
    assert_eq!(n, usize::MAX);
    err_clear();
    let s = unsafe { ap_ce::exports_t5r4::PyLong_AsSsize_t(int_handle(5)) };
    assert_eq!(s, 5);
    assert!(!err_is_set());
}

#[test]
fn w1_from_double_truncates_and_from_size() {
    let t1 = int_handle(0); // placeholder to keep types hot
    let _ = t1;
    let a = unsafe { ap_ce::exports_t5r4::PyLong_FromDouble(3.99) };
    let a1 = unsafe { ap_ce::exports_t5r4::PyLong_AsSsize_t(a) };
    assert_eq!(a1, 3);
    let b = unsafe { ap_ce::exports_t5r4::PyLong_FromDouble(-3.99) };
    let b1 = unsafe { ap_ce::exports_t5r4::PyLong_AsSsize_t(b) };
    assert_eq!(b1, -3);
    let c = unsafe { ap_ce::exports_t5r4::PyLong_FromSize_t(12_345) };
    let c1 = unsafe { ap_ce::exports_t5r4::PyLong_AsSsize_t(c) };
    assert_eq!(c1, 12_345);
    err_clear();
}

#[test]
fn w1_void_ptr_round_trip() {
    let p = 0x1234usize as *mut core::ffi::c_void;
    let o = unsafe { ap_ce::exports_t5r4::PyLong_FromVoidPtr(p) };
    let back = unsafe { ap_ce::exports_t5r4::PyLong_AsVoidPtr(o) };
    assert_eq!(back, p);
    err_clear();
}

#[test]
fn w1_complex_round_trip() {
    let c = Py_complex {
        real: 1.5,
        imag: -2.25,
    };
    let o = unsafe { ap_ce::exports_t5r4::PyComplex_FromCComplex(c) };
    let back = unsafe { ap_ce::exports_t5r4::PyComplex_AsCComplex(o) };
    assert_eq!(back.real, 1.5);
    assert_eq!(back.imag, -2.25);
    // Numeric conversions.
    let ci = unsafe { ap_ce::exports_t5r4::PyComplex_AsCComplex(int_handle(7)) };
    assert_eq!(ci.real, 7.0);
    assert_eq!(ci.imag, 0.0);
    err_clear();
}

#[test]
fn w1_index_check_dialects() {
    assert_eq!(
        unsafe { ap_ce::exports_t5r4::PyIndex_Check(int_handle(1)) },
        1
    );
    let f = new_handle(CeKind::Float, CePayload::Float(1.5)) as PyObjPtr;
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyIndex_Check(f) }, 0);
    let s = new_handle(CeKind::Str, CePayload::Str("x".into())) as PyObjPtr;
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyIndex_Check(s) }, 0);
}

#[test]
fn w1_no_memory_sets_empty_memoryerror() {
    let r = unsafe { ap_ce::exports_t5r4::PyErr_NoMemory() };
    assert!(r.is_null());
    assert!(err_is_set());
    // The (class, text) pair: MemoryError with the EMPTY message (CPython's
    // str(MemoryError()) == "").
    let taken = ap_ce::state::err_take();
    assert_eq!(taken.as_ref().map(|(c, _)| c.as_str()), Some("MemoryError"));
    assert_eq!(taken.map(|(_, m)| m), Some(String::new()));
}

#[test]
fn w1_set_none_carries_empty_text() {
    let tok = ap_ce::exports::apx_PyExc_ValueError();
    unsafe { ap_ce::exports_t5r4::PyErr_SetNone(tok) };
    assert!(err_is_set());
    let taken = ap_ce::state::err_take();
    assert_eq!(taken.as_ref().map(|(c, _)| c.as_str()), Some("ValueError"));
    assert_eq!(taken.map(|(_, m)| m), Some(String::new()));
}
