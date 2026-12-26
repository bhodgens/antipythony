//! PEP-342 resumable generators (lazy suspension).
//!
//! The v0 executor materialized generator bodies eagerly: the first pull ran
//! the whole body, catching `Flow::YieldBack` into a sink, then replayed the
//! stream. That is unobservable only for programs that never interleave
//! observation with production — pytest's pluggy wrapper hooks (issue #7),
//! contextlib._GeneratorContextManager, and async are not such programs.
//!
//! This module replaces the def-generator path with a STACKFUL FIBER per
//! generator (corosensei): the fiber's Rust stack *is* the suspended frame —
//! locals, call depth, loop cursors, and the try/except stack simply live on
//! it between resumes. `Expr::Yield` suspends by handing the value to the
//! parent stack; `send`/`throw`/`close` resume the fiber with a GenInput
//! that the yield site turns into the yield-expression's value, a raise at
//! the suspension point, or GeneratorExit.
//!
//! NESTING (yield from): each fiber's identity is an explicit (fiber_id,
//! yielder) pair on a thread-local stack. The invariant: the TOP entry is
//! always the fiber that is about to execute the next statement. Suspending
//! a fiber moves its entry to PARKED (so a nested fiber can run with a
//! correct top); resuming moves it back on top. gen_yield always suspends
//! the ACTIVE top.
//!
//! Generator expressions keep the materialization path (documented).

use std::cell::RefCell;
use std::sync::atomic::Ordering;

use corosensei::{Coroutine, CoroutineResult};

use crate::frame::FnEntry;
use crate::Flow;
use ap_obj::value::Value;

/// What the resumer hands INTO the fiber.
pub enum GenInput {
    /// send(v): v becomes the yield expression's value (None on first resume).
    Send(Value),
    /// throw(e): raise e AT the suspension point.
    Throw(crate::exc_hier::ExceptionValue),
    /// close(): raise GeneratorExit at the suspension point.
    Close,
}

/// What the fiber hands back OUT at a suspension.
pub enum GenOutput {
    /// yield v — the fiber is now suspended.
    Yield(Value),
}

type FiberYielder = corosensei::Yielder<GenInput, GenOutput>;

/// E6: fibers carry a pooled stack (PooledStack), not corosensei's
/// DefaultStack — the Coroutine type parameter names the stack owner.
pub type GenFiber = Coroutine<GenInput, GenOutput, (), PooledStack>;

/// Per-generator state (stored in interp.generators behind GenFrame::Live).
pub struct GenState {
    pub fiber: Option<GenFiber>,
    pub started: bool,
    pub running: bool,
    /// Terminal: closed()/exhausted without the fiber ever having run (the
    /// unstarted close()/throw() early-retire). All later resumes are
    /// StopIteration — the fiber must never be started after retirement.
    pub retired: bool,
    /// W112-T1 (scrapy DepthMiddleware async-gen super()): the bound-method
    /// zero-arg super() context staged when the (async) generator function
    /// was CALLED. The fiber body runs on the DRIVER's stack (Task.__step /
    /// gen_pull), where no method ctx sits — CPython keeps __class__ + self
    /// on the generator's OWN frame across resumes, so resume_live pushes
    /// this ctx around every resume slice and pops it after.
    pub super_ctx: Option<(std::sync::Arc<ap_obj::classes::TypeObject>, Value, bool)>,
}

thread_local! {
    /// G10 (oom-bughunt-2026-11-06): tb_frames depth at resume_live entry.
    /// The generator-raise arm inserts the fiber frame AT this index instead
    /// of 0 — an index-0 insert lands BELOW the driver's pre-resume snapshot,
    /// so the try/except cleanup (truncate to snapshot) never removed it
    /// (leak + O(n) shift per event = O(n^2)). Inserting AT the resume depth
    /// keeps the frame inside the snapshot window: cleanup removes it, and
    /// the Vec no longer grows per caught generator exception.
    static GEN_TB_BASE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Stack of fiber ids whose bodies are executing on this thread. TOP =
    /// the fiber that executes the next statement.
    ///
    /// 02.10 2a (cross-thread resume): entries are pushed/popped by
    /// `resume_live` around each `fiber.resume` SLICE — never at fiber
    /// creation. The old create-time push lived on the FIRST resuming
    /// thread's TLS forever; a later resume from ANOTHER thread (legal since
    /// 02.09) found an empty CURRENT/ACTIVE, `in_fiber()` went false, and the
    /// body's `yield` fell into the legacy `Flow::YieldBack` path — the fiber
    /// ran to completion silently swallowing every yield (observed: a
    /// cross-thread second next() returned StopIteration with zero side
    /// effects). Per-slice push/pop is thread-correct by construction.
    static ACTIVE: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

/// Fiber id -> yielder raw pointer, for fibers whose closure has STARTED.
/// Process-global (fiber resume may migrate threads; thread-locals cannot
/// carry the mapping across). Written once at closure start, removed when
/// the closure ENDS — including an abnormal end: the removal is Drop-guarded
/// (issue #169 RT-09), so a fiber force-dropped mid-suspension (Coroutine
/// drop -> corosensei force_unwind unwinds the fiber stack, running the
/// locals' destructors) or a Rust panic inside the body releases the entry.
/// `gen_yield` reads it to suspend — the yielder lives in the coroutine's
/// initial frame, which stays alive inside GenState for the whole
/// suspension window.
static YIELDERS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<u64, usize>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

fn yielder_for(fiber_id: u64) -> *const FiberYielder {
    let p = YIELDERS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&fiber_id)
        .copied()
        .unwrap_or(0);
    p as *const FiberYielder
}

// 02.09a P1-rest: the old fiber-id minter (NEXT_FIBER) is GONE — 02.10 2a
// unifies the id space: a fiber is stashed/identified by its GENERATOR
// REGISTRY id (the same odd id resume_live/gen_yield/resume_tls_* use). The
// separate minters produced colliding keys across the two spaces (registry
// id 1 vs fiber id 1) and yielder_for() could return the WRONG fiber's
// yielder, relay yields to the wrong coroutine.

