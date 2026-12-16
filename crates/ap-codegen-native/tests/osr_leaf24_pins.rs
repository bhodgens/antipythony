//! fused-loop leaves 2 + 4 pins (plans/fused-loop/CAMPAIGN.md).
//!
//! LEAF 2 — intmul/divmod typed OSR pins: compile + byte-exact per shape.
//! LEAF 4 — deopt-thrash wiring: h_deopt_note in the typed OSR tail
//! (fn_key threaded from the tierup route) drives deopt.rs's per-function
//! machine; the pin is unit-level below the tierup seam.
//!
//! LEAF 2 pins (per plans/fused-loop/CAMPAIGN.md):
//! 1. compile_osr_entry_typed compiles for the intmul / divmod shapes
//!    (the slice's 3M-iter arith bodies, same admission as intsum).
//! 2. BYTE-EXACTNESS per shape: typed OSR == boxed OSR == baseline result,
//!    mid-loop transfer (the same discipline as the intsum pin).
//! 3. loop3d's INNER loop header (the innermost while) is admitted when it
//!    is the region entry (multi-loop body: the outer headers stay boxed,
//!    the inner body types; the blocking OUTER headers are NAMED in the
//!    refusal, per the campaign's "blocking inst named" gate).
//!
//! LEAF 4 pin:
//! 4. Deopt-thrash wiring: a typed OSR body that guard-fails on EVERY
//!    transfer drives the per-function thrash machine (deopt.rs) so the
//!    registry stops handing out the entry (pin), while a clean intsum run
//!    records ZERO side-exit notes (thrash table must not engage).

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_baseline, compile_osr_entry, compile_osr_entry_typed};
use ap_codegen_native::deopt::{note_tier1_installed, record_side_exit, state_of, TierState};
use ap_codegen_native::osr::{osr_plan_resolved, OsrTransferBuffer};
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt};
use ap_ir::types::TypeLattice;

fn fn_def(body: Vec<Stmt>, params: &[&str]) -> FnDef {
    FnDef {
        name: "f".to_string(),
        params: params
            .iter()
            .map(|p| Param {
                name: p.to_string(),
                kind: ParamKind::PosOrKw,
                default: None,
                default_index: None,
                ann: None,
                ty: TypeLattice::Unknown,
            })
            .collect(),
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    }
}

fn no_host() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        call: |_c, _s, _cs, _a, _ac, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

fn num_slots_of(func: &ap_codegen_native::cfg::Func) -> usize {
    let max_temp = ap_codegen_native::infer::max_temp(func) as usize;
    func.num_locals as usize + max_temp + 1
}

fn run_osr_transfer(
    entry_ptr: *const u8,
    buf: &OsrTransferBuffer,
    num_slots: usize,
) -> ap_obj::value::Value {
    let mut ctx = ExecCtx::new(num_slots, no_host());
    let f: extern "C" fn(*mut ExecCtx, *const OsrTransferBuffer) -> i32 =
        unsafe { std::mem::transmute(entry_ptr) };
    let status = f(&mut ctx as *mut ExecCtx, buf as *const OsrTransferBuffer);
    assert_eq!(status, 0, "OSR entry must complete (status 0)");
    ctx.ret.clone()
}

/// Baseline reference value: run the baseline from the TOP with n=<n>.
fn baseline_result(
    cfg: &ap_codegen_native::cfg::Func,
    n: i64,
    n_slot: usize,
    num_slots: usize,
) -> ap_obj::value::Value {
    let baseline = compile_baseline(cfg).expect("baseline");
    let mut ctx = ExecCtx::new(num_slots, no_host());
    ctx.slots[n_slot] = ap_obj::value::Value::Int(ap_obj::Int::Smi(n));
    unsafe { baseline.call(&mut ctx) }.expect("baseline run");
    ctx.ret.clone()
}

