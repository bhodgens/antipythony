//! PC stage-3 gate tests (plans/pc-stage3-region-loop/00T-gate-tests.md),
//! F1 + F3: the C1 fused-call-shape admission predicate, for-loop REGION
//! formation over a dict-get call body, and the C4 APX_NO_FUSED_FORLOOP
//! kill switch.
//!
//! RED state (pre-implementation): the C1 predicate
//! `call_eligible_in_fused_loop` and the C4 `RegionCtx` kill-switch
//! surface do not exist, so this file must FAIL TO COMPILE on exactly
//! those missing symbols — the missing-symbol error IS the RED
//! evidence. (The leaf's RED discipline: compile-crash-from-typo is a
//! test bug; missing-implementation-symbol compile failure is the
//! contract-specified RED reason for T1/T4.)
//!
//! Harness shape copied from tests/tier1_loopbody_region.rs and
//! tests/tier1_smirow_probe.rs (self-contained helpers).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_ir::expr::{Arg, BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;

// ---------------------------------------------------------------------------
// C1 (leaf 01-call-shape.md) + C4 (leaf 03-region-admission.md): the
// missing surfaces these gate tests consume. RED until the owning
// leaves land — the compile error on these imports is the RED reason.
// ---------------------------------------------------------------------------

use ap_codegen_native::region::{
    call_eligible_in_fused_loop, fused_forloop_kill_switch_enabled, RegionCtx,
};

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

/// The stage-3 gate shape: a for-loop over `keys` whose body calls the
/// dict-get seam `d.get(k)` (NOT the fused `is not None` shape — a bare
/// Call whose result is STORED, i.e. the C1 subscript-get call shape the
/// :554-576 blanket currently rejects).
fn get_call_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![
                Stmt::Assign(
                    vec![Target::Name("v".into())],
                    Expr::Call(
                        Box::new(Expr::Attribute(Box::new(name("d")), "get".into(), 0)),
                        vec![Arg::Pos(name("k"))],
                        0,
                    ),
                ),
                Stmt::AugAssign(Target::Name("hit".into()), BinOp::Add, name("v")),
            ],
            vec![],
        ),
        Stmt::Return(Some(name("hit"))),
    ]
}

fn dict_hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| match specializable(i) {
            // Leaf 03-b: the DictGet site is its own specializable kind —
            // the (obj, key) pair the bare-get typing arm reads.
            Some(SiteKind::Subscript) | Some(SiteKind::DictGet) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Dict, TypeTag::IntI64)),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
            },
        })
        .collect()
}

fn lowered_fused_call_fn() -> ap_codegen_native::cfg::Func {
    let f = fn_def(&["d", "keys"], get_call_body());
    lower_fn(&f).expect("stage-3 gate body must lower via cfg::lower_fn")
}

fn fused_call_site(func: &ap_codegen_native::cfg::Func) -> ap_codegen_native::cfg::TempId {
    let mut call_dst = None;
    for b in &func.blocks {
        for i in &b.insts {
            if let ap_codegen_native::cfg::Inst::DictGet(_, _, _, d) = i {
                call_dst = Some(*d);
            }
        }
    }
    // Leaf-01 deviation (dispatch addendum): `d.get(k)` DESUGARS TO
    // Inst::DictGet, not Inst::Call (cfg.rs's fused mint) — the C1
    // admission and this pin both key on the DictGet site. The
    // composed-Call route (a non-Name receiver) stays a real Inst::Call
    // and rides the same C1 predicate; this pin names the FUSED site.
    call_dst.expect("d.get(k) body must lower to an Inst::DictGet site (leaf-01 desugar deviation)")
}

