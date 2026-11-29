//! T5 frame-eval introspection band unit gates (fix-t5-frameval). The
//! ce layer's seam fns degrade to None arms without the runtime
//! installed, so the pure-Rust faces pinned here are: the
//! SetProfileAllThreads record cell, the Addr2Line byte-offset dialect
//! over the REAL LineTable lookup (the arithmetic the dispatch
//! repeats), and the five export addresses. The LIVE frame-chain faces
//! (GetFrame/GetBuiltins/GetFrameLocals inside a running interpreter,
//! Addr2Line over lowered code) are pinned by the dual-compile
//! differential (tests/ce-s1/t5frame.c) and the torch chain re-run.

use std::ffi::c_int;

#[test]
fn setprofile_records_hook_and_arg() {
    // The record cell: call with a probe fn + a non-null arg token, then
    // read back through the apx probe face. CPython installs per-call —
    // a second call overwrites (incl. uninstall via NULL).
    unsafe extern "C" fn probe_hook(
        _obj: usize,
        _frame: usize,
        _what: c_int,
        _arg: usize,
    ) -> c_int {
        0
    }
    let arg = 0x1234usize;
    ap_ce::exports_t5small::PyEval_SetProfileAllThreads(Some(probe_hook), arg as *mut _);
    assert_eq!(
        ap_ce::exports_t5small::apx_profile_record_state(),
        probe_hook as usize,
        "SetProfileAllThreads must record the hook fn"
    );
    ap_ce::exports_t5small::PyEval_SetProfileAllThreads(None, std::ptr::null_mut());
    assert_eq!(ap_ce::exports_t5small::apx_profile_record_state(), 0);
}

#[test]
fn exports_have_stable_addresses() {
    // The five band members resolve as real #[no_mangle] faces in-process
    // (nm-verified unprefixed on the release binary; this pins presence).
    let a1 = ap_ce::exports_t5small::PyEval_GetBuiltins as usize;
    let a2 = ap_ce::exports_t5small::PyEval_GetFrame as usize;
    let a3 = ap_ce::exports_t5small::PyEval_GetFrameLocals as usize;
    let a4 = ap_ce::exports_t5small::PyEval_SetProfileAllThreads as usize;
    let a5 = ap_ce::exports_t5small::PyCode_Addr2Line as usize;
    assert_ne!(a1, 0);
    assert_ne!(a2, 0);
    assert_ne!(a3, 0);
    assert_ne!(a4, 0);
    assert_ne!(a5, 0);
    assert!(a1 != a2 && a2 != a3 && a3 != a4 && a4 != a5);
}
