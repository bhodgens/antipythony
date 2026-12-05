//! Scratch probe 4 (Stage B leaf): admit the back-edge COND re-eval into
//! the region finder's tolerance — verify the shrunk-but-real loop region
//! compiles. Deleted after the leaf lands.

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

#[test]
fn scratch_loop_body_region() {
    let body = vec![
        Stmt::Assign(vec![Target::Name("total".into())], Expr::LitInt(0)),
        Stmt::Assign(vec![Target::Name("i".into())], Expr::LitInt(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![name("i"), name("n")], 0),
            vec![
                Stmt::AugAssign(
                    Target::Name("total".into()),
                    BinOp::Add,
                    Expr::Subscript(Box::new(name("d")), Box::new(name("i")), 0),
                ),
                Stmt::AugAssign(Target::Name("i".into()), BinOp::Add, Expr::LitInt(1)),
            ],
            vec![],
        ),
        Stmt::Return(Some(name("total"))),
    ];
    let f = fn_def(&["d", "n"], body);
    let func = lower_fn(&f).expect("lower");
    let snaps: Vec<CellSnapshot> = func
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| match specializable(i) {
            Some(SiteKind::Subscript) => hot_snap(TypeTag::Dict),
            _ => hot_snap(TypeTag::IntI64),
        })
        .collect();
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    println!("== regions = {:?}", plan.regions);
    println!("== boxed = {:?}", plan.boxed_blocks);
    // The loop BODY (block 2) must be a region member now.
    assert!(
        plan.regions.iter().any(|r| r.blocks.contains(&2)),
        "loop body block 2 must be a region member"
    );
    let t1 = compile_tier1(&func, &snaps, 42)
        .expect("compile_tier1")
        .expect("fast path expected");
    assert!(t1.regions >= 1);
    println!("== tier1 compiled, regions={}", t1.regions);
}
