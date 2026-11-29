//! T5 chain R4 wave-4 unit gates (in-process): the vtable-free unicode
//! faces. The variadic call faces + format-string parser live in
//! apx_shim.c and are gated by the byte-exact C differential:
//! tests/ce-s1/t5r4w4.c + t5r4w4_driver.py vs
//! tests/ce-s1/expected/t5r4w4_cpython314_stdout.txt.

use ap_ce::ffi_types::PyObjPtr;
use ap_ce::state::{err_clear, err_is_set, new_handle, CeKind, CePayload};

fn str_handle(s: &str) -> PyObjPtr {
    new_handle(CeKind::Str, CePayload::Str(s.into())) as PyObjPtr
}

#[test]
fn w4_as_utf8_and_utf8_string() {
    let u = str_handle("abc");
    let p = unsafe { ap_ce::exports_t5r4::PyUnicode_AsUTF8(u) };
    let s = unsafe { std::ffi::CStr::from_ptr(p) }.to_str().unwrap();
    assert_eq!(s, "abc");
    // AsUTF8String: a NEW BYTES object (PyBytes_Size answers, measured 3).
    let enc = unsafe { ap_ce::exports_t5r4::PyUnicode_AsUTF8String(u) };
    assert!(!enc.is_null());
    let n = unsafe { ap_ce::exports_errtb::PyBytes_Size(enc) };
    assert_eq!(n, 3);
    err_clear();
}

#[test]
fn w4_compare_order() {
    let a = str_handle("abc");
    let b = str_handle("abc");
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyUnicode_Compare(a, b) }, 0);
    let lo = str_handle("aab");
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyUnicode_Compare(lo, a) }, -1);
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyUnicode_Compare(a, lo) }, 1);
}

#[test]
fn w4_decode_utf8_len() {
    // "héllo" utf8 = 6 bytes, 5 code points (measured U4 declen=5).
    let bytes = "h\u{e9}llo".as_bytes();
    let p = bytes.as_ptr() as *const std::ffi::c_char;
    let d = unsafe { ap_ce::exports_t5r4::PyUnicode_DecodeUTF8(p, 6, std::ptr::null()) };
    assert_eq!(unsafe { ap_ce::exports_errtb::PyUnicode_GetLength(d) }, 5);
    err_clear();
}

#[test]
fn w4_intern_identity() {
    let k = std::ffi::CString::new("w4_interned").unwrap();
    let a = unsafe { ap_ce::exports_t5r4::PyUnicode_InternFromString(k.as_ptr()) };
    let b = unsafe { ap_ce::exports_t5r4::PyUnicode_InternFromString(k.as_ptr()) };
    assert_eq!(a, b, "interned strings answer the SAME handle");
    err_clear();
}

#[test]
fn w4_join_list() {
    let sep = str_handle("-");
    let parts = unsafe { ap_ce::exports::PyList_New(2) };
    unsafe { ap_ce::exports_containers::PyList_SetItem(parts, 0, str_handle("a")) };
    unsafe { ap_ce::exports_containers::PyList_SetItem(parts, 1, str_handle("b")) };
    let j = unsafe { ap_ce::exports_t5r4::PyUnicode_Join(sep, parts) };
    assert!(!j.is_null());
    let p = unsafe { ap_ce::exports::PyUnicode_AsUTF8AndSize(j, std::ptr::null_mut()) };
    let s = unsafe { std::ffi::CStr::from_ptr(p) }.to_str().unwrap();
    assert_eq!(s, "a-b");
    err_clear();
}

#[test]
fn w4_from_kind_and_data_1byte() {
    let d = unsafe {
        ap_ce::exports_t5r4::PyUnicode_FromKindAndData(
            1,
            std::ffi::CString::new("xyz").unwrap().as_ptr() as *const _,
            3,
        )
    };
    assert_eq!(unsafe { ap_ce::exports_errtb::PyUnicode_GetLength(d) }, 3);
    err_clear();
}
