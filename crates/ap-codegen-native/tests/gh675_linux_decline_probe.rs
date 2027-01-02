//! gh #675 linux-decline probe: dump the full region plan + per-block
//! eligibility for the smi_iter_getitem_body shape. Diagnostic surface
//! for the linux-only tier1 decline (darwin green, linux CI reported
//! "no typed regions (blocks=11 regions=0 boxed=[b0:non-smi constant,
//! b8:non-smi constant, b10:mixed eligibility])").
//!
//! ROOT CAUSE (gh #675, post-diagnosis): NOT a platform gate and NOT a
//! foreign-thread plan — the branch was built from a main WITHOUT the
//! PERF-R1 ghoist transform, and CI tests the PR MERGE. Merged with
//! main (5e57145b7 perf(aot) PERF-R1), cfg::lower_fn unconditionally
//! runs apply_ghoist (kill switch APX_NO_GHOIST, default ON): the
//! in-loop `_DICT` LoadGlobal hoists into probe block 9 (GhoistProbe,
//! Branch fast-edge into the for-head) + resolve block 10 (GhoistResolve
//! → Goto head) — hence blocks=11 vs the untransformed 9, with the
//! region entry's outside preds {9, 10} both >= E=1, demoting the
//! for-head region on BOTH platforms (any tree with the transform).
//!
//! Cross-platform pin: the plan must have the head+body region AND the
//! tier-1 install must survive the prefix admission (the probe/resolve
//! pair is instrumentation pass-through; the emitter re-validates the
//! epoch in the entry guard chain — see clif.rs ghoist_entry_probe_block).

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Stmt, Target};
use ap_ir::types::TypeLattice;

fn smi_iter_getitem_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("k".into()),
            Expr::Name("_KEYS".to_string()),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Subscript(
                            Box::new(Expr::Name("_DICT".to_string())),
                            Box::new(Expr::Name("k".to_string())),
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
        Stmt::Return(Some(Expr::Name("hit".to_string()))),
    ]
}

fn fn_def(body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: "workload".to_string(),
        params: vec![],
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    }
}

fn hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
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
                tags: Some((TypeTag::Dict, TypeTag::Other)),
            },
        })
        .collect()
}

#[test]
fn probe_smi_iter_getitem_plan() {
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    println!("=== blocks: {} ===", func.blocks.len());
    for (bi, b) in func.blocks.iter().enumerate() {
        println!("block {bi}:");
        for i in &b.insts {
            println!("  {i:?}");
        }
        println!("  term: {:?}", b.term);
    }
    println!("=== regions: {:?} ===", plan.regions);
    println!("=== boxed: {:?} ===", plan.boxed_blocks);
    // The cross-platform pin: the plan must carry the fused head+body
    // region (head = the IterNext block, body = the Subscript block).
    let head_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::IterNext(..)))
        })
        .expect("for-head block");
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::Subscript(..)))
        })
        .expect("subscript body block");
    let head_in = plan
        .regions
        .iter()
        .any(|r| r.blocks.contains(&(head_idx as u32)));
    let body_in = plan
        .regions
        .iter()
        .any(|r| r.blocks.contains(&(body_idx as u32)));
    assert!(
        head_in && body_in,
        "smi-iter getitem body must classify typed on EVERY platform \
         (head_in={head_in} body_in={body_in} regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
    // And the full tier-1 install must follow (the prefix admission keeps
    // the region — compile_tier1 must not decline).
    let t1 = compile_tier1(&func, &snaps, 0x6750)
        .expect("compile_tier1")
        .expect("tier-1 install (region plan must survive prefix admission)");
    assert!(t1.regions >= 1, "at least one typed region installed");
}