/// Run the fiber body with its identity established as the ACTIVE top.
/// The fiber id of the generator body CURRENTLY executing on this
/// thread (0 = none). Used to key pending generator errors per fiber
/// so a nested resume (unraisable hook during alloc) cannot steal the
/// outer body's staged error.
pub fn current_running_fiber_id() -> u64 {
    ACTIVE.with(|a| a.borrow().last().copied().unwrap_or(0))
}

/// Run one fiber-closure lifetime: stash the yielder pointer (gen_yield reads
/// it), run the body, unstash. NO thread-local bookkeeping here — the closure
/// may start on one thread and finish on another; identity is re-established
/// per resume slice by resume_tls_push/pop in resume_live.
///
/// issue #169 (RT-09): the unstash is Drop-guarded rather than a plain
/// statement after `f()`. The old shape leaked `YIELDERS[fiber_id]` whenever
/// the closure ended ABNORMALLY — a fiber dropped while suspended (corosensei
/// force_unwinds its stack at Drop; the `f()` call site never returns) or a
/// Rust panic escaping the body — and abandoned suspended generators
/// (`for x in gen(): break` with the generator later GC'd) grew the map
/// unboundedly for the process lifetime. Dropping the guard runs the
/// removal on every exit path, normal or unwound.
fn run_fiber_body<R>(fiber_id: u64, y: *const FiberYielder, f: impl FnOnce() -> R) -> R {
    stash_yielder(fiber_id, y);
    let _guard = YielderUnstashGuard { fiber_id };
    f()
}

/// RAII half of the RT-09 fix: removes the fiber's YIELDERS entry when the
/// fiber closure's stack unwinds, whatever the reason.
struct YielderUnstashGuard {
    fiber_id: u64,
}

impl Drop for YielderUnstashGuard {
    fn drop(&mut self) {
        unstash_yielder(self.fiber_id);
    }
}

/// Push/pop the fiber's identity around ONE resume slice (same thread,
/// same scope — see ACTIVE docs for why this moved out of run_fiber_body).
pub fn resume_tls_push(fiber_id: u64) {
    ACTIVE.with(|a| a.borrow_mut().push(fiber_id));
}

pub fn resume_tls_pop(fiber_id: u64) {
    ACTIVE.with(|a| {
        let mut b = a.borrow_mut();
        if b.last().copied() == Some(fiber_id) {
            b.pop();
        } else if let Some(pos) = b.iter().rposition(|id| *id == fiber_id) {
            b.remove(pos);
        }
    });
}

fn stash_yielder(fiber_id: u64, y: *const FiberYielder) {
    YIELDERS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(fiber_id, y as usize);
}

fn unstash_yielder(fiber_id: u64) {
    YIELDERS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&fiber_id);
}

/// True when the current Rust stack is inside a generator fiber body.
pub fn in_fiber() -> bool {
    ACTIVE.with(|a| !a.borrow().is_empty())
}

/// The `yield` expression: suspend the ACTIVE-top fiber.
pub fn gen_yield(v: Value) -> Result<Value, Flow> {
    let fiber_id = ACTIVE.with(|a| a.borrow().last().copied());
    let Some(fiber_id) = fiber_id else {
        return Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
            "SyntaxError",
            "'yield' outside function",
        )));
    };
    let y = yielder_for(fiber_id);
    if y.is_null() {
        return Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
            "SyntaxError",
            "'yield' outside function",
        )));
    }
    // SAFETY: the yielder lives in the suspended coroutine's initial frame;
    // the coroutine object stays alive in interp.generators for the whole
    // suspension window.
    let resume_in = unsafe { (*y).suspend(GenOutput::Yield(v)) };
    match resume_in {
        GenInput::Send(val) => Ok(val),
        GenInput::Throw(e) => Err(Flow::Raise(e)),
        GenInput::Close => Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
            "GeneratorExit",
            "",
        ))),
    }
}

