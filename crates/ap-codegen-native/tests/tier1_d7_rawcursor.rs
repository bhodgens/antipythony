//! D7 (raw-smi dict-cursor pull): structural + behavioral pins.
//!
//! The raw lever's minimum bar is COUNTER-PROVEN at the helper level:
//! the raw seam consumes the dedicated dict.iter shape per element with
//! ZERO boxed Value mints on the claimed shape (the boxed stepper is
//! never entered), while every fallback shape (non-smi key, non-dict
//! iterator, exhaustion-first-pull) hands the pull to the unchanged
//! boxed path. These pins exercise `h_iter_next_t` DIRECTLY (a raw
//! ExecCtx + a fake iterator handle — no compiled blob needed, the
//! helper is a plain extern "C" fn over the seam pointers), so the
//! seam contract is proven independent of the emitter:
//!
//! 1. `d7_raw_claim_no_box_alloc` — a wired raw seam answers Smi for
//!    every element: h_iter_next_t returns the raw bits, TIER1_ELEM_STEPS
//!    advances per element, and the boxed stepper counter proves the
//!    boxed pull NEVER ran (zero Value mints on the claimed shape).
//! 2. `d7_boxed_fallback_non_smi` — a NonSmiKey answer hands the pull
//!    to the boxed stepper: the boxed fn runs, its boxed Value lands in
//!    dst, GUARD_FAIL_SENTINEL comes back (the emitter's twin contract).
//! 3. `d7_exhaustion_st_semantics` — the raw Exhausted answer writes
//!    st=True and returns ITER_EXH_BIT, byte-identical to the boxed
//!    Ok(None) arm.
//! 4. `d7_exc_park_semantics` — the raw Exc answer parks the exception
//!    and returns ITER_EXC_BIT, byte-identical to the boxed Err arm.
//! 5. `d7_unwired_seam_falls_through` — raw seam unwired: the boxed
//!    stepper serves every pull (the pre-D7 behavior, byte-identical).

use ap_codegen_native::runtime as rt;
use ap_obj::value::Value;

type StepFn = fn(&Value) -> Result<Option<Value>, String>;

static SEAM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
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
    /// The boxed stepper's per-element pull count — the "boxed pull ran"
    /// proof counter (each pull mints exactly one boxed Value on the
    /// boxed path, so pull-count == alloc-count there).
    static BOXED_PULLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The raw claim-seal's remaining element count (fn-pointer seam —
    /// no captures, so the payload rides a thread_local).
    static RAW_REMAINING: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// The raw claim-seal's element limit.
    static RAW_LIMIT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// The boxed stepper's payload (fn-pointer seam, same discipline).
    static BOXED_ITEMS: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn boxed_pull_count() -> u64 {
    BOXED_PULLS.with(|c| c.get())
}

/// Install a minimal boxed stepper over a fixed payload (the value list
/// is handed out in order; the handle is ignored).
fn install_boxed_stepper(items: Vec<Value>) {
    BOXED_ITEMS.with(|c| *c.borrow_mut() = items);
    let stepper: StepFn = |_h: &Value| {
        BOXED_PULLS.with(|c| c.set(c.get() + 1));
        BOXED_ITEMS.with(|c| {
            let mut items = c.borrow_mut();
            if items.is_empty() {
                return Ok(None);
            }
            Ok(Some(items.remove(0)))
        })
    };
    rt::set_iter_next_fn(Some(stepper));
}

/// The raw seam closure for the claimed shape: N smi elements (0..N
/// ascending) then exhaustion, answered with NO boxed Value anywhere.
fn install_raw_smi_seal(n: i64) {
    RAW_REMAINING.with(|c| c.set(0));
    RAW_LIMIT.with(|c| c.set(n));
    let raw: fn(&Value) -> rt::RawSmiStep = |_h: &Value| {
        RAW_REMAINING.with(|c| {
            let v = c.get();
            if v >= RAW_LIMIT.with(|l| l.get()) {
                return rt::RawSmiStep::Exhausted;
            }
            c.set(v + 1);
            rt::RawSmiStep::Smi(v)
        })
    };
    rt::set_iter_next_smi_fn(Some(raw));
}

