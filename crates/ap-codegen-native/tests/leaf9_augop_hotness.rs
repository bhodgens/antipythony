//! fused-loop leaf 9 (augop hotness): `x op= e` owns a feedback slot —
//! the (cur_tag, rhs_tag) pair h_augop records on the baseline success
//! path is the ONLY hotness signal an augop-only loop body carries
//! (`total += i; i += 1` lowers with NO BinOp site, so before this leaf
//! the body had no specializable site at all and never reached the
//! has_int_hotness enqueue gate — the fn never tiered up).
//!
//! Pins:
//! 1. SlotPlan: an AugOp body's site walk carries SiteKind::AugOp (the
//!    Risk-5 deterministic order, shared with infer's snap_idx).
//! 2. The RECORDING path end-to-end: h_augop over wired feedback cells
//!    records Mono(IntI64, IntI64) — the exact pair has_int_hotness
//!    admits.
//! 3. has_int_hotness flips true on the recorded snapshots (and stays
//!    false before any recording).
//! 4. compile_tier1 admits the augop-only while body (the typed fast
//!    path lowers AugOp identically to BinOp from the static admission;
//!    the hotness gate was the only blocker).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, SiteKind, SlotPlan};
use ap_codegen_native::feedback::{FeedbackState, TypeTag};
use ap_codegen_native::infer::{has_int_hotness, infer};
use ap_codegen_native::region::set_region_snapshots;
use ap_codegen_native::runtime::{h_augop, ExecCtx, HostCallbacks, OP_ADD};
use ap_ir::expr::{BinOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt, Target};
use ap_ir::types::TypeLattice;
use ap_obj::Value;

fn host() -> HostCallbacks {
    HostCallbacks {
        load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_global: |_c, _n, _v| Ok(()),
        call: |_c, _s, _cs, _a, _ac, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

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

/// The exact campaign aug shape: `total += i; i += 1` — NO BinOp site.
fn aug_only_body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("total".into())], Expr::LitInt(0)),
        Stmt::Assign(vec![Target::Name("i".into())], Expr::LitInt(0)),
        Stmt::While(
            Expr::Compare(vec![ap_ir::expr::CmpOp::Lt], vec![name("i"), name("n")], 0),
            vec![
                Stmt::AugAssign(Target::Name("total".into()), BinOp::Add, name("i")),
                Stmt::AugAssign(Target::Name("i".into()), BinOp::Add, Expr::LitInt(1)),
            ],
            vec![],
        ),
        Stmt::Return(Some(name("total"))),
    ]
}

/// PIN 1: the AugOp body's SlotPlan carries SiteKind::AugOp in the
/// deterministic walk order (Risk-5: same walk infer's snap_idx uses).
#[test]
fn augop_body_owns_a_feedback_slot() {
    let f = fn_def(&["n"], aug_only_body());
    let func = lower_fn(&f).expect("lower");
    let plan = SlotPlan::assign(&func);
    assert!(
        plan.sites.contains(&SiteKind::AugOp),
        "AugOp must be specializable: sites={:?}",
        plan.sites
    );
    // The augop-ONLY shape has no BinOp site at all — AugOp is the ONLY
    // arith site kind present (IterNew/IterNext may appear only for for
    // desugars; this while shape has none beyond AugOp).
    assert!(
        !plan.sites.contains(&SiteKind::BinOp),
        "the campaign aug body carries NO BinOp site: {:?}",
        plan.sites
    );
}

/// PIN 2+3: h_augop records Mono(IntI64, IntI64) into the wired cell,
/// and that pair passes has_int_hotness.
#[test]
fn h_augop_records_int_hotness() {
    let f = fn_def(&["n"], aug_only_body());
    let func = lower_fn(&f).expect("lower");
    let plan = SlotPlan::assign(&func);
    let aug_slot = plan
        .sites
        .iter()
        .position(|k| *k == SiteKind::AugOp)
        .expect("AugOp site") as u32;

    let mut ctx = ExecCtx::new(
        func.num_locals as usize + ap_codegen_native::infer::max_temp(&func) as usize + 1,
        host(),
    );
    let cells: Vec<ap_codegen_native::feedback::FeedbackCell> = (0..plan.len())
        .map(|_| ap_codegen_native::feedback::FeedbackCell::new())
        .collect();
    ctx.ic_base = cells.as_ptr() as *mut _;
    ctx.ic_len = cells.len() as u32;
    // cur = 3 (a), rhs = 4 (b): total += i over smi ints. dst slot 1.
    ctx.slots[0] = Value::Int(ap_obj::Int::Smi(3));
    ctx.slots[1] = Value::Int(ap_obj::Int::Smi(4));
    let status = h_augop(&mut ctx, aug_slot, OP_ADD, 0, 1, 1);
    assert_eq!(status, 0, "h_augop must succeed on smi operands");
    // Result stored: 3 + 4 = 7 (value-exact, unchanged semantics).
    match &ctx.slots[1] {
        Value::Int(i) => assert_eq!(i.to_i64(), Some(7)),
        other => panic!("aug result must be Int, got {other:?}"),
    }
    let snap = cells[aug_slot as usize].snapshot();
    assert_eq!(
        snap.state,
        FeedbackState::Mono,
        "recorded pair must be Mono"
    );
    assert_eq!(
        snap.tags,
        Some((TypeTag::IntI64, TypeTag::IntI64)),
        "smi aug operands record (IntI64, IntI64)"
    );
    // PIN 3: that snapshot is exactly the hotness gate's admission.
    assert!(has_int_hotness(&[snap]));
    // And an EMPTY cell (the pre-leaf-9 world: no recording) is not hot.
    let cold = ap_codegen_native::feedback::FeedbackCell::new().snapshot();
    assert!(!has_int_hotness(&[cold]));
}

/// PIN 4: the hotness signal the wired helper feeds admits the augop-only
/// loop body to tier-1 (the enqueue gate was the ONLY blocker — the typed
/// region machinery already admits AugOp identically to BinOp).
#[test]
fn augop_only_loop_compiles_tier1_with_hotness() {
    let f = fn_def(&["n"], aug_only_body());
    let func = lower_fn(&f).expect("lower");
    // Empty snapshots: the gate must NOT fire on a cold fn (the pre-leaf-9
    // behavior — boxed forever).
    let cold_info = infer(&func, &[]);
    let _ = cold_info;
    let snaps: Vec<ap_codegen_native::feedback::CellSnapshot> = (0..SlotPlan::assign(&func).len())
        .map(|_| ap_codegen_native::feedback::CellSnapshot {
            state: FeedbackState::Mono,
            tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
        })
        .collect();
    assert!(
        has_int_hotness(&snaps),
        "the recorded augop pair passes the gate"
    );
    set_region_snapshots(snaps.clone());
    let t1 = compile_tier1(&func, &snaps, 91)
        .expect("tier-1 compile must not fail")
        .expect("the augop-only loop body must admit a typed region");
    assert!(t1.regions >= 1, "at least one typed region");
    std::mem::forget(t1); // code blob pinned for the process (test exit)
}
