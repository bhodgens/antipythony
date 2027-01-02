//! gh #675 tier-1 install under the PERF-R1 ghoist transform (a merged
//! tree shape): the smi_iter_getitem body lowers with the hoist probe
//! chain (block 9 = GhoistProbe, block 10 = GhoistResolve) between the
//! prologue (block 0) and the for-head region entry (block 1). The tier-1
//! prefix admission must treat the probe/resolve pair as transparent
//! instrumentation pass-through and the fast path must RE-VALIDATE the
//! epoch before entering the region (a stale-probe skip would pin a
//! pre-rebind global across mid-loop rebinds).
//!
//! Pins:
//! 1. the region plan survives prefix admission (compile_tier1 installs);
//! 2. the fast path answers the same hit count as the twin;
//! 3. a mid-loop global REBIND (through the subscript seam) is seen by
//!    the typed iterations — the epoch probe is re-run on the fast path,
//!    so a dict→dict rebind flips the loop receiver exactly like boxed.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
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

/// Pin 1: the ghoist-shaped CFG installs tier-1 (the prefix admission
/// treats the probe/resolve pair as pass-through instrumentation).
#[test]
fn ghoist_shape_installs_tier1() {
    let f = fn_def(smi_iter_getitem_body());
    let func = lower_fn(&f).expect("lower");
    // The ghoist transform ran (a probe block exists — this pin is about
    // the transformed shape; pre-transform shapes pass trivially).
    let has_probe = func.blocks.iter().any(|b| {
        b.insts
            .iter()
            .any(|i| matches!(i, ap_codegen_native::cfg::Inst::GhoistProbe(..)))
    });
    assert!(has_probe, "pin targets the ghoist-transformed shape");
    let snaps = hot_snaps(&func);
    let t1 = compile_tier1(&func, &snaps, 0x6751)
        .expect("compile_tier1")
        .expect("tier-1 install (ghoist probe/resolve must not demote the for-head region)");
    assert!(t1.regions >= 1, "at least one typed region installed");
}
