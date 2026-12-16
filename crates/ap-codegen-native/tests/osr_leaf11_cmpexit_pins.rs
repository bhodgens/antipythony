//! fused-loop leaf 11 pins (plans/fused-loop/CAMPAIGN.md): Compare/Bool
//! exit boxing on the typed OSR body — measure-first leaf.
//!
//! MEASURE-FIRST VERDICT (see CAMPAIGN.md leaf 11): the typed OSR body
//! ALREADY branches on the native compare bit — `Inst::Compare` emits the
//! raw icmp into the SSA map and `Terminator::Branch` brifs it directly
//! (clif.rs emit_typed_osr_body). No re-box, no per-iteration
//! `h_truthy_bit` (that helper exists ONLY on the boxed route and the
//! for-head SENTINEL slow path — once per transfer, not per iteration).
//! A `Bool`-typed temp STORED to a local is refused at admission
//! (Inferred::Bool is not unboxable) — the boxed lowering keeps it exact.
//! So the leaf lands as a measured NO-OP (no codegen change), and these
//! pins lock the contract: the three compare/bool exit shapes compile
//! typed and stay byte-exact across a mid-loop transfer (typed == boxed
//! == baseline).
//!
//! Shapes (probes/leaf11_shape_*.py, verbatim):
//!   cmp_lt   `while i < n`  — the canonical compare-exit while
//!   cmp_ne   `while i != n` — equality compare exit
//!   truthy   `while n - i`  — Bool exit riding Inst::Truthy
//! Measured lift (probes/leaf11_cmpexit_fn.py, median of 3, adaptive tier):
//! typed/boxed = 0.03-0.05x per shape (19-27x faster than boxed OSR) —
//! well over the 1.1x land bar; the "keep boxed" branch of the
//! measure-first protocol does not apply.

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_baseline, compile_osr_entry, compile_osr_entry_typed};
use ap_codegen_native::osr::{osr_plan_resolved, OsrTransferBuffer};
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_ir::expr::{BinOp, CmpOp, Expr};
use ap_ir::item::{FnBody, FnDef, Param, ParamKind, Stmt};
use ap_ir::types::TypeLattice;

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

fn no_host() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |_c, _s, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        call: |_c, _s, _cs, _a, _ac, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

fn num_slots_of(func: &ap_codegen_native::cfg::Func) -> usize {
    let max_temp = ap_codegen_native::infer::max_temp(func) as usize;
    func.num_locals as usize + max_temp + 1
}

/// `def f(n): total = 0; i = 0; while <COND>: total += i; i += 1; return total`
fn loop_body(cond: Expr) -> Vec<Stmt> {
    let nm = |s: &str| Expr::Name(s.to_string());
    let lit = |v: i64| Expr::LitInt(v as i128);
    vec![
        Stmt::Assign(vec![ap_ir::item::Target::Name("total".into())], lit(0)),
        Stmt::Assign(vec![ap_ir::item::Target::Name("i".into())], lit(0)),
        Stmt::While(
            cond,
            vec![
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("total".into())],
                    Expr::BinOp(BinOp::Add, Box::new(nm("total")), Box::new(nm("i")), 0),
                ),
                Stmt::Assign(
                    vec![ap_ir::item::Target::Name("i".into())],
                    Expr::BinOp(BinOp::Add, Box::new(nm("i")), Box::new(lit(1)), 0),
                ),
            ],
            vec![],
        ),
        Stmt::Return(Some(nm("total"))),
    ]
}

fn cond_lt() -> Expr {
    let nm = |s: &str| Expr::Name(s.to_string());
    Expr::Compare(vec![CmpOp::Lt], vec![nm("i"), nm("n")], 0)
}
fn cond_ne() -> Expr {
    let nm = |s: &str| Expr::Name(s.to_string());
    Expr::Compare(vec![CmpOp::NotEq], vec![nm("i"), nm("n")], 0)
}
/// `while n - i:` — the Bool exit (arithmetic truthiness).
fn cond_truthy() -> Expr {
    let nm = |s: &str| Expr::Name(s.to_string());
    Expr::BinOp(BinOp::Sub, Box::new(nm("n")), Box::new(nm("i")), 0)
}

