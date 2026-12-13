//! PC stage-3 gate tests (plans/pc-stage3-region-loop/00T-gate-tests.md),
//! F4: C2 per-header deopt keying.
//!
//! RED state (pre-implementation): `DeoptKey` and
//! `record_side_exit_keyed` do not exist in deopt.rs — the pinning
//! surface is per-FUNCTION (deopt.rs record_side_exit :211-240,
//! DEOPT_PIN_EPOCH=8). This file must FAIL TO COMPILE on exactly those
//! missing symbols — the missing-symbol error IS the RED evidence
//! (contract-specified RED reason for T3; see the leaf's RED
//! discipline note).
//!
//! Behavior contract under test: GIVEN two loops in one fn where loop A
//! guard-fails repeatedly, WHEN epochs exhaust, THEN only A's header is
//! Disabled and B keeps tier-1. Back-compat: the old FnKey-only API
//! (`record_side_exit(key: u64)`) must still compile and keep its
//! per-function behavior.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::deopt::{
    note_tier1_installed, record_side_exit, record_side_exit_keyed, reset_for_test, state_of,
    tier_up_allowed, word_cell, DeoptKey, TierState, DEOPT_PIN_EPOCH, DEOPT_THRASH_THRESHOLD,
};

/// Read the keyed site's state via the existing word surface (the impl
/// leaf keys the word table by DeoptKey; `word_cell` is the published
/// per-key accessor).
fn state_of_keyed(key: &DeoptKey) -> TierState {
    ap_codegen_native::deopt::state_byte_of(word_cell(key.fn_key_word()))
}

/// Drive one keyed site through DEOPT_PIN_EPOCH full epochs (the same
/// arithmetic the existing per-function pin test uses: the final epoch's
/// threshold-crossing note IS the pin).
fn drive_keyed_pin(key: &DeoptKey) -> TierState {
    let mut st = TierState::Tier0;
    note_tier1_installed(key.fn_key_word());
    for _ in 0..DEOPT_PIN_EPOCH {
        for _ in 0..DEOPT_THRASH_THRESHOLD {
            st = record_side_exit_keyed(key);
        }
    }
    st
}

/// F4 core: a guard-failing loop pins ONLY its own header key — the
/// sibling loop's key stays Tier1-eligible.
#[test]
fn guard_failing_header_pins_alone_sibling_stays_enabled() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_for_test();
    let a = DeoptKey::header(0xA11CE, Some(0));
    let b = DeoptKey::header(0xA11CE, Some(1));
    let pinned = drive_keyed_pin(&a);
    assert_eq!(
        pinned,
        TierState::Disabled,
        "loop A's header must pin Disabled after DEOPT_PIN_EPOCH epochs"
    );
    assert_eq!(
        state_of_keyed(&a),
        TierState::Disabled,
        "loop A's header state must read Disabled"
    );
    assert_eq!(
        state_of_keyed(&b),
        TierState::Tier1,
        "loop B's header must be UNTOUCHED by A's guard failures"
    );
    assert!(
        tier_up_allowed(b.fn_key_word(), 0),
        "loop B must stay tier-up eligible (tier-1 kept)"
    );
}

/// F4 isolation: two DISTINCT functions' headers never interact, and two
/// headers of the same function pin independently (the whole point of
/// per-header keying: a pin on one header must not blanket the fn).
#[test]
fn header_keys_are_independent_across_fns_and_headers() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_for_test();
    let f1_h0 = DeoptKey::header(1, Some(0));
    let f2_h0 = DeoptKey::header(2, Some(0));
    let f1_h1 = DeoptKey::header(1, Some(1));
    let _ = drive_keyed_pin(&f1_h0);
    assert_eq!(state_of_keyed(&f1_h0), TierState::Disabled);
    assert_eq!(state_of_keyed(&f2_h0), TierState::Tier1, "fn 2 untouched");
    assert_eq!(
        state_of_keyed(&f1_h1),
        TierState::Tier1,
        "header 1 untouched"
    );
}

/// Back-compat: the OLD FnKey-only API still compiles and keeps its
/// per-function behavior (Tier1 -> pin through the same epoch ladder).
#[test]
fn fn_key_only_api_still_pins_per_function() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_for_test();
    let k = 77_004u64;
    note_tier1_installed(k);
    assert_eq!(state_of(k), TierState::Tier1);
    let mut st = TierState::Tier0;
    for _ in 0..DEOPT_PIN_EPOCH {
        for _ in 0..DEOPT_THRASH_THRESHOLD {
            st = record_side_exit(k);
        }
    }
    assert_eq!(
        st,
        TierState::Disabled,
        "the legacy per-function pin path must be unchanged"
    );
    assert_eq!(state_of(k), TierState::Disabled);
}

/// The keyed sites do not cross-contaminate counters: A at the last
/// pre-pin epoch must read Deferred while B stays freshly installed.
#[test]
fn keyed_sites_do_not_cross_contaminate_counters() {
    let _g = TEST_LOCK.lock().unwrap();
    reset_for_test();
    let a = DeoptKey::header(9_001, Some(3));
    let b = DeoptKey::header(9_001, Some(4));
    note_tier1_installed(a.fn_key_word());
    note_tier1_installed(b.fn_key_word());
    // Epoch pressure on A only, one epoch short of the pin.
    for _ in 0..(DEOPT_PIN_EPOCH - 1) {
        for _ in 0..DEOPT_THRASH_THRESHOLD {
            let _ = record_side_exit_keyed(&a);
        }
    }
    assert_eq!(
        state_of_keyed(&a),
        TierState::Deferred,
        "A should sit at the last epoch (Deferred, not yet pinned)"
    );
    assert_eq!(
        state_of_keyed(&b),
        TierState::Tier1,
        "B's counters must be A-independent"
    );
}

static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
