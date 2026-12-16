//! gh #268 wall 2 — iter YIELD i64-domain classification: structural +
//! behavioral pins over `h_iter_next_t`'s boxed-pull arm (the D7 rawcursor
//! harness pattern: a raw ExecCtx + wired seam pointers, no compiled blob).
//!
//! LEAF OUTCOME (evidence-backed, see the soundness comment at
//! h_iter_next_t's boxed arm): the spec'd widening (C3: Big `to_i64()` =
//! Some → raw v) is UNSOUND against the current emitter —
//! 1. ENCODING: raw returns collide with ITER_EXC_BIT/ITER_EXH_BIT at
//!    |v| >= 2^60 (a 1<<62 key returned raw read as ITER_EXH → phantom
//!    exhaustion → twin re-materialized the loop var → KeyError);
//! 2. RESIDENCY: even in-band (2^59..2^60) raw Big yields violate
//!    "every flushable register value is in the smi domain by construction"
//!    (clif.rs guard_or_cont) and h_slot_smi_v's smi entry guards — a
//!    two-typed-loop function over 2^59-band keys corrupts from the first
//!    tier1 execution (work() returns None from call 3, deterministic).
//!
//! These pins therefore lock the SOUND behavior: every Big yield — gate-band,
//! at/above the encoding boundary, and beyond-i64 alike — keeps the exact
//! existing sentinel continuation; the Smi arm and the raw seam's smi claim
//! are byte-unchanged. The i64-domain raw return lands when wall 4's
//! out-of-band return register (master.md OQ-1) + finder residency widening
//! exist; runtime.rs's Big arm carries the full analysis inline.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::runtime as rt;
use ap_obj::value::Value;

type StepFn = fn(&Value) -> Result<Option<Value>, String>;

static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

/// An i64-magnitude Big (outside the smi domain — from_i64 mints Big).
fn big(v: i64) -> Value {
    Value::Int(ap_obj::Int::from_i64(v))
}

/// A Big BEYOND the i64 domain (to_i64() = None): 2^100.
fn big_beyond() -> Value {
    Value::Int(ap_obj::Int::from_big(
        num_bigint::BigInt::from(2u8).pow(100u32),
    ))
}

fn mk_ctx(n: usize) -> rt::ExecCtx {
    rt::ExecCtx::new(
        n,
        rt::HostCallbacks {
            store_global: |_ctx, _nidx, _vslot| Ok(()),
            load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            call: |_c, _s, _cs, _a, _ac, _d| {
                Err(ap_obj::PyException::new("SystemError", "no host"))
            },
            load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
        },
    )
}

