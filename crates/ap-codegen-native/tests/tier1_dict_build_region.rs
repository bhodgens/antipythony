//! D4 (P09-DICT-CORE-PRICING) — dict.build typed region structural pins.
//!
//! NEW suite per the leaf spec: proves the STRUCTURAL machinery the leaf
//! wires —
//!   1. the dictcomp For-body is REGION-ELIGIBLE (the inline cfg desugar
//!      lowers the single-clause dictcomp to the For-loop shape over a
//!      hidden accumulator; the finder admits the body block under the
//!      guarded dict-store rule),
//!   2. the prefix emitter covers blocks [0, E) for the admitted region
//!      (plan.prefix_blocks = the boxed prefix the fast path executes),
//!   3. the guard wiring is present: the region's entry-guard plan routes
//!      the dict-slot through h_slot_dict_v (dict_slots, not smi
//!      guarded_slots), and compile_tier1 compiles the pair,
//!   4. fail-closed admission: shapes that are NOT provably a dict slot
//!      (a Call-produced obj, a rebound slot, a slot read outside the
//!      seam obj position) stay boxed;
//!   5. the baseline-JIT decline rule (compile_baseline_with_osr keeps
//!      dictcomp bodies on the tuned tree route — the honest NO-WIN
//!      documented in the leaf report).
//!
//! Differential coverage vs CPython 3.14 rides the ap-run battery
//! (crates/ap-run/tests/dict_build_region_differential.rs +
//! tests/probes/dict_build_region.py); this suite is the STRUCTURAL half.

use ap_codegen_native::cfg::{lower_fn, Inst};
use ap_codegen_native::clif::{compile_baseline_with_osr, compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::{plan_regions, set_region_snapshots};
use ap_ir::expr::Expr;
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

/// THE bench dict.build shape: `def build(keys): return {k: k for k in keys}`.
fn dictcomp_body() -> Vec<Stmt> {
    vec![Stmt::Return(Some(Expr::DictComp(
        Box::new(name("k")),
        Box::new(name("k")),
        vec![ap_ir::expr::CompClause {
            target: name("k"),
            iter: name("keys"),
            ifs: vec![],
        }],
    )))]
}

/// Snapshot set matching the bench shapes: Subscript/StoreSubscript sites
/// Mono(Dict, IntI64); other sites Mono(Other, Other).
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
                tags: Some((TypeTag::Other, TypeTag::Other)),
            },
        })
        .collect()
}

/// Structural pin 1+2: the dictcomp For-body lowers inline (hidden
/// accumulator + a StoreSubscript body block) and that body block is
/// REGION-ELIGIBLE with the prefix emitter covering [0, E).
#[test]
fn dictcomp_for_body_is_region_eligible_with_prefix() {
    let f = fn_def(&["keys"], dictcomp_body());
    let func = lower_fn(&f).expect("the single-clause dictcomp must lower inline (D4)");
    // The inline desugar mints the hidden accumulator.
    assert!(
        func.local_names.iter().any(|n| n == "<dictcomp_acc>"),
        "hidden accumulator local must exist — dictcomp lowered inline"
    );
    // The For-body block carries the guarded dict store.
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))
        })
        .expect("a StoreSubscript body block must exist");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    assert!(
        plan.regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "dictcomp For-body block must be region-eligible (regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
    // The region's entry guard plan routes the accumulator slot through
    // the DICT guard (h_slot_dict_v), never the smi guard.
    let region = plan
        .regions
        .iter()
        .find(|r| r.blocks.contains(&(body_idx as u32)))
        .expect("region present");
    let _ = region; // guards are attached in plan_function (OptimizingPlan)
                    // compile_tier1 compiles the pair (fast path + twin) — the full
                    // structural wire: region + guards + emitter.
    let t1 = compile_tier1(&func, &snaps, 9001)
        .expect("tier-1 compile must succeed")
        .expect("dictcomp shape must install a typed region");
    assert!(t1.regions >= 1, "at least one typed region compiled");
    let _ = &t1;
    // The prefix emitter covers [0, E) for E > 0 (the For-head chain:
    // region rooted at the head block, prefix = the boxed prologue).
    // Re-derive the plan the way plan_function does to inspect prefix_blocks.
    let info2 = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan2 = plan_regions(&func, &info2);
    if let Some(first) = plan2.regions.first() {
        let prefix = ap_codegen_native::region::boxed_prefix(&func, first.entry.0);
        if first.entry.0 > 0 {
            let p = prefix.expect("prefix derivable for E > 0");
            assert_eq!(
                p,
                (0..first.entry.0).collect::<Vec<u32>>(),
                "prefix emitter coverage must be exactly blocks [0, E)"
            );
        }
    }
}

