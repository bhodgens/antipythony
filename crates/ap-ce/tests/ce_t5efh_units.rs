//! T5 EFH band unit gates (fix-t5-efh): the 6-member S2S4-eval-frame-hooks
//! bucket (the torch R10 chain gate). CPython 3.14.7 semantics probed
//! first-hand (v3.14.7 source + live C driver probes; transcript in
//! NEXT-T5-EFH.md). RED-first: all 6 faces were nm-ABSENT from the
//! pre-band release binary (checked at band start; the torch chain stop
//! = _PyEval_EvalFrameDefault), so every assertion below failed on the
//! pre-band tree. These gates pin the measured dialects:
//!
//! - GetEvalFrameFunc on the unset interp answers the DEFAULT
//!   (_PyEval_EvalFrameDefault itself — never NULL);
//! - SetEvalFrameFunc normalizes default -> NULL; no-op when unchanged;
//!   records a foreign hook; Get round-trips it;
//! - EvalFrameDefault is the stable identity token (the default face);
//! - StopTheWorld/StartTheWorld answer the no-op posture (no crash);
//! - _PyEval_SliceIndex: None untouched rv 1; int/bool convert (clamp
//!   beyond range, no error); str -> TypeError rv 0.
//!
//! The LIVE torch-chain face (the dlopen advance) is pinned by the
//! dual-compile differential (tests/ce-s1/t5efh.c) + the chain re-run.

use ap_ce::exports_t5small as band;
use ap_ce::state::new_handle;
use ap_ce::state::{CeKind, CePayload};
fn interp_token() -> ap_ce::exports_t5small::PyInterpreterStatePtr {
    ap_ce::exports_t5small::PyInterpreterState_Get()
}

extern "C" fn foreign_hook(
    _tstate: usize,
    _frame: usize,
    _throwflag: libc::c_int,
) -> ap_ce::ffi_types::PyObjPtr {
    std::ptr::null_mut()
}

#[test]
fn get_unset_answers_the_default() {
    // The NULL-face dialect (pystate.c exact): the default walker, never
    // NULL — and the identity IS the exported _PyEval_EvalFrameDefault.
    let g = band::_PyInterpreterState_GetEvalFrameFunc(interp_token());
    let f = g.expect("GetEvalFrameFunc unset answers the DEFAULT (non-NULL)");
    assert_eq!(
        f as usize,
        band::_PyEval_EvalFrameDefault as usize,
        "the default IS _PyEval_EvalFrameDefault (measured)"
    );
}

#[test]
fn set_normalizes_default_and_records_foreign() {
    let interp = interp_token();
    // Install the default: normalized to the unset cell.
    band::_PyInterpreterState_SetEvalFrameFunc(
        interp,
        Some(unsafe {
            std::mem::transmute::<
                usize,
                unsafe extern "C" fn(usize, usize, libc::c_int) -> ap_ce::ffi_types::PyObjPtr,
            >(band::_PyEval_EvalFrameDefault as usize)
        }),
    );
    assert_eq!(
        band::apx_eval_frame_hook_cell(),
        0,
        "SetEvalFrameFunc(default) NORMALIZES to the unset cell (pystate.c exact)"
    );
    // Install a foreign hook: recorded.
    band::_PyInterpreterState_SetEvalFrameFunc(interp, Some(foreign_hook));
    assert_eq!(
        band::apx_eval_frame_hook_cell(),
        foreign_hook as usize,
        "SetEvalFrameFunc(foreign) records the hook"
    );
    let g = band::_PyInterpreterState_GetEvalFrameFunc(interp);
    assert_eq!(
        g.map(|f| f as usize),
        Some(foreign_hook as usize),
        "Get round-trips the foreign hook (measured)"
    );
    // SetEvalFrameFunc(default) again: normalizes back to unset.
    band::_PyInterpreterState_SetEvalFrameFunc(
        interp,
        Some(unsafe {
            std::mem::transmute::<
                usize,
                unsafe extern "C" fn(usize, usize, libc::c_int) -> ap_ce::ffi_types::PyObjPtr,
            >(band::_PyEval_EvalFrameDefault as usize)
        }),
    );
    assert_eq!(
        band::apx_eval_frame_hook_cell(),
        0,
        "the normalization face removes the hook"
    );
    // Restore the pristine state for the sibling tests (shared process cell).
    band::_PyInterpreterState_SetEvalFrameFunc(interp, None);
    assert_eq!(band::apx_eval_frame_hook_cell(), 0);
}