thread_local! {
    /// The boxed stepper's per-element pull count (one boxed Value mint
    /// per pull on the boxed path).
    static BOXED_PULLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The boxed stepper's pull queue (D7 harness convention).
    static ITER_ITEMS: std::cell::RefCell<Vec<Value>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The raw claim-seal's remaining element count (fn-pointer seam —
    /// no captures, so the payload rides a thread_local).
    static RAW_REMAINING: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// The raw claim-seal's element limit.
    static RAW_LIMIT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn boxed_pull_count() -> u64 {
    BOXED_PULLS.with(|c| c.get())
}

/// Wire the boxed stepper to serve `items` in order then exhaust; every
/// pull counts (one boxed Value mint per pull on this path).
fn install_boxed_stepper(items: Vec<Value>) {
    ITER_ITEMS.with(|c| *c.borrow_mut() = items);
    BOXED_PULLS.with(|c| c.set(0));
    let new_fn: fn(&Value) -> Result<Value, String> = |_o: &Value| Ok(Value::None);
    rt::set_iter_new_fn(Some(new_fn));
    let stepper: StepFn = |_h: &Value| {
        BOXED_PULLS.with(|c| c.set(c.get() + 1));
        ITER_ITEMS.with(|c| {
            let mut items = c.borrow_mut();
            if items.is_empty() {
                return Ok(None);
            }
            Ok(Some(items.remove(0)))
        })
    };
    rt::set_iter_next_fn(Some(stepper));
}

/// Wire the raw seam to claim N smi elements (0..N ascending) then hand
/// the remainder to the boxed stepper (the mixed-dict NonSmiKey routing).
fn install_raw_smi_seal(n: i64) {
    RAW_REMAINING.with(|c| c.set(0));
    RAW_LIMIT.with(|c| c.set(n));
    let raw: fn(&Value) -> rt::RawSmiStep = |_h: &Value| {
        RAW_REMAINING.with(|c| {
            let v = c.get();
            if v >= RAW_LIMIT.with(|l| l.get()) {
                return rt::RawSmiStep::Boxed;
            }
            c.set(v + 1);
            rt::RawSmiStep::Smi(v)
        })
    };
    rt::set_iter_next_smi_fn(Some(raw));
}

fn unwire() {
    rt::set_iter_next_fn(None);
    rt::set_iter_new_fn(None);
    rt::set_iter_next_smi_fn(None);
}

// ---------------------------------------------------------------------------
// Smi arm unchanged: the D5 encoding is byte-identical (ELEM_STEPS advances
// per smi element; raw bits verbatim).
// ---------------------------------------------------------------------------

#[test]
fn yield_smi_arm_unchanged() {
    let _seam = SEAM_LOCK.lock().unwrap();
    install_boxed_stepper(vec![smi(5), smi(-6), smi(0)]);
    let before = rt::tier1_elem_steps();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    for want in [5i64, -6, 0] {
        let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
        assert_eq!(r, want, "smi yields keep the D5 encoding verbatim");
    }
    assert_eq!(rt::tier1_elem_steps() - before, 3, "smi arm ELEM_STEPS");
    unwire();
}

// ---------------------------------------------------------------------------
// THE WIDENING'S SOUNDNESS GATE: every Big yield sentinels — the gate-band
// values (2^59..2^60) whose raw return corrupted composed regions, and the
// >= 2^60 values whose raw return collides with the ITER status bits. The
// boxed value still lands in dst (the twin's re-run contract reads it there).
// ---------------------------------------------------------------------------

#[test]
fn yield_big_all_bands_sentinel() {
    let _seam = SEAM_LOCK.lock().unwrap();
    // Across the full i64 domain plus the beyond-i64 stratum: gate-band
    // (2^59..2^60), at/above the encoding boundary (1<<60, 1<<61, 1<<62 —
    // the last equals ITER_EXH_BIT if wrongly returned raw), negatives,
    // and beyond-i64 (to_i64()=None).
    let items = vec![
        big((1 << 59) + 5),
        big(-(1 << 59) - 7),
        big(1 << 60),
        big((1 << 61) + 123),
        big(1 << 62),
        big(-(1 << 62)),
        big_beyond(),
    ];
    install_boxed_stepper(items.clone());
    let before = rt::tier1_elem_steps();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    for (i, item) in items.iter().enumerate() {
        let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
        assert_eq!(
            r,
            rt::GUARD_FAIL_SENTINEL,
            "Big yield #{i} must sentinel (a raw return collides with the \
             ITER status bits above 2^60, and even in-band values violate \
             the region smi-residency contract — see runtime.rs)"
        );
        assert_ne!(
            r,
            rt::ITER_EXH_BIT,
            "the sentinel must never be misread as exhaustion"
        );
        match (&ctx.slots[1], item) {
            (Value::Int(a), Value::Int(b)) => {
                assert_eq!(
                    a.clone(),
                    b.clone(),
                    "dst holds the pulled boxed value (#{i})"
                );
            }
            other => panic!("dst must hold the boxed int, got {other:?}"),
        }
    }
    assert_eq!(
        rt::tier1_elem_steps() - before,
        0,
        "no Big yield advances ELEM_STEPS (the fast-edge claim requires the \
         wall-4 encoding fork + finder residency widening first)"
    );
    assert_eq!(boxed_pull_count(), 7, "one boxed pull per element");
    unwire();
}

// ---------------------------------------------------------------------------
// Str/None values → sentinel exactly (unchanged arms; the IsNone-fold's
// invariant: None never rides the fast edge).
// ---------------------------------------------------------------------------

#[test]
fn yield_str_and_none_sentinel() {
    let _seam = SEAM_LOCK.lock().unwrap();
    install_boxed_stepper(vec![
        Value::Str(ap_obj::PyString::new("s".to_string())),
        Value::None,
        smi(9),
    ]);
    let before = rt::tier1_elem_steps();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r1 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r1, rt::GUARD_FAIL_SENTINEL, "a Str yield sentinels");
    match &ctx.slots[1] {
        Value::Str(s) => assert_eq!(s.as_str(), "s", "dst holds the boxed str"),
        other => panic!("dst must hold the boxed str, got {other:?}"),
    }
    let r2 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r2,
        rt::GUARD_FAIL_SENTINEL,
        "a None yield sentinels (the IsNone-fold's invariant: None never \
         rides the fast edge)"
    );
    assert!(
        matches!(ctx.slots[1], Value::None),
        "dst holds the None singleton"
    );
    let r3 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r3, 9, "the smi arm still serves the next element");
    assert_eq!(rt::tier1_elem_steps() - before, 1, "only the smi stepped");
    unwire();
}

