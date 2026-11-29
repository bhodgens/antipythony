//! T5 R6 manageddict/unstable band unit gates (fix-t5-r6). CPython 3.14.7
//! semantics probed first-hand (C driver against libpython, /tmp/r6p*.c
//! probes; transcript in NEXT-T5-R6.md). RED-first: all 8 faces were
//! nm-ABSENT from the pre-band release binary (checked at band start;
//! torch chain stop = _PyObject_ClearManagedDict), so every assertion
//! below failed on the pre-band tree. These gates pin the measured
//! dialects:
//!
//! - ClearManagedDict empties the store getattr answers from (post-clear
//!   dict non-NULL len 0, identity-stable);
//! - VisitManagedDict calls the visitor per dict VALUE (3 values -> 3);
//! - SetManagedDict round-trips contents through the SAME store (getattr
//!   sees the new value);
//! - no-dict faces answer the no-crash posture (Clear no-op, Visit rv 0
//!   with zero visits);
//! - RequestCodeExtraIndex monotonic >= 0; SetExtra 0 (round-tripped
//!   pointer) / -1 unallocated; GetExtra ALWAYS 0 with *out = stored-or-NULL
//!   (measured dbg4 dialect: unset slot AND bad index both answer NULL).
//! - TryIncRef 1 for live non-NULL, 0 for NULL; EnableTryIncRef records.
//!
//! The LIVE torch-chain face (ClearManagedDict unblocks the dlopen) is
//! pinned by the dual-compile differential (tests/ce-s1/t5mddict.c) + the
//! chain re-run.

use ap_ce::exports_t5small as band;
use ap_ce::state::{new_handle, CeKind, CePayload};

fn mk_instance_with(a: &[(&str, i64)]) -> ap_ce::state::CeHandle {
    use ap_obj::value::{PyString, Value};
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, "C");
    {
        let d = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        for (k, v) in a {
            let _ = d.set(
                Value::Str(PyString::new(*k)),
                Value::Int(ap_obj::int::Int::from_i64(*v)),
            );
        }
    }
    new_handle(CeKind::Opaque, CePayload::Opaque(o))
}

extern "C" fn counting_visitor(_o: usize, arg: usize) -> libc::c_int {
    unsafe {
        let n = arg as *mut i32;
        *n += 1;
    }
    0
}

#[test]
fn clear_empties_the_getattr_store() {
    use ap_obj::value::{PyString, Value};
    let h = mk_instance_with(&[("x", 1), ("y", 2)]);
    // Pre: the store answers.
    {
        let o = match ap_ce::value_conv::to_value(h) {
            Some(Value::Obj(o)) => o,
            _ => panic!("payload must be an object"),
        };
        assert_eq!(o.attrs.lock().unwrap_or_else(|p| p.into_inner()).len(), 2);
    }
    // SAFETY: h is a live minted handle (unit-local).
    unsafe { band::PyObject_ClearManagedDict(h as ap_ce::ffi_types::PyObjPtr) };
    let d = match ap_ce::value_conv::to_value(h) {
        Some(Value::Obj(o)) => Some(o),
        _ => None,
    }
    .expect("payload object");
    {
        let g = d.attrs.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(
            g.len(),
            0,
            "post-clear: the store is EMPTY (measured: getattr -> AttributeError)"
        );
    }
    unsafe { band::PyObject_ClearManagedDict(std::ptr::null_mut()) }; // NULL no-crash
}

#[test]
fn visit_calls_per_dict_value() {
    use ap_obj::value::{PyList, PyString, Value};
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, "C");
    {
        let d = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = d.set(
            Value::Str(PyString::new("a")),
            Value::List(PyList::from_vec(vec![Value::Int(
                ap_obj::int::Int::from_i64(1),
            )])),
        );
        let _ = d.set(
            Value::Str(PyString::new("b")),
            Value::Int(ap_obj::int::Int::from_i64(2)),
        );
        let _ = d.set(
            Value::Str(PyString::new("s")),
            Value::Str(PyString::new("str")),
        );
    }
    let h = new_handle(CeKind::Opaque, CePayload::Opaque(o));
    let mut visits: i32 = 0;
    // SAFETY: h live handle; the visitor is our registered C fn; &mut
    // visits outlives the call.
    let rv = unsafe {
        band::PyObject_VisitManagedDict(
            h as ap_ce::ffi_types::PyObjPtr,
            Some(counting_visitor),
            &mut visits as *mut i32 as *mut core::ffi::c_void,
        )
    };
    assert_eq!(rv, 0, "VisitManagedDict answers 0 (measured)");
    assert_eq!(visits, 3, "visitor called PER DICT VALUE (measured 3/3)");
    // No-dict object: rv 0, visitor NOT called (measured int face).
    let ih = new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(7)));
    let mut visits2: i32 = -1;
    let rv2 = unsafe {
        band::PyObject_VisitManagedDict(
            ih as ap_ce::ffi_types::PyObjPtr,
            Some(counting_visitor),
            &mut visits2 as *mut i32 as *mut core::ffi::c_void,
        )
    };
    assert_eq!(rv2, 0, "no-dict: rv 0");
    assert_eq!(visits2, -1, "no-dict: visitor NOT called (measured)");
}