/// Run one generator body inside its fiber. Terminal states:
/// - Ok / Flow::Return: body done (PEP-342: return X == StopIteration(X);
///   the caller maps Done -> StopIteration carrying interp's si_value).
/// - Flow::Raise(StopIteration): PEP-479 — surfaced as RuntimeError by
///   pump_outcome.
/// - other Flow::Raise: propagate to the resumer (pending-error slot).
fn gen_fiber_body(
    interp: std::sync::Arc<crate::frame::Interpreter>,
    entry: FnEntry,
    func_obj: ap_obj::int::Gc<ap_obj::PyObject>,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
) {
    let def = entry.def.clone();
    let lambda_body = interp
        .lambda_bodies
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&func_obj.fn_id.unwrap_or(u32::MAX))
        .cloned();
    let bound =
        crate::interp::bind_params_for_generator(&interp, &entry, &def, &func_obj, &args, &kwargs);
    let (locals, my_cells, free_cells) = match bound {
        Ok(b) => b,
        Err(f) => {
            // Argument binding errors surface on FIRST resume (CPython
            // defers them too — the call itself cannot raise).
            crate::interp::set_pending_generator_error(f);
            return;
        }
    };
    let frame = std::sync::Arc::new(crate::frame::Frame::new_function(
        entry.globals.clone(),
        &entry.scope_path,
        &entry.qualname,
        crate::interp::scope_globals_pub(&interp, &entry),
        crate::interp::scope_nonlocals_pub(&interp, &entry),
        my_cells,
        free_cells,
        locals,
    ));
    // Frame-eval seam: stamp the def's registry key (PyCode_Addr2Line
    // route for generator/coroutine frames riding py_frames).
    frame
        .fn_key
        .set(std::sync::Arc::as_ptr(&entry.def) as usize);
    // T121-fix: the fiber's line cell is the frame's OWN line_track (the
    // same cell touch_line writes lock-free through the frame; the frame_stack
    // alias set is unchanged).
    let line_track = frame.line_track.clone();
    let mut pushed = false;
    for _ in 0..2000 {
        match interp.frame_stack.lock() {
            Ok(mut fs) => {
                fs.push(line_track.clone());
                pushed = true;
                break;
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_micros(50)),
        }
    }
    // T121-2: mirror the fiber's push (value rides the cell; the fiber's
    // own statements stamp it through Stmt::Line/touch_line).
    if pushed {
        interp.fs_depth.fetch_add(1, Ordering::Relaxed);
    }
    let reg = crate::interp::interp_registry(&interp);
    let result: Result<Value, Flow> = if let Some(body) = lambda_body {
        crate::interp::eval_expr_on_frame(&interp, &frame, &body, &reg)
    } else {
        crate::interp::exec_block(&interp.clone(), &frame, &def.body.blocks, &reg)
            .map(|_| Value::None)
    };
    for _ in 0..2000 {
        match interp.frame_stack.lock() {
            Ok(mut fs) => {
                // T121-2: mirror the fiber's pop — restore fs_top_line from
                // the NEW top (the resumer's cell), same protocol as
                // frame_stack_pop.
                let popped = fs.pop();
                let new_top = fs.last().cloned();
                if popped.is_some() {
                    interp.fs_depth.fetch_sub(1, Ordering::Relaxed);
                    let v = new_top.map(|c| c.get()).unwrap_or(0);
                    interp.fs_top_line.store(v, Ordering::Relaxed);
                    // T121-3: keep the executing thread's mirror in lockstep
                    // (call-granularity; same program point as the shared
                    // atomic — the fiber resume runs on this thread).
                    crate::interp::fs_top_line_local_set(v);
                }
                break;
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_micros(50)),
        }
    }
    if let Err(Flow::Raise(e)) = &result {
        if e.class == "NameError"
            && ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GenDebug)
        {
            let gname = entry
                .globals
                .get(&Value::Str(ap_obj::PyString::new("__name__")))
                .map(|v| crate::builtins::py_str_of(&v).unwrap_or_default())
                .unwrap_or_default();
            let has_sys = entry
                .globals
                .get(&Value::Str(ap_obj::PyString::new("sys")))
                .is_some();
            eprintln!("W-GEN NameError gen module={} has-sys={}", gname, has_sys);
        }
    }
    match result {
        Ok(_) | Err(Flow::Return(_)) => {
            // PEP-342: `return X` == StopIteration(X) (S-02-22). Park X for
            // the resumer; a plain Ok/None return parks nothing (None).
            if let Err(Flow::Return(v)) = result {
                interp
                    .si_value
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .replace(v);
            }
        }
        Err(Flow::Raise(mut e)) => {
            // Frame-exit traceback bookkeeping. T2 gate finding 2: the
            // per-exception tb is what pytest's formatter reads (pluggy
            // hooks ARE generators) — a generator frame that only landed
            // in the global tb_frames table vanished from e.__traceback__.
            // Insert(0) matches call_function (innermost first at record
            // time; the table renders outermost-first). The frame's OWN
            // last_line is the true source line (line_track carries the
            // global-ordinal mapping, which misattributes across modules).
            // frame.last_line is the statement's REAL source line (the
            // Stmt::Line markers); line_track carries the legacy global
            // ordinal mapping — prefer the real one, fall back to it.
            let line = {
                let fl = frame.last_line.get();
                if fl > 0 {
                    fl
                } else {
                    line_track.get()
                }
            };
            let file = crate::interp::fn_entry_file(&interp, &entry);
            if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GenDebug) {
                let msg = e
                    .args
                    .first()
                    .map(|v| {
                        crate::builtins::py_str_of(v)
                            .map(|s| s.as_str().to_string())
                            .unwrap_or_default()
                    })
                    .unwrap_or_default();
                let tbtxt: Vec<String> =
                    e.tb.iter()
                        .map(|(q, l, f)| format!("  {}:{} ({})", q, l, f))
                        .collect();
                eprintln!(
                    "[GEN-RAISE] fiber={} class={} msg={} at {}:{} ({}) tb_len={}\n{}",
                    current_running_fiber_id(),
                    e.class,
                    msg,
                    entry.qualname,
                    line,
                    file,
                    e.tb.len(),
                    tbtxt.join("\n")
                );
            }
            e.tb.insert(0, (entry.qualname.clone(), line, file.clone()));
            let base = GEN_TB_BASE.get();
            let idx = base.min(
                interp
                    .tb_frames
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .len(),
            );
            interp
                .tb_frames
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(idx, (entry.qualname.clone(), line, file));
            // fiber_id is owned by run_fiber_body's closure scope; the
            // CURRENT stack still holds it while the body executes.
            let fid = current_running_fiber_id();
            crate::interp::set_pending_generator_error_for(fid, Flow::Raise(e));
        }
        Err(_) => {}
    }
}