// ---------------------------------------------------------------------------
// Pin: the composed shape — the raw seam claims the smi run (RAW_STEPS
// advances), the boxed arm serves the remainder (Big yields sentinel per
// the soundness gate, EXACTLY as before this leaf). This is the mixed
// smi/i64 dict story: the raw cursor claims the smi run; NonSmiKey
// (jit_hook.rs:1005-1010) hands the i64-Big remainder boxed; the twin
// serves it. UNCHANGED from the pre-leaf behavior — the pin documents that
// the raw seam's smi claim was NOT touched by the wall-2 investigation.
// ---------------------------------------------------------------------------

#[test]
fn raw_claims_smi_run_boxed_serves_remainder() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let n_smis = 5i64;
    install_raw_smi_seal(n_smis);
    install_boxed_stepper(vec![big((1 << 59) + 11), big((1 << 59) + 9)]);
    let before_elem = rt::tier1_elem_steps();
    let before_raw = rt::tier1_raw_steps();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    // Raw claim: n_smis elements, raw bits verbatim (unchanged D7 path).
    for i in 0..n_smis {
        let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
        assert_eq!(r, i, "raw-claimed smi bits verbatim");
    }
    assert_eq!(
        rt::tier1_raw_steps() - before_raw,
        n_smis as u64,
        "RAW_STEPS advances per raw-claimed element"
    );
    // Remainder: the raw seal answers Boxed → the boxed arm sentinels the
    // Big yields (the soundness gate) — the twin continuation contract.
    let r1 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r1,
        rt::GUARD_FAIL_SENTINEL,
        "the boxed arm sentinels the i64-Big remainder (soundness gate)"
    );
    let r2 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r2, rt::GUARD_FAIL_SENTINEL);
    // Exhaustion through the boxed arm.
    let r3 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r3, rt::ITER_EXH_BIT);
    assert!(matches!(ctx.slots[2], Value::Bool(true)));
    assert_eq!(
        rt::tier1_elem_steps() - before_elem,
        n_smis as u64,
        "ELEM_STEPS covers exactly the raw-claimed smi run"
    );
    unwire();
}

// ---------------------------------------------------------------------------
// Exhaustion/exception st-slot writes unchanged (the contract the checklist
// pins): raw Exhausted/Exc answers keep their exact st semantics.
// ---------------------------------------------------------------------------

#[test]
fn raw_exhaustion_and_exc_st_unchanged() {
    let _seam = SEAM_LOCK.lock().unwrap();
    rt::set_iter_next_smi_fn(Some(|_h| rt::RawSmiStep::Exhausted));
    rt::set_iter_next_fn(None);
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXH_BIT);
    assert!(matches!(ctx.slots[2], Value::Bool(true)), "st=True written");
    rt::set_iter_next_smi_fn(Some(|_h| {
        rt::RawSmiStep::Exc("RuntimeError: dictionary changed size during iteration".to_string())
    }));
    let mut ctx2 = mk_ctx(8);
    ctx2.slots[0] = Value::None;
    let r2 = rt::h_iter_next_t(&mut ctx2, 0, 1, 2);
    assert_eq!(r2, rt::ITER_EXC_BIT);
    assert!(
        matches!(ctx2.slots[2], Value::Bool(false)),
        "st=False written (the boxed Err arm's exact convention)"
    );
    let exc = ctx2.pending_exc.as_ref().expect("exception parked");
    assert_eq!(exc.class, "RuntimeError");
    rt::set_iter_next_smi_fn(None);
}
