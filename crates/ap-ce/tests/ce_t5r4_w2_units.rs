//! T5 chain R4 wave-2 unit gates (in-process): the vtable-FREE members of
//! the module/import/function/iter/mapping slice (the runtime-backed
//! routes — attr reads, imports, GetItemString — are gated by the
//! byte-exact C differential: tests/ce-s1/t5r4w2.c + t5r4w2_driver.py vs
//! tests/ce-s1/expected/t5r4w2_cpython314_stdout.txt).

use ap_ce::ffi_types::PyObjPtr;
use ap_ce::state::{err_clear, err_is_set, new_handle, CeKind, CePayload};

fn int_handle(v: i64) -> PyObjPtr {
    new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(v))) as PyObjPtr
}

#[test]
fn w2_module_new_name_round_trip() {
    let name = std::ffi::CString::new("w2_unit_mod").unwrap();
    let m = unsafe { ap_ce::exports_t5r4::PyModule_New(name.as_ptr()) };
    assert!(!m.is_null());
    let got = unsafe { ap_ce::exports_t5r4::PyModule_GetName(m) };
    let s = unsafe { std::ffi::CStr::from_ptr(got) }.to_str().unwrap();
    assert_eq!(s, "w2_unit_mod");
    // GetState: NULL posture (no C state on S1 modules).
    assert!(unsafe { ap_ce::exports_t5r4::PyModule_GetState(m) }.is_null());
    err_clear();
}

#[test]
fn w2_mapping_check_dialects() {
    let d = unsafe { ap_ce::exports::PyDict_New() };
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyMapping_Check(d) }, 1);
    let l = unsafe { ap_ce::exports::PyList_New(0) };
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyMapping_Check(l) }, 1);
    let s = new_handle(CeKind::Str, CePayload::Str("x".into())) as PyObjPtr;
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyMapping_Check(s) }, 1);
    let i = int_handle(1);
    assert_eq!(unsafe { ap_ce::exports_t5r4::PyMapping_Check(i) }, 0);
}

#[test]
fn w2_self_iter_identity() {
    let l = unsafe { ap_ce::exports::PyList_New(1) };
    let it = unsafe { ap_ce::exports_t5r4::PyObject_SelfIter(l) };
    assert_eq!(it, l, "SelfIter answers the receiver (new ref)");
}

#[test]
fn w2_set_size_error_dialect() {
    // Non-set receiver: -1 + SystemError (the bad-internal-call dialect).
    let n = unsafe { ap_ce::exports_t5r4::PySet_Size(int_handle(1)) };
    assert_eq!(n, -1);
    assert!(err_is_set());
    err_clear();
}

#[test]
fn w2_as_file_descriptor_int_passthrough() {
    let fd = unsafe { ap_ce::exports_t5r4::PyObject_AsFileDescriptor(int_handle(3)) };
    assert_eq!(fd, 3);
    let bad = unsafe {
        ap_ce::exports_t5r4::PyObject_AsFileDescriptor(new_handle(
            CeKind::Str,
            CePayload::Str("x".into()),
        ) as PyObjPtr)
    };
    assert_eq!(bad, -1);
    assert!(err_is_set());
    err_clear();
}

#[test]
fn w2_add_type_uses_the_type_name() {
    let m = unsafe {
        ap_ce::exports_t5r4::PyModule_New(std::ffi::CString::new("w2_addtype").unwrap().as_ptr())
    };
    let long_tok = ap_ce::exports_pydantic::apx_PyLong_Type();
    // rc 0 without a runtime: AddObject's ns.set route is vtable-free.
    let rc = unsafe { ap_ce::exports_t5r4::PyModule_AddType(m, long_tok) };
    assert_eq!(rc, 0);
    err_clear();
}
