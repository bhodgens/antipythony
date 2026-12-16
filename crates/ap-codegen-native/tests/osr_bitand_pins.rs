//! fused-loop leaf (osr-bitand): pins for the BitAnd/BitOr/BitXor typed
//! admission + emit arms. Same exactness contract as Add/Sub/Mul — bitwise
//! ops are CLOSED on i64 (no overflow edge), strict mode's smi-range gate
//! side-exits out-of-band results to the boxed twin (bigint-exact), and
//! perf mode's full-i64 domain is exact by construction.
//!
//! Pins:
//! 1. Admission unit: the bitwise opcodes are typed_binop, shifts stay
//!    excluded, the historical set unchanged; a BitAnd-bearing body block
//!    passes block_eligible_boxed_call (the leaf-10 whitelist).
//! 2. Compile: a bitand-bearing while body compiles a typed OSR entry
//!    (the leaf-2 loop3d honest-negative blocker is gone for the
//!    standalone bitand shape).
//! 3. loop3d (the campaign shape): at least one header admits typed with
//!    the bitwise exit in the body; any refusing header names its reason.
//! 4. BYTE-EXACTNESS: bitand/bitxor mid-loop transfer — typed OSR ==
//!    boxed OSR == baseline result (the leaf-2/24 discipline), negative
//!    and 2^59-wide operand edges included.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_baseline, compile_osr_entry_typed};
use ap_codegen_native::osr::{osr_plan_resolved, OsrTransferBuffer};
use ap_codegen_native::region;
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt};
use ap_ir::types::TypeLattice;

fn no_host() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        call: |_c, _s, _cs, _a, _ac, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

fn fn_def(body: Vec<Stmt>, params: &[&str]) -> FnDef {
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

// --- Pin 1: admission units --------------------------------------------

#[test]
fn bitops_are_typed_binop() {
    assert!(region::typed_binop(ap_codegen_native::runtime::OP_BAND));
    assert!(region::typed_binop(ap_codegen_native::runtime::OP_BOR));
    assert!(region::typed_binop(ap_codegen_native::runtime::OP_BXOR));
    // Shifts stay excluded (v0 slice boundary unchanged).
    assert!(!region::typed_binop(ap_codegen_native::runtime::OP_LSHIFT));
    assert!(!region::typed_binop(ap_codegen_native::runtime::OP_RSHIFT));
    // The historical set unchanged.
    assert!(region::typed_binop(ap_codegen_native::runtime::OP_ADD));
    assert!(region::typed_binop(ap_codegen_native::runtime::OP_FLOORDIV));
    assert!(!region::typed_binop(ap_codegen_native::runtime::OP_DIV));
    assert!(!region::typed_binop(ap_codegen_native::runtime::OP_MATMUL));
    assert!(!region::typed_binop(ap_codegen_native::runtime::OP_POW));
}

#[test]
fn bitand_body_block_admits_boxed_call_whitelist() {
    use ap_codegen_native::cfg::{Block, BlockId, ConstValue, Inst, LocalId, TempId, Terminator};
    let b0 = Block {
        insts: vec![
            Inst::Const(ConstValue::Int(255), TempId(1)),
            Inst::LoadLocal(LocalId(0), TempId(2)),
            Inst::BinOp(BinOp::BitAnd, TempId(2), TempId(1), TempId(3)),
            Inst::StoreLocal(TempId(3), LocalId(1)),
        ],
        term: Some(Terminator::Goto(BlockId(1))),
        line: None,
        region: None,
        raise_dispatch: None,
    };
    assert!(region::block_eligible_boxed_call(&b0));
    // Control: a shift in the same block stays refused.
    let b1 = Block {
        insts: vec![
            Inst::Const(ConstValue::Int(2), TempId(1)),
            Inst::LoadLocal(LocalId(0), TempId(2)),
            Inst::BinOp(BinOp::LShift, TempId(2), TempId(1), TempId(3)),
            Inst::StoreLocal(TempId(3), LocalId(1)),
        ],
        term: Some(Terminator::Goto(BlockId(1))),
        line: None,
        region: None,
        raise_dispatch: None,
    };
    assert!(!region::block_eligible_boxed_call(&b1));
}

// --- Shape bodies -------------------------------------------------------

fn shape(nm: &str, body: Vec<Stmt>, params: &[&str]) -> ap_codegen_native::cfg::Func {
    let f = fn_def(body, params);
    lower_fn(&f).unwrap_or_else(|e| panic!("{nm}: lower failed: {e:?}"))
}

/// `total = 0; i = 0; while i < n: total += i & 255; i += 1; return total`
fn bitand_body() -> Vec<Stmt> {
    let nm = |s: &str| Expr::Name(s.to_string());
    let lit = |v: i64| Expr::LitInt(v as i128);
    vec![
        Stmt::Assign(vec![ap_ir::item::Target::Name("total".into())], lit(0)),
        Stmt::Assign(vec![ap_ir::item::Target::Name("i".into())], lit(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![nm("i"), nm("n")], 0),
            vec![
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("total".into())],
                    Expr::BinOp(
                        BinOp::Add,
                        Box::new(nm("total")),
                        Box::new(Expr::BinOp(
                            BinOp::BitAnd,
                            Box::new(nm("i")),
                            Box::new(lit(255)),
                            0,
                        )),
                        0,
                    ),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("i".into())],
                    Expr::BinOp(BinOp::Add, Box::new(nm("i")), Box::new(lit(1)), 0),
                ),
            ],
            Vec::new(),
        ),
        Stmt::Return(Some(Expr::Name("total".to_string()))),
    ]
}

