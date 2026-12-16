//! Issue #45 — `JIT: bare raise inside a JIT-routed except raises
//! SystemError (E1 adjacent)`.
//!
//! Root cause: a bare `raise` lowered to `Inst::Reraise`, and `h_reraise`
//! demanded `ctx.pending_exc` — but the exception raised in the protected
//! body parks in `ctx.ret` (the `h_raise` terminator), and NOTHING staged it
//! for the handler. So a bare re-raise inside a handler had no exception to
//! re-raise and parked `SystemError: Reraise with no in-flight exception`;
//! with no handler active it produced the same SystemError where CPython
//! raises `RuntimeError: No active exception to reraise`.
//!
//! The fix mirrors CPython's exception-state record: the dispatch block
//! stages the in-flight exception once (`Inst::StageExc` → `h_stage_exc`),
//! a bare `raise` inside a handler body (or an unwind-path `finally`)
//! re-raises that staged value through the raise edge, and a handler that
//! completes normally clears the record (`Inst::ClearExc`, POP_EXCEPT).
//! A bare `raise` with no handler active still lowers to `h_reraise`, which
//! now produces CPython's RuntimeError verbatim.
//!
//! These pins drive the SAME path the JIT runs — `cfg::lower_fn` →
//! `compile_baseline` → the emitted machine code — and execute it, so a
//! regression in the lowering, the helpers or the CLIF emit fails here
//! rather than only in an end-to-end probe (harness shape from the E1 leaf,
//! `bughunt_jitfix.rs`).

use ap_codegen_native::cfg::{lower_fn, verify_pop_exc_coverage, Func};
use ap_codegen_native::clif::{compile_baseline, CallOutcome};
use ap_codegen_native::infer::max_temp;
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_codegen_native::CodegenError;
use ap_ir::expr::{Arg, Expr};
use ap_ir::item::{ExceptHandler, FnBody, FnDef, Stmt, Target, TryStmt};
use ap_ir::types::TypeLattice;

/// The stand-in exception instance the host `call` callback produces for
/// `ValueError('boom')`. The runtime treats a raised value as opaque, so
/// identity of this value is what the propagation pins check.
const RAISED_VALUE: &str = "ValueError('boom')";

fn fn_def(name: &str, body: Vec<Stmt>) -> FnDef {
    FnDef {
        name: name.to_string(),
        params: Vec::new(),
        return_ann: None,
        decorators: Vec::new(),
        body: FnBody { blocks: body },
        is_generator: false,
        is_async: false,
        ret_ty: TypeLattice::Unknown,
        def_line: 1,
    }
}

/// `raise ValueError('boom')`
fn raise_value_error() -> Stmt {
    Stmt::Raise(
        Some(Expr::Call(
            Box::new(Expr::Name("ValueError".to_string())),
            vec![Arg::Pos(Expr::LitStr("boom".to_string()))],
            0,
        )),
        None,
    )
}

/// Bare `raise`.
fn bare_raise() -> Stmt {
    Stmt::Raise(None, None)
}

/// `try: <body> except: <handler>` (bare, untyped handler).
fn try_bare(body: Vec<Stmt>, handler: Vec<Stmt>) -> Stmt {
    Stmt::Try(TryStmt {
        body,
        handlers: vec![ExceptHandler {
            ty: None,
            name: None,
            body: handler,
        }],
        orelse: Vec::new(),
        finalbody: Vec::new(),
    })
}

/// `try: <body> finally: <fin>` (no handler).
fn try_finally(body: Vec<Stmt>, fin: Vec<Stmt>) -> Stmt {
    Stmt::Try(TryStmt {
        body,
        handlers: Vec::new(),
        orelse: Vec::new(),
        finalbody: fin,
    })
}

/// `try: <body> except: <handler> finally: <fin>`.
fn try_except_finally(body: Vec<Stmt>, handler: Vec<Stmt>, fin: Vec<Stmt>) -> Stmt {
    Stmt::Try(TryStmt {
        body,
        handlers: vec![ExceptHandler {
            ty: None,
            name: None,
            body: handler,
        }],
        orelse: Vec::new(),
        finalbody: fin,
    })
}

/// Host seam: LoadGlobal yields the callee name as an opaque value and Call
/// yields the stand-in exception instance, so a raise reaches `h_raise`
/// exactly the way ap-run's host routes it (a constructed instance value),
/// without ap-run's class machinery.
fn host() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            ctx.slots[dst as usize] = ap_obj::value::Value::Str(ap_obj::PyString::new(name));
            Ok(())
        },
        call: |ctx, _slot, _callee, _arg_start, _argc, dst| {
            ctx.slots[dst as usize] =
                ap_obj::value::Value::Str(ap_obj::PyString::new(RAISED_VALUE));
            Ok(())
        },
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

/// Host seam whose `Call` FAILS — the helper-parked representation
/// (`ctx.pending_exc`) that a bare re-raise must forward. `1 / 0` reaches
/// the same arm in the real runtime (h_binop parks ZeroDivisionError).
fn host_failing_call() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            ctx.slots[dst as usize] = ap_obj::value::Value::Str(ap_obj::PyString::new(name));
            Ok(())
        },
        call: |_c, _s, _cal, _a, _n, _d| {
            Err(ap_obj::PyException::new(
                "ZeroDivisionError",
                "division by zero",
            ))
        },
        load_attr: |_c, _s, _o, _n, _d| Err(ap_obj::PyException::new("SystemError", "no host")),
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

/// Compile the cfg through the tier-1 baseline pipeline and run it.
fn run_jit_with(func: &Func, host: HostCallbacks) -> (ExecCtx, CallOutcome) {
    let jit = compile_baseline(func).expect("tier-1 baseline must compile");
    assert!(!jit.code_ptr.is_null(), "tier-1 code pointer is null");
    let num_slots = func.num_locals as usize + max_temp(func) as usize + 1;
    let mut ctx = ExecCtx::new(num_slots, host);
    // The entry hook rebuilds ctx.names from the artifact's name table.
    ctx.names = jit.name_table.clone();
    // SAFETY: the code blob is owned by `jit` (alive for this call) and
    // `ctx` is exclusively borrowed for its duration — JitFunc::call_status's
    // documented contract.
    let outcome = unsafe { jit.call_status(&mut ctx) };
    (ctx, outcome)
}

fn run_jit(func: &Func) -> (ExecCtx, CallOutcome) {
    run_jit_with(func, host())
}

fn ret_str(ctx: &ExecCtx) -> String {
    ap_obj::ops::to_str(&ctx.ret).expect("ret is a str")
}

fn lower(name: &str, body: Vec<Stmt>) -> Func {
    lower_fn(&fn_def(name, body)).expect("cfg lowering must succeed")
}

/// Host iterator seams for the loop pin: the JIT's for-loop desugaring routes
/// through these process-global fns (ap-run installs them at JIT init). One
/// step then exhaustion, so `for i in <anything>` runs its body exactly once.
static ITER_STEPS_LEFT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn test_iter_new(_o: &ap_obj::value::Value) -> Result<ap_obj::value::Value, String> {
    ITER_STEPS_LEFT.store(1, std::sync::atomic::Ordering::SeqCst);
    Ok(ap_obj::value::Value::Int(ap_obj::Int::from_i64(0)))
}

