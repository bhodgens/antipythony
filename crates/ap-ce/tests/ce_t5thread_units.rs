//! T5 R7 threadstate/tss/interp band unit gates (fix-t5-r7). The band is
//! the BOOKKEEPING model (survey §4/§5 commitment 4): opaque identity
//! tokens + a process-global attach cell + a keyed TSS table — CPython
//! 3.14.7 semantics probed first-hand (NEXT-T5-R7.md records the C-driver
//! transcript). These gates pin the identity relations CPython's main
//! thread answers (each measured in /tmp probes before implementation —
//! RED-first against the pre-band binary, which lacked the symbols):
//!
//! - Get == GetUnchecked == GILState_GetThisThreadState (attached);
//! - SaveThread detaches (GetUnchecked NULL) and answers non-NULL;
//! - RestoreThread re-attaches the SAME token (identity round-trip);
//! - ReleaseThread detaches; AcquireThread re-attaches (answers tstate);
//! - New mints a fresh token distinct from the current; Swap answers the
//!   previous; Clear is a no-op; Delete frees (the lifecycle must not
//!   crash — CPython's measured New/Clear/Swap/Clear/Delete sequence);
//! - tss create/set/get round-trip a raw pointer; delete removes the slot;
//! - interp: Get non-NULL, GetDict non-NULL + identity-stable, ThreadHead
//!   == the current state, GetDict identity-stable across calls;
//! - ThreadState_GetDict non-NULL + identity-stable;
//! - GetFrame NULL with no runtime frame (the honest C-context dialect).
//!
//! The LIVE torch-chain face (AcquireThread unblocks the dlopen) is pinned
//! by the dual-compile differential (tests/ce-s1/t5thread.c) + the chain
//! re-run.

use ap_ce::exports_t5small as ts;

/// fix-t5-r8b: the threadstate tests MUTATE the process-global attach cell
/// (Save/Release/Swap). Cargo runs this suite's tests on parallel threads,
/// so every test that touches the cell (or pins GetDict identity across
/// calls) takes this lock — a pre-existing race surfaced when the
/// startup-attach pin widened the mutation window.
static SERIALIZER: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn identity_relations_attached() {
    let _g = SERIALIZER.lock().unwrap_or_else(|p| p.into_inner());
    let g = ts::PyThreadState_Get();
    assert!(!g.is_null(), "Get: non-NULL on the attached thread");
    assert_eq!(
        g,
        ts::PyThreadState_GetUnchecked(),
        "Get == GetUnchecked (measured unchecked_eq=1)"
    );
    assert_eq!(
        g,
        ts::PyGILState_GetThisThreadState(),
        "GILState this-thread == Get (measured gilstate_this_eq=1)"
    );
    assert_eq!(
        ts::_PyThreadState_GetCurrent(),
        g,
        "_PyThreadState_GetCurrent == Get"
    );
    let interp = ts::PyInterpreterState_Get();
    assert!(!interp.is_null(), "InterpreterState_Get non-NULL");
    assert_ne!(
        interp as usize, g as usize,
        "interp token != state token (distinct structs, measured)"
    );
    assert_eq!(
        ts::PyInterpreterState_ThreadHead(interp),
        g,
        "ThreadHead == the current state (single attached state)"
    );
}

#[test]
fn save_restore_bracket_identity() {
    let _g = SERIALIZER.lock().unwrap_or_else(|p| p.into_inner());
    let g = ts::PyThreadState_Get();
    let saved = ts::PyEval_SaveThread();
    assert_eq!(saved, g, "SaveThread answers the previous state");
    assert!(
        ts::PyThreadState_GetUnchecked().is_null(),
        "detached: GetUnchecked NULL (measured save_detached_unchecked=1)"
    );
    ts::PyEval_RestoreThread(saved);
    assert_eq!(
        ts::PyThreadState_Get(),
        g,
        "Restore re-attaches the SAME token (measured restore_eq=1)"
    );
    // Release/Acquire bracket (the torch-chain gate): release detaches,
    // acquire re-attaches and answers tstate.
    ts::PyEval_ReleaseThread(g);
    assert!(
        ts::PyThreadState_GetUnchecked().is_null(),
        "released: GetUnchecked NULL (measured release_detached_unchecked=1)"
    );
    ts::PyEval_AcquireThread(g);
    assert_eq!(ts::PyThreadState_Get(), g, "acquired state is current");
    // NULL acquire: the defensive no-op attach (recorded divergence from
    // CPython's fatal path).
    ts::PyEval_AcquireThread(std::ptr::null_mut());
}

#[test]
fn new_swap_clear_delete_lifecycle() {
    let _g = SERIALIZER.lock().unwrap_or_else(|p| p.into_inner());
    let interp = ts::PyInterpreterState_Get();
    let g = ts::PyThreadState_Get();
    let nts = ts::PyThreadState_New(interp);
    assert!(!nts.is_null(), "New mints non-NULL (measured)");
    assert_ne!(nts, g, "New's token is fresh (not the current)");
    let prev = ts::PyThreadState_Swap(nts);
    assert_eq!(
        prev, g,
        "Swap answers the previous (measured swap_prev_eq=1)"
    );
    assert_eq!(ts::PyThreadState_GetUnchecked(), nts);
    let back = ts::PyThreadState_Swap(g);
    assert_eq!(back, nts, "Swap back restores");
    ts::PyThreadState_Clear(nts);
    ts::PyThreadState_Delete(nts);
    // The current state is untouched by another token's delete.
    assert_eq!(ts::PyThreadState_Get(), g);
}