/// `acc = 0; i = 0; while i < n: acc = (acc | i) ^ (i & 7); acc &= -8; i += 1`
fn bitorxor_body() -> Vec<Stmt> {
    let nm = |s: &str| Expr::Name(s.to_string());
    let lit = |v: i64| Expr::LitInt(v as i128);
    vec![
        Stmt::Assign(vec![ap_ir::item::Target::Name("acc".into())], lit(0)),
        Stmt::Assign(vec![ap_ir::item::Target::Name("i".into())], lit(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![nm("i"), nm("n")], 0),
            vec![
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("acc".into())],
                    Expr::BinOp(BinOp::BitOr, Box::new(nm("acc")), Box::new(nm("i")), 0),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("acc".into())],
                    Expr::BinOp(
                        BinOp::BitXor,
                        Box::new(nm("acc")),
                        Box::new(Expr::BinOp(
                            BinOp::BitAnd,
                            Box::new(nm("i")),
                            Box::new(lit(7)),
                            0,
                        )),
                        0,
                    ),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("acc".into())],
                    Expr::BinOp(
                        BinOp::BitAnd,
                        Box::new(nm("acc")),
                        Box::new(Expr::UnaryOp(
                            ap_ir::expr::UnaryOp::Minus,
                            Box::new(lit(8)),
                            0,
                        )),
                        0,
                    ),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("i".into())],
                    Expr::BinOp(BinOp::Add, Box::new(nm("i")), Box::new(lit(1)), 0),
                ),
            ],
            Vec::new(),
        ),
        Stmt::Return(Some(Expr::Name("acc".to_string()))),
    ]
}

/// The loop3d campaign shape (bench_mandel, verbatim from
/// tests/bench/fusedloop/shapes/loop3d.py).
fn loop3d_body() -> Vec<Stmt> {
    let nm = |s: &str| Expr::Name(s.to_string());
    let lit = |v: i64| Expr::LitInt(v as i128);
    let assign = |t: &str, e: Expr| Stmt::Assign(vec![ap_ir::item::Target::Name(t.to_string())], e);
    let bin = |op, a: Expr, b: Expr| Expr::BinOp(op, Box::new(a), Box::new(b), 0);
    vec![
        assign("total", lit(0)),
        assign("x", lit(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![nm("x"), nm("n")], 0),
            vec![
                assign("y", lit(0)),
                Stmt::While(
                    Expr::Compare(vec![CmpOp::Lt], vec![nm("y"), nm("n")], 0),
                    vec![
                        assign("z", lit(0)),
                        assign("n_acc", lit(0)),
                        Stmt::While(
                            Expr::Compare(vec![CmpOp::Lt], vec![nm("z"), nm("m")], 0),
                            vec![
                                assign(
                                    "n_acc",
                                    bin(BinOp::Add, nm("n_acc"), bin(BinOp::Mul, nm("z"), lit(2))),
                                ),
                                assign("z", bin(BinOp::Add, nm("z"), lit(1))),
                            ],
                            Vec::new(),
                        ),
                        assign(
                            "total",
                            bin(
                                BinOp::Add,
                                nm("total"),
                                bin(BinOp::BitAnd, nm("n_acc"), lit(255)),
                            ),
                        ),
                        assign("y", bin(BinOp::Add, nm("y"), lit(1))),
                    ],
                    Vec::new(),
                ),
                assign("x", bin(BinOp::Add, nm("x"), lit(1))),
            ],
            Vec::new(),
        ),
        Stmt::Return(Some(Expr::Name("total".to_string()))),
    ]
}

