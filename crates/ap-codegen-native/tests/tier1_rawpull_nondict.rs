//! gh #268 wall 4 (raw-pull to non-dict iterables): CONSUMER-LEVEL pins.
//!
//! The D7 raw seam (h_iter_next_t's raw first-try) extended its claim to
//! list/tuple/range/set iteration: new RawSmiStep variants carry the
//! family so the per-family selection counters advance (the RAW vs
//! RAWVAL split convention — one counter per claimed family). These pins
//! exercise `h_iter_next_t` DIRECTLY with seam seals that answer the new
//! variants (the tier1_d7_rawcursor.rs model — no compiled blob needed),
//! proving the consumer contract independent of the emitter:
//!
//! 1. per-family claim pins — SmiRange/SmiList/SmiTuple/SmiSet each
//!    advance TIER1_ELEM_STEPS by exactly n, their OWN family counter by
//!    exactly n, the OTHER family counters by 0, and pull ZERO boxed
//!    Values (the boxed stepper is wired but never entered).
//! 2. refusal-boundary pins — the raw claim's per-pull REFUSAL (a
//!    non-Smi element, or an i64::MIN element per the OQ-1 encoding
//!    rule) answers `Boxed`: the boxed stepper serves exactly that pull
//!    (dst holds the boxed value, GUARD_FAIL_SENTINEL returns), and
//!    ELEM_STEPS advances ACROSS the refusal boundary (leaf-02's
//!    composed behavior: boxed fast-edge after the boundary).
//! 3. exhaustion/exc byte-semantics through a family claim — unchanged
//!    from the D7 pins (re-pinned here for the new-variant context).
//!
//! The REAL claim/capture machinery (jit_hook.rs iter_next_smi_pull —
//! cache seeding, per-pull refusal invalidation, the range-window gate)
//! is pinned end-to-end by the rawpull_nondict differential battery +
//! its counter leg (crates/ap-run/tests/rawpull_nondict_differential.rs).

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
    /// proof counter (each boxed pull mints exactly one boxed Value).
    static BOXED_PULLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The boxed stepper's payload (fn-pointer seam — no captures).
    static BOXED_ITEMS: std::cell::RefCell<Vec<Value>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The family claim-seal's remaining element count.
    static RAW_REMAINING: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    /// The family claim-seal's element limit.
    static RAW_LIMIT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

fn boxed_pull_count() -> u64 {
    BOXED_PULLS.with(|c| c.get())
}

/// Install a minimal boxed stepper over a fixed payload (handed out in
/// order; the handle is ignored) — same shape as the D7 suite's.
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

/// The family the seal answers (one seal builder, four families — the
/// variant selection is the pin's subject).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Fam {
    Range,
    List,
    Tuple,
    Set,
}

fn step_of(fam: Fam, v: i64) -> rt::RawSmiStep {
    match fam {
        Fam::Range => rt::RawSmiStep::SmiRange(v),
        Fam::List => rt::RawSmiStep::SmiList(v),
        Fam::Tuple => rt::RawSmiStep::SmiTuple(v),
        Fam::Set => rt::RawSmiStep::SmiSet(v),
    }
}

fn counter_of(fam: Fam) -> u64 {
    match fam {
        Fam::Range => rt::tier1_raw_range_steps(),
        Fam::List => rt::tier1_raw_list_steps(),
        Fam::Tuple => rt::tier1_raw_tuple_steps(),
        Fam::Set => rt::tier1_raw_set_steps(),
    }
}

/// Install a family claim-seal: N smi elements (0..N ascending) answered
/// with the family's variant, then exhaustion — NO boxed Value anywhere.
fn install_family_seal(fam: Fam, n: i64) {
    RAW_REMAINING.with(|c| c.set(0));
    RAW_LIMIT.with(|c| c.set(n));
    // fn pointers cannot capture; the family rides a thread_local
    // (indexed by the Fam discriminant).
    FAM.with(|f| f.set(fam as u8));
    let raw: fn(&Value) -> rt::RawSmiStep = |_h: &Value| {
        RAW_REMAINING.with(|c| {
            let v = c.get();
            if v >= RAW_LIMIT.with(|l| l.get()) {
                return rt::RawSmiStep::Exhausted;
            }
            c.set(v + 1);
            let f = match FAM.with(|f| f.get()) {
                0 => Fam::Range,
                1 => Fam::List,
                2 => Fam::Tuple,
                _ => Fam::Set,
            };
            step_of(f, v)
        })
    };
    rt::set_iter_next_smi_fn(Some(raw));
}

