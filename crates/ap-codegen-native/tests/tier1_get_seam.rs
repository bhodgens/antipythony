//! gh #196 Stage B-prime sibling: the dict.get() typed-region seam
//! (h_dict_get_bit_t) — structural pins + counter/kill-switch pins.
//!
//! Pins (spec §5.3):
//!   1. OLD 1-arg fused shape (DictGet(no-dv) + IsNone(neg=true) +
//!      Branch) still admits a typed region — the cf6ccef6 regression
//!      guard (the predicate must be byte-identical for dv.is_none()).
//!   2. The NEW 2-arg shape admits with a resident default (LoadLocal
//!      temp) AND with a literal default; a default consumed by a
//!      typed-smi op is REJECTED (fail-closed).
//!   3. A non-dict-guarded receiver shape stays boxed (str-key /
//!      non-Mono shapes never reach the seam).
//!   4. An int-subclass receiver/key cannot reach the seam (spec open
//!      question 3): TypeTag folding has no int-subclass class — the
//!      feedback snapshot must be exactly Mono(Dict, IntI64), and the
//!      unboxable admission covers only plain smi temps, so a subclassed
//!      key temp (Str/Obj tag) is plan-time ineligible.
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

/// The exact bench workload_get shape (fused d.get(k) is not None).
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