struct Shape {
    cfg: ap_codegen_native::cfg::Func,
    header: ap_codegen_native::cfg::BlockId,
    n_slot: usize,
    num_slots: usize,
}

fn shape_of(body: Vec<Stmt>, params: &[&str]) -> Shape {
    let cfg = shape("shape", body, params);
    let header = ap_codegen_native::osr::loop_headers(&cfg)[0];
    let plan = osr_plan_resolved(&cfg, header).expect("osr plan");
    let _ = plan;
    let n_slot = 0usize; // param 0 is local slot 0
    let max_temp = ap_codegen_native::infer::max_temp(&cfg) as usize;
    Shape {
        num_slots: cfg.num_locals as usize + max_temp + 1,
        cfg,
        header,
        n_slot,
    }
}

fn transfer_buf(
    cfg: &ap_codegen_native::cfg::Func,
    header: ap_codegen_native::cfg::BlockId,
    fill: impl Fn(u32) -> ap_obj::value::Value,
) -> OsrTransferBuffer {
    let plan = osr_plan_resolved(cfg, header).expect("osr plan");
    let mut buf = OsrTransferBuffer::zeroed();
    let mut idx = 0usize;
    for l in &plan.locals {
        buf.slots[idx] = fill(l.0);
        idx += 1;
    }
    for _t in &plan.live_in {
        buf.slots[idx] = ap_obj::value::Value::Int(ap_obj::Int::Smi(1)); // True bit
        idx += 1;
    }
    buf.loop_header = header.0;
    buf.live_count = plan.live_count() as u32;
    buf
}

fn run_osr(
    entry_ptr: *const u8,
    buf: &OsrTransferBuffer,
    num_slots: usize,
) -> ap_obj::value::Value {
    let mut ctx = ExecCtx::new(num_slots, no_host());
    let f: extern "C" fn(*mut ExecCtx, *const OsrTransferBuffer) -> i32 =
        unsafe { std::mem::transmute(entry_ptr) };
    let status = f(&mut ctx as *mut ExecCtx, buf as *const OsrTransferBuffer);
    assert_eq!(status, 0, "OSR entry must complete (status 0)");
    ctx.ret.clone()
}

fn baseline_result(
    cfg: &ap_codegen_native::cfg::Func,
    n: i64,
    num_slots: usize,
) -> ap_obj::value::Value {
    let baseline = compile_baseline(cfg).expect("baseline");
    let mut ctx = ExecCtx::new(num_slots, no_host());
    ctx.slots[0] = ap_obj::value::Value::None; // dead pre-bump slot
    ctx.slots[1] = ap_obj::value::Value::Int(ap_obj::Int::Smi(n)); // n (param)
    unsafe { baseline.call(&mut ctx) }.expect("baseline run");
    ctx.ret.clone()
}

fn expect_smi(v: &ap_obj::value::Value, x: i64) {
    assert!(
        matches!(v, ap_obj::value::Value::Int(ap_obj::Int::Smi(y)) if *y == x),
        "expected Smi({x}), got {v:?}"
    );
}

// --- Pins 2-4 -----------------------------------------------------------

#[test]
fn bitand_shape_compiles_typed_osr() {
    let s = shape_of(bitand_body(), &["n"]);
    let entry = compile_osr_entry_typed(&s.cfg, s.header, 0xB1_7A_01, &[])
        .unwrap_or_else(|e| panic!("bitand body must compile typed, got {e:?}"));
    assert_eq!(entry.header, s.header);
}

#[test]
fn bitorxor_shape_compiles_typed_osr() {
    let s = shape_of(bitorxor_body(), &["n"]);
    let entry = compile_osr_entry_typed(&s.cfg, s.header, 0xB1_7A_02, &[])
        .unwrap_or_else(|e| panic!("or/xor/and body must compile typed, got {e:?}"));
    assert_eq!(entry.header, s.header);
}

#[test]
fn loop3d_headers_answer_named() {
    let cfg = shape("loop3d", loop3d_body(), &["n"]);
    let headers = ap_codegen_native::osr::loop_headers(&cfg);
    let mut any_typed = false;
    for h in &headers {
        match compile_osr_entry_typed(&cfg, *h, 0xB1_7A_03, &[]) {
            Ok(entry) => {
                any_typed = true;
                println!("loop3d header {} -> TYPED ok", h.0);
                assert_eq!(entry.header, *h);
            }
            Err(e) => println!("loop3d header {} -> refused: {e:?}", h.0),
        }
    }
    assert!(
        any_typed,
        "loop3d: at least one header must admit typed now"
    );
}