/// F1 (T1) part one: the C1 predicate exists and admits the mono_dict
/// smi-site dict-get call shape inside a for-loop body, while rejecting
/// the same Call outside any fused-loop context (fail-closed contract).
#[test]
fn c1_predicate_admits_dict_get_call_in_for_loop_only() {
    let func = lowered_fused_call_fn();
    let snaps = dict_hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps);
    let dst = fused_call_site(&func);
    // In a fused-loop context (the for-head-chain region this function's
    // loop forms): TRUE — this is the whole point of stage 3.
    let ctx = RegionCtx::for_function(&func, &info);
    assert!(
        call_eligible_in_fused_loop(
            &ap_codegen_native::cfg::Inst::Call(dst, vec![dst], dst),
            &ctx,
        ),
        "C1 must admit the mono_dict smi-site dict-get call shape in a fused for-loop"
    );
    // Fail-closed: a bogus/decoy context must NOT admit it.
    let decoy = RegionCtx::default();
    assert!(
        !call_eligible_in_fused_loop(
            &ap_codegen_native::cfg::Inst::Call(dst, vec![dst], dst),
            &decoy,
        ),
        "C1 must stay fail-closed outside a fused-loop context"
    );
}

/// F1 (T1) part two: GIVEN the for-loop over a mono_dict smi site with a
/// dict-get call in the body, WHEN lowered + planned, THEN the typed
/// region forms over the whole loop (head + body blocks are region
/// members — the Call blanket no longer splits the loop).
#[test]
fn fused_forloop_region_forms_over_dict_get_call_body() {
    let func = lowered_fused_call_fn();
    let snaps = dict_hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps);
    let plan = plan_regions(&func, &info);
    // The loop body block is the one carrying the fused dict-get site
    // (Inst::DictGet — the leaf-01 desugar deviation; see fused_call_site).
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::DictGet(..)))
        })
        .expect("call body block");
    assert!(
        plan.regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "stage-3: the for-loop region must form over the dict-get CALL body \
         (regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
    // The head block (OsrPoll + IterNext signature) is a member too: the
    // WHOLE loop is tier-1 covered, not just an arm of it.
    let head_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::IterNext(..)))
        })
        .expect("for-head block");
    assert!(
        plan.regions
            .iter()
            .any(|r| r.blocks.contains(&(head_idx as u32))),
        "stage-3: the for-loop HEAD block must be a region member \
         (regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
}

/// F3 (T4): the C4 kill switch exists on the RegionCtx surface and,
/// given APX_NO_FUSED_FORLOOP=1, forces C1 -> false (revert to the
/// :554 blanket byte-identically — no fused region forms over the call
/// body). Pre-impl RED: neither the flag surface nor the env read
/// exists.
#[test]
fn kill_switch_forces_c1_false_and_reverts_region_formation() {
    // The switch surface: read once at init in jit_hook.rs, surfaced via
    // RegionCtx (no direct env reads in region.rs — C4 contract).
    let forced = fused_forloop_kill_switch_enabled();
    let func = lowered_fused_call_fn();
    let snaps = dict_hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps);
    let ctx = RegionCtx::for_function(&func, &info);
    // Mirror the switch state on the ctx surface: when APX_NO_FUSED_FORLOOP
    // is set the ctx must report the blanket behavior.
    assert_eq!(
        ctx.fused_forloop_enabled, !forced,
        "RegionCtx must surface the APX_NO_FUSED_FORLOOP switch state"
    );
    if forced {
        let dst = fused_call_site(&func);
        assert!(
            !call_eligible_in_fused_loop(
                &ap_codegen_native::cfg::Inst::Call(dst, vec![dst], dst),
                &ctx,
            ),
            "APX_NO_FUSED_FORLOOP=1 must force C1 -> false (blanket revert)"
        );
        let plan = plan_regions(&func, &info);
        let body_idx = func
            .blocks
            .iter()
            .position(|b| {
                b.insts
                    .iter()
                    .any(|i| matches!(i, ap_codegen_native::cfg::Inst::DictGet(..)))
            })
            .expect("call body block");
        assert!(
            !plan
                .regions
                .iter()
                .any(|r| r.blocks.contains(&(body_idx as u32))),
            "kill switch set: no fused region may form over the call body \
             (regions={:?})",
            plan.regions
        );
    }
}