/// Resume a live generator (in interp.generators[id]) with input.
/// Ok(Some(v)) = yielded v; Ok(None) = exhausted (StopIteration);
/// Err(Flow::Raise) = the body's exception (surfaces to the CALLER).
pub fn resume_live(
    interp: &std::sync::Arc<crate::frame::Interpreter>,
    id: u64,
    input: GenInput,
) -> Result<Option<Value>, Flow> {
    // Pull the live state out of the registry for the duration of the
    // resume (a re-entrant resume of the SAME generator must not find it).
    let mut live = {
        let mut gens = interp.generators.lock().unwrap_or_else(|p| p.into_inner());
        match gens.remove(&id) {
            Some(crate::interp::GenFrame::Live(st)) => {
                // 02.10 2a: register the resume slice UNDER THE SAME MAP LOCK
                // as the remove — a concurrent puller either sees the entry
                // (and takes the running arm below) or sees it gone WITH the
                // running marker already set (the absent arm's ValueError).
                // Without this, remove + begin are two critical sections and
                // a racing next() slips through both checks as "absent and
                // not running" -> silent StopIteration.
                if !crate::generators::gen_begin_running(id) {
                    gens.insert(id, crate::interp::GenFrame::Live(st));
                    return Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
                        "ValueError",
                        "generator already executing",
                    )));
                }
                // Leave a RUNNING PLACEHOLDER in the map for the slice so a
                // concurrent puller's contains_key gate routes it to
                // resume_live (running arm -> ValueError) instead of the
                // plain iterator table (silent StopIteration). The gap
                // between "removed" and "begun" is now closed: both
                // happen under this one lock.
                gens.insert(
                    id,
                    crate::interp::GenFrame::Live(crate::generators::GenState {
                        fiber: None,
                        started: st.started,
                        running: true,
                        retired: st.retired,
                        super_ctx: st.super_ctx.clone(),
                    }),
                );
                st
            }
            other => {
                // G8: entry absent after exhaustion-retire (or a bare
                // ensure_fiber miss). CPython semantics for a finished
                // generator: send/next -> StopIteration(StopIteration.value
                // path), throw(e) -> re-raise e AT the exhaustion point
                // (G001 pins "exhausted-throw late": the thrown ValueError
                // propagates), close() -> Ok.
                if let Some(g) = other {
                    interp
                        .generators
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .insert(id, g);
                }
                // 02.10 2a: an ABSENT entry while a resume slice is in flight
                // (the first puller holds the removed state) is NOT exhaustion
                // — it is a concurrent pull of a LIVE generator. CPython
                // raises ValueError('generator already executing'); the old
                // silent StopIteration was the concurrent-pull divergence.
                if crate::generators::gen_is_running(id) {
                    return Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
                        "ValueError",
                        "generator already executing",
                    )));
                }
                return match input {
                    GenInput::Throw(e) => Err(Flow::Raise(e)),
                    _ => Ok(None),
                };
            }
        }
    };
    if live.running {
        interp
            .generators
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, crate::interp::GenFrame::Live(live));
        return Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
            "ValueError",
            "generator already executing",
        )));
    }
    let Some(mut fiber) = live.fiber.take() else {
        // 02.10 2a: fiber=None is EITHER a mid-slice RUNNING placeholder
        // (concurrent pull — CPython: ValueError 'generator already
        // executing') or a genuinely dead state. The old silent Ok(None)
        // turned a racing next() into a false StopIteration.
        let running = live.running || crate::generators::gen_is_running(id);
        live.fiber = None;
        interp
            .generators
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, crate::interp::GenFrame::Live(live));
        if running {
            return Err(Flow::Raise(crate::exc_hier::ExceptionValue::msg(
                "ValueError",
                "generator already executing",
            )));
        }
        return match input {
            GenInput::Throw(e) => Err(Flow::Raise(e)),
            _ => Ok(None),
        };
    };
    if live.retired || fiber.done() {
        live.fiber = Some(fiber);
        interp
            .generators
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, crate::interp::GenFrame::Live(live));
        return match input {
            GenInput::Throw(e) => {
                // 03.07 (GE003) CPython 3.14 parity: throw() on a FINISHED
                // generator (exhausted / closed-before-start / thrown-at)
                // re-raises the thrown exception AT THE CALL SITE — the same
                // answer the absent-entry arm gives for the exhausted G8
                // path. The old empty-StopIteration rewrite diverged from
                // CPython (probe: `g = pre(); g.close(); g.throw(ValueError
                // ('x'))` raises the ValueError in 3.14, not StopIteration).
                Err(Flow::Raise(e))
            }
            _ => Ok(None),
        };
    }
    live.running = true;
    if let Err(f) = interp.enter_call() {
        // Recursion-limit refusal: the resume never happened — release the
        // running registration (a leaked id would poison every later pull).
        crate::generators::gen_end_running(id);
        live.running = false;
        interp
            .generators
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, crate::interp::GenFrame::Live(live));
        return Err(f);
    }
    // G10: record the tb_frames depth AT resume entry — the fiber-raise arm
    // inserts its frame here (not at 0), keeping it inside the driver's
    // cleanup window (see GEN_TB_BASE docs).
    GEN_TB_BASE.with(|b| {
        b.set(
            interp
                .tb_frames
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .len(),
        )
    });
    // PEP-342: a throw()/close() into a NOT-YET-STARTED generator never
    // runs the body. Stage the error for the resumer; the single resume
    // starts the closure, which unwinds immediately without body effects
    // (the closure itself never observes the throw — the error surfaces
    // from the pending slot on Return).
    if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GenDebug) {
        if let GenInput::Throw(e) = &input {
            let tbtxt: Vec<String> =
                e.tb.iter()
                    .map(|(q, l, f)| format!("  {}:{} ({})", q, l, f))
                    .collect();
            eprintln!(
                "[THROW-IN] fiber={} id={} class={} tb_len={}\n{}",
                current_running_fiber_id(),
                id,
                e.class,
                e.tb.len(),
                tbtxt.join("\n")
            );
        }
    }
    if !live.started {
        let pre_start: Option<crate::exc_hier::ExceptionValue> = match &input {
            GenInput::Throw(e) => Some(e.clone()),
            GenInput::Close => Some(crate::exc_hier::ExceptionValue::msg("GeneratorExit", "")),
            GenInput::Send(_) => None,
        };
        if let Some(e) = pre_start {
            crate::interp::set_pending_generator_error(Flow::Raise(e));
            // Retire the fiber WITHOUT starting it: corosensei has no
            // "abort before start", so force-reset the state; `retired`
            // makes every later resume a clean StopIteration.
            live.running = false;
            crate::generators::gen_end_running(id);
            live.fiber = Some(fiber);
            live.started = true;
            live.retired = true;
            interp
                .generators
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(id, crate::interp::GenFrame::Live(live));
            interp.exit_call();
            if let Some(f) = crate::interp::take_pending_generator_error() {
                return Err(f);
            }
            return Ok(None);
        }
    }
    let out = {
        // W112-T1: a generator method's zero-arg super() context rides the
        // fiber, not the driver stack. Push it just for this resume slice
        // (the body runs to the next yield or completion), then pop. A
        // nested plain call inside the body pushes/pops its own sentinel
        // above/below within the slice, leaving our ctx on top when the
        // body finally suspends — the pop below restores parity.
        let ctx = live.super_ctx.clone();
        if let Some(c) = &ctx {
            interp.super_push(c.clone());
        }
        // 02.10 2a: re-establish the fiber's identity on THIS thread for the
        // slice (cross-thread resumes are legal post-02.09). The stash may
        // still be absent on the very first resume (the closure runs inside
        // this call and stashes at its start) — gen_yield reads it at yield
        // time, which is always after the stash. Push/pop are symmetric in
        // this scope, so the TLS state is thread-correct no matter which
        // thread resumes next.
        crate::generators::resume_tls_push(id);
        let r = fiber.resume(input);
        crate::generators::resume_tls_pop(id);
        if ctx.is_some() {
            interp.super_pop();
        }
        r
    };
    interp.exit_call();
    live.running = false;
    if fiber.done() {
        crate::generators::gen_end_running(id);
        live.fiber = None;
        // G8 (oom-bughunt-2026-11-06 static audit): an exhausted generator
        // used to stay in interp.generators as a Live entry with
        // fiber=None, pinning func_obj/args/kwargs/super_ctx forever. The
        // StopIteration protocol state (a `return X` value) lives in
        // interp.si_value (interp-level, not the GenFrame), so dropping
        // the entry here loses nothing: later resumes find no entry and
        // resume_live's callers answer None / StopIteration exactly as
        // the fiber:None re-insert path did (verify: gen_send/gen_throw/
        // gen_close look up the entry — absent = already-exhausted arm).
        interp
            .generators
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        live.retired = true;
        return match out {
            CoroutineResult::Yield(GenOutput::Yield(v)) => Ok(Some(v)),
            CoroutineResult::Return(()) => {
                if let Some(f) = crate::interp::take_pending_generator_error() {
                    return Err(f);
                }
                // L10 (memperf M3): the take drained the DEFAULT slot or ANY
                // map entry. When it found nothing, any entry still keyed to
                // THIS fiber (staged earlier, e.g. an unraisable-hook error
                // mid-body that no resumer ever picked up) would survive
                // retirement forever — the Flow payload + map slot leak per
                // fiber. Sweep this fiber's slot on retire: the fiber is
                // retired; nothing reads its slot afterwards.
                crate::interp::remove_pending_generator_error_for(id);
                Ok(None)
            }
        };
    }
    live.fiber = Some(fiber);
    live.started = true;
    interp
        .generators
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(id, crate::interp::GenFrame::Live(live));
    // 02.10 2a: release the running registration ONLY AFTER the suspended
    // state is back in the registry — a gap here let a racing next() see
    // "absent AND not running" and answer a false StopIteration.
    crate::generators::gen_end_running(id);
    match out {
        CoroutineResult::Yield(GenOutput::Yield(v)) => Ok(Some(v)),
        CoroutineResult::Return(()) => {
            if let Some(f) = crate::interp::take_pending_generator_error() {
                return Err(f);
            }
            Ok(None)
        }
    }
}

