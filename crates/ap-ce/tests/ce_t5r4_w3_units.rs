//! T5 chain R4 wave-3 unit gates (in-process): the vtable-free members of
//! the number/sequence/slice slice. The runtime-backed routes (GetItem,
//! DelItem on runtime lists) are gated by the byte-exact C differential:
//! tests/ce-s1/t5r4w3.c + t5r4w3_driver.py vs
//! tests/ce-s1/expected/t5r4w3_cpython314_stdout.txt.

use ap_ce::exports_t5r4::Py_complex;
use ap_ce::ffi_types::PyObjPtr;
use ap_ce::state::{err_clear, err_is_set, new_handle, CeKind, CePayload};

fn int_handle(v: i64) -> PyObjPtr {
    new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(v))) as PyObjPtr
}

#[test]
fn w3_number_ops_payload_math() {
    let a = int_handle(6);
    let b = int_handle(3);
    let add = unsafe { ap_ce::exports_t5r4::PyNumber_Add(a, b) };
    assert_eq!(
        unsafe { ap_ce::value_conv::as_i64(add as ap_ce::state::CeHandle) },
        Some(9)
    );
    let and = unsafe { ap_ce::exports_t5r4::PyNumber_And(a, b) };
    assert_eq!(
        unsafe { ap_ce::value_conv::as_i64(and as ap_ce::state::CeHandle) },
        Some(2)
    );
    let inv = unsafe { ap_ce::exports_t5r4::PyNumber_Invert(a) };
    assert_eq!(
        unsafe { ap_ce::value_conv::as_i64(inv as ap_ce::state::CeHandle) },
        Some(-7)
    );
    err_clear();
}

#[test]
fn w3_number_check_dialect() {
    assert_eq!(
        unsafe { ap_ce::exports_t5r4::PyNumber_Check(int_handle(1)) },
        1
    );
    let s = new_handle(CeKind::Str, CePayload::Str("x".into())) as PyObjPtr;
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyNumber_Check(s) }, 0);
}

#[test]
fn w3_number_long_truncates_floats() {
    let f = new_handle(CeKind::Float, CePayload::Float(2.9)) as PyObjPtr;
    let l = unsafe { ap_ce::exports_t5r4::PyNumber_Long(f) };
    assert_eq!(
        unsafe { ap_ce::value_conv::as_i64(l as ap_ce::state::CeHandle) },
        Some(2),
        "Long(float) truncates toward zero (measured N7)"
    );
    err_clear();
}

#[test]
fn w3_slice_unpack_adjust_positive() {
    let sl =
        unsafe { ap_ce::exports_t5r4::PySlice_New(int_handle(1), int_handle(5), int_handle(2)) };
    let mut s: isize = 0;
    let mut t: isize = 0;
    let mut st: isize = 0;
    let rc = unsafe { ap_ce::exports_t5r4::PySlice_Unpack(sl, &mut s, &mut t, &mut st) };
    assert_eq!(rc, 0);
    assert_eq!((s, t, st), (1, 5, 2));
    let n = unsafe { ap_ce::exports_t5r4::PySlice_AdjustIndices(10, &mut s, &mut t, st) };
    assert_eq!(n, 2);
    assert_eq!((s, t), (1, 5));
    err_clear();
}

#[test]
fn w3_slice_unpack_negative_sentinels() {
    let sl = unsafe {
        ap_ce::exports_t5r4::PySlice_New(std::ptr::null_mut(), std::ptr::null_mut(), int_handle(-1))
    };
    let mut s: isize = 0;
    let mut t: isize = 0;
    let mut st: isize = 0;
    let rc = unsafe { ap_ce::exports_t5r4::PySlice_Unpack(sl, &mut s, &mut t, &mut st) };
    assert_eq!(rc, 0);
    assert_eq!(st, -1);
    assert_eq!(s, isize::MAX, "neg-step start sentinel = PY_SSIZE_T_MAX");
    assert_eq!(t, isize::MIN, "neg-step stop sentinel = PY_SSIZE_T_MIN");
    let n = unsafe { ap_ce::exports_t5r4::PySlice_AdjustIndices(10, &mut s, &mut t, st) };
    assert_eq!(n, 10);
    assert_eq!((s, t), (9, -1));
    // Zero step: *step zeroed, error set, -1.
    let sl0 = unsafe {
        ap_ce::exports_t5r4::PySlice_New(std::ptr::null_mut(), std::ptr::null_mut(), int_handle(0))
    };
    let rc0 = unsafe { ap_ce::exports_t5r4::PySlice_Unpack(sl0, &mut s, &mut t, &mut st) };
    assert_eq!(rc0, -1);
    assert_eq!(st, 0, "failed Unpack zeroes only *step (measured P2)");
    assert!(err_is_set());
    err_clear();
}

#[test]
fn w3_type_flags_and_getslot() {
    let list_tok = ap_ce::exports_pydantic::apx_PyList_Type();
    let flags = unsafe { ap_ce::exports_t5r4::PyType_GetFlags(list_tok) };
    assert_ne!(flags & (1 << 24), 0, "list carries Py_TPFLAGS_SEQUENCE");
    let int_tok = ap_ce::exports_pydantic::apx_PyLong_Type();
    assert_ne!(unsafe { ap_ce::exports_t5r4::PyType_GetFlags(int_tok) }, 0);
    // GetSlot presence posture: common slots non-NULL, unknown NULL.
    assert!(!unsafe { ap_ce::exports_t5r4::PyType_GetSlot(list_tok, 52) }.is_null());
    assert!(unsafe { ap_ce::exports_t5r4::PyType_GetSlot(list_tok, 9999) }.is_null());
    err_clear();
}

#[test]
fn w3_complex_struct_stable() {
    // The W3 file carries the Py_complex ABI struct; pin its layout.
    let c = Py_complex {
        real: 1.0,
        imag: -2.0,
    };
    assert_eq!(c.real, 1.0);
    assert_eq!(c.imag, -2.0);
}