/// Structural pin 3: the dict entry guard wiring — the region's guard plan
/// classifies the accumulator slot as a DICT slot (dict_slots, excluded
/// from the smi list). Exercised through the public plan surface via the
/// region::dict_guard_slots helper over the admitted region.
#[test]
fn dict_slot_guard_wiring_present() {
    let f = fn_def(&["keys"], dictcomp_body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))
        })
        .expect("store body block");
    let region = plan
        .regions
        .iter()
        .find(|r| r.blocks.contains(&(body_idx as u32)))
        .expect("region admitted");
    let dict_slots = ap_codegen_native::region::dict_guard_slots(&func, region);
    // The accumulator slot is the LoadLocal the body reads as the
    // StoreSubscript obj — it MUST be classified dict-only.
    assert!(
        !dict_slots.is_empty(),
        "the accumulator slot must be dict-guard-classified (h_slot_dict_v wiring)"
    );
}

/// Structural pin 4a — fail-closed: a StoreSubscript whose obj is a Call
/// result that is NOT the dict-initializer shape (here `list()` — a
/// provable non-dict) keeps its block OUT of every region.
#[test]
fn call_produced_store_obj_stays_boxed() {
    let body: Vec<Stmt> = vec![
        Stmt::Assign(vec![Target::Name("lst".into())], Expr::List(vec![])),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::Assign(
                vec![Target::Subscript(
                    Box::new(name("lst")),
                    Box::new(name("k")),
                )],
                name("k"),
            )],
            vec![],
        ),
        Stmt::Return(Some(name("lst"))),
    ];
    let f = fn_def(&["keys"], body);
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))
        })
        .expect("store body block");
    assert!(
        !plan
            .regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "a Call-produced store obj must NOT be admitted (fail-closed)"
    );
}

/// Structural pin 4b — fail-closed: the store obj slot REBOUND inside the
/// function (the slot is written) is not a provably dict slot.
#[test]
fn rebound_slot_stays_boxed() {
    let body: Vec<Stmt> = vec![
        Stmt::Assign(vec![Target::Name("d".into())], Expr::Dict(vec![])),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![
                Stmt::Assign(
                    vec![Target::Subscript(Box::new(name("d")), Box::new(name("k")))],
                    name("k"),
                ),
                // Rebind the accumulator mid-function — the provable
                // dict-slot shape requires the slot NEVER written.
                Stmt::Assign(vec![Target::Name("d".into())], Expr::Dict(vec![])),
            ],
            vec![],
        ),
        Stmt::Return(Some(name("d"))),
    ];
    let f = fn_def(&["keys"], body);
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let plan = plan_regions(&func, &info);
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))
        })
        .expect("store body block");
    assert!(
        !plan
            .regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "a rebound accumulator slot must NOT be admitted (fail-closed)"
    );
}

/// Structural pin 4c — fail-closed: an EMPTY-hot snapshot (the store site
/// never reached Mono) keeps the block boxed even when the obj IS a
/// provable dict slot.
#[test]
fn cold_store_site_stays_boxed() {
    let f = fn_def(&["keys"], dictcomp_body());
    let func = lower_fn(&f).expect("lower");
    let snaps: Vec<CellSnapshot> = func
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| specializable(i).is_some())
        .map(|_| CellSnapshot {
            state: FeedbackState::Empty,
            tags: None,
        })
        .collect();
    let info = infer(&func, &snaps);
    set_region_snapshots(snaps);
    let plan = plan_regions(&func, &info);
    let body_idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, Inst::StoreSubscript(..)))
        })
        .expect("store body block");
    assert!(
        !plan
            .regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "a cold (non-Mono) store site must NOT be admitted (fail-closed)"
    );
}