#[test]
fn set_roundtrips_through_the_same_store() {
    use ap_obj::value::{PyString, Value};
    let h = mk_instance_with(&[("old", 0)]);
    let nd = Gc_new_dict(&[("x", 42i64)]);
    let nh = new_handle(CeKind::Dict, CePayload::Dict(nd));
    // SAFETY: both handles are live unit-local mints.
    let rv = unsafe {
        band::_PyObject_SetManagedDict(
            h as ap_ce::ffi_types::PyObjPtr,
            nh as ap_ce::ffi_types::PyObjPtr,
        )
    };
    assert_eq!(rv, 0, "SetManagedDict answers 0 (measured)");
    let o = match ap_ce::value_conv::to_value(h) {
        Some(Value::Obj(o)) => o,
        _ => panic!("payload must be an object"),
    };
    let g = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
    assert_eq!(
        g.get(&Value::Str(PyString::new("x")))
            .and_then(|v| v.as_int())
            .and_then(|i| i.to_i64()),
        Some(42),
        "getattr's store answers the NEW dict's value (measured x=42)"
    );
    assert!(
        g.get_str("old").is_none(),
        "old contents replaced (the store getattr answers from)"
    );
}

fn Gc_new_dict(entries: &[(&str, i64)]) -> std::sync::Arc<ap_obj::dict::PyDict> {
    use ap_obj::value::{PyString, Value};
    let d = ap_obj::dict::PyDict::new();
    for (k, v) in entries {
        let _ = d.set(
            Value::Str(PyString::new(*k)),
            Value::Int(ap_obj::int::Int::from_i64(*v)),
        );
    }
    d
}

#[test]
fn code_extra_slot_table_roundtrip() {
    let i1 = band::PyUnstable_Eval_RequestCodeExtraIndex(None);
    let i2 = band::PyUnstable_Eval_RequestCodeExtraIndex(None);
    assert!(i1 >= 0, "slot index >= 0 (measured 0 first call)");
    assert_eq!(i2, i1 + 1, "monotonic slots (measured)");
    let code = new_handle(CeKind::Opaque, CePayload::Opaque(bare_obj()));
    let mut out: *mut core::ffi::c_void = 0x1usize as *mut core::ffi::c_void;
    // SAFETY: code is a live unit-local handle; out is a stack slot.
    let unset =
        unsafe { band::PyUnstable_Code_GetExtra(code as ap_ce::ffi_types::PyObjPtr, i1, &mut out) };
    assert_eq!(unset, 0, "GetExtra UNSET answers 0 (measured dbg4)");
    assert_eq!(out as usize, 0, "unset: *out = NULL (measured dbg4)");
    // SAFETY: as above.
    let set = unsafe {
        band::PyUnstable_Code_SetExtra(
            code as ap_ce::ffi_types::PyObjPtr,
            i1,
            0xBEEFusize as *mut core::ffi::c_void,
        )
    };
    assert_eq!(set, 0, "SetExtra answers 0 (measured)");
    let mut got: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: as above.
    let grv =
        unsafe { band::PyUnstable_Code_GetExtra(code as ap_ce::ffi_types::PyObjPtr, i1, &mut got) };
    assert_eq!(grv, 0, "GetExtra set answers 0");
    assert_eq!(got as usize, 0xBEEF, "raw pointer round-trips (measured)");
    // Unallocated index: both -1 (measured).
    // SAFETY: as above.
    assert_eq!(
        unsafe {
            band::PyUnstable_Code_SetExtra(
                code as ap_ce::ffi_types::PyObjPtr,
                i1 + 100,
                std::ptr::null_mut(),
            )
        },
        -1,
        "SetExtra unallocated -> -1 (measured)"
    );
    // SAFETY: as above.
    assert_eq!(
        unsafe {
            band::PyUnstable_Code_GetExtra(code as ap_ce::ffi_types::PyObjPtr, i1 + 100, &mut got)
        },
        0,
        "GetExtra unallocated -> 0 with *out NULL (measured dbg4)"
    );
    assert!(got.is_null(), "unallocated *out NULL (measured dbg4)");
}

fn bare_obj() -> std::sync::Arc<ap_obj::object::PyObject> {
    ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "code")
}

#[test]
fn try_incref_faces() {
    let h = mk_instance_with(&[]);
    // SAFETY: h is a live unit-local handle.
    let r1 = unsafe { band::PyUnstable_TryIncRef(h as ap_ce::ffi_types::PyObjPtr) };
    assert_eq!(
        r1, 1,
        "TryIncRef live object answers 1 (measured, no enable needed)"
    );
    unsafe { band::PyUnstable_EnableTryIncRef(h as ap_ce::ffi_types::PyObjPtr) };
    assert_eq!(
        ap_ce::exports_t5small::apx_tryincref_enabled(h as ap_ce::ffi_types::PyObjPtr),
        1,
        "enable recorded"
    );
    // SAFETY: as above.
    let r2 = unsafe { band::PyUnstable_TryIncRef(h as ap_ce::ffi_types::PyObjPtr) };
    assert_eq!(r2, 1, "TryIncRef after enable answers 1 (measured)");
    // SAFETY: NULL answers 0 (defensive).
    assert_eq!(
        unsafe { band::PyUnstable_TryIncRef(std::ptr::null_mut()) },
        0
    );
}

#[test]
fn exports_have_stable_addresses() {
    let a = [
        band::PyObject_ClearManagedDict as usize,
        band::PyObject_VisitManagedDict as usize,
        band::_PyObject_SetManagedDict as usize,
        band::PyUnstable_Code_GetExtra as usize,
        band::PyUnstable_Code_SetExtra as usize,
        band::PyUnstable_Eval_RequestCodeExtraIndex as usize,
        band::PyUnstable_TryIncRef as usize,
        band::PyUnstable_EnableTryIncRef as usize,
    ];
    for (i, x) in a.iter().enumerate() {
        assert_ne!(*x, 0, "member {i} must be exported");
    }
    for i in 0..a.len() {
        for j in (i + 1)..a.len() {
            assert_ne!(a[i], a[j], "members {i} and {j} must be distinct fns");
        }
    }
}