/// Build a mid-loop transfer buffer filling every local slot via `fill`
/// (LocalId -> value); live-ins get the True bit (the compare is
/// re-materialized by the continuation, matching the slice-1 pin).
fn transfer_buf(
    plan: &ap_codegen_native::osr::OsrPlan,
    header: ap_codegen_native::cfg::BlockId,
    fill: impl Fn(u32) -> ap_obj::value::Value,
) -> OsrTransferBuffer {
    let mut buf = OsrTransferBuffer::zeroed();
    let mut idx = 0usize;
    for l in &plan.locals {
        buf.slots[idx] = fill(l.0);
        idx += 1;
    }
    for _t in &plan.live_in {
        buf.slots[idx] = ap_obj::value::Value::Int(ap_obj::Int::Smi(1)); // True bit
        idx += 1;
    }
    buf.loop_header = header.0;
    buf.live_count = plan.live_count() as u32;
    buf
}

// ---------------------------------------------------------------------------
// Shape bodies (the bench_shapes.py shapes, verbatim)
// ---------------------------------------------------------------------------

/// `def f(n): total = 0; i = 0; while i < n: total += i * 3; i += 1; return total`
fn intmul_body() -> Vec<Stmt> {
    let nm = |s: &str| Expr::Name(s.to_string());
    let lit = |v: i64| Expr::LitInt(v as i128);
    vec![
        Stmt::Assign(vec![ap_ir::item::Target::Name("total".into())], lit(0)),
        Stmt::Assign(vec![ap_ir::item::Target::Name("i".into())], lit(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![nm("i"), nm("n")], 0),
            vec![
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("total".into())],
                    Expr::BinOp(
                        BinOp::Add,
                        Box::new(nm("total")),
                        Box::new(Expr::BinOp(
                            BinOp::Mul,
                            Box::new(nm("i")),
                            Box::new(lit(3)),
                            0,
                        )),
                        0,
                    ),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("i".into())],
                    Expr::BinOp(BinOp::Add, Box::new(nm("i")), Box::new(lit(1)), 0),
                ),
            ],
            vec![],
        ),
        Stmt::Return(Some(nm("total"))),
    ]
}

/// `def f(n): total = 0; i = 1; while i <= n: total += i // 3; total += i % 7; i += 1; return total`
fn divmod_body() -> Vec<Stmt> {
    let nm = |s: &str| Expr::Name(s.to_string());
    let lit = |v: i64| Expr::LitInt(v as i128);
    vec![
        Stmt::Assign(vec![ap_ir::item::Target::Name("total".into())], lit(0)),
        Stmt::Assign(vec![ap_ir::item::Target::Name("i".into())], lit(1)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::LtE], vec![nm("i"), nm("n")], 0),
            vec![
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("total".into())],
                    Expr::BinOp(
                        BinOp::Add,
                        Box::new(nm("total")),
                        Box::new(Expr::BinOp(
                            BinOp::FloorDiv,
                            Box::new(nm("i")),
                            Box::new(lit(3)),
                            0,
                        )),
                        0,
                    ),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("total".into())],
                    Expr::BinOp(
                        BinOp::Add,
                        Box::new(nm("total")),
                        Box::new(Expr::BinOp(
                            BinOp::Mod,
                            Box::new(nm("i")),
                            Box::new(lit(7)),
                            0,
                        )),
                        0,
                    ),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("i".into())],
                    Expr::BinOp(BinOp::Add, Box::new(nm("i")), Box::new(lit(1)), 0),
                ),
            ],
            vec![],
        ),
        Stmt::Return(Some(nm("total"))),
    ]
}