/// Fiber stack sizes (F1, oom-bughunt-2026-11-06; t7 gh #602 FACE 1 sizing
/// policy). The original single 64MB-per-generator stack made every
/// suspended def-generator pin its full reservation and risked VA exhaustion
/// (8k held generators = 512GB VA). Two shapes need depth:
/// - plain generator bodies: vendored-stdlib nesting (genexpr/listcomp inside
///   a generator) costs real Rust stack — measured: the T2 pytest gate
///   (pluggy plugin chain) SIGBUSes below 4MB in debug builds;
/// - deep recursion THROUGH a generator chain (rare): opt-in via
///   AP_GEN_STACK_MB. AP_GEN_STACK_MB=64 still restores the old size exactly.
///   Committed RSS is UNCHANGED by the reservation size for shallow
///   generators (a fiber commits only its touched pages, ~330KB measured);
///   the knob bounds the RESERVATION, which is what compounds across
///   simultaneously-held fibers.
///
/// t7 (gh #602 FACE 1): rich's Syntax.__rich_console__ runs highlight()
/// INSIDE a generator fiber; the cold-pygments path (LEXERS ~450-entry alias
/// scan -> importlib -> PythonLexer(**kwargs)) needs more than 8MB of debug
/// frame — SIGBUS/rc=138 measured at the 8MB default on darwin/debug. The
/// default is therefore raised 2x to 16MB (~1/4 of the 64MB old-size
/// restore), which fits the pygments chain with headroom: the minimal
/// Syntax render (the FACE 1 repro) is byte-exact vs CPython 3.14 at 16MB
/// with NO env knob. Measured upper bound on this image: the full t7
/// corpus traceback row (FACE 2's print_exception, which re-enters the
/// pygments lexer per frame through fibers) still exhausts 16MB in debug
/// and completes at 24MB — that row is already byte-divergent (FACE 2,
/// deferred) and its differential arm pins AP_GEN_STACK_MB=64 until the
/// interpreter face lands, so 16MB covers FACE 1 and the knob covers the
/// rest.
///
/// Tradeoff (why a constant and not a tiered watermark rule): the pool does
/// NOT track per-fiber touched-pages watermarks (PooledStack is a plain
/// size-classed free list — no accounting beyond the madvise-on-drop), so a
/// tiered rule has nothing to key on and the simple constant raise wins.
/// The cost of the larger constant is RESERVATION compounding across
/// simultaneously-held fibers. Measured bound: the full t7 rich corpus
/// (rows 1-6, instrumented run) holds at most 52 fibers simultaneously, so
/// the worst-case peak reservation is 52 x 16MB ~= 832MB VA (vs 416MB at
/// the old 8MB) while committed RSS stays ~52 x 330KB ~= 17MB — the same
/// class of committed cost. The per-class pool cap (STACK_POOL_CLASS_CAP=16)
/// bounds the POOLED VA at 16 x 16MB = 256MB per thread per class; live
/// (non-pooled) fibers hold their reservation only while suspended. VA
/// exhaustion therefore still needs ~tens of thousands of simultaneously
/// suspended generators, not thousands. AP_GEN_STACK_MB remains the
/// override and wins over this default.
pub fn gen_stack_size() -> usize {
    let mb = std::env::var("AP_GEN_STACK_MB")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(16);
    mb.max(1) * 1024 * 1024
}