thread_local! {
    /// The seal's family (fn-pointer seam payload discipline).
    static FAM: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

fn unwire() {
    rt::set_iter_next_smi_fn(None);
    rt::set_iter_next_fn(None);
}

// ---------------------------------------------------------------------------
// Pin 1 (per family): the claim serves the whole loop raw — counter == n,
// ELEM_STEPS == n, zero boxed mints, exhaustion byte-exact.
// ---------------------------------------------------------------------------

fn family_claim_pin(fam: Fam) {
    let _seam = SEAM_LOCK.lock().unwrap();
    let n = 20i64;
    install_family_seal(fam, n);
    // Boxed seam WIRED but must never be pulled on the claimed shape.
    install_boxed_stepper(vec![smi(999)]);
    let before_elem = rt::tier1_elem_steps();
    let before_fam = counter_of(fam);
    let before_raw = rt::tier1_raw_steps();
    let before_val = rt::tier1_raw_val_steps();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None; // the iterator handle (the seal ignores it)
    for i in 0..n {
        let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
        assert_eq!(r, i, "{fam:?}: raw bits must carry the element verbatim");
    }
    assert_eq!(
        counter_of(fam) - before_fam,
        n as u64,
        "{fam:?}: the family counter must advance once per claimed element"
    );
    assert_eq!(
        rt::tier1_elem_steps() - before_elem,
        n as u64,
        "{fam:?}: TIER1_ELEM_STEPS must advance once per raw element"
    );
    // The dict families' counters must NOT move (column/family isolation).
    assert_eq!(
        rt::tier1_raw_steps() - before_raw,
        0,
        "{fam:?}: RAW (dict keys) flat"
    );
    assert_eq!(
        rt::tier1_raw_val_steps() - before_val,
        0,
        "{fam:?}: RAWVAL flat"
    );
    // The final pull exhausts through the raw seam (byte-exact st semantics).
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r,
        rt::ITER_EXH_BIT,
        "{fam:?}: exhaustion returns the EXH bit"
    );
    assert!(
        matches!(ctx.slots[2], Value::Bool(true)),
        "{fam:?}: st=True written"
    );
    assert_eq!(
        boxed_pull_count(),
        0,
        "{fam:?}: the boxed stepper must NEVER run on the claimed shape \
         (zero boxed Value mints — the lever's whole point)"
    );
    unwire();
}

#[test]
fn rawpull_range_claim_no_box_alloc() {
    family_claim_pin(Fam::Range);
}

#[test]
fn rawpull_list_claim_no_box_alloc() {
    family_claim_pin(Fam::List);
}

#[test]
fn rawpull_tuple_claim_no_box_alloc() {
    family_claim_pin(Fam::Tuple);
}

#[test]
fn rawpull_set_claim_no_box_alloc() {
    family_claim_pin(Fam::Set);
}

// ---------------------------------------------------------------------------
// Pin 2: the refusal boundary. The real per-pull refusal (jit_hook) answers
// `Boxed` and clears the cache; what the CONSUMER must guarantee is: the
// boxed stepper serves exactly that pull (boxed value lands in dst,
// sentinel returns for non-smi shapes), and ELEM_STEPS keeps advancing
// across the boundary (leaf-02 composed behavior). Pinned for both refusal
// causes: a non-Smi element and an i64::MIN element (the OQ-1 encoding
// rule — i64::MIN can never ride raw; the claim refuses it per pull).
// ---------------------------------------------------------------------------

#[test]
fn rawpull_nonsmi_refusal_boxed_serves_element() {
    let _seam = SEAM_LOCK.lock().unwrap();
    // A list claim over [5, "s", 7]: raw serves 5, refuses the str (Boxed),
    // then re-claims 7 — the mixed-list thrash shape, at helper level.
    install_family_seal(Fam::List, 1); // one element (5), then Exhausted
                                       // Re-point the seal manually is overkill: build the exact sequence
                                       // with a bespoke seal — 5 raw, refuse, 7 raw, exhaust.
    let raw: fn(&Value) -> rt::RawSmiStep = |_h: &Value| {
        SEQ.with(|s| {
            let mut q = s.borrow_mut();
            if q.is_empty() {
                return rt::RawSmiStep::Exhausted;
            }
            q.remove(0)
        })
    };
    rt::set_iter_next_smi_fn(Some(raw));
    SEQ.with(|s| {
        *s.borrow_mut() = vec![
            rt::RawSmiStep::SmiList(5),
            rt::RawSmiStep::Boxed, // the refusal ANSWER (cache cleared in jit_hook)
            rt::RawSmiStep::SmiList(7),
        ];
    });
    install_boxed_stepper(vec![
        Value::Str(ap_obj::PyString::new("s".to_string())),
        smi(999), // must never be pulled: 7 comes back raw
    ]);
    let before_elem = rt::tier1_elem_steps();
    let before_boxed = boxed_pull_count();
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    let r1 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r1, 5, "the raw claim serves the pre-refusal smi");
    let r2 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r2,
        rt::GUARD_FAIL_SENTINEL,
        "the refused pull falls to the boxed stepper (sentinel contract)"
    );
    match &ctx.slots[1] {
        Value::Str(s) => assert_eq!(s.as_str(), "s", "the boxed str landed in dst"),
        other => panic!("dst must hold the refused element boxed, got {other:?}"),
    }
    let r3 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r3, 7,
        "the claim resumes raw after the refusal (re-capture)"
    );
    let r4 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r4, rt::ITER_EXH_BIT);
    assert!(matches!(ctx.slots[2], Value::Bool(true)));
    // ELEM_STEPS advances ACROSS the refusal boundary: 5 (raw) + 7 (raw)
    // ride the counter; the boxed str pull sentinels (non-smi → no
    // ELEM advance — the pre-leaf boxed classification).
    assert_eq!(
        rt::tier1_elem_steps() - before_elem,
        2,
        "ELEM_STEPS covers exactly the two raw smis across the boundary"
    );
    assert_eq!(
        boxed_pull_count() - before_boxed,
        1,
        "the boxed stepper ran exactly once (the refused pull)"
    );
    unwire();
}