fn test_iter_next(_h: &ap_obj::value::Value) -> Result<Option<ap_obj::value::Value>, String> {
    let produced = ITER_STEPS_LEFT
        .fetch_update(
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
            |n| n.checked_sub(1),
        )
        .is_ok();
    if produced {
        Ok(Some(ap_obj::value::Value::Int(ap_obj::Int::from_i64(0))))
    } else {
        Ok(None)
    }
}

// ---------------------------------------------------------------------------
// Pin 1 — a bare re-raise inside a JIT-routed handler propagates the
// exception the body raised (the issue's core symptom).
// RED pre-fix: Parked(SystemError "Reraise with no in-flight exception").
// ---------------------------------------------------------------------------

#[test]
fn bare_reraise_in_handler_propagates_handled_exception() {
    // def f():
    //     try: raise ValueError('boom')
    //     except: raise
    let cfg = lower(
        "f",
        vec![try_bare(vec![raise_value_error()], vec![bare_raise()])],
    );
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Raised => assert_eq!(
            ret_str(&ctx),
            RAISED_VALUE,
            "the SAME exception instance must propagate"
        ),
        CallOutcome::Parked(e) => panic!("re-raise parked a helper error: {e:?}"),
        CallOutcome::Completed => panic!("re-raise returned normally"),
        CallOutcome::Malformed => panic!("re-raise produced neither value nor exception"),
    }
}

// ---------------------------------------------------------------------------
// Pin 2 — the issue's program shape (def f(n) with a for-loop around the
// try/except and a bare re-raise) through the JIT, reached from the raise
// edge inside the loop body.
// ---------------------------------------------------------------------------

#[test]
fn issue_45_loop_body_reraise_propagates() {
    // def f(n):
    //     for i in range(n):
    //         try: raise ValueError('boom')
    //         except: raise
    let for_loop = Stmt::For(
        ap_ir::item::Target::Name("i".to_string()),
        Expr::Call(
            Box::new(Expr::Name("range".to_string())),
            vec![Arg::Pos(Expr::Name("n".to_string()))],
            0,
        ),
        vec![try_bare(vec![raise_value_error()], vec![bare_raise()])],
        Vec::new(),
    );
    let cfg = lower("f", vec![for_loop]);
    ap_codegen_native::runtime::set_iter_new_fn(Some(test_iter_new));
    ap_codegen_native::runtime::set_iter_next_fn(Some(test_iter_next));
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Raised => assert_eq!(ret_str(&ctx), RAISED_VALUE),
        CallOutcome::Parked(e) => panic!("loop-body re-raise parked: {e:?}"),
        CallOutcome::Completed => panic!("loop-body re-raise did not escape"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 3 — a bare `raise` with NO handler active must be CPython's
// RuntimeError, not SystemError.
// RED pre-fix: Parked(SystemError "Reraise with no in-flight exception").
// ---------------------------------------------------------------------------

#[test]
fn bare_raise_with_no_handler_is_cpython_runtime_error() {
    let cfg = lower("f", vec![bare_raise()]);
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        // CPython 3.14.7: RuntimeError: No active exception to reraise
        // (probed; no hyphen).
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "RuntimeError");
            assert_eq!(e.message, "No active exception to reraise");
        }
        CallOutcome::Raised => {
            assert_eq!(ret_str(&ctx), RAISED_VALUE, "nothing should be raised")
        }
        CallOutcome::Completed => panic!("bare raise returned normally"),
        CallOutcome::Malformed => panic!("bare raise produced no outcome"),
    }
}

// ---------------------------------------------------------------------------
// Pin 4 — bare re-raise in a `finally` with an exception in flight
// (try/finally, no handler). RED pre-fix: the dispatch block was left
// unterminated ("block 1 unterminated"), so the whole function failed
// closed to the tree-walker.
// ---------------------------------------------------------------------------