// ===========================================================================
// E6 (memperf audit 2026-11-06): pooled fiber stacks.
//
// corosensei 0.3.4's DefaultStack mmaps a fresh region (size + guard page,
// PROT_NONE then mprotect RW) per generator and munmaps it on Drop. With
// thousands of short-lived generators that is thousands of mmap/munmap
// round-trips plus (8MB default) VA held per SUSPENDED fiber. This is a
// size-classed free list implementing corosensei's `Stack` trait over the
// same layout DefaultStack uses: take a pooled region on make_fiber, return
// it on fiber Drop instead of unmapping. Guard pages stay intact — the pool
// stores whole mmap regions (guard + usable); a reused region's dirty pages
// below the fresh frame pointer are never read (the fiber starts at base).
//
// The pool is thread_local (regions move freely between threads — they are
// plain address-space memory), capped per size class so a burst of deep
// nesting that spikes the pool eventually munmaps the surplus.
// ===========================================================================

/// Per-thread pool of freed stack regions, keyed by the exact mmap length.
const STACK_POOL_CLASS_CAP: usize = 16;

/// Per-thread pool of freed regions. On THREAD EXIT the map's Drop munmaps
/// everything still pooled (munmap is VA bookkeeping — no interpreter Rc
/// involved, so running it from the TLS destructor outside the GIL is
/// safe); without this, every short-lived worker that pooled a stack would
/// leak up to class-cap x region-size of address space per size class.
pub struct StackPool(std::collections::HashMap<usize, Vec<usize>>);

impl Drop for StackPool {
    fn drop(&mut self) {
        #[cfg(unix)]
        for (len, regions) in self.0.iter() {
            for raw in regions {
                // SAFETY: each (raw, len) was recorded from a successful map_region mmap on
                // this thread and pooling is thread-local; at thread exit no live coroutine
                // can alias a pooled region, so munmap of the exact original span is valid.
                unsafe {
                    libc::munmap(*raw as *mut libc::c_void, *len);
                }
            }
        }
    }
}

thread_local! {
    static STACK_POOL: RefCell<StackPool> =
        RefCell::new(StackPool(std::collections::HashMap::new()));
}

/// A stack region compatible with corosensei's Stack contract: one guard
/// page at the low end, `usable` bytes above it, base = top of the region.
pub struct PooledStack {
    /// Raw mmap address (base - mmap_len), stored as usize so the pool's
    /// Vec<usize> needs no pointer Send gymnastics.
    raw: usize,
    mmap_len: usize,
    base: corosensei::stack::StackPointer,
    #[cfg(not(unix))]
    inner: corosensei::stack::DefaultStack,
}

#[cfg(unix)]
impl PooledStack {
    /// Reserve `usable` bytes with a low guard page, mirroring DefaultStack's
    /// layout exactly (page-rounded mmap_len, PROT_NONE map then mprotect RW
    /// on the usable span).
    fn map_region(mmap_len: usize, usable: usize) -> Result<usize, std::io::Error> {
        let map_flags = libc::MAP_ANONYMOUS | libc::MAP_PRIVATE;
        // SAFETY: mmap MAP_ANONYMOUS|MAP_PRIVATE with a page-rounded length (result
        // checked against MAP_FAILED); mprotect targets [mmap+page, mmap+page+usable)
        // fully inside the mapping; munmap runs only on the mprotect-failure path.
        unsafe {
            let mmap = libc::mmap(
                std::ptr::null_mut(),
                mmap_len,
                libc::PROT_NONE,
                map_flags,
                -1,
                0,
            );
            if mmap == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error());
            }
            let page = page_size();
            if libc::mprotect(
                (mmap as *mut u8).add(page).cast::<libc::c_void>(),
                usable,
                libc::PROT_READ | libc::PROT_WRITE,
            ) != 0
            {
                libc::munmap(mmap, mmap_len);
                return Err(std::io::Error::last_os_error());
            }
            Ok(mmap as usize)
        }
    }

    /// Take a same-class region from this thread's pool, or map a new one.
    pub(crate) fn new(usable: usize) -> Result<Self, std::io::Error> {
        let page = page_size();
        let usable = usable.max(corosensei::stack::MIN_STACK_SIZE);
        // Page-round the usable span FIRST (mirrors DefaultStack): with
        // `usable` page-aligned, mmap_len = usable + page and the mprotect
        // covers exactly [mmap+page, mmap+mmap_len) — no PROT_NONE padding
        // directly under the base, which would fault the fresh frame.
        let usable = (usable + page - 1) & !(page - 1);
        let mmap_len = usable + page;
        let raw =
            match STACK_POOL.with(|p| p.borrow_mut().0.get_mut(&mmap_len).and_then(|v| v.pop())) {
                Some(raw) => raw,
                None => Self::map_region(mmap_len, usable)?,
            };
        let base = corosensei::stack::StackPointer::new(raw + mmap_len)
            .ok_or_else(|| std::io::Error::other("stack base overflow"))?;
        Ok(PooledStack {
            raw,
            mmap_len,
            base,
        })
    }
}

#[cfg(unix)]
fn page_size() -> usize {
    use std::sync::OnceLock;
    static PS: OnceLock<usize> = OnceLock::new();
    *PS.get_or_init(|| {
        // SAFETY: sysconf(3) with a pure name query (_SC_PAGESIZE), no pointer
        // arguments; the return is sanity-checked before use.
        let p = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        if p.is_power_of_two() && p >= 4096 {
            p
        } else {
            4096
        }
    })
}