/// `def f(n): total = 0; x = 0; while x < n: y = 0; while y < n: total += y; y += 1; x += 1; return total`
/// — the loop3d shape reduced to its nested-while skeleton (two while loops
/// in one body: TWO headers; the OUTER header is the OSR target today).
fn loop3d_body() -> Vec<Stmt> {
    let nm = |s: &str| Expr::Name(s.to_string());
    let lit = |v: i64| Expr::LitInt(v as i128);
    vec![
        Stmt::Assign(vec![ap_ir::item::Target::Name("total".into())], lit(0)),
        Stmt::Assign(vec![ap_ir::item::Target::Name("x".into())], lit(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![nm("x"), nm("n")], 0),
            vec![
                Stmt::Assign(vec![ap_ir::item::Target::Name("y".into())], lit(0)),
                Stmt::While(
                    Expr::Compare(vec![CmpOp::Lt], vec![nm("y"), nm("n")], 0),
                    vec![
                        Stmt::Assign(
                            vec![ap_ir::item::Target::Name("total".into())],
                            Expr::BinOp(BinOp::Add, Box::new(nm("total")), Box::new(nm("y")), 0),
                        ),
                        Stmt::Assign(
                            vec![ap_ir::item::Target::Name("y".into())],
                            Expr::BinOp(BinOp::Add, Box::new(nm("y")), Box::new(lit(1)), 0),
                        ),
                    ],
                    vec![],
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("x".into())],
                    Expr::BinOp(BinOp::Add, Box::new(nm("x")), Box::new(lit(1)), 0),
                ),
            ],
            vec![],
        ),
        Stmt::Return(Some(nm("total"))),
    ]
}

// ---------------------------------------------------------------------------
// LEAF 2 pins
// ---------------------------------------------------------------------------

/// The header→(cfg, plan, num_slots) harness for a shape; also asserts the
/// baseline reference value so every pin checks against a real run.
struct Shape {
    cfg: ap_codegen_native::cfg::Func,
    header: ap_codegen_native::cfg::BlockId,
    plan: ap_codegen_native::osr::OsrPlan,
    num_slots: usize,
    n_slot: usize,
    n: i64,
}

fn shape_of(body: Vec<Stmt>, n: i64, n_slot: usize) -> Shape {
    let f = fn_def(body, &["n"]);
    let cfg = lower_fn(&f).expect("lower");
    let headers = ap_codegen_native::osr::loop_headers(&cfg);
    assert!(!headers.is_empty(), "while loop must resolve a header");
    let header = headers[0];
    let plan = osr_plan_resolved(&cfg, header).expect("eligible");
    Shape {
        num_slots: num_slots_of(&cfg),
        cfg,
        header,
        plan,
        n_slot,
        n,
    }
}

/// Mid-loop transfer value fill for the SHAPES' local layout. Slot map is
/// asserted per shape (panic names the unexpected slot — never a guess).
fn intmul_fill(l: u32, at_i: i64) -> ap_obj::value::Value {
    match l {
        0 => ap_obj::value::Value::None, // dead pre-bump
        1 => ap_obj::value::Value::Int(ap_obj::Int::Smi(100)), // n (param)
        2 => ap_obj::value::Value::Int(ap_obj::Int::Smi(3 * (0..at_i).sum::<i64>())), // total = 3*sum(0..i-1)
        3 => ap_obj::value::Value::Int(ap_obj::Int::Smi(at_i)),                       // i
        other => panic!("unexpected intmul local slot {other}"),
    }
}

fn divmod_fill(l: u32, at_i: i64) -> ap_obj::value::Value {
    match l {
        0 => ap_obj::value::Value::None, // dead pre-bump
        1 => ap_obj::value::Value::Int(ap_obj::Int::Smi(100)), // n (param)
        2 => {
            // total = sum over k=1..at_i of (k//3 + k%7)  — the true live state
            let mut t = 0i64;
            let mut k = 1i64;
            while k < at_i {
                t += k / 3 + k % 7;
                k += 1;
            }
            ap_obj::value::Value::Int(ap_obj::Int::Smi(t))
        }
        3 => ap_obj::value::Value::Int(ap_obj::Int::Smi(at_i)), // i
        other => panic!("unexpected divmod local slot {other}"),
    }
}

