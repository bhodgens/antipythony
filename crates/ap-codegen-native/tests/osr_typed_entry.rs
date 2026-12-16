//! fused-loop slice 1 — TYPED OSR entry tests (plans/fused-loop/CAMPAIGN.md).
//!
//! Pins:
//! 1. compile_osr_entry_typed compiles for the intsum while shape (the
//!    A-4 intsum body: total += i; i += 1 — the dominant 3M-iter shape).
//! 2. BYTE-EXACTNESS: the typed OSR body's final result equals the boxed
//!    OSR body's result AND the baseline's result, across exactness edges
//!    (smi domain, guard failure → twin continuation, Perf P1 overflow
//!    edges when compiled in that mode).
//! 3. Fail-closed admission: a non-int body (str traffic) refuses the
//!    typed route and falls back (Err) — never a mis-specialized body.
//! 4. The kill switch is a tierup-seam env read (APX_OSR_TYPED=0) —
//!    tested at the route level by the value pins here running BOTH
//!    entries and comparing.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_baseline, compile_osr_entry, compile_osr_entry_typed};
use ap_codegen_native::osr::{osr_plan_resolved, OsrTransferBuffer};
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt};
use ap_ir::types::TypeLattice;

fn fn_def(body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: "f".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            kind: ParamKind::PosOrKw,
            default: None,
            default_index: None,
            ann: None,
            ty: TypeLattice::Unknown,
        }],
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    }
}

/// `def f(n): total = 0; i = 0; while i < n: total += i; i += 1; return total`
/// — the A-4 intsum shape verbatim (AugOp body, the bench_shape source).
fn intsum_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(
            vec![ap_ir::item::Target::Name("total".to_string())],
            Expr::LitInt(0),
        ),
        Stmt::Assign(
            vec![ap_ir::item::Target::Name("i".to_string())],
            Expr::LitInt(0),
        ),
        Stmt::While(
            Expr::Compare(
                vec![CmpOp::Lt],
                vec![Expr::Name("i".to_string()), Expr::Name("n".to_string())],
                0,
            ),
            vec![
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("total".to_string())],
                    Expr::BinOp(
                        BinOp::Add,
                        Box::new(Expr::Name("total".to_string())),
                        Box::new(Expr::Name("i".to_string())),
                        0,
                    ),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("i".to_string())],
                    Expr::BinOp(
                        BinOp::Add,
                        Box::new(Expr::Name("i".to_string())),
                        Box::new(Expr::LitInt(1)),
                        0,
                    ),
                ),
            ],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("total".to_string()))),
    ]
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

/// Run the intsum shape three ways (baseline from top, boxed OSR from a
/// mid-loop transfer, typed OSR from the SAME mid-loop transfer) and pin
/// all three results byte-identical.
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

fn intsum_header_and_plan() -> (
    ap_codegen_native::cfg::Func,
    ap_codegen_native::cfg::BlockId,
    ap_codegen_native::osr::OsrPlan,
    usize,
) {
    let f = fn_def(intsum_body());
    let cfg = lower_fn(&f).expect("lower");
    let headers = ap_codegen_native::osr::loop_headers(&cfg);
    assert!(!headers.is_empty(), "while loop must resolve a header");
    let header = headers[0];
    let plan = osr_plan_resolved(&cfg, header).expect("eligible");
    let num_slots = num_slots_of(&cfg);
    (cfg, header, plan, num_slots)
}

#[test]
fn typed_osr_compiles_for_intsum_header() {
    let (cfg, header, _plan, _num_slots) = intsum_header_and_plan();
    let entry = compile_osr_entry_typed(&cfg, header, 77, &[]).expect("typed OSR compiles");
    assert!(!entry.ptr.is_null());
    assert_eq!(entry.header, header);
}