fn shape_of(body: Vec<Stmt>, n: i64, n_slot: usize) -> Shape {
    let f = fn_def(body, &["n"]);
    let cfg = lower_fn(&f).expect("lower");
    let headers = ap_codegen_native::osr::loop_headers(&cfg);
    assert!(!headers.is_empty(), "while loop must resolve a header");
    let header = headers[0];
    let plan = osr_plan_resolved(&cfg, header).expect("eligible");
    Shape {
        num_slots: num_slots_of(&cfg),
        cfg,
        header,
        plan,
        n_slot,
        n,
    }
}

#[allow(dead_code)] // n_slot/n mirror the sibling pins' harness shape
struct Shape {
    cfg: ap_codegen_native::cfg::Func,
    header: ap_codegen_native::cfg::BlockId,
    plan: ap_codegen_native::osr::OsrPlan,
    num_slots: usize,
    n_slot: usize,
    n: i64,
}

fn baseline_result(
    cfg: &ap_codegen_native::cfg::Func,
    n: i64,
    n_slot: usize,
    num_slots: usize,
) -> ap_obj::value::Value {
    let baseline = compile_baseline(cfg).expect("baseline");
    let mut ctx = ExecCtx::new(num_slots, no_host());
    ctx.slots[n_slot] = ap_obj::value::Value::Int(ap_obj::Int::Smi(n));
    unsafe { baseline.call(&mut ctx) }.expect("baseline run");
    ctx.ret.clone()
}

fn transfer_buf(
    plan: &ap_codegen_native::osr::OsrPlan,
    header: ap_codegen_native::cfg::BlockId,
    fill: impl Fn(u32) -> ap_obj::value::Value,
) -> OsrTransferBuffer {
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

fn run_osr_transfer(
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

/// Slot map for the 3 shapes: 0 = dead pre-bump, 1 = n (param), 2 = total,
/// 3 = i. Panic names the unexpected slot (never a guess).
fn fill(l: u32, at_i: i64) -> ap_obj::value::Value {
    match l {
        0 => ap_obj::value::Value::None,
        1 => ap_obj::value::Value::Int(ap_obj::Int::Smi(100)), // n
        2 => ap_obj::value::Value::Int(ap_obj::Int::Smi((0..at_i).sum::<i64>())), // total
        3 => ap_obj::value::Value::Int(ap_obj::Int::Smi(at_i)), // i
        other => panic!("unexpected local slot {other}"),
    }
}

fn is_exact(v: &ap_obj::value::Value, want: i64) -> bool {
    matches!(v, ap_obj::value::Value::Int(ap_obj::Int::Smi(x)) if *x == want)
}

/// One pin per shape: typed OSR compiles AND a mid-loop transfer (i == 57)
/// lands the exact full sum — typed == boxed OSR == baseline. The compare
/// exit rides the native bit (no re-box); the truthy exit rides the typed
/// Truthy fold (no h_truthy_bit per iteration).
#[test]
fn leaf11_compare_bool_exit_shapes_byte_exact() {
    for (name, cond) in [
        ("cmp_lt", cond_lt()),
        ("cmp_ne", cond_ne()),
        ("truthy", cond_truthy()),
    ] {
        let s = shape_of(loop_body(cond), 100, 1);
        let want = (0..100).sum::<i64>();
        let expected = baseline_result(&s.cfg, 100, s.n_slot, s.num_slots);
        assert!(
            is_exact(&expected, want),
            "{name}: baseline must be the exact sum, got {expected:?}"
        );

        let boxed = compile_osr_entry(&s.cfg, s.header)
            .unwrap_or_else(|e| panic!("{name}: boxed OSR must compile, got {e:?}"));
        let typed = compile_osr_entry_typed(&s.cfg, s.header, 0xA11_0B, &[]).unwrap_or_else(|e| {
            panic!("{name}: typed OSR must compile (compare-exit shape), got {e:?}")
        });

        let buf = transfer_buf(&s.plan, s.header, |l| fill(l, 57));
        let boxed_ret = run_osr_transfer(boxed.ptr, &buf, s.num_slots);
        let typed_ret = run_osr_transfer(typed.ptr, &buf, s.num_slots);
        assert!(
            is_exact(&boxed_ret, want) && is_exact(&typed_ret, want),
            "{name}: typed OSR must equal boxed OSR byte-for-byte across the \
             mid-loop compare exit (boxed={boxed_ret:?} typed={typed_ret:?})"
        );
    }
}
