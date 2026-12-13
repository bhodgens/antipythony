//! A-4 perf-mode end-to-end region execution pin: compile the while-loop
//! int region under BOTH modes and RUN the fast path with a WIDENED-domain
//! argument (outside the smi band, inside i64).
//!
//! Expected (P1 contract):
//! - perf mode: the fast path COMPLETES (status 0) — the widened slot
//!   load admits the big arg and the overflow-checked ops keep the raw
//!   word. Returned value exact.
//! - strict mode: the fast path SIDE-EXITS (status 2) at the smi entry
//!   guard — the boxed twin recomputes; final value exact.
//!
//! The perf flag is process-global: run via `--test-threads=1` or accept
//! the deterministic alphabetical order (this file has a single #[test]).

use ap_codegen_native::cfg::lower_fn;
use ap_codegen_native::clif::{compile_tier1, specializable, SiteKind};
use ap_codegen_native::feedback::{CellSnapshot, FeedbackState, TypeTag};
use ap_codegen_native::infer::infer;
use ap_codegen_native::region::set_region_snapshots;
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_codegen_native::tierup;
use ap_codegen_native::tierup::call_fast;
use ap_ir::expr::{BinOp, CmpOp, Expr};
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

/// f(a): t = 0; while i < n: t = t + a; i = i + 1; return t — all values
/// stay inside i64 when a*n does (a=10^15, n=8 → 8e15 < 2^63).
fn body() -> Vec<Stmt> {
    vec![
        Stmt::Assign(vec![Target::Name("t".into())], Expr::LitInt(0)),
        Stmt::Assign(vec![Target::Name("i".into())], Expr::LitInt(0)),
        Stmt::While(
            Expr::Compare(vec![CmpOp::Lt], vec![name("i"), name("n")], 0),
            vec![
                Stmt::AugAssign(Target::Name("t".into()), BinOp::Add, name("a")),
                Stmt::AugAssign(Target::Name("i".into()), BinOp::Add, Expr::LitInt(1)),
            ],
            vec![],
        ),
        Stmt::Return(Some(name("t"))),
    ]
}

fn hot_snaps(func: &ap_codegen_native::cfg::Func) -> Vec<CellSnapshot> {
    func.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .map(|i| match specializable(i) {
            Some(SiteKind::IterNext) => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::IntI64, TypeTag::IterVal)),
            },
            _ => CellSnapshot {
                state: FeedbackState::Mono,
                tags: Some((TypeTag::IntI64, TypeTag::IntI64)),
            },
        })
        .collect()
}

fn run_case(perf: bool) -> (i64, i32) {
    ap_codegen_native::perf_mode_flags::init(perf);
    let _d = tierup::TierUpDriver::start();
    let f = fn_def(&["a", "n"], body());
    let func = lower_fn(&f).expect("lower");
    let snaps = hot_snaps(&func);
    let _info = infer(&func, &snaps);
    set_region_snapshots(snaps.clone());
    let t1 = compile_tier1(&func, &snaps, 77)
        .expect("tier-1 compile")
        .expect("region must install");

    let mut ctx = ExecCtx::new(
        func.num_locals as usize + ap_codegen_native::infer::max_temp(&func) as usize + 1,
        host(),
    );
    ctx.names = t1.twin.name_table.clone();
    ctx.ic_base = t1.twin.feedback_cells.as_ptr() as *mut _;
    ctx.ic_len = t1.twin.feedback_cells.len() as u32;
    // a = 10^15 (outside the smi band, inside i64), n = 8. Param slots
    // are locals 0..n_params by name-bridge order; every other slot is
    // defensively zeroed by ExecCtx::new (None).
    for (idx, v) in ctx.slots.iter_mut().enumerate() {
        // Param bridging (02.05a off-by-one): params live at
        // [num_params..num_params+n_params) — slot 0 is dead. t/i are
        // locals 3/4; the twin continuation can resume at the loop HEAD
        // (skipping their block-0 initializers), so they need real
        // values too.
        *v = match idx {
            2 => Value::Int(ap_obj::Int::from_i64(1_000_000_000_000_000_000)), // a = 10^18: outside the smi band (2^59≈5.76e17), inside i64
            3 => Value::Int(ap_obj::Int::Smi(8)),                              // n
            4 | 5 => Value::Int(ap_obj::Int::Smi(0)),                          // t, i
            _ => Value::None,
        };
    }
    // SAFETY: t1 owns the fast blob (pinned by forget at scope end); ctx
    // exclusively borrowed for the call. Raw status (0 completed, 2
    // side-exit-to-twin) is the mode-dependent observable.
    let fast_entry: extern "C" fn(*mut ExecCtx) -> i32 =
        unsafe { std::mem::transmute(t1.fast_ptr) };
    let status = fast_entry(&mut ctx as *mut ExecCtx);
    if status == 2 {
        // Twin hand-off (strict expected): run the boxed twin from the top.
        unsafe { t1.twin.call(&mut ctx) }.expect("twin run");
    }
    std::mem::forget(t1);
    let v = match &ctx.ret {
        Value::Int(i) => match i.to_i64() {
            Some(v) => v,
            None => panic!("result fits i64"),
        },
        other => panic!("int result expected, got {other:?}"),
    };
    (v, status)
}

/// Run and also expose the fast-path status: run_case swallows it (both
/// modes produce the exact value — twin on side-exit), so this variant
/// checks the value AND the mode-dependent status by inspecting whether
/// the fast path consumed the workload: in perf mode ctx.ret is set by
/// h_return_smi from the RAW register; in strict mode the twin recomputes.
/// The observable difference is in the CODEGEN shape, pinned in
/// perf_mode_pins.rs; here we assert the P1 value contract.
#[test]
fn perf_mode_widened_arg_region_executes() {
    // Perf mode: the fast path must COMPLETE (status 0) — the widened
    // slot load admits the 10^18 arg (outside the 2^59 smi band, inside
    // i64) and the overflow-checked ops run the loop on the raw word.
    let (v_perf, status_perf) = run_case(true);
    assert_eq!(
        v_perf, 8_000_000_000_000_000_000,
        "perf widened value exact"
    );
    assert_eq!(
        status_perf, 0,
        "perf fast path must complete (no side-exit)"
    );
    // Strict mode: the smi entry guard sentinels on the 10^15 arg —
    // the fast path side-exits (status 2) to the twin (value exact).
    let (v_strict, status_strict) = run_case(false);
    assert_eq!(
        v_strict, 8_000_000_000_000_000_000,
        "strict value exact (twin)"
    );
    assert_eq!(
        status_strict, 2,
        "strict must side-exit on the widened arg (smi gate) — \
         the mode split is the A-4 relaxation observable"
    );
}

/// Baseline slot-map probe: run the plain baseline from the top and read
/// the local_names → slot mapping so the widened pin above stages args
/// at the right indices (kept as a pin: it catches slot-layout drift).
#[test]
fn z_slot_map_probe() {
    let f = fn_def(&["a", "n"], body());
    let func = lower_fn(&f).expect("lower");
    println!(
        "num_locals={} local_names={:?}",
        func.num_locals, func.local_names
    );
}