#[test]
fn d7_raw_claim_no_box_alloc() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let n = 20i64;
    install_raw_smi_seal(n);
    // Boxed seam WIRED but must never be pulled on the claimed shape.
    install_boxed_stepper(vec![smi(999)]);
    let before_steps = rt::tier1_elem_steps();
    let before_boxed = boxed_pull_count();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None; // the iterator handle (raw seam ignores it)
    for i in 0..n {
        let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
        assert_eq!(r, i, "raw bits must carry the element value verbatim");
    }
    assert_eq!(
        rt::tier1_elem_steps() - before_steps,
        n as u64,
        "TIER1_ELEM_STEPS must advance once per raw element"
    );
    assert_eq!(
        boxed_pull_count() - before_boxed,
        0,
        "the boxed stepper must NEVER run on the claimed shape \
         (zero boxed Value mints — the lever's whole point)"
    );
    // The final pull exhausts through the raw seam.
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXH_BIT, "exhaustion returns the EXH bit");
    assert!(matches!(ctx.slots[2], Value::Bool(true)), "st=True written");
    rt::set_iter_next_smi_fn(None);
    rt::set_iter_next_fn(None);
}

#[test]
fn d7_boxed_fallback_non_smi() {
    let _seam = SEAM_LOCK.lock().unwrap();
    // Raw seam claims nothing (answers Boxed — e.g. a str-key dict).
    rt::set_iter_next_smi_fn(Some(|_h| rt::RawSmiStep::Boxed));
    install_boxed_stepper(vec![
        Value::Str(ap_obj::PyString::new("s".to_string())),
        smi(7),
    ]);
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r,
        rt::GUARD_FAIL_SENTINEL,
        "a boxed non-smi pull answers the sentinel (twin-continuation contract)"
    );
    assert_eq!(boxed_pull_count(), 1, "the boxed pull ran exactly once");
    match &ctx.slots[1] {
        Value::Str(s) => assert_eq!(s.as_str(), "s", "the boxed value landed in dst"),
        other => panic!("dst must hold the boxed str, got {other:?}"),
    }
    rt::set_iter_next_smi_fn(None);
    rt::set_iter_next_fn(None);
}

#[test]
fn d7_exhaustion_st_semantics() {
    let _seam = SEAM_LOCK.lock().unwrap();
    rt::set_iter_next_smi_fn(Some(|_h| rt::RawSmiStep::Exhausted));
    // Boxed seam ABSENT: the raw Exhausted answer must stand alone (the
    // boxed fall-through would park SystemError — proves no fall-through).
    rt::set_iter_next_fn(None);
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXH_BIT);
    assert!(matches!(ctx.slots[2], Value::Bool(true)), "st=True written");
    rt::set_iter_next_smi_fn(None);
}

#[test]
fn d7_exc_park_semantics() {
    let _seam = SEAM_LOCK.lock().unwrap();
    rt::set_iter_next_smi_fn(Some(|_h| {
        rt::RawSmiStep::Exc("RuntimeError: dictionary changed size during iteration".to_string())
    }));
    rt::set_iter_next_fn(None); // same no-fall-through proof
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXC_BIT, "a raw exception returns the EXC bit");
    assert!(
        matches!(ctx.slots[2], Value::Bool(false)),
        "st=False written (the boxed Err arm's exact convention)"
    );
    let exc = ctx.pending_exc.as_ref().expect("exception parked");
    assert_eq!(exc.class, "RuntimeError");
    assert_eq!(
        exc.message, "dictionary changed size during iteration",
        "the parked exception is the boxed-path's interned-class twin"
    );
    rt::set_iter_next_smi_fn(None);
}

#[test]
fn d7_unwired_seam_falls_through() {
    let _seam = SEAM_LOCK.lock().unwrap();
    // Raw seam unwired: every pull goes boxed (pre-D7 behavior).
    rt::set_iter_next_smi_fn(None);
    install_boxed_stepper(vec![smi(5), smi(6)]);
    let before = rt::tier1_elem_steps();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r1 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r1, 5, "boxed smi pulls keep the D5 encoding");
    let r2 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r2, 6);
    assert_eq!(rt::tier1_elem_steps() - before, 2);
    rt::set_iter_next_fn(None);
}

// ---------------------------------------------------------------------------
// gh #196: VALUES-path pins. The raw pull extended to the entry VALUE
// column — the same helper-level counter proofs as the keys pins, over
// TIER1_RAW_VAL_STEPS (the [TIER1-RAWVAL-STEPS] line's counter).
// ---------------------------------------------------------------------------

