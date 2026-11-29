//! DESIGN-PyDealloc phase-1 unit gates: the lease table, the DECREF-to-zero
//! crossing, the tombstone, and the one-shot destructor chain (C-21).
//!
//! Posture: the lease is OPT-IN — plain `new_handle` handles keep the
//! historical never-acts emulation (the landed bands' contract), so these
//! gates exercise ONLY `new_leased_handle` routes plus the immortal
//! short-circuit. Each gate carries its OWN counter atomics (tests run in
//! parallel and share the process-global lease table).

use ap_ce::state::{
    ce_dealloc, ce_newref, ce_xdecref, handle_is_dead, new_handle, new_leased_handle, refcnt,
    CeDtor, CeKind, CePayload,
};
use std::sync::atomic::{AtomicUsize, Ordering};

const fn zero() -> AtomicUsize {
    AtomicUsize::new(0)
}

#[test]
fn leased_handle_decref_to_zero_fires_dtor_once_and_tombstones() {
    static FIRES: AtomicUsize = zero();
    static LAST_CTX: AtomicUsize = zero();
    fn dtor(ctx: usize) {
        FIRES.fetch_add(1, Ordering::SeqCst);
        LAST_CTX.store(ctx, Ordering::SeqCst);
    }
    let h = new_leased_handle(
        CeKind::Opaque,
        CePayload::Str("leased".into()),
        Some(dtor as CeDtor),
    );
    assert_eq!(refcnt(h), 1, "mint baseline is 1 like new_handle");
    assert!(!handle_is_dead(h));

    // INCREF extends the lease: no dealloc at the intermediate floor.
    ce_newref(h);
    assert_eq!(refcnt(h), 2);
    ce_xdecref(h);
    assert_eq!(refcnt(h), 1);
    assert!(!handle_is_dead(h), "lease still live at refcount 1");
    assert_eq!(FIRES.load(Ordering::SeqCst), 0);

    // The zero crossing: tombstone FIRST, then the one-shot destructor.
    ce_xdecref(h);
    assert_eq!(refcnt(h), 0);
    assert!(handle_is_dead(h), "tombstone visible after dealloc");
    assert_eq!(FIRES.load(Ordering::SeqCst), 1, "dtor fired exactly once");
    assert_eq!(LAST_CTX.load(Ordering::SeqCst), h as usize);

    // C-21: further DECREFs never re-fire (count clamps at 0; the fired
    // bit guards a direct ce_dealloc too).
    ce_xdecref(h);
    ce_dealloc(h);
    assert_eq!(FIRES.load(Ordering::SeqCst), 1, "no double-fire");
    assert!(handle_is_dead(h));
}

#[test]
fn plain_handles_keep_the_never_acts_emulation() {
    // A non-leased mint reaching refcount 0 must NOT tombstone or fire
    // anything (the landed bands' transient-handle contract is inert).
    let h = new_handle(CeKind::Opaque, CePayload::Str("plain".into()));
    ce_xdecref(h);
    assert_eq!(refcnt(h), 0);
    assert!(!handle_is_dead(h), "non-leased handles never tombstone");
    // And the payload survives (never-free identity): a fresh INCREF
    // still works on the same handle.
    ce_newref(h);
    assert_eq!(refcnt(h), 1);
}

#[test]
fn immortals_short_circuit_before_any_zero_test() {
    let none = ap_ce::state::py_none();
    assert_eq!(refcnt(none), isize::MAX);
    ce_xdecref(none); // must be a no-op, never a zero-crossing
    assert_eq!(refcnt(none), isize::MAX, "immortal unaffected");
    assert!(!handle_is_dead(none), "immortals carry no lease row");
    ce_newref(none);
    assert_eq!(refcnt(none), isize::MAX);
}

#[test]
fn dtor_free_leased_handle_still_tombstones() {
    // dtor=None is the valid lease shape (teardown = tombstone only).
    let h = new_leased_handle(CeKind::Opaque, CePayload::Str("bare".into()), None);
    ce_xdecref(h);
    assert!(handle_is_dead(h));
    // Re-dealloc is a no-op (the fired bit), not a crash.
    ce_dealloc(h);
    assert!(handle_is_dead(h));
}

#[test]
fn leased_payload_is_taken_at_dealloc() {
    // The payload Option is taken at ce_dealloc (the Gc-edge hand-back).
    let h = new_leased_handle(CeKind::Opaque, CePayload::Str("gone".into()), None);
    // SAFETY (test): live leased handle, Box never freed; short borrow.
    let before = unsafe { (*h).payload.borrow().is_some() };
    assert!(before);
    ce_xdecref(h);
    let after = unsafe { (*h).payload.borrow().is_some() };
    assert!(!after, "payload taken at dealloc (runtime edge hand-back)");
}

#[test]
fn lease_table_is_process_scoped_and_independent_per_handle() {
    static FIRES: AtomicUsize = zero();
    fn dtor(_ctx: usize) {
        FIRES.fetch_add(1, Ordering::SeqCst);
    }
    let a = new_leased_handle(
        CeKind::Opaque,
        CePayload::Str("a".into()),
        Some(dtor as CeDtor),
    );
    let b = new_leased_handle(
        CeKind::Opaque,
        CePayload::Str("b".into()),
        Some(dtor as CeDtor),
    );
    ce_xdecref(a);
    assert!(handle_is_dead(a));
    assert!(!handle_is_dead(b), "sibling lease unaffected");
    ce_xdecref(b);
    assert_eq!(FIRES.load(Ordering::SeqCst), 2);
    // Killing b again is inert (its own fired bit).
    ce_xdecref(b);
    assert_eq!(FIRES.load(Ordering::SeqCst), 2);
}