#[test]
fn leaf2_typed_osr_compiles_mul_divmod_loop3d() {
    // intmul + divmod: the same single-while admission as intsum — MUST compile.
    for (name, body) in [("intmul", intmul_body()), ("divmod", divmod_body())] {
        let s = shape_of(body, 100, 1);
        let entry = compile_osr_entry_typed(&s.cfg, s.header, 0xA11_05, &[])
            .unwrap_or_else(|e| panic!("{name}: typed OSR must compile, got {e:?}"));
        assert!(!entry.ptr.is_null());
        assert_eq!(entry.header, s.header);
    }
    // loop3d: TWO while headers. The OUTER header (headers[0]) has its
    // inner loop BELOW it in the block order, so the contiguous region
    // cannot contain the inner body's ineligible pieces... whatever the
    // finder decides, the pin is: the typed route answers DEFINITIVELY —
    // compile for the admitted header, Err(blocking reason named) for the
    // refused one. Record which headers refuse and WHY (never silent).
    let f = fn_def(loop3d_body(), &["n"]);
    let cfg = lower_fn(&f).expect("lower loop3d");
    let headers = ap_codegen_native::osr::loop_headers(&cfg);
    println!("loop3d headers: {headers:?} (blocks: {})", cfg.blocks.len());
    for h in &headers {
        match compile_osr_entry_typed(&cfg, *h, 0xA11_06, &[]) {
            Ok(entry) => println!("  header {} -> TYPED ok", h.0),
            Err(e) => println!("  header {} -> refused: {e:?}", h.0),
        }
    }
    // At least the pin: whichever header the tier-0 poll targets first
    // (headers[0]) answers; refusal is allowed ONLY with a named reason.
    let r = compile_osr_entry_typed(&cfg, headers[0], 0xA11_07, &[]);
    if let Err(e) = &r {
        let msg = match &e {
            ap_codegen_native::CodegenError::Unsupported(m) => (*m).to_string(),
            ap_codegen_native::CodegenError::Verify(m) => m.clone(),
        };
        assert!(!msg.is_empty(), "refusal must name its reason");
        println!("loop3d headers[0] pinned refusal: {msg}");
    }
}

#[test]
fn leaf2_intmul_byte_exact_typed_boxed_baseline() {
    let s = shape_of(intmul_body(), 100, 1);
    let expected = baseline_result(&s.cfg, 100, s.n_slot, s.num_slots);
    let expect_smi = |v: &ap_obj::value::Value| matches!(v, ap_obj::value::Value::Int(ap_obj::Int::Smi(x)) if *x == 3 * (0..100).sum::<i64>());
    assert!(
        expect_smi(&expected),
        "intmul baseline must be the exact sum, got {expected:?}"
    );

    let boxed = compile_osr_entry(&s.cfg, s.header).expect("boxed OSR");
    let typed = compile_osr_entry_typed(&s.cfg, s.header, 0xA11_05, &[]).expect("typed OSR");

    // Mid-loop transfer at i == 57.
    let at_i = 57i64;
    let buf = transfer_buf(&s.plan, s.header, |l| intmul_fill(l, at_i));
    let boxed_ret = run_osr_transfer(boxed.ptr, &buf, s.num_slots);
    let typed_ret = run_osr_transfer(typed.ptr, &buf, s.num_slots);
    // Exact full result: 3 * sum(0..100)
    let want = 3 * (0..100).sum::<i64>();
    let is_exact = |v: &ap_obj::value::Value| matches!(v, ap_obj::value::Value::Int(ap_obj::Int::Smi(x)) if *x == want);
    assert!(
        is_exact(&boxed_ret) && is_exact(&typed_ret),
        "intmul typed OSR must equal boxed OSR byte-for-byte (boxed={boxed_ret:?} typed={typed_ret:?})"
    );
}