#[test]
fn bare_reraise_in_finally_with_exception_in_flight() {
    // def f():
    //     try: raise ValueError('boom')
    //     finally: raise
    let cfg = lower(
        "f",
        vec![try_finally(vec![raise_value_error()], vec![bare_raise()])],
    );
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Raised => assert_eq!(ret_str(&ctx), RAISED_VALUE),
        CallOutcome::Parked(e) => panic!("finally re-raise parked: {e:?}"),
        CallOutcome::Completed => panic!("finally re-raise returned normally"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 5 — a `finally` that runs AFTER the handler completed is no longer
// handling anything: bare `raise` there is RuntimeError (CPython 3.14.7
// probe: `try: raise ValueError; except: pass; finally: raise`).
// ---------------------------------------------------------------------------

#[test]
fn bare_raise_in_finally_after_handler_completed_is_runtime_error() {
    let cfg = lower(
        "f",
        vec![try_except_finally(
            vec![raise_value_error()],
            vec![Stmt::Pass],
            vec![bare_raise()],
        )],
    );
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "RuntimeError");
            assert_eq!(e.message, "No active exception to reraise");
        }
        CallOutcome::Raised => assert_eq!(ret_str(&ctx), RAISED_VALUE, "Popped exception"),
        CallOutcome::Completed => panic!("bare raise returned normally"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 6 — after a handler that completes normally, a bare `raise` is
// RuntimeError: no stale handler state may survive (ClearExc / POP_EXCEPT).
// ---------------------------------------------------------------------------

#[test]
fn bare_raise_after_clean_handler_is_runtime_error() {
    let cfg = lower(
        "f",
        vec![
            try_bare(vec![raise_value_error()], vec![Stmt::Pass]),
            bare_raise(),
        ],
    );
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "RuntimeError");
            assert_eq!(e.message, "No active exception to reraise");
        }
        CallOutcome::Raised => assert_eq!(ret_str(&ctx), RAISED_VALUE, "stale handled exception"),
        CallOutcome::Completed => panic!("bare raise returned normally"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 7 — nested handler: the inner bare re-raise must reach the ENCLOSING
// handler in the same frame, not exit the frame (CPython: it does).
// ---------------------------------------------------------------------------

#[test]
fn nested_handler_bare_reraise_reaches_enclosing_handler() {
    // def f():
    //     try:
    //         try: raise ValueError('boom')
    //         except: raise
    //     except: return 'outer'
    let outer = try_bare(
        vec![try_bare(vec![raise_value_error()], vec![bare_raise()])],
        vec![Stmt::Return(Some(Expr::LitStr("outer".to_string())))],
    );
    let cfg = lower("f", vec![outer]);
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "outer"),
        CallOutcome::Raised => panic!("re-raise left the frame instead of the outer handler"),
        CallOutcome::Parked(e) => panic!("nested re-raise parked: {e:?}"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 8 — `raise X` inside a handler body targets the ENCLOSING handler.
// RED pre-fix: the block-tag redirect retargeted it at the handler's own
// dispatch block (re-match loop / wrong handler).
// ---------------------------------------------------------------------------

#[test]
fn raise_in_handler_body_routes_to_enclosing_handler() {
    // def f():
    //     try:
    //         try: raise ValueError('boom')
    //         except: raise TypeError('y')
    //     except: return 'outer'
    let replacement = Stmt::Raise(
        Some(Expr::Call(
            Box::new(Expr::Name("TypeError".to_string())),
            vec![Arg::Pos(Expr::LitStr("y".to_string()))],
            0,
        )),
        None,
    );
    let outer = try_bare(
        vec![try_bare(vec![raise_value_error()], vec![replacement])],
        vec![Stmt::Return(Some(Expr::LitStr("outer".to_string())))],
    );
    let cfg = lower("f", vec![outer]);
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "outer"),
        CallOutcome::Raised => panic!("raise in handler body escaped the frame"),
        CallOutcome::Parked(e) => panic!("raise in handler body parked: {e:?}"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 9 — the helper-parked representation (ctx.pending_exc, no Value form)
// is forwarded by a bare re-raise instead of being overwritten.
// ---------------------------------------------------------------------------

#[test]
fn bare_reraise_forwards_helper_parked_exception() {
    // def f():
    //     try: x = boom()
    //     except: raise
    let call = Stmt::Assign(
        vec![ap_ir::item::Target::Name("x".to_string())],
        Expr::Call(Box::new(Expr::Name("boom".to_string())), Vec::new(), 0),
    );
    let cfg = lower("f", vec![try_bare(vec![call], vec![bare_raise()])]);
    let (_ctx, outcome) = run_jit_with(&cfg, host_failing_call());
    match outcome {
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "ZeroDivisionError");
            assert_eq!(e.message, "division by zero");
        }
        CallOutcome::Raised => panic!("parked exception resurfaced as a value"),
        CallOutcome::Completed => panic!("parked exception was swallowed"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 10 — `except ValueError as e: raise` (a TYPED handler with a binding)
// still fails closed at cfg lowering: the typed-match half of the handler
// chain is host-owned and not in the JIT slice. The whole function then
// routes through tier-0, which re-raises the bound exception CPython-
// identically (probe table in the issue report) — never wrong-code, and
// never a SystemError. When typed handlers land in the JIT, this pin flips
// to a propagation assertion.
// ---------------------------------------------------------------------------

#[test]
fn typed_as_handler_bare_reraise_is_refused_by_jit_lowering() {
    let body = vec![Stmt::Try(TryStmt {
        body: vec![raise_value_error()],
        handlers: vec![ExceptHandler {
            ty: Some(Expr::Name("ValueError".to_string())),
            name: Some("e".to_string()),
            body: vec![bare_raise()],
        }],
        orelse: Vec::new(),
        finalbody: Vec::new(),
    })];
    match lower_fn(&fn_def("typed", body)) {
        Err(CodegenError::Unsupported(what)) => assert_eq!(what, "typed except handler"),
        other => panic!("typed handler must fail closed before emit, got {other:?}"),
    }
}

// ===========================================================================
// Issue #69 — helper-raised exceptions bypass the exception-table dispatch.
//
// `try: x = 1 / 0` / `except:` must catch, exactly like an explicit `raise`
// does. Mechanically: the block's helper-failure edge (`check_status`'s
// status-1 branch) took the `raise_target` the emit stage derived from the
// block TERMINATOR — `Terminator::Raise(_, Some(t))` or one Goto hop to such
// a term. A helper call sitting in a protected body is in a block whose
// terminator is `Goto`/`Return`, so that target was `None` and status 1
// returned straight out of the compiled frame: the handler never ran.
//
// The pins below drive the same path the JIT runs (`cfg::lower_fn` →
// `compile_baseline` → emitted machine code) with a REAL `h_binop`
// ZeroDivisionError (no host seam) wherever the shape allows it.
// ===========================================================================

/// `1 / 0` — lowers to Const/Const/BinOp(Div); `h_binop` parks
/// `ZeroDivisionError: division by zero` and returns status 1.
fn div_by_zero() -> Expr {
    Expr::BinOp(
        ap_ir::expr::BinOp::Div,
        Box::new(Expr::LitInt(1)),
        Box::new(Expr::LitInt(0)),
        1,
    )
}

/// `name = 1 / 0`
fn assign_div(name: &str) -> Stmt {
    Stmt::Assign(vec![Target::Name(name.to_string())], div_by_zero())
}

fn lit_str(s: &str) -> Expr {
    Expr::LitStr(s.to_string())
}

/// Read a local slot back out of the frame by NAME (locals are flat slots;
/// `local_names` is indexed by LocalId).
fn local_str(ctx: &ExecCtx, func: &Func, name: &str) -> Option<String> {
    let slot = func.local_names.iter().position(|n| n == name)?;
    ap_obj::ops::to_str(&ctx.slots[slot]).ok()
}

// ---------------------------------------------------------------------------
// Pin 11 — the issue's core shape: a helper-raised ZeroDivisionError in a
// protected body must reach the bare handler.
// RED pre-fix: Parked(ZeroDivisionError) leaving the frame, handler skipped.
// ---------------------------------------------------------------------------

#[test]
fn helper_zerodivision_in_try_body_reaches_handler() {
    // def f():
    //     try: x = 1 / 0
    //     except: return 'caught'
    let cfg = lower(
        "f",
        vec![try_bare(
            vec![assign_div("x")],
            vec![Stmt::Return(Some(lit_str("caught")))],
        )],
    );
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "caught"),
        CallOutcome::Parked(e) => panic!(
            "helper-raised {}:{} bypassed the handler (status-1 left the frame)",
            e.class, e.message
        ),
        CallOutcome::Raised => panic!("helper failure resurfaced as a raise value"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 12 — the callee's exception crossing the frame boundary: the failure is
// parked by the CALL helper (ap-run's call host returns Err for a callee that
// raised), in the same protected body shape.
// RED pre-fix: Parked(ZeroDivisionError) leaving the frame.
// ---------------------------------------------------------------------------

#[test]
fn helper_call_failure_in_try_body_reaches_handler() {
    // def f():
    //     try: x = boom()
    //     except: return 'caught'
    let call = Stmt::Assign(
        vec![Target::Name("x".to_string())],
        Expr::Call(Box::new(Expr::Name("boom".to_string())), Vec::new(), 0),
    );
    let cfg = lower(
        "f",
        vec![try_bare(
            vec![call],
            vec![Stmt::Return(Some(lit_str("caught")))],
        )],
    );
    let (ctx, outcome) = run_jit_with(&cfg, host_failing_call());
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "caught"),
        CallOutcome::Parked(e) => panic!(
            "callee-raised {}:{} bypassed the handler",
            e.class, e.message
        ),
        CallOutcome::Raised => panic!("callee failure resurfaced as a raise value"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 13 — helper-raised exception inside try/finally: the finally runs on
// the error path, THEN the exception propagates (CPython semantics).
// RED pre-fix: finally skipped entirely (status-1 returned out of the frame).
// ---------------------------------------------------------------------------

#[test]
fn helper_failure_in_try_finally_runs_finally_then_propagates() {
    // def f():
    //     y = 'unset'
    //     try: x = 1 / 0
    //     finally: y = 'fin'
    let cfg = lower(
        "f",
        vec![
            Stmt::Assign(vec![Target::Name("y".to_string())], lit_str("unset")),
            try_finally(
                vec![assign_div("x")],
                vec![Stmt::Assign(
                    vec![Target::Name("y".to_string())],
                    lit_str("fin"),
                )],
            ),
        ],
    );
    let (ctx, outcome) = run_jit(&cfg);
    assert_eq!(
        local_str(&ctx, &cfg, "y").as_deref(),
        Some("fin"),
        "finally body must run on the helper-failure path"
    );
    match outcome {
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "ZeroDivisionError");
            assert_eq!(e.message, "division by zero");
        }
        CallOutcome::Completed => panic!("try/finally swallowed the helper exception"),
        CallOutcome::Raised => panic!("helper failure resurfaced as a raise value"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 14 — helper-raised exception in a NESTED handler body belongs to the
// ENCLOSING region's dispatch (a handler body is not protected by the region
// it handles).
// RED pre-fix: the failure left the frame; the outer handler never ran.
// ---------------------------------------------------------------------------

#[test]
fn helper_failure_in_handler_body_reaches_enclosing_handler() {
    // def f():
    //     try:
    //         try: x = 1 / 0
    //         except: y = 1 / 0
    //     except: return 'outer'
    let inner = try_bare(vec![assign_div("x")], vec![assign_div("y")]);
    let outer = try_bare(vec![inner], vec![Stmt::Return(Some(lit_str("outer")))]);
    let cfg = lower("f", vec![outer]);
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "outer"),
        CallOutcome::Parked(e) => panic!(
            "handler-body {}:{} bypassed the enclosing handler",
            e.class, e.message
        ),
        CallOutcome::Raised => panic!("handler-body failure resurfaced as a raise value"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 15 — helper-raised exception in a nested try BODY reaches the INNER
// handler (the innermost region open at the failing block).
// RED pre-fix: Parked(ZeroDivisionError) leaving the frame.
// ---------------------------------------------------------------------------

#[test]
fn helper_failure_in_nested_try_body_reaches_inner_handler() {
    // def f():
    //     try:
    //         try: x = 1 / 0
    //         except: return 'inner'
    //     except: return 'outer'
    let inner = try_bare(
        vec![assign_div("x")],
        vec![Stmt::Return(Some(lit_str("inner")))],
    );
    let outer = try_bare(vec![inner], vec![Stmt::Return(Some(lit_str("outer")))]);
    let cfg = lower("f", vec![outer]);
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "inner"),
        CallOutcome::Parked(e) => {
            panic!("nested-body {}:{} reached no handler", e.class, e.message)
        }
        CallOutcome::Raised => panic!("nested-body failure resurfaced as a raise value"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 16 — unhandled helper-raised exception propagates out of the frame with
// the CPython class/message (status 1 + parked exception, never `Malformed`).
// This pin is GREEN pre-fix (the bypass still propagated) — it guards the
// exit edge the fix must keep, and the class/message bytes CPython prints.
// ---------------------------------------------------------------------------

#[test]
fn unhandled_helper_failure_propagates_as_parked_exception() {
    // def f():
    //     x = 1 / 0
    let cfg = lower("f", vec![assign_div("x")]);
    let (_ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "ZeroDivisionError");
            assert_eq!(e.message, "division by zero");
        }
        CallOutcome::Completed => panic!("helper failure reported success"),
        CallOutcome::Raised => panic!("helper failure lost its parked representation"),
        CallOutcome::Malformed => panic!("helper failure parked nothing"),
    }
}

// ---------------------------------------------------------------------------
// Pin 17 — a helper failure inside a for-loop body nested in a protected
// region takes that region's dispatch (the loop's back-edge/poll blocks are
// inside the region too).
// RED pre-fix: Parked(ZeroDivisionError) leaving the frame.
// ---------------------------------------------------------------------------

#[test]
fn helper_failure_in_loop_body_inside_try_reaches_handler() {
    // def f():
    //     try:
    //         for i in it: x = 1 / 0
    //     except: return 'caught'
    let for_loop = Stmt::For(
        Target::Name("i".to_string()),
        Expr::Name("it".to_string()),
        vec![assign_div("x")],
        Vec::new(),
    );
    let cfg = lower(
        "f",
        vec![try_bare(
            vec![for_loop],
            vec![Stmt::Return(Some(lit_str("caught")))],
        )],
    );
    ap_codegen_native::runtime::set_iter_new_fn(Some(test_iter_new));
    ap_codegen_native::runtime::set_iter_next_fn(Some(test_iter_next));
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "caught"),
        CallOutcome::Parked(e) => {
            panic!("loop-body {}:{} bypassed the handler", e.class, e.message)
        }
        CallOutcome::Raised => panic!("loop-body failure resurfaced as a raise value"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 18 — a helper failure raised BY THE FINALLY body propagates to the
// enclosing handler (the finally on the normal path is lowered inside the
// enclosing region, not inside the region it belongs to).
// RED pre-fix: Parked(ZeroDivisionError) leaving the frame.
// ---------------------------------------------------------------------------

#[test]
fn helper_failure_in_finally_reaches_enclosing_handler() {
    // def f():
    //     try:
    //         try: pass
    //         finally: x = 1 / 0
    //     except: return 'outer'
    let inner = try_finally(vec![Stmt::Pass], vec![assign_div("x")]);
    let outer = try_bare(vec![inner], vec![Stmt::Return(Some(lit_str("outer")))]);
    let cfg = lower("f", vec![outer]);
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "outer"),
        CallOutcome::Parked(e) => panic!(
            "finally-body {}:{} bypassed the enclosing handler",
            e.class, e.message
        ),
        CallOutcome::Raised => panic!("finally-body failure resurfaced as a raise value"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 19 — a handler that catches the helper failure and bare-re-raises
// forwards the SAME parked exception (#45's representation rule, now reached
// through the helper-failure dispatch instead of an explicit raise).
// RED pre-fix: the handler never ran, so the outcome came from the body exit.
// ---------------------------------------------------------------------------

#[test]
fn handler_catches_helper_failure_then_bare_reraise_forwards() {
    // def f():
    //     try: x = 1 / 0
    //     except: y = 'handler'; raise
    let handler = vec![
        Stmt::Assign(vec![Target::Name("y".to_string())], lit_str("handler")),
        bare_raise(),
    ];
    let cfg = lower("f", vec![try_bare(vec![assign_div("x")], handler)]);
    let (ctx, outcome) = run_jit(&cfg);
    assert_eq!(
        local_str(&ctx, &cfg, "y").as_deref(),
        Some("handler"),
        "the handler body must run on the helper-failure path"
    );
    match outcome {
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "ZeroDivisionError");
            assert_eq!(e.message, "division by zero");
        }
        CallOutcome::Raised => {
            assert_eq!(ret_str(&ctx), RAISED_VALUE, "forwarded the wrong exception")
        }
        CallOutcome::Completed => panic!("helper failure was swallowed"),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 20 — a TYPED handler around a helper failure still fails closed at cfg
// lowering (typed-match is host-owned in the JIT slice); the function routes
// through tier-0, which catches CPython-identically. GREEN pre-fix by design:
// pinned so a typed-handler JIT landing cannot silently start mis-routing
// helper failures.
// ---------------------------------------------------------------------------

#[test]
fn typed_handler_helper_failure_fails_closed_to_tier0() {
    let body = vec![Stmt::Try(TryStmt {
        body: vec![assign_div("x")],
        handlers: vec![ExceptHandler {
            ty: Some(Expr::Name("ZeroDivisionError".to_string())),
            name: None,
            body: vec![Stmt::Return(Some(lit_str("caught")))],
        }],
        orelse: Vec::new(),
        finalbody: Vec::new(),
    })];
    match lower_fn(&fn_def("typed", body)) {
        Err(CodegenError::Unsupported(what)) => assert_eq!(what, "typed except handler"),
        other => panic!("typed handler must fail closed before emit, got {other:?}"),
    }
}

// ===========================================================================
// Issue #74 — `try: return f(...)` inside a protected region.
//
// `Stmt::Return` set `Terminator::Return` in place, so a return inside a
// protected body left the region's `PushExcInfo` record live: the cfg
// verifier rejected the body (`region N: block M exits protected region
// without PopExcInfo`) and EVERY `try: return f(x)` silently fell back to
// tier-0. The same gap in a HANDLER body was worse than a fallback — the
// handler entry already pops the record, so the body lowered and simply
// skipped the try's `finally` (wrong answer, no diagnostic).
//
// The fix routes a return through `Lowerer::lower_return`: the value is
// lowered first (still inside the region, so a raising call reaches the
// handler), then each open scope is unwound innermost-first — `PopExcInfo`
// (or `ClearExc` when leaving a handler body), the owed `finally` in a fresh
// block, and a `finally` that returns/raises discards the pending value.
//
// The pins assert the FAST PATH three ways: `lower_fn` succeeds, the region
// verifier accepts the cfg, and the compiled body's own host seam records the
// call trace (a shape that had fallen back to the tree-walker would never
// touch it).
// ===========================================================================

/// Ordered callee names the compiled body's `Call` sites resolved through the
/// host seam. `finally` pins assert the exact trace, which proves the owed
/// finally was lowered onto the return path (not skipped, not tree-walked).
static CALL_TRACE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Serializes the trace-asserting pins: `CALL_TRACE` is process-global (the
/// host seam is a plain fn pointer) and cargo runs the pins in parallel.
static TRACE_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn trace_begin() -> std::sync::MutexGuard<'static, ()> {
    let guard = TRACE_GUARD.lock().unwrap_or_else(|e| e.into_inner());
    CALL_TRACE.lock().unwrap().clear();
    guard
}

fn trace() -> Vec<String> {
    CALL_TRACE.lock().unwrap().clone()
}

/// Host seam that records every call by callee name and yields `7`, with a
/// working attribute load (so a method-call shape lowers) — the value is
/// irrelevant to the region discipline under test.
fn host_traced() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            ctx.slots[dst as usize] = ap_obj::value::Value::Str(ap_obj::PyString::new(name));
            Ok(())
        },
        call: |ctx, _slot, callee, _arg_start, _argc, dst| {
            let name = ap_obj::ops::to_str(&ctx.slots[callee as usize]).unwrap_or_default();
            CALL_TRACE.lock().unwrap().push(name);
            ctx.slots[dst as usize] = ap_obj::value::Value::Int(ap_obj::Int::from_i64(7));
            Ok(())
        },
        load_attr: |ctx, _slot, _obj, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            ctx.slots[dst as usize] = ap_obj::value::Value::Str(ap_obj::PyString::new(name));
            Ok(())
        },
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

/// Lower and demand the fast path: the cfg must lower AND satisfy the region
/// verifier. Pre-fix a `return` inside a protected region panics here with the
/// exact message the issue reported.
fn lower_fast(name: &str, body: Vec<Stmt>) -> Func {
    let cfg = match lower_fn(&fn_def(name, body)) {
        Ok(f) => f,
        Err(CodegenError::Verify(m)) => {
            panic!("issue #74: fast path rejected by the cfg verifier: {m}")
        }
        Err(e) => panic!("lowering failed: {e}"),
    };
    verify_pop_exc_coverage(&cfg).expect("region verifier must accept the body");
    cfg
}

/// `<name>()` — a call with no arguments (the shape's value expression).
fn call_of(name: &str) -> Expr {
    Expr::Call(Box::new(Expr::Name(name.to_string())), Vec::new(), 0)
}

/// `return <expr>`
fn ret(e: Expr) -> Stmt {
    Stmt::Return(Some(e))
}

/// `h()` as a statement — the `finally` bodies' observable side effect.
fn call_stmt(name: &str) -> Stmt {
    Stmt::ExprStmt(call_of(name))
}

/// Run a fast-path pin's cfg and require a normal return of `want`.
fn run_expect_completed(cfg: &Func, host: HostCallbacks, want: &str) {
    let (ctx, outcome) = run_jit_with(cfg, host);
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), want),
        CallOutcome::Raised => panic!("raised {} where {want} was expected", ret_str(&ctx)),
        CallOutcome::Parked(e) => {
            panic!("parked {}:{} where {want} was expected", e.class, e.message)
        }
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 21 — the issue's exact shape: `try: return g()` / `except: return -1`.
// RED pre-fix: lower_fn → Verify("region 0: block 2 exits protected region
// without PopExcInfo"), i.e. a tier-0 fallback in the real driver.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_return_call_in_try_except_lowers_and_returns() {
    let _trace = trace_begin();
    let cfg = lower_fast(
        "f",
        vec![try_bare(
            vec![ret(call_of("g"))],
            vec![ret(Expr::LitInt(-1))],
        )],
    );
    run_expect_completed(&cfg, host_traced(), "7");
    assert_eq!(trace(), vec!["g"], "the body call must run in the JIT");
}

// ---------------------------------------------------------------------------
// Pin 22 — `try: return g()` / `finally: h()`: the finally runs on the return
// path, after the value is computed.
// RED pre-fix: verifier reject (same message).
// ---------------------------------------------------------------------------
#[test]
fn issue_74_return_call_in_try_finally_runs_finally() {
    let _trace = trace_begin();
    let cfg = lower_fast(
        "f",
        vec![try_finally(vec![ret(call_of("g"))], vec![call_stmt("fin")])],
    );
    run_expect_completed(&cfg, host_traced(), "7");
    assert_eq!(
        trace(),
        vec!["g", "fin"],
        "finally must run after the value"
    );
}

// ---------------------------------------------------------------------------
// Pin 23 — `try: return g()` / `except: return -1` / `finally: h()`.
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_return_call_in_try_except_finally_runs_finally() {
    let _trace = trace_begin();
    let cfg = lower_fast(
        "f",
        vec![try_except_finally(
            vec![ret(call_of("g"))],
            vec![ret(Expr::LitInt(-1))],
            vec![call_stmt("fin")],
        )],
    );
    run_expect_completed(&cfg, host_traced(), "7");
    assert_eq!(trace(), vec!["g", "fin"]);
}

// ---------------------------------------------------------------------------
// Pin 24 — `try: return g()` where the callee raises: the exception must
// reach the try's own handler (the value expression stays inside the region;
// the helper-failure edge is the region dispatch).
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_raising_return_call_reaches_handler() {
    let cfg = lower_fast(
        "f",
        vec![try_bare(
            vec![ret(call_of("g"))],
            vec![ret(Expr::LitInt(-1))],
        )],
    );
    let (ctx, outcome) = run_jit_with(&cfg, host_failing_call());
    match outcome {
        CallOutcome::Completed => assert_eq!(ret_str(&ctx), "-1"),
        CallOutcome::Raised => panic!("the call's exception left the frame"),
        CallOutcome::Parked(e) => panic!("parked {}:{}", e.class, e.message),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 25 — `try: return a + b`: not call-specific; any return value in a
// protected region was rejected.
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_return_binop_in_try_except() {
    let sum = Expr::BinOp(
        ap_ir::expr::BinOp::Add,
        Box::new(Expr::LitInt(1)),
        Box::new(Expr::LitInt(2)),
        1,
    );
    let cfg = lower_fast(
        "f",
        vec![try_bare(vec![ret(sum)], vec![ret(Expr::LitInt(-1))])],
    );
    run_expect_completed(&cfg, host_traced(), "3");
}

// ---------------------------------------------------------------------------
// Pin 26 — `try: return len(x)`: a builtin call in value position.
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_return_len_call_in_try_except() {
    let _trace = trace_begin();
    let len_x = Expr::Call(
        Box::new(Expr::Name("len".to_string())),
        vec![Arg::Pos(lit_str("abcd"))],
        0,
    );
    let cfg = lower_fast(
        "f",
        vec![try_bare(vec![ret(len_x)], vec![ret(Expr::LitInt(-1))])],
    );
    run_expect_completed(&cfg, host_traced(), "7");
    assert_eq!(trace(), vec!["len"]);
}

// ---------------------------------------------------------------------------
// Pin 27 — `try: return obj.m()`: the method call goes LoadLocal/Attribute/
// Call inside the region.
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_return_method_call_in_try_except() {
    let _trace = trace_begin();
    let method = Expr::Call(
        Box::new(Expr::Attribute(
            Box::new(Expr::Name("obj".to_string())),
            "m".to_string(),
            0,
        )),
        Vec::new(),
        0,
    );
    let cfg = lower_fast(
        "f",
        vec![try_bare(vec![ret(method)], vec![ret(Expr::LitInt(-1))])],
    );
    run_expect_completed(&cfg, host_traced(), "7");
    assert_eq!(trace(), vec!["m"]);
}

// ---------------------------------------------------------------------------
// Pin 28 — the nested shape from the issue:
//     try: try: return g() finally: pass except: return -1
// RED pre-fix: verifier reject at region 1 (the INNER region's block).
// ---------------------------------------------------------------------------
#[test]
fn issue_74_nested_try_return_call() {
    let _trace = trace_begin();
    let inner = try_finally(vec![ret(call_of("g"))], vec![Stmt::Pass]);
    let cfg = lower_fast(
        "f",
        vec![try_bare(vec![inner], vec![ret(Expr::LitInt(-1))])],
    );
    run_expect_completed(&cfg, host_traced(), "7");
    assert_eq!(trace(), vec!["g"]);
}

// ---------------------------------------------------------------------------
// Pin 29 — `try: return 1`: a non-call return was rejected by the same rule
// (the issue names the call shape, but the leak was value-independent).
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_return_const_in_try_except() {
    let cfg = lower_fast(
        "f",
        vec![try_bare(
            vec![ret(Expr::LitInt(1))],
            vec![ret(Expr::LitInt(-1))],
        )],
    );
    run_expect_completed(&cfg, host_traced(), "1");
}

// ---------------------------------------------------------------------------
// Pin 30 — `except: return v` with a `finally`: the handler body DID lower
// pre-fix (its record is popped at handler entry) but returned WITHOUT running
// the finally — a silent wrong answer, not a fallback.
// RED pre-fix: FIN never called (trace empty, output missing the finally).
// ---------------------------------------------------------------------------
#[test]
fn issue_74_handler_return_runs_finally() {
    let _trace = trace_begin();
    let cfg = lower_fast(
        "f",
        vec![try_except_finally(
            vec![raise_value_error()],
            vec![ret(lit_str("handler"))],
            vec![call_stmt("fin")],
        )],
    );
    run_expect_completed(&cfg, host_traced(), "handler");
    assert_eq!(
        trace(),
        vec!["ValueError", "fin"],
        "returning out of the handler must still run the try's finally"
    );
}

// ---------------------------------------------------------------------------
// Pin 31 — `except: return v` with NO finally: already lowered pre-fix; the
// return path now also mirrors POP_EXCEPT (`ClearExc`) — this pin keeps that
// from regressing the value or the lowering.
// GREEN pre-fix by design (regression guard).
// ---------------------------------------------------------------------------
#[test]
fn issue_74_handler_return_without_finally_still_lowers() {
    let _trace = trace_begin();
    let cfg = lower_fast(
        "f",
        vec![try_bare(
            vec![raise_value_error()],
            vec![ret(lit_str("handler"))],
        )],
    );
    run_expect_completed(&cfg, host_traced(), "handler");
    assert_eq!(trace(), vec!["ValueError"]);
}

// ---------------------------------------------------------------------------
// Pin 32 — a raising `finally` overrides the pending return.
// RED pre-fix: verifier reject on the body return.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_raising_finally_overrides_return() {
    let cfg = lower_fast(
        "f",
        vec![try_finally(
            vec![ret(lit_str("body"))],
            vec![raise_value_error()],
        )],
    );
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Raised => assert_eq!(ret_str(&ctx), RAISED_VALUE),
        CallOutcome::Completed => panic!("the finally's raise was swallowed"),
        CallOutcome::Parked(e) => panic!("parked {}:{}", e.class, e.message),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 33 — a `finally` that returns overrides the pending return.
// RED pre-fix: verifier reject on the body return.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_returning_finally_overrides_pending_return() {
    let cfg = lower_fast(
        "f",
        vec![try_finally(
            vec![ret(lit_str("body"))],
            vec![ret(lit_str("override"))],
        )],
    );
    run_expect_completed(&cfg, host_traced(), "override");
}

// ---------------------------------------------------------------------------
// Pin 34 — nested cleanups run innermost-first on the return path.
// RED pre-fix: verifier reject at the inner region.
// ---------------------------------------------------------------------------
#[test]
fn issue_74_nested_cleanups_run_innermost_first() {
    let _trace = trace_begin();
    let inner = try_finally(vec![ret(lit_str("v"))], vec![call_stmt("fin_inner")]);
    let cfg = lower_fast(
        "f",
        vec![try_finally(vec![inner], vec![call_stmt("fin_outer")])],
    );
    run_expect_completed(&cfg, host_traced(), "v");
    assert_eq!(trace(), vec!["fin_inner", "fin_outer"]);
}

// ===========================================================================
// Issue #85 — the two exits #74 did not cover.
//
// (a) `break` / `continue` out of a protected region. `Stmt::Break` /
// `Stmt::Continue` jumped straight to the loop's `brk`/`cont` block, so the
// edge left a `PushExcInfo` record live: the cfg verifier rejected the whole
// body (`region N: block M exits protected region without PopExcInfo`) and
// every such function silently fell back to tier-0 — byte-identical output,
// no fast path. The same edge also skipped the `finally` of a `try` opened
// inside the loop (a wrong answer, not just a fallback).
//
// (b) A HELPER FAILURE inside a HANDLER body. The handler block's
// `raise_dispatch` was the ENCLOSING region (`None` at top level), so a
// status-1 call jumped straight out of the frame and the try's `finally`
// never ran — CPython runs it and then lets the new exception escape. The
// #74 return path never helped here: the call fails before the return.
//
// Mechanism: `Lowerer::cleanups` (from #74) is now unwound by
// `Lowerer::unwind_cleanups(keep)` for every non-local transfer, where
// `keep` is the loop's own scope depth for break/continue (a `break` out of
// an inner loop must not pop an outer `try`, and a `continue` whose `try`
// WRAPS the loop must not run its `finally` at the jump at all — that copy
// runs once, after the loop). A handler body's cleanups entry additionally
// carries an unwind TRAMPOLINE: StageExc + the owed `finally` + re-raise
// outward, which is what `Block::raise_dispatch` and `raise_to_enclosing`
// now target while the handler still owes the `finally`.
//
// Every pin asserts the FAST PATH three ways: `lower_fn` returns Ok,
// `verify_pop_exc_coverage` accepts the cfg, and the compiled body's own
// host seam records the call trace (a tier-0 fallback would never touch it).
// ===========================================================================

/// `while True: <body>`
fn while_true(body: Vec<Stmt>) -> Stmt {
    Stmt::While(Expr::LitBool(true), body, Vec::new())
}

/// `while <cond>: <body>`
fn while_cond(cond: Expr, body: Vec<Stmt>) -> Stmt {
    Stmt::While(cond, body, Vec::new())
}

/// `name = <expr>`
fn assign(name: &str, e: Expr) -> Stmt {
    Stmt::Assign(vec![Target::Name(name.to_string())], e)
}

/// `name < v`
fn lt(name: &str, v: i128) -> Expr {
    Expr::Compare(
        vec![ap_ir::expr::CmpOp::Lt],
        vec![Expr::Name(name.to_string()), Expr::LitInt(v)],
        0,
    )
}

/// `name = name + 1`
fn incr(name: &str) -> Stmt {
    assign(
        name,
        Expr::BinOp(
            ap_ir::expr::BinOp::Add,
            Box::new(Expr::Name(name.to_string())),
            Box::new(Expr::LitInt(1)),
            0,
        ),
    )
}

/// `return <int>`
fn ret_int(v: i128) -> Stmt {
    Stmt::Return(Some(Expr::LitInt(v)))
}

/// Issue #85's fast-path demand — as `lower_fast`, with the issue named so a
/// RED points at the gap under test rather than at #74's.
fn lower_fast_85(name: &str, body: Vec<Stmt>) -> Func {
    match lower_fn(&fn_def(name, body)) {
        Ok(f) => {
            verify_pop_exc_coverage(&f).expect("region verifier must accept the body");
            f
        }
        Err(CodegenError::Verify(m)) => {
            panic!("issue #85: fast path rejected by the cfg verifier: {m}")
        }
        Err(e) => panic!("lowering failed: {e}"),
    }
}

/// Callee name whose `Call` returns status 1 in [`host_traced_raising`] — the
/// helper-parked representation (`ctx.pending_exc`) a handler body can hit.
/// In the real runtime `1 / 0` reaches the same arm (h_binop parks
/// ZeroDivisionError).
const FAILING_CALLEE: &str = "fail";

/// Traced host seam whose `fail()` call FAILS, and whose other calls yield the
/// stand-in exception instance [`RAISED_VALUE`] (so a propagating `raise`
/// value is observable, like `host()`). One seam serves both #85(b) families:
/// the trace shows the sites, the outcome distinguishes a raise from a parked
/// helper failure.
fn host_traced_raising() -> HostCallbacks {
    HostCallbacks {
        store_global: |_ctx, _nidx, _vslot| Ok(()),
        load_global: |ctx, _slot, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            ctx.slots[dst as usize] = ap_obj::value::Value::Str(ap_obj::PyString::new(name));
            Ok(())
        },
        call: |ctx, _slot, callee, _arg_start, _argc, dst| {
            let name = ap_obj::ops::to_str(&ctx.slots[callee as usize]).unwrap_or_default();
            CALL_TRACE.lock().unwrap().push(name.clone());
            if name == FAILING_CALLEE {
                return Err(ap_obj::PyException::new(
                    "ZeroDivisionError",
                    "division by zero",
                ));
            }
            ctx.slots[dst as usize] =
                ap_obj::value::Value::Str(ap_obj::PyString::new(RAISED_VALUE));
            Ok(())
        },
        load_attr: |ctx, _slot, _obj, name_idx, dst| {
            let name = ctx
                .names
                .get(name_idx as usize)
                .cloned()
                .unwrap_or_default();
            ctx.slots[dst as usize] = ap_obj::value::Value::Str(ap_obj::PyString::new(name));
            Ok(())
        },
        store_attr: |_c, _s, _n, _v| Err(ap_obj::PyException::new("SystemError", "no host")),
    }
}

/// Run a helper-failure pin: the owed `finally` ran, then the parked
/// exception left the frame with CPython's class/message.
fn expect_parked_zero_division(cfg: &Func, host: HostCallbacks) {
    let (ctx, outcome) = run_jit_with(cfg, host);
    match outcome {
        CallOutcome::Parked(e) => {
            assert_eq!(e.class, "ZeroDivisionError");
            assert_eq!(e.message, "division by zero");
        }
        CallOutcome::Completed => {
            panic!("swallowed the exception: returned {}", ret_str(&ctx))
        }
        CallOutcome::Raised => panic!("lost the parked representation: {}", ret_str(&ctx)),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 35 — the issue's exact shape (a): `break` inside `try/finally`.
// RED pre-fix: lower_fn → Verify("region 0: block 6 exits protected region
// without PopExcInfo") → tier-0 fallback.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_break_in_try_finally_runs_finally() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "f",
        vec![
            while_true(vec![try_finally(vec![Stmt::Break], vec![call_stmt("fin")])]),
            ret_int(1),
        ],
    );
    run_expect_completed(&cfg, host_traced(), "1");
    assert_eq!(
        trace(),
        vec!["fin"],
        "break out of try/finally must run the finally exactly once"
    );
}

// ---------------------------------------------------------------------------
// Pin 36 — `break` inside `try/except`: no finally to run, but the record
// must still be popped (the verifier's leak is region-record, not finally).
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_break_in_try_except_lowers() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "f",
        vec![
            while_true(vec![try_bare(vec![Stmt::Break], vec![Stmt::Pass])]),
            ret_int(2),
        ],
    );
    run_expect_completed(&cfg, host_traced(), "2");
    assert_eq!(trace(), Vec::<String>::new(), "the handler must not run");
}

// ---------------------------------------------------------------------------
// Pin 37 — `continue` inside `try/finally`, once per iteration.
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_continue_in_try_finally_runs_finally_each_iteration() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "f",
        vec![
            assign("i", Expr::LitInt(0)),
            while_cond(
                lt("i", 2),
                vec![try_finally(
                    vec![incr("i"), Stmt::Continue],
                    vec![call_stmt("fin")],
                )],
            ),
            Stmt::Return(Some(Expr::Name("i".to_string()))),
        ],
    );
    run_expect_completed(&cfg, host_traced(), "2");
    assert_eq!(
        trace(),
        vec!["fin", "fin"],
        "the finally runs at every continue jump, once per iteration"
    );
}

// ---------------------------------------------------------------------------
// Pin 38 — `continue` with the try OUTSIDE the loop: nothing is owed at the
// jump (the region encloses the loop), and the region's own normal-exit copy
// runs the finally exactly ONCE after the loop. This is the depth-scoping
// half of the mechanism: unwinding by `loops` alone would double-run it.
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_continue_with_try_outside_loop_runs_finally_once() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "f",
        vec![
            assign("i", Expr::LitInt(0)),
            try_finally(
                vec![while_cond(lt("i", 3), vec![incr("i"), Stmt::Continue])],
                vec![call_stmt("fin")],
            ),
            Stmt::Return(Some(Expr::Name("i".to_string()))),
        ],
    );
    run_expect_completed(&cfg, host_traced(), "3");
    assert_eq!(
        trace(),
        vec!["fin"],
        "a try wrapping the loop runs its finally once, after the loop"
    );
}