#[test]
fn set_noop_when_unchanged() {
    let interp = interp_token();
    band::_PyInterpreterState_SetEvalFrameFunc(interp, Some(foreign_hook));
    let cell_before = band::apx_eval_frame_hook_cell();
    // Re-set the SAME hook: CPython returns without touching anything.
    band::_PyInterpreterState_SetEvalFrameFunc(interp, Some(foreign_hook));
    assert_eq!(
        band::apx_eval_frame_hook_cell(),
        cell_before,
        "SetEvalFrameFunc(same) is a no-op (pystate.c exact)"
    );
    band::_PyInterpreterState_SetEvalFrameFunc(interp, None);
    assert_eq!(band::apx_eval_frame_hook_cell(), 0);
}

#[test]
fn eval_frame_default_is_stable_identity() {
    // The identity token: same answer every time (the process-lifetime
    // fn pointer), non-NULL.
    let a = band::_PyEval_EvalFrameDefault as usize;
    let b = band::_PyEval_EvalFrameDefault as usize;
    assert_ne!(a, 0);
    assert_eq!(a, b, "the default's identity is stable");
    // The direct-call face: NULL + no error (no C frame interception —
    // recorded S4 gap; the import dialect never calls it).
    let r = band::_PyEval_EvalFrameDefault(0, 0, 0);
    assert!(r.is_null(), "EvalFrameDefault direct-call answers NULL");
}

#[test]
fn the_world_barriers_noop() {
    // The no-op posture (pycore_pystate.h: no-op outside Py_GIL_DISABLED
    // builds — ours is the same no-op): the call returns, no crash.
    band::_PyEval_StopTheWorld(interp_token());
    band::_PyEval_StartTheWorld(interp_token());
}

#[test]
fn slice_index_faces() {
    use ap_obj::int::Int;
    use ap_obj::value::{PyString, Value};
    // int face: exact conversion.
    let ih = new_handle(CeKind::Int, CePayload::Int(Int::from_i64(42)));
    let mut out: libc::ptrdiff_t = -777;
    // SAFETY: live unit-local handle + stack out-slot.
    let rv = unsafe { band::_PyEval_SliceIndex(ih as ap_ce::ffi_types::PyObjPtr, &mut out) };
    assert_eq!(rv, 1, "int face answers 1");
    assert_eq!(out, 42, "the value converts exactly");
    // negative int.
    let nh = new_handle(CeKind::Int, CePayload::Int(Int::from_i64(-5)));
    let mut out2: libc::ptrdiff_t = 0;
    // SAFETY: as above.
    let rv2 = unsafe { band::_PyEval_SliceIndex(nh as ap_ce::ffi_types::PyObjPtr, &mut out2) };
    assert_eq!(rv2, 1);
    assert_eq!(out2, -5);
    // bool face: nb_index (True -> 1).
    let bh = new_handle(CeKind::Bool, CePayload::Bool(true));
    let mut out3: libc::ptrdiff_t = 0;
    // SAFETY: as above.
    let rv3 = unsafe { band::_PyEval_SliceIndex(bh as ap_ce::ffi_types::PyObjPtr, &mut out3) };
    assert_eq!(rv3, 1, "bool is an index object");
    assert_eq!(out3, 1, "True converts to 1");
    // None face: rv 1, out-slot UNTOUCHED (the sentinel survives).
    let none_v = crate_apx_none_handle();
    let mut out4: libc::ptrdiff_t = 0x5A5A;
    // SAFETY: as above.
    let rv4 = unsafe { band::_PyEval_SliceIndex(none_v as ap_ce::ffi_types::PyObjPtr, &mut out4) };
    assert_eq!(rv4, 1, "None answers 1");
    assert_eq!(out4, 0x5A5A, "None leaves *pi UNTOUCHED (measured)");
    // str face: TypeError, rv 0.
    let sh = new_handle(CeKind::Str, CePayload::Str("x".to_string()));
    let mut out5: libc::ptrdiff_t = 0x5A5A;
    // SAFETY: as above.
    let rv5 = unsafe { band::_PyEval_SliceIndex(sh as ap_ce::ffi_types::PyObjPtr, &mut out5) };
    assert_eq!(rv5, 0, "str answers 0 + TypeError (measured)");
    assert_eq!(out5, 0x5A5A, "the error face leaves *pi untouched too");
}

fn crate_apx_none_handle() -> ap_ce::state::CeHandle {
    // The None singleton via the immortal handle (state::py_none).
    ap_ce::state::py_none()
}

#[test]
fn exports_have_stable_addresses() {
    let a = [
        band::_PyEval_EvalFrameDefault as usize,
        band::_PyEval_SliceIndex as usize,
        band::_PyEval_StartTheWorld as usize,
        band::_PyEval_StopTheWorld as usize,
        band::_PyInterpreterState_GetEvalFrameFunc as usize,
        band::_PyInterpreterState_SetEvalFrameFunc as usize,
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