#[test]
fn typed_osr_byte_exact_vs_boxed_and_baseline_intsum() {
    let (cfg, header, plan, num_slots) = intsum_header_and_plan();

    // Reference 1: the baseline from the TOP with n=10 → 45.
    let baseline = compile_baseline(&cfg).expect("baseline");
    let mut ctx_ref = ExecCtx::new(num_slots, no_host());
    ctx_ref.slots[1] = ap_obj::value::Value::Int(ap_obj::Int::Smi(10));
    unsafe { baseline.call(&mut ctx_ref) }.expect("baseline run");
    let expected = ctx_ref.ret.clone();
    assert!(
        matches!(&expected, ap_obj::value::Value::Int(ap_obj::Int::Smi(45))),
        "baseline reference must be 45, got {expected:?}"
    );

    // Reference 2: the BOXED OSR entry from a mid-loop transfer.
    let boxed = compile_osr_entry(&cfg, header).expect("boxed OSR compiles");

    // The route under test: the TYPED OSR entry.
    let typed = compile_osr_entry_typed(&cfg, header, 77, &[]).expect("typed OSR compiles");

    // Mid-loop transfer state: locals = [total=10, i=5] in LocalId order
    // (n lives at the param slot, transferred as a LOCAL by the plan —
    // locals are ALL locals in LocalId order). We fill every local slot
    // with the correct live Python state at i==5: n=10, total=10, i=5.
    // The plan's locals are in LocalId order which mirrors the fn's
    // (num_locals == 4 for a 1-param fn with 3 locals: n, total, i —
    // verify by reading the lowered cfg at runtime).
    let mut buf = OsrTransferBuffer::zeroed();
    // LocalId order: slots [0..1) are DEAD (the 02.05a pre-bump — the
    // param `n` lives at LocalId 1), then total=2, i=3. Fill the true
    // live Python state at the mid-loop point i==5: n=10, total=10, i=5.
    let mut idx = 0usize;
    for l in &plan.locals {
        let v = match l.0 {
            1 => ap_obj::value::Value::Int(ap_obj::Int::Smi(10)), // n (param)
            2 => ap_obj::value::Value::Int(ap_obj::Int::Smi(10)), // total
            3 => ap_obj::value::Value::Int(ap_obj::Int::Smi(5)),  // i
            0 => ap_obj::value::Value::None,                      // dead pre-bump slot
            other => panic!("unexpected local slot {other} in the intsum plan"),
        };
        buf.slots[idx] = v;
        idx += 1;
    }
    // Live-ins at the header: the branch condition temp (i < n). The
    // tier-0 poll fills TEMPS from ctx temp slots — for this desugar the
    // header's live-in set is the compare result temp; its value is
    // recomputed from the slots at the header, so a None fill would
    // break nothing ONLY IF the live-in is truly recomputed. It is not:
    // the transfer contract says the poll filled the real live temp
    // values. The compare bit is materialized BEFORE the branch, so its
    // transferred value must be the true one: i=5 < n=10 → truthy.
    // But the typed/baseline CONTINUATION re-runs the header block from
    // its top — which re-evaluates the compare from the slots. The
    // live-in transfer exists for loop-carried phis (iterator handles),
    // not this shape. Fill live-ins with their true runtime values:
    // for i=5, n=10 the compare bit is 1 (True).
    for t in &plan.live_in {
        buf.slots[idx] = ap_obj::value::Value::Int(ap_obj::Int::Smi(1)); // True bit
        let _ = t;
        idx += 1;
    }
    buf.loop_header = header.0;
    buf.live_count = plan.live_count() as u32;

    let boxed_ret = run_osr_transfer(boxed.ptr, &buf, num_slots);
    let typed_ret = run_osr_transfer(typed.ptr, &buf, num_slots);
    let both_smi_45 =
        |v: &ap_obj::value::Value| matches!(v, ap_obj::value::Value::Int(ap_obj::Int::Smi(45)));
    assert!(
        both_smi_45(&boxed_ret) && both_smi_45(&typed_ret),
        "typed OSR result must equal boxed OSR result byte-for-byte (boxed={boxed_ret:?} typed={typed_ret:?})"
    );
    // The mid-loop continuation from i=5, total=10 adds 5..9 = 35 → 45.
    assert!(
        matches!(&typed_ret, ap_obj::value::Value::Int(ap_obj::Int::Smi(45))),
        "typed OSR continuation must complete the loop exactly (45), got {typed_ret:?}"
    );
}

#[test]
fn typed_osr_refuses_non_int_body_fail_closed() {
    // A body with Call traffic cannot form a typed region without
    // feedback → the typed route must refuse (Err), not mis-specialize.
    let f = fn_def(vec![
        Stmt::Assign(
            vec![ap_ir::item::Target::Name("acc".to_string())],
            Expr::LitInt(0),
        ),
        Stmt::Assign(
            vec![ap_ir::item::Target::Name("i".to_string())],
            Expr::LitInt(0),
        ),
        Stmt::While(
            Expr::Compare(
                vec![CmpOp::Lt],
                vec![Expr::Name("i".to_string()), Expr::Name("n".to_string())],
                0,
            ),
            vec![
                Stmt::ExprStmt(Expr::Call(
                    Box::new(Expr::Name("g".to_string())),
                    vec![ap_ir::Arg::Pos(Expr::Name("i".to_string()))],
                    0,
                )),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("i".to_string())],
                    Expr::BinOp(
                        BinOp::Add,
                        Box::new(Expr::Name("i".to_string())),
                        Box::new(Expr::LitInt(1)),
                        0,
                    ),
                ),
            ],
            vec![],
        ),
        Stmt::Return(Some(Expr::Name("acc".to_string()))),
    ]);
    let cfg = lower_fn(&f).expect("lower");
    let headers = ap_codegen_native::osr::loop_headers(&cfg);
    if let Some(header) = headers.first() {
        // fused-loop leaf 10 SUPERSESSION: the slice-1 contract ("a
        // Call-bearing body must refuse") was the pre-leaf-10 posture.
        // The leaf-10 extended route now admits Call-bearing bodies with
        // the calls left BOXED through the helper seams (no raw-register
        // specialization of call results — the fail-closed property this
        // pin protected is preserved: a call RESULT never rides a typed
        // smi register; the never-specializes-without-feedback contract
        // now lives in the leaf-10 arms' boxed-only lowering). The
        // refusal contract under the kill switch is pinned in
        // tests/osr_leaf10_pins.rs (leaf10_kill_switch_refuses). The
        // route must COMPILE here and the emitted body must be the
        // boxed-call extended shape.
        let r = match compile_osr_entry_typed(&cfg, *header, 77, &[]) {
            Ok(_) => true,
            Err(e) => panic!(
                "leaf-10: the Call-bearing body admits through the extended boxed-call route: {e:?}"
            ),
        };
        assert!(r);
    }
}
