//! T5 R10 unit gates (issue #54): the native `_datetime` band + the
//! error_already_set convention gap.
//!
//! Pins (RED-first, per the leaf contract):
//! 1. `PyType_FromSpec` (the flat-namespace C face) returns a NON-NULL
//!    PyTypeObject-shaped token on success — CPython's contract; the
//!    pre-R10 index-return made pybind's
//!    `get_function_record_PyTypeObject` read NULL and throw
//!    error_already_set with NO pending indicator (issue #54's observed
//!    RuntimeError). NULL only on failure, WITH the indicator set.
//! 2. error_already_set ctor convention: `PyErr_Fetch` with NO pending
//!    error answers (NULL, NULL, NULL), clears nothing that wasn't set,
//!    and does NOT fabricate a RuntimeError (CPython captures the CURRENT
//!    error state; none pending => stores NULL).
//! 3. `PyType_FromMetaclass`-adjacent check: the token is identity-stable
//!    per registered spec (the same spec name registers once; a second
//!    FromSpec for the same name mints a distinct token — CPython mints
//!    a fresh type per call too).

use ap_ce::ffi_types::PyObjPtr;

// ---------------------------------------------------------------------------
// (1) PyType_FromSpec returns a non-NULL type token
// ---------------------------------------------------------------------------

// Minimal CPython PyType_Spec/PyType_Slot layouts (read-only on our side;
// the shim's walker is the parser — we only pass pointers through).
#[repr(C)]
struct Spec {
    name: *const std::ffi::c_char,
    basicsize: std::ffi::c_int,
    itemsize: std::ffi::c_int,
    flags: std::ffi::c_uint,
    slots: *mut Slot, // CPython PyType_Spec.slots at byte +24; the export reads this
}
#[repr(C)]
struct Slot {
    slot: std::ffi::c_int,
    pfunc: *mut std::ffi::c_void,
}

// CE-02: the exported PyType_FromSpec takes ONE argument (CPython's ABI). It
// recovers the slot array from the spec's embedded `slots` member. The
// two-argument shape belongs only to the internal dialect symbol
// apx_PyType_FromSpec, never to this flat-namespace export.
unsafe extern "C" {
    fn PyType_FromSpec(spec: *mut Spec) -> PyObjPtr;
}

/// Py_tp_dealloc per CPython typeslots.h (52).
const PY_TP_DEALLOC: std::ffi::c_int = 52;
/// Py_tp_init (60), Py_tp_methods (64), Py_tp_new (65).
const PY_TP_INIT: std::ffi::c_int = 60;
const PY_TP_METHODS: std::ffi::c_int = 64;
const PY_TP_NEW: std::ffi::c_int = 65;

unsafe extern "C" fn dummy_dealloc(_self: PyObjPtr) {}
unsafe extern "C" fn dummy_new(_cls: PyObjPtr, _args: PyObjPtr) -> PyObjPtr {
    std::ptr::null_mut()
}
unsafe extern "C" fn dummy_init(
    _self: PyObjPtr,
    _args: PyObjPtr,
    _kwds: PyObjPtr,
) -> std::ffi::c_int {
    0
}

fn spec_with_name(name: &std::ffi::CStr, slots: *mut Slot) -> Spec {
    Spec {
        name: name.as_ptr(),
        basicsize: std::mem::size_of::<usize>() as std::ffi::c_int * 4,
        itemsize: 0,
        flags: 0,
        slots,
    }
}

#[test]
fn pytype_fromspec_returns_non_null_token() {
    let mut slots = [
        Slot {
            slot: PY_TP_DEALLOC,
            pfunc: dummy_dealloc as *mut std::ffi::c_void,
        },
        Slot {
            slot: PY_TP_NEW,
            pfunc: dummy_new as *mut std::ffi::c_void,
        },
        Slot {
            slot: PY_TP_INIT,
            pfunc: dummy_init as *mut std::ffi::c_void,
        },
        Slot {
            slot: PY_TP_METHODS,
            pfunc: std::ptr::null_mut(),
        },
        Slot {
            slot: 0,
            pfunc: std::ptr::null_mut(),
        },
    ];
    let name = std::ffi::CString::new("apx_r10_probe_type").unwrap();
    let mut spec = spec_with_name(&name, slots.as_mut_ptr());
    // SAFETY: spec (with its embedded slots) is live across the call; the
    // token is only checked for NULL (no derefs — the S0 token dialect).
    let tok = unsafe { PyType_FromSpec(&mut spec) };
    assert!(
        !tok.is_null(),
        "PyType_FromSpec must return a NON-NULL type token on success \
         (the R10 fix: the pre-R10 index return read as NULL by CPython-ABI \
         callers -> pybind error_already_set with no pending indicator)"
    );
}