// ---------------------------------------------------------------------------
// Pin 39 — `break` out of a NESTED try: both owed finalies run,
// innermost first, and both records are popped.
// RED pre-fix: verifier reject at the inner region.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_break_from_nested_try_runs_both_innermost_first() {
    let _trace = trace_begin();
    let inner = try_finally(vec![Stmt::Break], vec![call_stmt("fin_inner")]);
    let outer = try_finally(vec![inner], vec![call_stmt("fin_outer")]);
    let cfg = lower_fast_85("f", vec![while_true(vec![outer]), ret_int(3)]);
    run_expect_completed(&cfg, host_traced(), "3");
    assert_eq!(trace(), vec!["fin_inner", "fin_outer"]);
}

// ---------------------------------------------------------------------------
// Pin 40 — a `finally` on the break path that RAISES discards the jump and
// propagates (CPython never reaches the statement after the loop).
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_break_finally_raises_overrides_jump() {
    let cfg = lower_fast_85(
        "f",
        vec![
            while_true(vec![try_finally(
                vec![Stmt::Break],
                vec![raise_value_error()],
            )]),
            ret_int(4),
        ],
    );
    let (ctx, outcome) = run_jit(&cfg);
    match outcome {
        CallOutcome::Raised => assert_eq!(ret_str(&ctx), RAISED_VALUE),
        CallOutcome::Completed => panic!("the finally's raise was swallowed"),
        CallOutcome::Parked(e) => panic!("parked {}:{}", e.class, e.message),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
}

// ---------------------------------------------------------------------------
// Pin 41 — `break` inside a HANDLER body: POP_EXCEPT (ClearExc) then the
// try's finally, then the loop exit — the pop:false half of the cleanup
// stack, reached by a jump instead of a return.
// RED pre-fix: verifier reject.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_break_in_handler_body_runs_finally() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "f",
        vec![
            while_true(vec![try_except_finally(
                vec![raise_value_error()],
                vec![Stmt::Break],
                vec![call_stmt("fin")],
            )]),
            ret_int(5),
        ],
    );
    run_expect_completed(&cfg, host_traced(), "5");
    assert_eq!(
        trace(),
        vec!["ValueError", "fin"],
        "leaving the handler by break still owes the try's finally"
    );
}

