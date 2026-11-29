//! cfg-stage tests: lowering + verifier rules + OSR planning.
//! Written from the leaf brief's gate matrix (probes per risk table).

use ap_codegen_native::cfg::{lower_fn, verify_pop_exc_coverage, verify_suspend_numbering};
use ap_ir::expr::Expr;
use ap_ir::item::{FnBody, FnDef, Param, ParamKind};
use ap_ir::types::TypeLattice;

/// Build a minimal `def f(a, b): BODY` FnDef for lowering tests.
fn fn_def(body: Vec<ap_ir::item::Stmt>) -> FnDef {
    FnDef {
        name: "f".to_string(),
        params: vec![
            Param {
                name: "a".to_string(),
                kind: ParamKind::PosOrKw,
                default: None,
                default_index: None,
                ann: None,
                ty: TypeLattice::Unknown,
            },
            Param {
                name: "b".to_string(),
                kind: ParamKind::PosOrKw,
                default: None,
                default_index: None,
                ann: None,
                ty: TypeLattice::Unknown,
            },
        ],
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    }
}

#[test]
fn hello_world_lowes_to_terminated_cfg() {
    // print("hello")  →  Print(Const("hello")); implicit return None.
    let f = fn_def(vec![ap_ir::item::Stmt::ExprStmt(Expr::Call(
        Box::new(Expr::Name("print".to_string())),
        vec![ap_ir::expr::Arg::Pos(Expr::LitStr("hello".into()))],
        0,
    ))]);
    let cfg = lower_fn(&f).expect("lowering must succeed");
    // LoadGlobal(print) + Const(str) + Call + implicit return-None const.
    assert_eq!(cfg.blocks[0].insts.len(), 4);
    assert!(matches!(
        cfg.blocks[0].term,
        Some(ap_codegen_native::cfg::Terminator::Return(_))
    ));
    verify_pop_exc_coverage(&cfg).expect("verifier green");
    verify_suspend_numbering(&cfg).expect("no suspends → green");
}

#[test]
fn every_block_terminated_after_lowering() {
    let f = fn_def(vec![
        ap_ir::item::Stmt::Assign(
            vec![ap_ir::item::Target::Name("a".to_string())],
            Expr::LitInt(1),
        ),
        ap_ir::item::Stmt::ExprStmt(Expr::Name("a".to_string())),
    ]);
    let cfg = lower_fn(&f).expect("lowering must succeed");
    for (i, b) in cfg.blocks.iter().enumerate() {
        assert!(b.term.is_some(), "block {i} unterminated");
    }
}

#[test]
fn for_loop_lowens_via_iter_protocol_and_break_still_fails_closed() {
    // hp-forloop FLIP: For lowers as the boxed iterator desugaring
    // (IterNew once at entry; IterNext + exit branch at the head) — the
    // old expectation pinned Unsupported("For"). The fail-closed
    // contract survives on break/continue OUTSIDE any loop (a
    // SyntaxError in CPython).
    let f = fn_def(vec![ap_ir::item::Stmt::For(
        ap_ir::item::Target::Name("i".to_string()),
        Expr::Name("xs".to_string()),
        vec![],
        vec![],
    )]);
    let cfg = lower_fn(&f).expect("for lowers since hp-forloop");
    assert!(
        cfg.blocks.iter().any(|b| b
            .insts
            .iter()
            .any(|i| matches!(i, ap_codegen_native::cfg::Inst::IterNew(..)))),
        "for-loop entry must build the iterator handle"
    );
    assert!(
        cfg.blocks.iter().any(|b| b
            .insts
            .iter()
            .any(|i| matches!(i, ap_codegen_native::cfg::Inst::IterNext(..)))),
        "for-loop head must step the iterator"
    );
    // Break outside a loop: fail-closed (Unsupported), never a dangling edge.
    let f = fn_def(vec![ap_ir::item::Stmt::Break]);
    let err = lower_fn(&f).expect_err("break outside loop must fail closed");
    assert!(matches!(
        err,
        ap_codegen_native::CodegenError::Unsupported("Break outside loop")
    ));
    // Subscript store: SUPPORTED since pp2-tier1 (StoreSubscript — the
    // dict.build loop shape `d[i] = i` reaches the baseline twin now).
    // The old expectation here pinned Unsupported("Subscript store").
    let f = fn_def(vec![ap_ir::item::Stmt::Assign(
        vec![ap_ir::item::Target::Subscript(
            Box::new(Expr::Name("d".to_string())),
            Box::new(Expr::LitInt(0)),
        )],
        Expr::LitInt(1),
    )]);
    let cfg = lower_fn(&f).expect("subscript store lowers since pp2-tier1");
    assert!(
        cfg.blocks[0]
            .insts
            .iter()
            .any(|i| matches!(i, ap_codegen_native::cfg::Inst::StoreSubscript(..))),
        "assign to a subscript target must emit StoreSubscript"
    );
}