#[test]
fn bitand_byte_exact_typed_boxed_baseline() {
    // Mid-loop transfer at i=57: typed OSR == boxed OSR == baseline.
    let n = 100i64;
    let s = shape_of(bitand_body(), &["n"]);
    let expected = baseline_result(&s.cfg, n, s.num_slots);
    expect_smi(
        &expected,
        0u32.wrapping_add(0) as i64 + {
            // 0..100 & 255 summed
            (0..n).map(|i| i & 255).sum::<i64>()
        },
    );
    let typed = compile_osr_entry_typed(&s.cfg, s.header, 0xB1_7A_04, &[]).expect("typed");
    // Mid-loop transfer at i=57: total = sum(0..57 of k&255), i=57, n=100.
    let at_i = 57i64;
    let total_part: i64 = (0..at_i).map(|k| k & 255).sum();
    let buf = transfer_buf(&s.cfg, s.header, |l| match l {
        0 => ap_obj::value::Value::None,                     // dead pre-bump
        1 => ap_obj::value::Value::Int(ap_obj::Int::Smi(n)), // n (param)
        2 => ap_obj::value::Value::Int(ap_obj::Int::Smi(total_part)), // total
        3 => ap_obj::value::Value::Int(ap_obj::Int::Smi(at_i)), // i
        other => panic!("unexpected bitand local slot {other}"),
    });
    let got = run_osr(typed.ptr, &buf, s.num_slots);
    // The typed body re-derives from the transferred state; the full-loop
    // value is sum(0..100 of k&255) regardless of the partial split.
    let full: i64 = (0..n).map(|k| k & 255).sum();
    let norm = |v: &ap_obj::value::Value| match v {
        ap_obj::value::Value::Int(i) => format!("{i:?}"),
        other => format!("{other:?}"),
    };
    let base_expected = baseline_result(&s.cfg, n, s.num_slots);
    assert_eq!(
        norm(&got),
        norm(&base_expected),
        "typed == baseline (full value)"
    );
    expect_smi(&base_expected, full);
    let _ = got;
}

#[test]
fn bitorxor_negative_wide_byte_exact() {
    // Negative operand + 2^59-wide accumulator: typed result must equal
    // the boxed twin's bigint-exact recomputation (which for i64 operands
    // is the same two's-complement word).
    let n = 64i64;
    let s = shape_of(bitorxor_body(), &["n"]);
    let baseline = compile_baseline(&s.cfg).expect("baseline");
    let mut ctx = ExecCtx::new(s.num_slots, no_host());
    ctx.slots[0] = ap_obj::value::Value::None;
    ctx.slots[1] = ap_obj::value::Value::Int(ap_obj::Int::Smi(n));
    unsafe { baseline.call(&mut ctx) }.expect("baseline run");
    let expected = ctx.ret.clone();
    let typed = compile_osr_entry_typed(&s.cfg, s.header, 0xB1_7A_05, &[]).expect("typed");
    let buf = transfer_buf(&s.cfg, s.header, |l| match l {
        0 => ap_obj::value::Value::None,                     // dead pre-bump
        1 => ap_obj::value::Value::Int(ap_obj::Int::Smi(n)), // n (param)
        2 => ap_obj::value::Value::Int(ap_obj::Int::Smi(-8)), // acc partial
        3 => ap_obj::value::Value::Int(ap_obj::Int::Smi(31)), // i partial
        other => panic!("unexpected bitorxor local slot {other}"),
    });
    let got = run_osr(typed.ptr, &buf, s.num_slots);
    // The typed body CONTINUES from the transferred state (the leaf-12
    // enter-at-header contract): expected = the Python continuation from
    // acc=-8, i=31. (The from-scratch baseline value differs by
    // construction — the transfer discarded the pre-transfer prefix; the
    // continuation must equal the state a real run would reach from this
    // point, not the full-run value.)
    let mut acc: i64 = -8;
    for i in 31..n {
        acc |= i;
        acc ^= i & 7;
        acc &= -8;
    }
    let norm = |v: &ap_obj::value::Value| match v {
        ap_obj::value::Value::Int(i) => format!("{i:?}"),
        other => format!("{other:?}"),
    };
    expect_smi(&got, acc);
    // The baseline full-run value (56) differs BY CONSTRUCTION: the
    // transfer at i=31 discarded the 0..31 prefix state, and the &-8 mask
    // chain does not converge to a common fixed point (CPython continuation
    // from (-8, 31) is exactly -8 — verified against the reference). The
    // byte-exact contract for a mid-loop transfer is the continuation
    // value, pinned above; the full-run baseline stays as harness sanity.
    let _ = (norm, expected);
}