// ---------------------------------------------------------------------------
// Pin 42 — a `break` out of an INNER loop must not pop the outer try's
// record nor run its finally: the inner loop's depth includes it.
// RED pre-fix: verifier reject (region 1 leak at the break block).
// ---------------------------------------------------------------------------
#[test]
fn issue_85_break_inner_loop_keeps_outer_region() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "f",
        vec![
            assign("i", Expr::LitInt(0)),
            try_finally(
                vec![while_cond(
                    lt("i", 2),
                    vec![
                        try_finally(
                            vec![while_true(vec![Stmt::Break])],
                            vec![call_stmt("fin_inner")],
                        ),
                        incr("i"),
                    ],
                )],
                vec![call_stmt("fin_outer")],
            ),
            Stmt::Return(Some(Expr::Name("i".to_string()))),
        ],
    );
    run_expect_completed(&cfg, host_traced(), "2");
    assert_eq!(trace(), vec!["fin_inner", "fin_inner", "fin_outer"]);
}

// ---------------------------------------------------------------------------
// Pin 43 — gap (b): the issue's shape. A helper failure inside a HANDLER
// body must run the try's finally before the exception leaves the frame.
// RED pre-fix: `fin` never ran (the failure left the frame directly).
// ---------------------------------------------------------------------------
#[test]
fn issue_85_helper_failure_in_handler_body_runs_finally() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "hh",
        vec![try_except_finally(
            vec![raise_value_error()],
            vec![call_stmt(FAILING_CALLEE)],
            vec![call_stmt("fin")],
        )],
    );
    expect_parked_zero_division(&cfg, host_traced_raising());
    assert_eq!(
        trace(),
        vec!["ValueError", "fail", "fin"],
        "the owed finally must run on the helper-failure edge"
    );
}

