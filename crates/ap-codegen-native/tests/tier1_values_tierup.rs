//! gh #259 — the values() tier-up structural pins.
//!
//! ROOT CAUSE (fixed here): `for v in d.values():` lowers its block 0 as
//! LoadLocal(d) + LoadAttr("values") + Call(view) + IterNew(view). The
//! boxed-prefix admission (`region::block_prefix_eligible`) allowed only
//! the D4 dict-init zero-arg Call — so the for-head region was demoted
//! every compile (`compile_tier1` → Ok(None)) and the values harness was
//! permanently DISABLED at tier-up (keys' block 0 is LoadLocal + IterNew
//! and always admitted). The raw values machinery (DictValuesCursor arm,
//! RawSmiStep::SmiVal, TIER1_RAW_VAL_STEPS) was fully wired but
//! dead-coded.
//!
//! PINS (new transitions under the widened prefix admission):
//!   1. the values for-head lowers with a prefix carrying LoadAttr + a
//!      zero-arg Call whose callee is the LoadAttr result,
//!   2. the prefix is ADMITTED (compile_tier1 installs the typed
//!      region — no Ok(None) demotion, no disabled tier-up),
//!   3. fail-closed: a prefix Call whose callee does NOT come from a
//!      same-block LoadAttr / LoadGlobal("dict") (an arg'd call) stays
//!      prefix-ineligible — unknown shapes stay boxed, never drift.
//!
//! Counter-proof + differential coverage vs CPython 3.14: the raw seam's
//! values claim (RawSmiStep::SmiVal / TIER1_RAW_VAL_STEPS) is pinned in
//! tier1_d7_rawcursor.rs::d196_values_claim_no_box_alloc; the 13 values
//! differential shapes ride tests/probe-batteries/t1loop-probes/
//! d7_rawcursor.py (byte-exact under BOXED and adaptive).

use ap_codegen_native::cfg::{lower_fn, Inst};
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::{infer, InferInfo};
use ap_codegen_native::region::{block_prefix_eligible, set_region_snapshots};
use ap_ir::expr::{Arg, BinOp, Expr};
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

/// THE bench values shape: `def workload_values(d):
///     n = 0
///     for v in d.values():
///         n += 1
///     return n` (the /private/tmp/values_harness.py harness pattern).
fn values_loop_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("n".into())], Expr::LitInt(0)),
        Stmt::For(
            Target::Name("v".into()),
            Expr::Call(
                Box::new(Expr::Attribute(
                    Box::new(name("d")),
                    "values".to_string(),
                    0,
                )),
                vec![],
                0,
            ),
            vec![Stmt::AugAssign(
                Target::Name("n".into()),
                BinOp::Add,
                Expr::LitInt(1),
            )],
            vec![],
        ),
        Stmt::Return(Some(name("n"))),
    ]
}

/// Snapshot set for the values shape: the IterNext site Mono(IntI64,
/// IterVal) — the loop-step hotness pair (the ONLY writer is
/// h_iter_next's produced arm).
fn hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|i| match specializable(i) {
            Some(SiteKind::IterNext) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::IntI64, TypeTag::IterVal)),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::Other, TypeTag::Other)),
            },
        })
        .collect()
}

/// Pin 1+2 (gh #259 THE fix): the values for-head lowers with block 0
/// carrying LoadAttr + zero-arg Call(callee = LoadAttr result); the
/// prefix is admitted and compile_tier1 installs a typed region — no
/// Ok(None) demotion, no disabled tier-up.
#[test]
fn values_for_head_prefix_admitted_and_compiles() {
    let f = fn_def(&["d"], values_loop_body());
    let func = lower_fn(&f).expect("the values loop lowers");
    // Block 0 carries the view construction: LoadAttr + zero-arg Call.
    assert!(
        func.blocks[0]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::LoadAttr(_, n, _) if n == "values")),
        "block 0 must carry the d.values() LoadAttr (the gh #259 shape)"
    );
    let attr_dst = func.blocks[0]
        .insts
        .iter()
        .find_map(|i| match i {
            Inst::LoadAttr(_, _, d) => Some(d.0),
            _ => None,
        })
        .expect("LoadAttr dst");
    assert!(
        func.blocks[0]
            .insts
            .iter()
            .any(|i| matches!(i, Inst::Call(c, args, _) if args.is_empty() && c.0 == attr_dst)),
        "block 0 must carry the zero-arg view-mint Call over the LoadAttr dst"
    );
    assert!(
        block_prefix_eligible(&func, &func.blocks[0]),
        "the values prefix block must be ADMITTED (gh #259: it rejected every compile)"
    );
    let snaps = hot_snaps(&func);
    let info: InferInfo = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let t1 = compile_tier1(&func, &snaps, 2591)
        .expect("tier-1 compile must succeed")
        .expect(
            "the values for-head must install a typed region (gh #259: was Ok(None) → disabled)",
        );
    assert!(t1.regions >= 1, "at least one typed region compiled");
    let _ = info;
}

/// Pin 3 (fail-closed): an ARG'D prefix Call (callee from a same-block
/// LoadAttr) stays prefix-INELIGIBLE — the admission admits only the
/// zero-arg view-mint shape. Shapes beyond the re-run proof stay boxed.
#[test]
fn argd_prefix_call_stays_ineligible() {
    let body = vec![Stmt::For(
        Target::Name("v".into()),
        Expr::Call(
            Box::new(Expr::Attribute(Box::new(name("d")), "mk".to_string(), 0)),
            vec![Arg::Pos(Expr::LitInt(1))],
            0,
        ),
        vec![],
        vec![],
    )];
    let f = fn_def(&["d"], body);
    let func = lower_fn(&f).expect("arg'd method call lowers");
    let has_argd_call = func.blocks[0]
        .insts
        .iter()
        .any(|i| matches!(i, Inst::Call(_, args, _) if !args.is_empty()));
    assert!(has_argd_call, "block 0 must carry the arg'd Call shape");
    assert!(
        !block_prefix_eligible(&func, &func.blocks[0]),
        "an arg'd prefix Call must stay prefix-INELIGIBLE (fail-closed)"
    );
}