thread_local! {
    /// The raw VALUES claim-seal's remaining element count.
    static RAW_VAL_REMAINING: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// The raw VALUES claim-seal's element limit.
    static RAW_VAL_LIMIT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// The raw seam closure for the claimed VALUES shape: N smi values
/// (0..N ascending) then exhaustion, answered with NO boxed Value.
fn install_raw_values_seal(n: i64) {
    RAW_VAL_REMAINING.with(|c| c.set(0));
    RAW_VAL_LIMIT.with(|c| c.set(n));
    let raw: fn(&Value) -> rt::RawSmiStep = |_h: &Value| {
        RAW_VAL_REMAINING.with(|c| {
            let v = c.get();
            if v >= RAW_VAL_LIMIT.with(|l| l.get()) {
                return rt::RawSmiStep::Exhausted;
            }
            c.set(v + 1);
            rt::RawSmiStep::SmiVal(v)
        })
    };
    rt::set_iter_next_smi_fn(Some(raw));
}

#[test]
fn d196_values_claim_no_box_alloc() {
    let _seam = SEAM_LOCK.lock().unwrap();
    let n = 20i64;
    install_raw_values_seal(n);
    // Boxed seam WIRED but must never be pulled on the claimed shape.
    install_boxed_stepper(vec![smi(999)]);
    let before_steps = rt::tier1_elem_steps();
    let before_val_steps = rt::tier1_raw_val_steps();
    let before_boxed = boxed_pull_count();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    for i in 0..n {
        let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
        assert_eq!(r, i, "raw VALUES bits carry the element value verbatim");
    }
    assert_eq!(
        rt::tier1_elem_steps() - before_steps,
        n as u64,
        "TIER1_ELEM_STEPS advances once per raw VALUES element"
    );
    assert_eq!(
        rt::tier1_raw_val_steps() - before_val_steps,
        n as u64,
        "TIER1_RAW_VAL_STEPS advances once per claimed VALUES element"
    );
    assert_eq!(
        boxed_pull_count() - before_boxed,
        0,
        "the boxed stepper must NEVER run on the claimed values shape \
         (zero boxed Value mints)"
    );
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXH_BIT, "values exhaustion returns the EXH bit");
    assert!(matches!(ctx.slots[2], Value::Bool(true)));
    rt::set_iter_next_smi_fn(None);
    rt::set_iter_next_fn(None);
}

#[test]
fn d196_values_boxed_fallback_non_smi() {
    let _seam = SEAM_LOCK.lock().unwrap();
    // Raw seam claims nothing (a str-valued dict — NonSmiValue twin).
    rt::set_iter_next_smi_fn(Some(|_h| rt::RawSmiStep::Boxed));
    install_boxed_stepper(vec![
        Value::Str(ap_obj::PyString::new("s".to_string())),
        smi(7),
    ]);
    let before_val = rt::tier1_raw_val_steps();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r,
        rt::GUARD_FAIL_SENTINEL,
        "boxed values pull answers the sentinel (twin-continuation contract)"
    );
    assert_eq!(
        rt::tier1_raw_val_steps() - before_val,
        0,
        "the RAWVAL counter stays flat when the boxed path owns the pull"
    );
    assert_eq!(boxed_pull_count(), 1, "the boxed pull ran exactly once");
    rt::set_iter_next_smi_fn(None);
    rt::set_iter_next_fn(None);
}

#[test]
fn d196_values_exhaustion_st_semantics() {
    let _seam = SEAM_LOCK.lock().unwrap();
    rt::set_iter_next_smi_fn(Some(|_h| rt::RawSmiStep::Exhausted));
    rt::set_iter_next_fn(None); // no fall-through proof
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXH_BIT);
    assert!(matches!(ctx.slots[2], Value::Bool(true)));
    rt::set_iter_next_smi_fn(None);
}

#[test]
fn d196_values_exc_park_semantics() {
    let _seam = SEAM_LOCK.lock().unwrap();
    rt::set_iter_next_smi_fn(Some(|_h| {
        rt::RawSmiStep::Exc("RuntimeError: dictionary changed size during iteration".to_string())
    }));
    rt::set_iter_next_fn(None);
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXC_BIT);
    assert!(matches!(ctx.slots[2], Value::Bool(false)));
    let exc = ctx.pending_exc.as_ref().expect("exception parked");
    assert_eq!(exc.class, "RuntimeError");
    assert_eq!(
        exc.message, "dictionary changed size during iteration",
        "the values-path parked exception is the boxed-path's interned twin"
    );
    rt::set_iter_next_smi_fn(None);
}
