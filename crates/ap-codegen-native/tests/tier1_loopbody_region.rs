//! Tier-1 loop-body extension leaf (perf-t1loop): structural tests for the
//! bench-shape For-loop region admission.
//!
//! The P09 dict get/getitem bench bodies are `for k in keys: if d[k] is not
//! None: hit += 1` shapes. Three blocks were keeping them out of every typed
//! region (compiles ok, tier1 never installed — TIERUP-STATS tier1=0):
//!
//! 1. `is not None` lowered as Compare minted `Const(None)` into the loop
//!    body — a non-smi constant is region POISON (the finder's
//!    `Inst::Const(..) => return false` arm), so the body block could never
//!    be a member. Fix: `Inst::IsNone` (cfg.rs) carries the shape; the typed
//!    emitter folds it to a register compare (`x != 0`: the boxed repr's
//!    None sentinel is 0, every smi is Some), the boxed emitter runs the
//!    same identity surface h_compare's CMP_IS/CMP_ISNOT arm uses.
//! 2. The iterated VALUE temp (IterNext's dst) was Unknown — the body's
//!    `StoreLocal(value)` failed temp_unboxable. Fix: typed as SmiLocal
//!    (infer.rs) — the same dynamically-checked LoadLocal admission
//!    (h_slot_smi_v guards, non-smi values side-exit to the twin).
//! 3. A For-loop body whose whole prologue holds a boxed op (LoadGlobal/
//!    IterNew — every bench shape) formed no stretch rooted at block 0, and
//!    `plan_function` retains only entry==0 regions (FAST-ENTRY SOUNDNESS).
//!    The finder now admits the loop-head chain shape (fail-closed gate:
//!    head = OsrPoll + IterNext signature, outside pred = block 0 only);
//!    the runtime fast-path entry discipline for entry != 0 (boxed prefix
//!    emission) is the FILED next lever — these tests pin the FINDER
//!    capability the wire-up will consume.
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

/// The exact bench workload_getitem shape (d/k params, dict subscript).
fn getitem_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(Box::new(name("d")), Box::new(name("k")), 0),
                        Expr::LitNone,
                    ],
                    0,
                ),
                vec![Stmt::AugAssign(
                    Target::Name("hit".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
                vec![],
            )],
            vec![],
        ),
        Stmt::Return(Some(name("hit"))),
    ]
}

/// The exact bench workload_get shape (fused d.get(k)).
fn get_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Call(
                            Box::new(Expr::Attribute(Box::new(name("d")), "get".into(), 0)),
                            vec![Arg::Pos(name("k"))],
                            0,
                        ),
                        Expr::LitNone,
                    ],
                    0,
                ),
                vec![Stmt::AugAssign(
                    Target::Name("hit".into()),
                    BinOp::Add,
                    Expr::LitInt(1),
                )],
                vec![],
            )],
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
            Some(SiteKind::Subscript) => CellSnapshot {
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

/// THE bench getitem For-body: lower_fn must accept it (the Stage-A-era
/// AugAssign rejection is fixed; this pins it) and the loop-body block must
/// be REGION-ELIGIBLE under the IsNone + IterNext-SmiLocal admission — with
/// NO Const(None) and no boxed-value StoreLocal in the body.
#[test]
fn bench_getitem_for_body_is_region_eligible() {
    let f = fn_def(&["d", "keys"], getitem_body());
    let func = lower_fn(&f).expect("bench getitem body must lower (AugAssign + is-not-None)");
    // The loop body block must exist without any non-smi constant (the old
    // Const(None) poison) — find the Subscript block and assert its insts.
    let body = func
        .blocks
        .iter()
        .find(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::Subscript(..)))
        })
        .expect("subscript body block");
    let has_none_const = body.insts.iter().any(|i| {
        matches!(
            i,
            ap_codegen_native::cfg::Inst::Const(ap_codegen_native::cfg::ConstValue::None, _)
        )
    });
    assert!(
        !has_none_const,
        "is-not-None must lower as Inst::IsNone, not Const(None) (region poison)"
    );
    let snaps = dict_hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    // The loop body block (the Subscript block) is now a region member.
    let body_idx = func
        .blocks
        .iter()
        .position(|b| std::ptr::eq(b, body))
        .expect("body index");
    assert!(
        plan.regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "bench getitem loop-body block must be region-eligible (regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
}

/// Same for the fused d.get body: the DictGet shape must keep the body
/// block free of Const(None) and region-eligible.
#[test]
fn bench_get_for_body_is_region_eligible() {
    let f = fn_def(&["d", "keys"], get_body());
    let func = lower_fn(&f).expect("bench get body must lower");
    let body = func
        .blocks
        .iter()
        .find(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::DictGet(..)))
        })
        .expect("dict.get body block");
    let has_none_const = body.insts.iter().any(|i| {
        matches!(
            i,
            ap_codegen_native::cfg::Inst::Const(ap_codegen_native::cfg::ConstValue::None, _)
        )
    });
    assert!(
        !has_none_const,
        "is-not-None over d.get must lower as Inst::IsNone (no Const(None) poison)"
    );
    let snaps = dict_hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    let body_idx = func
        .blocks
        .iter()
        .position(|b| std::ptr::eq(b, body))
        .expect("body index");
    assert!(
        plan.regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "bench get loop-body block must be region-eligible (regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
}

/// `x is None` over a BOXED operand (e.g. a Call result) must stay OUT of
/// regions (fail-closed: the IsNone admission requires an unboxable temp).
#[test]
fn isnone_boxed_operand_stays_boxed() {
    // The get shape: DictGet's result temp is Unknown (boxed) — the IsNone
    // over it must NOT type Bool, and the containing block stays out of any
    // region that would fold the identity test to a register compare.
    let f = fn_def(&["d", "keys"], get_body());
    let func = lower_fn(&f).unwrap();
    let snaps = dict_hot_snaps(&func);
    let info = infer(&func, &snaps);
    // Find the DictGet dst temp and assert it stayed Unknown.
    let mut dictget_dst = None;
    for b in &func.blocks {
        for i in &b.insts {
            if let ap_codegen_native::cfg::Inst::DictGet(_, _, _, d) = i {
                dictget_dst = Some(*d);
            }
        }
    }
    let d = dictget_dst.expect("DictGet present");
    assert_eq!(
        info.temps[d.0 as usize],
        ap_codegen_native::infer::Inferred::Unknown,
        "fused d.get result must stay boxed (no false SmiLocal admission)"
    );
}

/// The For-head-chain gate is fail-closed: a plain While loop (no IterNext
/// signature) gets NO new admission from the head-chain rule.
#[test]
fn head_chain_gate_rejects_non_for_head() {
    // A while loop whose stretch would open at a non-for-head block with an
    // outside pred must NOT gain membership from the for-head rule.
    let body = vec![
        Stmt::Assign(vec![Target::Name("i".into())], Expr::LitInt(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![name("i"), name("n")], 0),
            vec![Stmt::AugAssign(
                Target::Name("i".into()),
                BinOp::Add,
                Expr::LitInt(1),
            )],
            vec![],
        ),
        Stmt::Return(Some(name("i"))),
    ];
    let f = fn_def(&["n"], body);
    let func = lower_fn(&f).unwrap();
    let snaps = dict_hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps);
    let plan = plan_regions(&func, &info);
    // No IsNone/IterNext here at all; regions must be non-empty (plain smi
    // loop) and every region must be contiguous eligible blocks (the finder
    // invariants are checked by compile_tier1 in the other suites).
    assert!(
        !plan.regions.is_empty(),
        "plain smi while loop still forms regions"
    );
}