// ---------------------------------------------------------------------------
// Pin 44 — the same owed finally when the failure happens inside a NESTED
// try in the handler body: the inner finally runs (its own dispatch), then
// the outer finally, then the exception propagates.
// RED pre-fix: only `fin_inner` ran.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_helper_failure_in_nested_try_of_handler_runs_outer_finally() {
    let _trace = trace_begin();
    let inner = try_finally(
        vec![call_stmt(FAILING_CALLEE)],
        vec![call_stmt("fin_inner")],
    );
    let cfg = lower_fast_85(
        "hh",
        vec![try_except_finally(
            vec![raise_value_error()],
            vec![inner],
            vec![call_stmt("fin_outer")],
        )],
    );
    expect_parked_zero_division(&cfg, host_traced_raising());
    assert_eq!(
        trace(),
        vec!["ValueError", "fail", "fin_inner", "fin_outer"]
    );
}

// ---------------------------------------------------------------------------
// Pin 45 — an explicit `raise` out of a handler body takes the same unwind:
// the finally runs, then the new exception propagates (the raise value, not
// the handled exception).
// RED pre-fix: `fin` never ran.
// ---------------------------------------------------------------------------
#[test]
fn issue_85_raise_in_handler_body_runs_finally() {
    let _trace = trace_begin();
    let cfg = lower_fast_85(
        "hh",
        vec![try_except_finally(
            vec![raise_value_error()],
            vec![bare_raise()],
            vec![call_stmt("fin")],
        )],
    );
    let (ctx, outcome) = run_jit_with(&cfg, host_traced_raising());
    match outcome {
        CallOutcome::Raised => assert_eq!(ret_str(&ctx), RAISED_VALUE),
        CallOutcome::Completed => panic!("the re-raise was swallowed"),
        CallOutcome::Parked(e) => panic!("parked {}:{}", e.class, e.message),
        CallOutcome::Malformed => panic!("malformed helper status"),
    }
    assert_eq!(trace(), vec!["ValueError", "fin"]);
}