#[test]
fn rawpull_i64min_refusal_boxed_byte_exact() {
    let _seam = SEAM_LOCK.lock().unwrap();
    // OQ-1 resolution at the consumer level: an i64::MIN element can never
    // ride raw (it IS GUARD_FAIL_SENTINEL). The claim refuses it per pull —
    // the ANSWER is Boxed, the boxed stepper serves exactly that element,
    // and dst holds the boxed i64::MIN Value byte-exactly. The loop then
    // continues raw past it.
    let raw: fn(&Value) -> rt::RawSmiStep = |_h: &Value| {
        SEQ.with(|s| {
            let mut q = s.borrow_mut();
            if q.is_empty() {
                return rt::RawSmiStep::Exhausted;
            }
            q.remove(0)
        })
    };
    rt::set_iter_next_smi_fn(Some(raw));
    SEQ.with(|s| {
        *s.borrow_mut() = vec![
            rt::RawSmiStep::SmiSet(3),
            rt::RawSmiStep::Boxed, // the i64::MIN refusal
            rt::RawSmiStep::SmiSet(4),
        ];
    });
    install_boxed_stepper(vec![smi(i64::MIN), smi(999)]);
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    assert_eq!(
        rt::h_iter_next_t(&mut ctx, 0, 1, 2),
        3,
        "pre-refusal smi raw"
    );
    let r2 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(
        r2,
        rt::GUARD_FAIL_SENTINEL,
        "the i64::MIN pull refused raw — boxed continuation"
    );
    match &ctx.slots[1] {
        Value::Int(ap_obj::Int::Smi(v)) => {
            assert_eq!(*v, i64::MIN, "dst holds the boxed i64::MIN byte-exactly")
        }
        other => panic!("dst must hold the boxed i64::MIN, got {other:?}"),
    }
    assert_eq!(
        rt::h_iter_next_t(&mut ctx, 0, 1, 2),
        4,
        "claim resumes past MIN"
    );
    let r4 = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r4, rt::ITER_EXH_BIT);
    assert!(
        matches!(ctx.slots[2], Value::Bool(true)),
        "st=True (boxed-exhaustion byte form)"
    );
    unwire();
}

thread_local! {
    /// The scripted refusal-sequence seal's payload.
    static SEQ: std::cell::RefCell<Vec<rt::RawSmiStep>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

// ---------------------------------------------------------------------------
// Pin 3: exhaustion/exception through a family claim — the st-slot writes
// are the boxed arms' exact byte forms (unchanged D7 contract, re-pinned
// in the new-variant context so a variant refactor cannot drift it).
// ---------------------------------------------------------------------------

#[test]
fn rawpull_family_exhaustion_and_exc_byte_forms() {
    let _seam = SEAM_LOCK.lock().unwrap();
    rt::set_iter_next_smi_fn(Some(|_h| rt::RawSmiStep::SmiRange(0)));
    rt::set_iter_next_fn(None); // no fall-through proof
    let mut ctx = mk_ctx(8);
    ctx.slots[0] = Value::None;
    assert_eq!(rt::h_iter_next_t(&mut ctx, 0, 1, 2), 0, "range claim raw");
    // Now exhaustion: st=True + EXH bit, byte-identical to boxed Ok(None).
    rt::set_iter_next_smi_fn(Some(|_h| rt::RawSmiStep::Exhausted));
    let r = rt::h_iter_next_t(&mut ctx, 0, 1, 2);
    assert_eq!(r, rt::ITER_EXH_BIT);
    assert!(matches!(ctx.slots[2], Value::Bool(true)), "st=True written");
    // Exception: st=False + EXC bit + the interned-class park.
    rt::set_iter_next_smi_fn(Some(|_h| {
        rt::RawSmiStep::Exc("RuntimeError: dictionary changed size during iteration".to_string())
    }));
    let mut ctx2 = mk_ctx(8);
    ctx2.slots[0] = Value::None;
    let r2 = rt::h_iter_next_t(&mut ctx2, 0, 1, 2);
    assert_eq!(r2, rt::ITER_EXC_BIT);
    assert!(
        matches!(ctx2.slots[2], Value::Bool(false)),
        "st=False written"
    );
    let exc = ctx2.pending_exc.as_ref().expect("exception parked");
    assert_eq!(exc.class, "RuntimeError");
    assert_eq!(exc.message, "dictionary changed size during iteration");
    unwire();
}