#[cfg(unix)]
impl Drop for PooledStack {
    fn drop(&mut self) {
        // Return to the size-class pool (bounded); munmap the surplus so a
        // one-off deep-nesting burst cannot grow the pool unboundedly.
        let keep = STACK_POOL.with(|p| {
            let mut pool = p.borrow_mut();
            let v = pool.0.entry(self.mmap_len).or_default();
            if v.len() < STACK_POOL_CLASS_CAP {
                // Drop the resident pages (RSS) while keeping the mapping
                // (VA + no mmap churn). Usable range ONLY — the low guard
                // page keeps its PROT_NONE mapping for the region's whole
                // life (madvise on it could return zero-filled RW pages
                // on some platforms and silently kill the overflow guard).
                let page = page_size();
                // SAFETY: MADV_DONTNEED on the usable span only — [raw+page, raw+mmap_len)
                // lies inside this thread's own mapping (page-rounded sizes), and the low
                // PROT_NONE guard page is deliberately excluded.
                unsafe {
                    libc::madvise(
                        (self.raw + page) as *mut libc::c_void,
                        self.mmap_len - page,
                        libc::MADV_DONTNEED,
                    );
                }
                v.push(self.raw);
                true
            } else {
                false
            }
        });
        if !keep {
            // SAFETY: self.raw/self.mmap_len describe one mapping produced by map_region
            // (or popped from this thread's pool) with no live stack aliasing it — Drop
            // ownership was just taken; munmap of the exact original (addr, len) is valid.
            unsafe {
                libc::munmap(self.raw as *mut _, self.mmap_len);
            }
        }
    }
}

// SAFETY: the region has a guard page at its low end (the first `page_size`
// bytes of the mapping are PROT_NONE), exposes >= MIN_STACK_SIZE usable
// bytes, base/limit are page-aligned (mmap_len is page-rounded, base is the
// mapping end), and nothing else aliases the usable span while a Coroutine
// owns it. Same contract as corosensei's DefaultStack (we replicate its
// unix layout 1:1); on Drop the region is either pooled (exclusive owner
// hand-off) or unmapped.
#[cfg(unix)]
unsafe impl corosensei::stack::Stack for PooledStack {
    #[inline]
    fn base(&self) -> corosensei::stack::StackPointer {
        self.base
    }
    #[inline]
    fn limit(&self) -> corosensei::stack::StackPointer {
        corosensei::stack::StackPointer::new(self.base.get() - self.mmap_len).unwrap()
    }
}

#[cfg(not(unix))]
impl PooledStack {
    fn new(usable: usize) -> Result<Self, std::io::Error> {
        Ok(PooledStack {
            raw: 0,
            mmap_len: 0,
            base: corosensei::stack::StackPointer::new(corosensei::stack::STACK_ALIGNMENT).unwrap(),
            inner: corosensei::stack::DefaultStack::new(usable)?,
        })
    }
}

#[cfg(not(unix))]
unsafe impl corosensei::stack::Stack for PooledStack {
    #[inline]
    fn base(&self) -> corosensei::stack::StackPointer {
        self.inner.base()
    }
    #[inline]
    fn limit(&self) -> corosensei::stack::StackPointer {
        self.inner.limit()
    }
    #[inline]
    fn teb_fields(&self) -> corosensei::stack::StackTebFields {
        self.inner.teb_fields()
    }
    #[inline]
    fn update_teb_fields(&mut self, stack_limit: usize, guaranteed_stack_bytes: usize) {
        self.inner
            .update_teb_fields(stack_limit, guaranteed_stack_bytes)
    }
}

/// Build the fiber for a def-generator (does NOT start it — corosensei runs
/// the closure lazily on first resume). The stack is bounded (gen_stack_size):
/// nested genexpr/listcomp evaluation inside a generator body costs real Rust
/// stack, and the 1MB corosensei default overflows on vendored-stdlib shapes,
/// so the floor is 8MB — but a per-generator 64MB was the F1 leak class.
/// E6: the region comes from the thread-local size-classed pool when one is
/// available (no mmap round-trip), and returns there on fiber Drop.
pub fn make_fiber(
    interp: std::sync::Arc<crate::frame::Interpreter>,
    entry: FnEntry,
    func_obj: ap_obj::int::Gc<ap_obj::PyObject>,
    args: Vec<Value>,
    kwargs: Vec<(String, Value)>,
    fiber_id: u64,
) -> Result<GenFiber, crate::Flow> {
    // RESID-fiber (memperf M1): PooledStack::new mmaps; exhaustion used to
    // `.expect()`-panic the process. Map the Err to a Python MemoryError at
    // every construction site (CPython raises MemoryError from deep
    // generator chains too).
    let stack =
        PooledStack::new(gen_stack_size()).map_err(|e| make_fiber_alloc_error(fiber_id, &e))?;
    Ok(Coroutine::with_stack(stack, move |y, _first_input| {
        let yptr: *const FiberYielder = y;
        run_fiber_body(fiber_id, yptr, || {
            gen_fiber_body(interp, entry, func_obj, args, kwargs)
        })
    }))
}

/// The panic->MemoryError mapping shared by both fiber builders: an mmap
/// failure becomes Flow::Raise(MemoryError) with the errno surfaced in the
/// message (unit-tested directly — deliberately exhausting a host's mmap
/// pool is impractical in a suite).
fn make_fiber_alloc_error(fiber_id: u64, e: &std::io::Error) -> crate::Flow {
    crate::Flow::Raise(crate::exc_hier::ExceptionValue::msg(
        "MemoryError",
        format!("unable to allocate generator fiber stack (fiber {fiber_id}): {e}"),
    ))
}

// ===========================================================================
// 02.10 stage 2a: generator expressions join the resumable-fiber protocol.
//
// GenExprs used to MATERIALIZE on first pull (run the whole clause tree into
// a sink Vec, then stream from it). That was a documented v0 divergence with
// four observable faces: produce-side side effects ran at first next() (not
// lazily), send() could not receive, throw()/close() could not act at a
// suspension point, and two concurrent pullers raced on one shared
// completion. The fix gives a genexp the SAME fiber machinery a def-generator
// gets: the fiber body walks the clause tree and SUSPENDS at each element
// (run_comp_clauses' genexp_yield arm calls gen_yield). One mechanism now
// backs every generator shape; send/throw/close/concurrent-pull semantics
// come from resume_live verbatim.
//
// CONCURRENT-PULL GUARD: CPython raises ValueError('generator already
// executing') when a generator is resumed while a resume is in flight (same
// thread re-entry or another thread pulling concurrently — legal since
// 02.09). resume_live removes the Live entry for the resume slice, so a
// concurrent puller used to see an absent entry and answer a silent
// StopIteration. RUNNING_GENS closes that window: the id is registered for
// the whole resume slice and a concurrent resume raises ValueError.
// ===========================================================================