#[test]
fn pytype_fromspec_null_only_on_failure_with_indicator() {
    // NULL spec name -> CPython raises SystemError and returns NULL.
    let mut slots = [Slot {
        slot: PY_TP_DEALLOC,
        pfunc: dummy_dealloc as *mut std::ffi::c_void,
    }];
    let mut spec = Spec {
        name: std::ptr::null(),
        basicsize: 0,
        itemsize: 0,
        flags: 0,
        slots: slots.as_mut_ptr(),
    };
    // SAFETY: same shape as above; the NULL-name failure path is the pin.
    let tok = unsafe { PyType_FromSpec(&mut spec) };
    assert!(
        tok.is_null(),
        "PyType_FromSpec must return NULL when the spec is invalid"
    );
    let set = ap_ce::state::err_is_set();
    // The failure indicator must be set (CPython: SystemError "NULL spec").
    assert!(
        set,
        "a FromSpec failure must set the error indicator (CPython-exact; \
         a NULL return WITHOUT an indicator is what feeds pybind's \
         error_already_set ctor its no-pending-error state)"
    );
    ap_ce::state::err_clear();
}

#[test]
fn pytype_fromspec_tokens_are_distinct_per_registration() {
    // CPython mints a fresh type object per FromSpec call; two registrations
    // of (different-named) specs give distinct tokens.
    let mut slots = [
        Slot {
            slot: PY_TP_DEALLOC,
            pfunc: dummy_dealloc as *mut std::ffi::c_void,
        },
        Slot {
            slot: 0,
            pfunc: std::ptr::null_mut(),
        },
    ];
    let name_a = std::ffi::CString::new("apx_r10_probe_a").unwrap();
    let name_b = std::ffi::CString::new("apx_r10_probe_b").unwrap();
    let mut spec_a = spec_with_name(&name_a, slots.as_mut_ptr());
    let mut spec_b = spec_with_name(&name_b, slots.as_mut_ptr());
    // SAFETY: live spec/slots across each call; tokens only compared.
    let ta = unsafe { PyType_FromSpec(&mut spec_a) };
    let tb = unsafe { PyType_FromSpec(&mut spec_b) };
    assert!(!ta.is_null() && !tb.is_null());
    assert_ne!(
        ta, tb,
        "distinct FromSpec registrations mint distinct tokens"
    );
}

// ---------------------------------------------------------------------------
// (2) error_already_set ctor convention: Fetch with no pending error
// ---------------------------------------------------------------------------

#[test]
fn fetch_with_no_pending_error_stores_null_and_sets_nothing() {
    // CPython's error_already_set ctor: PyErr_Fetch captures the CURRENT
    // error state; with none pending it stores NULL. Our face must answer
    // (NULL, NULL, NULL) WITHOUT fabricating an error (the pre-R10
    // RuntimeError fabrication is the convention gap in issue #54).
    ap_ce::state::err_clear();
    let mut exc: PyObjPtr = std::ptr::null_mut();
    let mut val: PyObjPtr = std::ptr::null_mut();
    let mut tb: PyObjPtr = std::ptr::null_mut();
    // SAFETY: out-slots are live locals; Fetch is the documented seam.
    unsafe { ap_ce::exports_errtb::PyErr_Fetch(&mut exc, &mut val, &mut tb) };
    assert!(exc.is_null(), "no pending error => exc NULL (stores NULL)");
    assert!(val.is_null(), "no pending error => val NULL");
    assert!(
        ap_ce::state::err_is_set() == false,
        "Fetch with nothing pending must NOT fabricate an error \
         (the bare-RuntimeError ctor gap)"
    );
    // And the indicator stays clear after the fetch.
    assert!(!ap_ce::state::err_is_set());
}

#[test]
fn fetch_consumes_a_pending_error_into_the_slots() {
    // The companion pin: WITH an error pending, Fetch moves it out and
    // clears the indicator (CPython semantics — the ctor then HAS the
    // state and never fails).
    ap_ce::state::err_clear();
    ap_ce::state::err_set("ValueError", "r10-probe");
    let mut exc: PyObjPtr = std::ptr::null_mut();
    let mut val: PyObjPtr = std::ptr::null_mut();
    let mut tb: PyObjPtr = std::ptr::null_mut();
    // SAFETY: out-slots are live locals.
    unsafe { ap_ce::exports_errtb::PyErr_Fetch(&mut exc, &mut val, &mut tb) };
    assert!(!exc.is_null(), "pending error => exc non-NULL");
    assert!(!ap_ce::state::err_is_set(), "Fetch consumes the indicator");
}
