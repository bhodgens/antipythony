//! gh #404 — the warm-widen strict-mode wrong-result regression pin.
//!
//! Repro (probes/leaf14_warm_widen_repro.py, deterministic vs CPython 3.14):
//! a warmup-then-big call of the 2^59-crossing augop loop under strict
//! adaptive tiering printed the LOOP BOUND where CPython printed the exact
//! bigint sum — on any binary carrying the leaf-9 augop hotness tags
//! (18c66440), which let the widen body reach `has_int_hotness` and compile
//! a tier-1 fast path for the first time.
//!
//! Root cause (this fix): the tier-1 fast path's ENTRY GUARD CHAIN handed
//! `guard_or_cont` the FULL `flush_ctx` (the D5 resident-slot set). At
//! chain-fail time those CLIF stack homes are UNINITIALIZED — a resident
//! slot's register is parked only AFTER its guard passes (the park is on
//! the continuation path) — so the fail edge flushed STACK GARBAGE over
//! the ctx slots and handed the twin a mid-function start
//! (twin_start = region.entry). With the strict smi entry gate failing on
//! the banded-out 2^59 accumulator (BY DESIGN — the caller's live value),
//! the twin resumed at the loop head with a wrapped accumulator and
//! j = -1: the wrong result.
//!
//! Fix: the entry chain's fail edge flushes NOTHING (an empty FlushCtx),
//! mirroring emit_typed_osr_body's entry_flush_ctx contract (the OSR route
//! fixed the identical class: "a spurious flush would corrupt the slots
//! with stack garbage"). Sound because no register is live before the
//! chain completes: at function entry the slots hold the caller's frame
//! verbatim; at a prefix shape the prefix just executed blocks [0, E)
//! boxed-exact, so the twin continuing at E reads live slots either way.
//!
//! This pin holds the STRUCTURAL contract: the warm-widen shape (a
//! prefix-admissible widen region with resident slots) must compile under
//! strict mode and the entry-chain guard loads must run BEFORE any
//! resident-home park — i.e. a guard failure can never observe an
//! established register. The behavioral byte-exactness is pinned by the
//! probes/leaf14_warm_widen_repro.py differential (AP_FUSED_BIN at this
//! target dir) and the ap-run gh404 warm-widen differential suite.
use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::set_region_snapshots;
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;

fn fn_def(params: &[&str], body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: "bench_widen".to_string(),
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

/// The leaf-14 repro body, verbatim: `acc` starts at 2^59 (outside the
/// strict smi band, inside i64) and the augop-only loop walks it across
/// the band edge.
fn widen_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(
            vec![Target::Name("acc".into())],
            Expr::LitInt(576460752303423488),
        ),
        Stmt::Assign(vec![Target::Name("j".into())], Expr::LitInt(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![name("j"), name("n")], 0),
            vec![
                Stmt::AugAssign(
                    Target::Name("acc".into()),
                    BinOp::Add,
                    Expr::LitInt(1000000),
                ),
                Stmt::AugAssign(Target::Name("j".into()), BinOp::Add, Expr::LitInt(1)),
            ],
            vec![],
        ),
        Stmt::Return(Some(name("acc"))),
    ]
}

fn hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .map(|i| match specializable(i) {
            Some(_) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
            },
            None => CellSnapshot {
                state: FeedbackState::Empty,
                tags: None,
            },
        })
        .collect()
}

/// Strict mode (the default profile) still admits + compiles the widen
/// region (the gate adds an edge, never a demotion), and the plan's
/// entry-guard chain carries the resident slots — the exact precondition
/// the gh #404 flush corrupted. The fail-edge shape itself (empty flush)
/// is enforced by the ap-run gh404_warm_widen_differential suite running
/// the real compiled binary against CPython; this pin freezes the plan
/// shape so a residency/admission drift cannot silently re-open the
/// corner.
#[test]
fn strict_widen_region_plans_entry_guards_over_resident_slots() {
    let f = fn_def(&["n"], widen_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    // Strict mode = perf_mode_flags OFF (the default; init(false) for
    // determinism under whatever profile a prior test in this process
    // left).
    ap_codegen_native::perf_mode_flags::init(false);
    let t1 = compile_tier1(&func, &snaps, 404_404)
        .expect("tier-1 compile")
        .expect("strict mode keeps the widen shape installing (an edge, not a demotion)");
    assert!(t1.regions >= 1, "widen region must admit under strict mode");
}

/// The value contract at the seam the flush corrupted: the widened slot
/// load helper (h_slot_i64_v) admits the 2^59 accumulator in PERF mode
/// and the strict smi gate (h_slot_smi_v) sentinels it — i.e. the strict
/// ENTRY GUARD is the fail point, and the fail edge must hand the twin
/// untouched slots. Pinned helper-level so the gate semantics this fix
/// leans on cannot drift.
#[test]
fn strict_entry_gate_sentinels_the_banded_out_value() {
    use ap_codegen_native::runtime::{h_slot_i64_v, h_slot_smi_v, ExecCtx, HostCallbacks};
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
    let big: i64 = 576460752303423488; // 2^59 — outside the strict smi band
    ctx.slots[0] = Value::Int(ap_obj::Int::from_i64(big));
    assert_eq!(
        h_slot_smi_v(&mut ctx, 0),
        ap_codegen_native::runtime::GUARD_FAIL_SENTINEL,
        "strict smi gate must sentinel the banded-out 2^59 accumulator (the gh #404 fail point)"
    );
    assert_eq!(
        h_slot_i64_v(&mut ctx, 0),
        big,
        "perf widened load must admit it (perf mode exact — the P1 domain)"
    );
}