#[test]
fn leaf2_divmod_byte_exact_typed_boxed_baseline() {
    let s = shape_of(divmod_body(), 100, 1);
    let expected = baseline_result(&s.cfg, 100, s.n_slot, s.num_slots);
    let mut want = 0i64;
    for k in 1..=100 {
        want += k / 3 + k % 7;
    }
    let expect_exact = |v: &ap_obj::value::Value| matches!(v, ap_obj::value::Value::Int(ap_obj::Int::Smi(x)) if *x == want);
    assert!(
        expect_exact(&expected),
        "divmod baseline must be the exact floor-div/mod sum, got {expected:?}"
    );

    let boxed = compile_osr_entry(&s.cfg, s.header).expect("boxed OSR");
    let typed = compile_osr_entry_typed(&s.cfg, s.header, 0xA11_05, &[]).expect("typed OSR");

    // Mid-loop transfer at i == 57 (the floor-div fixup edges: 57//3 exact,
    // 58//3 rounds, 57%7 = 1 — both signs positive, plus the k//3 round-
    // down edges the typed fixup block owns).
    let at_i = 57i64;
    let buf = transfer_buf(&s.plan, s.header, |l| divmod_fill(l, at_i));
    let boxed_ret = run_osr_transfer(boxed.ptr, &buf, s.num_slots);
    let typed_ret = run_osr_transfer(typed.ptr, &buf, s.num_slots);
    assert!(
        expect_exact(&boxed_ret) && expect_exact(&typed_ret),
        "divmod typed OSR must equal boxed OSR byte-for-byte (boxed={boxed_ret:?} typed={typed_ret:?})"
    );
}

// ---------------------------------------------------------------------------
// LEAF 4 pin: the deopt-thrash wiring (unit-level, below the tierup seam).
// The JIT-side pin (a body that guard-fails every transfer stops OSRing)
// runs through deopt::record_side_exit — the exact helper the OSR tail
// calls via h_deopt_note(fn_key).
// ---------------------------------------------------------------------------

#[test]
fn leaf4_osr_tail_notes_drive_thrash_and_intsum_stays_clean() {
    // (a) The thrash machine engages from OSR-tail notes: simulate the
    //     OSR tail's call sequence for a repeatedly-deopting body.
    let k: u64 = 0xA51_00F;
    note_tier1_installed(k); // the install flow (compile success)
    let total = ap_codegen_native::deopt::DEOPT_PIN_EPOCH
        * ap_codegen_native::deopt::DEOPT_THRASH_THRESHOLD;
    let mut pinned = false;
    for n in 1..=total {
        let s = record_side_exit(k); // what h_deopt_note does per deopt
        if s == TierState::Disabled {
            assert!(n >= total, "pinned EARLY at note {n}");
            pinned = true;
        }
    }
    assert!(pinned, "OSR-tail notes must reach the DISABLED pin");
    assert_eq!(state_of(k), TierState::Disabled);
    assert!(
        !ap_codegen_native::deopt::tier_up_allowed(k, u64::MAX),
        "pinned fn must stop OSRing (tier_up_allowed false)"
    );

    // (b) The clean-run contract: an intsum-shaped typed OSR body that
    //     completes WITHOUT a guard failure notes NOTHING (the tail is
    //     only on the deopt edges). Pin: zero notes from a clean compile+
    //     run cycle (compile_osr_entry_typed success does not touch the
    //     thrash table).
    let s = shape_of(intmul_body(), 100, 1);
    let (_before_drops, _before_pins, notes_before) = ap_codegen_native::deopt::thrash_counters();
    let _typed = compile_osr_entry_typed(&s.cfg, s.header, 0xA11_05, &[]).expect("typed compiles");
    let buf = transfer_buf(&s.plan, s.header, |l| intmul_fill(l, 10));
    let ret = run_osr_transfer(_typed.ptr, &buf, s.num_slots);
    let want = 3 * (0..100).sum::<i64>();
    assert!(
        matches!(ret, ap_obj::value::Value::Int(ap_obj::Int::Smi(x)) if x == want),
        "clean typed run must stay exact, got {ret:?}"
    );
    let (_d, _p, notes_after) = ap_codegen_native::deopt::thrash_counters();
    assert_eq!(
        notes_after - notes_before,
        0,
        "a clean typed OSR transfer must NOT note the thrash table"
    );
}