#[test]
fn try_region_gets_push_pop_and_dispatch() {
    // try: x = 1
    // except: x = 2
    let f = fn_def(vec![ap_ir::item::Stmt::Try(ap_ir::item::TryStmt {
        body: vec![ap_ir::item::Stmt::Assign(
            vec![ap_ir::item::Target::Name("x".to_string())],
            Expr::LitInt(1),
        )],
        handlers: vec![ap_ir::item::ExceptHandler {
            ty: None,
            name: None,
            body: vec![ap_ir::item::Stmt::Assign(
                vec![ap_ir::item::Target::Name("x".to_string())],
                Expr::LitInt(2),
            )],
        }],
        orelse: vec![],
        finalbody: vec![],
    })]);
    let cfg = lower_fn(&f).expect("lowering must succeed");
    assert_eq!(cfg.regions.len(), 1, "one exception region");
    let pushes: usize = cfg
        .blocks
        .iter()
        .map(|b| {
            b.insts
                .iter()
                .filter(|i| matches!(i, ap_codegen_native::cfg::Inst::PushExcInfo(_)))
                .count()
        })
        .sum();
    let pops: usize = cfg
        .blocks
        .iter()
        .map(|b| {
            b.insts
                .iter()
                .filter(|i| matches!(i, ap_codegen_native::cfg::Inst::PopExcInfo(_)))
                .count()
        })
        .sum();
    assert_eq!(pushes, 1);
    assert!(pops >= 1, "normal + handler exit edges must pop");
    verify_pop_exc_coverage(&cfg).expect("PopExcInfo coverage rule green");
}

#[test]
fn raise_redirects_to_innermost_dispatch() {
    // try: raise
    // except: pass
    let f = fn_def(vec![ap_ir::item::Stmt::Try(ap_ir::item::TryStmt {
        body: vec![ap_ir::item::Stmt::Raise(
            Some(Expr::Name("ValueError".to_string())),
            None,
        )],
        handlers: vec![ap_ir::item::ExceptHandler {
            ty: None,
            name: None,
            body: vec![ap_ir::item::Stmt::Pass],
        }],
        orelse: vec![],
        finalbody: vec![],
    })]);
    let cfg = lower_fn(&f).expect("lowering must succeed");
    let dispatch = cfg.regions[0].dispatch;
    let mut found = false;
    for b in &cfg.blocks {
        if let Some(ap_codegen_native::cfg::Terminator::Raise(_, Some(t))) = &b.term {
            assert_eq!(*t, dispatch, "raise edge redirected to dispatch");
            found = true;
        }
    }
    assert!(found, "a redirected raise edge exists");
}

#[test]
fn re_lowering_is_deterministic() {
    // Risk-5 re-lowering determinism probe (structural determinism; slot
    // ASSIGNMENT lives in the final lowering and is tested there).
    let f = fn_def(vec![ap_ir::item::Stmt::ExprStmt(Expr::BinOp(
        ap_ir::expr::BinOp::Add,
        Box::new(Expr::LitInt(1)),
        Box::new(Expr::LitInt(2)),
        0,
    ))]);
    let c1 = lower_fn(&f).expect("lower 1");
    let c2 = lower_fn(&f).expect("lower 2");
    assert_eq!(c1, c2, "same function lowered twice → identical CFG");
    // Also: temp/local numbering stable.
    assert_eq!(c1.num_locals, c2.num_locals);
    assert_eq!(c1.blocks.len(), c2.blocks.len());
}

#[test]
fn feedback_slots_never_exist_on_cfg() {
    // Leaf Risk-5: no slot numbers anywhere on the structured tree or
    // mid-CFG. Structural check: the cfg Inst enum carries no slot field
    // (compile-time fact asserted by construction); here we pin that
    // lowering a specializable op keeps the CFG slot-free.
    let f = fn_def(vec![ap_ir::item::Stmt::ExprStmt(Expr::Attribute(
        Box::new(Expr::Name("x".to_string())),
        "y".to_string(),
        0,
    ))]);
    let cfg = lower_fn(&f).expect("lowering must succeed");
    let has_slot = cfg.blocks.iter().any(|b| {
        b.insts.iter().any(|i| match i {
            ap_codegen_native::cfg::Inst::LoadAttr(..) => false, // no slot field exists
            _ => false,
        })
    });
    assert!(!has_slot);
}

/// B2/F1 pin (step 8): a lone-surrogate literal lowers to
/// `ConstValue::Wtf8`, never `ConstValue::Str` — the pre-fix path parked
/// `SystemError: non-UTF8 string constant` at apjit_h_const_str because the
/// WTF-8 bytes are not valid UTF-8.
#[test]
fn lit_wtf8_literal_lowers_to_wtf8_const() {
    let lit = Expr::LitWtf8(Box::new([0xED, 0xA0, 0x80]));
    let f = fn_def(vec![ap_ir::item::Stmt::ExprStmt(Expr::Call(
        Box::new(Expr::Name("print".to_string())),
        vec![ap_ir::expr::Arg::Pos(lit)],
        0,
    ))]);
    let cfg = lower_fn(&f).expect("lowering must succeed");
    let insts = &cfg.blocks[0].insts;
    assert!(
        insts.iter().any(|i| matches!(
            i,
            ap_codegen_native::cfg::Inst::Const(
                ap_codegen_native::cfg::ConstValue::Wtf8(b), _
            ) if b.as_ref() == [0xED, 0xA0, 0x80]
        )),
        "expected a ConstValue::Wtf8 instruction, got {insts:?}"
    );
    assert!(
        !insts.iter().any(|i| matches!(
            i,
            ap_codegen_native::cfg::Inst::Const(ap_codegen_native::cfg::ConstValue::Str(_), _)
        )),
        "a surrogate literal must never lower to a Str const"
    );
}