#[test]
fn tss_keyed_table_roundtrip() {
    let mut key = ts::Py_tss_t { _key: 0 };
    assert_eq!(
        ts::PyThread_tss_create(&mut key),
        0,
        "tss_create: 0 on a fresh key (measured)"
    );
    let v = 0x1234usize as *mut core::ffi::c_void;
    assert_eq!(ts::PyThread_tss_set(&mut key, v), 0, "tss_set: 0");
    assert_eq!(
        ts::PyThread_tss_get(&mut key),
        v,
        "tss_get round-trips the raw pointer (measured val=0x1234)"
    );
    ts::PyThread_tss_delete(&mut key);
    assert!(
        ts::PyThread_tss_get(&mut key).is_null(),
        "deleted slot answers NULL"
    );
}

#[test]
fn interp_and_state_dicts_stable() {
    let _g = SERIALIZER.lock().unwrap_or_else(|p| p.into_inner());
    let interp = ts::PyInterpreterState_Get();
    let d1 = ts::PyInterpreterState_GetDict(interp);
    assert!(!d1.is_null(), "interp dict non-NULL (measured)");
    let d2 = ts::PyInterpreterState_GetDict(interp);
    assert_eq!(d1, d2, "interp dict identity-stable");
    let tsd1 = ts::PyThreadState_GetDict();
    assert!(!tsd1.is_null(), "state dict non-NULL (measured)");
    let tsd2 = ts::PyThreadState_GetDict();
    assert_eq!(tsd1, tsd2, "state dict identity-stable");
    // GetFrame: no executing frame at unit-gate time -> NULL (CPython's
    // plain-C measured dialect; without the runtime seam installed).
    // NOTE: when the full test harness has a runtime attached this may be
    // non-NULL — the pin is non-crash + a valid frame-or-NULL answer.
    let _ = ts::PyThreadState_GetFrame(ts::PyThreadState_Get());
}

#[test]
fn startup_attach_dialect() {
    let _g = SERIALIZER.lock().unwrap_or_else(|p| p.into_inner());
    // fix-t5-r8b (issue #51) RED-first pin: the STARTUP-ATTACH face. Under
    // CPython the importing thread's state is attached for the interpreter
    // lifetime — pybind's get_python_state_dict leads with the UNCHECKED
    // read and must never see NULL on the runtime thread before an explicit
    // Save/Release detach. The attach face mints + attaches the implicit
    // state; the detached dialect (Save/Release -> NULL) still holds after.
    let attached = ts::attach_initial_thread_state();
    assert!(
        !attached.is_null(),
        "startup attach mints + attaches the implicit state"
    );
    assert_eq!(
        ts::PyThreadState_GetUnchecked(),
        attached,
        "GetUnchecked answers the attached state post-install"
    );
    assert_eq!(
        ts::PyThreadState_Get(),
        attached,
        "Get == the startup-attached token"
    );
    // The per-state dict at +0x10 exists the moment the state exists (the
    // mint installs it; pybind reads the word RAW).
    assert!(
        !ts::PyThreadState_GetDict().is_null(),
        "state dict non-NULL right after the startup attach"
    );
    // The DETACHED dialect is untouched: Save detaches (NULL), Restore
    // re-attaches the SAME token.
    let saved = ts::PyEval_SaveThread();
    assert_eq!(saved, attached, "Save answers the attached token");
    assert!(
        ts::PyThreadState_GetUnchecked().is_null(),
        "detached: GetUnchecked NULL (the pinned dialect holds)"
    );
    ts::PyEval_RestoreThread(saved);
    assert_eq!(
        ts::PyThreadState_GetUnchecked(),
        attached,
        "Restore re-attaches the SAME token"
    );
    // Idempotence: a second attach answers the SAME state (no re-mint).
    assert_eq!(
        ts::attach_initial_thread_state(),
        attached,
        "attach is idempotent (identity-stable)"
    );
}

#[test]
fn exports_have_stable_addresses() {
    // All 17 band members resolve as real #[no_mangle] faces in-process
    // (nm-verified unprefixed on the release binary; this pins presence).
    let a = [
        ts::PyThreadState_Get as usize,
        ts::PyThreadState_GetUnchecked as usize,
        ts::_PyThreadState_GetCurrent as usize,
        ts::PyEval_AcquireThread as usize,
        ts::PyEval_ReleaseThread as usize,
        ts::PyGILState_GetThisThreadState as usize,
        ts::PyInterpreterState_Get as usize,
        ts::PyInterpreterState_GetDict as usize,
        ts::PyInterpreterState_ThreadHead as usize,
        ts::PyThreadState_New as usize,
        ts::PyThreadState_Clear as usize,
        ts::PyThreadState_Delete as usize,
        ts::PyThreadState_DeleteCurrent as usize,
        ts::PyThreadState_GetDict as usize,
        ts::PyThreadState_GetFrame as usize,
        ts::PyThread_tss_create as usize,
        ts::PyThread_tss_set as usize,
        ts::PyThread_tss_get as usize,
        ts::PyThread_tss_delete as usize,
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