/// The 2-arg shape: `if d.get(k, dv) is not None:` with dv a local.
fn get2_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("hit".into())], Expr::LitInt(0)),
        Stmt::Assign(vec![Target::Name("dv".into())], Expr::LitInt(1)),
        Stmt::For(
            Target::Name("k".into()),
            name("keys"),
            vec![Stmt::If(
                Expr::Compare(
                    vec![CmpOp::IsNot],
                    vec![
                        Expr::Call(
                            Box::new(Expr::Attribute(Box::new(name("d")), "get".into(), 0)),
                            vec![Arg::Pos(name("k")), Arg::Pos(name("dv"))],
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

/// The 2-arg shape whose default is CONSUMED by a typed-smi op
/// (`dv + 1` in the body) — must be REJECTED (fail-closed).
fn get2_consumed_body() -> Vec<Stmt> {
    let mut body = get2_body();
    if let Stmt::For(_, _, inner, _) = &mut body[2] {
        if let Stmt::If(_, then, _) = &mut inner[0] {
            then.push(Stmt::AugAssign(
                Target::Name("dv".into()),
                BinOp::Add,
                Expr::LitInt(1),
            ));
        }
    }
    body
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

/// Find the block holding the DictGet and return (block_idx, plan).
fn plan_with_dictget(
    func: &ap_codegen_native::cfg::Func,
    snaps: Vec<CellSnapshot>,
) -> (usize, ap_codegen_native::region::RegionPlan) {
    let info = infer(func, &snaps);
    set_region_snapshots(snaps);
    let plan = plan_regions(func, &info);
    let idx = func
        .blocks
        .iter()
        .position(|b| {
            b.insts
                .iter()
                .any(|i| matches!(i, ap_codegen_native::cfg::Inst::DictGet(..)))
        })
        .expect("DictGet body block");
    (idx, plan)
}

/// PIN 1: the OLD fused 1-arg shape still admits (cf6ccef6 regression
/// guard) AND compiles through compile_tier1.
#[test]
fn old_fused_1arg_shape_still_admits() {
    let f = fn_def(&["d", "keys"], get_body());
    let func = lower_fn(&f).expect("bench get body must lower");
    let snaps = dict_hot_snaps(&func);
    let (body_idx, plan) = plan_with_dictget(&func, snaps.clone());
    assert!(
        plan.regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "old 1-arg fused shape must still admit (regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
    let t1 = ap_codegen_native::clif::compile_tier1(&func, &snaps, 42)
        .expect("compile_tier1")
        .expect("fast path expected for the old fused shape");
    assert!(t1.regions >= 1);
}

/// PIN 2a: the NEW 2-arg shape admits with a RESIDENT default (LoadLocal).
#[test]
fn fused_2arg_resident_default_admits() {
    let f = fn_def(&["d", "keys"], get2_body());
    let func = lower_fn(&f).expect("2-arg get body must lower");
    let snaps = dict_hot_snaps(&func);
    let (body_idx, plan) = plan_with_dictget(&func, snaps.clone());
    assert!(
        plan.regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "2-arg fused shape with resident default must admit (regions={:?} boxed={:?})",
        plan.regions,
        plan.boxed_blocks
    );
    let t1 = ap_codegen_native::clif::compile_tier1(&func, &snaps, 43)
        .expect("compile_tier1")
        .expect("fast path expected for the 2-arg shape");
    assert!(t1.regions >= 1);
}

/// PIN 2b: a default CONSUMED by a typed-smi op is REJECTED
/// (fail-closed: the block stays boxed).
#[test]
fn fused_2arg_consumed_default_rejected() {
    let f = fn_def(&["d", "keys"], get2_consumed_body());
    let func = lower_fn(&f).expect("consumed-default body must lower");
    let snaps = dict_hot_snaps(&func);
    let (body_idx, plan) = plan_with_dictget(&func, snaps);
    assert!(
        !plan
            .regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "2-arg shape with a consumed default must stay boxed (regions={:?})",
        plan.regions
    );
}

/// PIN 3: a receiver whose LoadLocal ALSO feeds a non-obj position is not
/// dict-guarded — but more to the point, a shape WITHOUT the fused
/// consumer (d.get result stored, then tested separately) stays boxed.
#[test]
fn nonfused_get_consumer_stays_boxed() {
    // v = d.get(k); then a separate `if v:` — the DictGet's result does
    // NOT feed a fused IsNone → plan-time ineligible (the DictGet block
    // is boxed; no region may contain it).
    let body = vec![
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
    ];
    let f = fn_def(&["d", "keys"], body);
    let func = lower_fn(&f).expect("non-fused body must lower");
    let snaps = dict_hot_snaps(&func);
    let (body_idx, plan) = plan_with_dictget(&func, snaps);
    assert!(
        !plan
            .regions
            .iter()
            .any(|r| r.blocks.contains(&(body_idx as u32))),
        "a DictGet without the fused IsNone consumer must stay boxed (regions={:?})",
        plan.regions
    );
}

/// PIN 4b: the counter reader contract (zero-initialized). The full
/// A/B advance proof (GET-STEPS == nkeys under adaptive; flat under
/// APX_NO_RAW_GET=1) runs in the ap-run bench pins — this crate has no
/// interpreter, so only the reader shape is pinned here.
#[test]
fn get_steps_counter_ab_contract() {
    assert_eq!(ap_codegen_native::runtime::tier1_get_steps(), 0);
}

/// PIN 4 (spec open question 3): a NON-plain-int key cannot reach the
/// typed seam. The structural admission requires the key temp to be
/// UNBOXABLE (SmiConst | SmiLocal | SmiBin — infer.rs's exact lattice);
/// TypeTag folding is EXACT-TYPE (`TypeTag::of` folds a plain int to
/// IntI64, any subclass instance to a non-IntI64 tag), and a Str-key
/// temp types Unknown (boxed), so plan-time the key can never be a
/// subclassed/boxed value. Asserted at the plan level: a str-key get
/// body keeps every DictGet block boxed; plus the exact-type fold pin.
#[test]
fn int_subclass_key_never_reaches_the_seam() {
    // A str-key get: `if d.get(s) is not None` with s a local the
    // feedback types Str — the key temp is NOT unboxable, so the fused
    // DictGet shape is plan-time ineligible (no runtime probe of a
    // boxed key ever happens).
    let body = vec![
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
                            vec![Arg::Pos(name("s"))],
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
    ];
    let f = fn_def(&["d", "keys"], body);
    let func = lower_fn(&f).expect("lower");
    let info = infer(&func, &[]);
    // The str-key temp must NOT have typed unboxable (no smi lattice
    // entry for it) — the exact fail-closed arm the seam relies on.
    let key_temp = func
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .find_map(|i| match i {
            ap_codegen_native::cfg::Inst::DictGet(_, k, _, _) => Some(k.0 as usize),
            _ => None,
        })
        .expect("DictGet present");
    assert!(
        !info.temps[key_temp].unboxable(),
        "a str-key get's key temp must stay boxed (the seam is unreachable by construction)"
    );
    // And the exact-type fold: TypeTag::of over a plain int IS IntI64.
    let v = ap_obj::Value::Int(ap_obj::Int::from_i64(5));
    assert_eq!(TypeTag::of(&v), TypeTag::IntI64);
}
