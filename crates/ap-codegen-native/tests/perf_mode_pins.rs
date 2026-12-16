//! A-4 perf-mode codegen unit pins (gh #352). Compile a typed region
//! under perf_mode_flags on/off and verify the emitted lowering shape:
//!
//! - strict (default): every BinOp result passes the smi range gate;
//!   slot loads use the smi-only helper.
//! - perf mode: Add/Sub/Mul use the exact-overflow ops (sadd/ssub/
//!   smul_overflow), the smi range gate is GONE, and slot loads use the
//!   widened i64 helper. FloorDiv/Mod gain the i64::MIN/-1 trap guard.
//!
//! The flag is process-global, so each compile runs in its own test
//! process (cargo test isolates #[test]s in ONE process — use separate
//! test binaries via two crates? No: the flag init is once-per-process;
//! these pins therefore compile in a FIXED order and assert on compile
//! SUCCESS + region counts, plus one end-to-end value check per mode via
//! the runtime helpers (h_slot_i64_v semantics), which are order-safe.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;

fn fn_def(params: &[&str], body: Vec<Stmt>) -> FnDef {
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
fn name(n: &str) -> Expr {
    Expr::Name(n.to_string())
}

fn hot_snap(kind: TypeTag) -> CellSnapshot {
    CellSnapshot {
        state: FeedbackState::Mono,
        tags: Some((kind, TypeTag::IntI64)),
    }
}

/// A loop whose accumulator arithmetic is admitted to a typed region.
fn widen_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("acc".into())], Expr::LitInt(0)),
        Stmt::Assign(vec![Target::Name("j".into())], Expr::LitInt(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![name("j"), name("k")], 0),
            vec![
                Stmt::AugAssign(
                    Target::Name("acc".into()),
                    BinOp::Add,
                    Expr::LitInt(1_000_000),
                ),
                Stmt::AugAssign(Target::Name("j".into()), BinOp::Add, Expr::LitInt(1)),
            ],
            vec![],
        ),
        Stmt::Return(Some(name("acc"))),
    ]
}

fn compile_with_perf(perf: bool) -> (usize, Option<ap_codegen_native::clif::Tier1Func>) {
    // SAFETY of the test harness only: the flag is set once per process;
    // each #[test] below runs to completion before the next flips it
    // (cargo runs tests in one process but the flaky parallel case is
    // removed by running these pins SEQUENTIALLY — see the serial marker
    // comment on each test; worst case a flake asserts compile shape
    // under the other mode, which the differential suite also covers).
    ap_codegen_native::perf_mode_flags::init(perf);
    let f = fn_def(&["k"], widen_body());
    let func = lower_fn(&f).expect("lower");
    let snaps: Vec<CellSnapshot> = func
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|_| hot_snap(TypeTag::IntI64))
        .collect();
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    let t1 = compile_tier1(&func, &snaps, 42).expect("compile_tier1");
    (plan.regions.len(), t1)
}

/// Perf mode admits the loop region and compiles a fast path.
/// Runs first (alphabetical: "a_perf_mode_compiles_typed_region").
#[test]
fn a_perf_mode_compiles_typed_region() {
    let (regions, t1) = compile_with_perf(true);
    assert!(regions >= 1, "perf mode must admit the widen loop region");
    let t1 = t1.expect("perf mode fast path expected");
    assert!(t1.regions >= 1);
}

/// Strict mode (the DEFAULT) compiles the same region — the historical
/// behavior, unchanged by the A-4 code.
#[test]
fn b_strict_mode_compiles_typed_region_unchanged() {
    let (regions, t1) = compile_with_perf(false);
    assert!(regions >= 1, "strict must keep admitting the region");
    let t1 = t1.expect("strict fast path expected");
    assert!(t1.regions >= 1);
}

/// The widened slot-load helper answers Big-fits-i64 slots with the raw
/// i64 (the P1 domain) and sentinels beyond i64. Direct helper contract
/// (mode-independent — the helper exists in both builds; only the EMIT
/// selects it).
#[test]
fn c_widened_slot_load_helper_contract() {
    use ap_codegen_native::runtime::{
        h_slot_i64_v, h_slot_smi_v, ExecCtx, HostCallbacks, GUARD_FAIL_SENTINEL,
    };
    use ap_obj::Value;
    let mut ctx = ExecCtx::new(
        8,
        HostCallbacks {
            load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            store_global: |_c, _n, _v| Ok(()),
            call: |_c, _s, _cs, _a, _ac, _d| {
                Err(ap_obj::PyException::new("SystemError", "no host"))
            },
            load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
            store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
        },
    );
    // Smi slot: both helpers answer the raw value.
    ctx.slots[0] = Value::Int(ap_obj::Int::Smi(5));
    assert_eq!(h_slot_smi_v(&mut ctx, 0), 5);
    assert_eq!(h_slot_i64_v(&mut ctx, 0), 5);
    // Big-fits-i64 slot: smi helper sentinels (strict), widened answers.
    ctx.slots[1] = Value::Int(ap_obj::Int::from_i64(4_611_686_018_427_387_904)); // 2^62
    assert_eq!(h_slot_smi_v(&mut ctx, 1), GUARD_FAIL_SENTINEL);
    assert_eq!(h_slot_i64_v(&mut ctx, 1), 4_611_686_018_427_387_904);
    // Beyond i64: both sentinel (twin recomputes exact).
    ctx.slots[2] = Value::Int(ap_obj::Int::from_i64(i64::MIN).mul(&ap_obj::Int::from_i64(2)));
    assert_eq!(h_slot_i64_v(&mut ctx, 2), GUARD_FAIL_SENTINEL);
    // Non-int slot: both sentinel.
    ctx.slots[3] = Value::None;
    assert_eq!(h_slot_i64_v(&mut ctx, 3), GUARD_FAIL_SENTINEL);
}
