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

use ap_codegen_native::cfg::{lower_fn, Func};
use ap_codegen_native::clif::{compile_baseline, CallOutcome};
use ap_codegen_native::infer::max_temp;
use ap_codegen_native::runtime::{ExecCtx, HostCallbacks};
use ap_codegen_native::CodegenError;
use ap_ir::expr::{Arg, Expr};
use ap_ir::item::{ExceptHandler, FnBody, FnDef, Stmt, TryStmt};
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