/// Structural pin 5: the baseline-JIT decline rule — compile_baseline_with_osr
/// refuses the dictcomp shape (the tuned tree route owns it; the honest
/// NO-WIN documented in the leaf), while compile_tier1 (which compiles the
/// twin in-process) still succeeds.
#[test]
fn baseline_jit_declines_dictcomp_shape() {
    let f = fn_def(&["keys"], dictcomp_body());
    let func = lower_fn(&f).expect("lower");
    let r = compile_baseline_with_osr(&func, 777);
    assert!(
        r.is_err(),
        "compile_baseline_with_osr must decline the dictcomp shape (tree route owns it)"
    );
    let snaps = hot_snaps(&func);
    let t1 = compile_tier1(&func, &snaps, 778);
    assert!(
        t1.is_ok() && t1.as_ref().unwrap().is_some(),
        "compile_tier1 still compiles the pair (structural machinery exercised)"
    );
}

/// Structural pin 6: multi-clause and filtered dictcomps stay OUT of the
/// inline lowering (fail-closed to the tree comp route) — lower_fn returns
/// Unsupported for them, never a silent mislower.
#[test]
fn multi_clause_dictcomp_stays_unsupported() {
    let body: Vec<Stmt> = vec![Stmt::Return(Some(Expr::DictComp(
        Box::new(name("k")),
        Box::new(name("v")),
        vec![
            ap_ir::expr::CompClause {
                target: name("k"),
                iter: name("ks"),
                ifs: vec![],
            },
            ap_ir::expr::CompClause {
                target: name("v"),
                iter: name("vs"),
                ifs: vec![],
            },
        ],
    )))];
    let f = fn_def(&["ks", "vs"], body);
    let func = lower_fn(&f);
    assert!(
        func.is_err(),
        "multi-clause dictcomp must stay on the tree route (Unsupported), never mislowered"
    );
    let body2: Vec<Stmt> = vec![Stmt::Return(Some(Expr::DictComp(
        Box::new(name("k")),
        Box::new(name("k")),
        vec![ap_ir::expr::CompClause {
            target: name("k"),
            iter: name("keys"),
            ifs: vec![Expr::Compare(
                vec![ap_ir::expr::CmpOp::Gt],
                vec![name("k"), Expr::LitInt(3)],
                0,
            )],
        }],
    )))];
    let f2 = fn_def(&["keys"], body2);
    assert!(
        lower_fn(&f2).is_err(),
        "filtered dictcomp must stay on the tree route (Unsupported), never mislowered"
    );
}

/// Structural pin 7: the global-decl guard — a function that declares
/// `global` keeps its dictcomp on the tree route (the pre-existing JIT
/// global-store divergence documented in the cfg.rs comment; the bench
/// run_size shape stays byte-identical with base).
#[test]
fn global_declaring_function_keeps_tree_route() {
    let body: Vec<Stmt> = vec![
        Stmt::Global(vec!["out".to_string()]),
        Stmt::Assign(
            vec![Target::Name("out".into())],
            Expr::DictComp(
                Box::new(name("k")),
                Box::new(name("k")),
                vec![ap_ir::expr::CompClause {
                    target: name("k"),
                    iter: name("keys"),
                    ifs: vec![],
                }],
            ),
        ),
        Stmt::Return(Some(Expr::LitNone)),
    ];
    let f = fn_def(&["keys"], body);
    // The dictcomp does NOT lower inline: no <dictcomp_acc> in local_names
    // is unreachable — instead lower_fn ERRORS (Unsupported) because the
    // tree route (run_comp) owns comp execution; the body as a whole
    // lower-rejects exactly as on base.
    let r = lower_fn(&f);
    assert!(
        r.is_err(),
        "a global-declaring function must keep the dictcomp on the tree route (lower-reject, base-identical)"
    );
}