/// Process-global set of generator ids with a resume slice IN FLIGHT.
static RUNNING_GENS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<u64>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

fn running_lock() -> std::sync::MutexGuard<'static, std::collections::HashSet<u64>> {
    RUNNING_GENS.lock().unwrap_or_else(|p| p.into_inner())
}

/// True when a resume of `id` is currently in flight on ANY thread.
pub fn gen_is_running(id: u64) -> bool {
    running_lock().contains(&id)
}

/// Register/unregister a resume slice. Returns false (and does NOT insert)
/// when the id is ALREADY running — the caller must raise
/// ValueError('generator already executing') like CPython.
pub fn gen_begin_running(id: u64) -> bool {
    running_lock().insert(id)
}

pub fn gen_end_running(id: u64) {
    running_lock().remove(&id);
}

/// Body runner for genexp fibers: mirrors gen_fiber_body's terminal-state
/// handling (tb bookkeeping + pending-error staging) for a closure body that
/// walks the clause tree and suspends at each element.
pub fn genexp_fiber_body(
    interp: std::sync::Arc<crate::frame::Interpreter>,
    fiber_id: u64,
    body: impl FnOnce() -> Result<(), crate::Flow>,
) {
    let result = body();
    match result {
        Ok(()) | Err(Flow::Return(_)) => {
            if let Err(Flow::Return(v)) = result {
                // A genexp body has no `return X` surface; park defensively
                // so exhaustion parity with def-generators holds if the
                // clause tree ever routes through Flow::Return.
                interp
                    .si_value
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .replace(v);
            }
        }
        Err(Flow::Raise(mut e)) => {
            // Same tb contract as gen_fiber_body: the exception must carry
            // the raising frame; insert at the resume-depth base so the
            // driver's cleanup window removes it (G10).
            let file = "<genexpr>".to_string();
            let line = 0usize;
            e.tb.insert(0, ("<genexpr>".to_string(), line, file.clone()));
            let base = GEN_TB_BASE.get();
            let idx = base.min(
                interp
                    .tb_frames
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .len(),
            );
            interp
                .tb_frames
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(idx, ("<genexpr>".to_string(), line, file));
            crate::interp::set_pending_generator_error_for(fiber_id, Flow::Raise(e));
        }
        Err(_) => {}
    }
}

/// Build a fiber running an arbitrary generator-protocol body (the genexp
/// clause walker). Does NOT start the fiber (corosensei runs the closure on
/// first resume), same lazy contract as make_fiber.
pub fn make_fiber_raw(
    fiber_id: u64,
    body: impl FnOnce(u64) -> Result<(), crate::Flow> + 'static,
) -> Result<GenFiber, crate::Flow> {
    // RESID-fiber (memperf M1): same mmap-exhaustion mapping as make_fiber.
    let stack =
        PooledStack::new(gen_stack_size()).map_err(|e| make_fiber_alloc_error(fiber_id, &e))?;
    Ok(Coroutine::with_stack(stack, move |y, _first_input| {
        let yptr: *const FiberYielder = y;
        let interp = crate::builtins_modules::current_interp()
            .expect("genexp fiber needs an active interpreter");
        run_fiber_body(fiber_id, yptr, || {
            genexp_fiber_body(interp, fiber_id, || body(fiber_id))
        })
    }))
}

#[cfg(test)]
mod fiber_alloc_tests {
    use super::*;

    /// RESID-fiber (memperf M1): the mmap failure path must map to a Python
    /// MemoryError Flow, never panic. Deliberately exhausting a host's
    /// address space in a suite is impractical, so this pins the mapping
    /// function directly (the same fn both make_fiber call sites route the
    /// PooledStack::new Err through).
    #[test]
    fn fiber_stack_alloc_error_maps_to_memory_error() {
        let e = std::io::Error::new(std::io::ErrorKind::OutOfMemory, "mmap failed");
        let flow = make_fiber_alloc_error(4242, &e);
        let crate::Flow::Raise(ev) = flow else {
            panic!("expected Flow::Raise (MemoryError), got another Flow variant");
        };
        assert_eq!(ev.class, "MemoryError");
        let crate::Flow::Raise(ev2) = make_fiber_alloc_error(4242, &e) else {
            unreachable!();
        };
        let text = format!("{:?}", ev2.args);
        assert!(
            text.contains("fiber stack"),
            "message must name the stack: {text}"
        );
        assert!(
            text.contains("4242"),
            "message must carry the fiber id: {text}"
        );
    }

    /// t7 (gh #602 FACE 1) sizing policy: the default reservation must be
    /// the raised 16MB (not the pre-t7 8MB floor), and AP_GEN_STACK_MB must
    /// still override the default in both directions (a larger value wins,
    /// and an explicit smaller value is honored — the knob is an override,
    /// not a floor). Env manipulation is serialized behind a mutex because
    /// gen_stack_size reads the process env directly.
    #[test]
    fn gen_stack_default_raised_and_knob_overrides() {
        static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        // Save + restore any inherited value so the default branch is real.
        let saved = std::env::var("AP_GEN_STACK_MB").ok();
        std::env::remove_var("AP_GEN_STACK_MB");
        assert_eq!(
            gen_stack_size(),
            16 * 1024 * 1024,
            "default reservation must be the raised 16MB (t7 FACE 1)"
        );
        std::env::set_var("AP_GEN_STACK_MB", "64");
        assert_eq!(
            gen_stack_size(),
            64 * 1024 * 1024,
            "AP_GEN_STACK_MB=64 must restore the old full size exactly"
        );
        std::env::set_var("AP_GEN_STACK_MB", "1");
        assert_eq!(
            gen_stack_size(),
            1024 * 1024,
            "an explicit smaller override must be honored (knob is an override, not a floor)"
        );
        match saved {
            Some(v) => std::env::set_var("AP_GEN_STACK_MB", v),
            None => std::env::remove_var("AP_GEN_STACK_MB"),
        }
    }
}
