# Runtime execution bughunt — 2026-12-01

Audit/reverification commit: `fc9ca57104c2b06e5b30889f2b06a983a999b37e`.
Base: `7a6d1365a9008c5d4cb027ab022a93175d7c7cc2`; window begins 2026-11-17 11:21:18 -0700.
Only `/Users/caimlas/.git/worktrees/bughunt-20261201-two-weeks/runtime` was used for repository operations. Final `git status --short` was empty and HEAD unchanged. Report only; no source changes or commits.

**Evidence restriction:** source-only review; **no live probe was run**. No builds, cargo, tests, or runtime/interpreter probes were launched. Snippets below are proposed differential repros, not recorded execution results. Predicted behavior follows the traced branches. Bytecode cases require `APX_TIER=bytecode` and functions, not module-only bodies.

## New actionable findings

### R1 — HIGH: generator close now silently discards every body error

- **Site:** `crates/ap-run/src/interp.rs:11789-11805`, especially the unconditional `outcome_val =>` match arm. The intended error arms at `11807-11818` are unreachable.
- **Trigger:** close a suspended generator whose finally block raises a non-GeneratorExit error.

```python
def g():
    try:
        yield 1
    finally:
        raise ValueError('cleanup failed')
it = g()
next(it)
it.close()
print('incorrectly accepted')
```

- **Evidence/caller trace:** `gen_close_pub` (`interp.rs:20096-20097`) calls `gen_close`; `resume_live` receives `GenInput::Close`, which becomes `Flow::Raise(GeneratorExit)` at `generators.rs:203-206`. The generator body error is returned by `resume_live` at `generators.rs:644-648`. But `gen_close` matches *all* results with its first arm and returns `Ok(())` unless the result was specifically `Ok(Some(_))`. A `ValueError`, or the `ValueError('generator already executing')` from a reentrant close, is therefore converted to success. Python should propagate the cleanup failure.
- **Provenance:** new regression in `0a53e3dad` (2026-11-28). Its diff replaces `Ok(Some(_))`/`Ok(None)` handling with the catch-all binding. Base `interp.rs:9928-9939` explicitly propagated non-GeneratorExit/non-StopIteration errors. This is a regression introduced while combining the A7 fix with pending-error cleanup, not the original A7 ignored-GeneratorExit defect.
- **Fix direction:** keep exhaustive distinct `Ok(Some(_))`, `Ok(None)`, and `Err` arms; perform pending-slot cleanup without changing the error result. Add cleanup-raises and recursive-close pins.
- **Verification:** no live probe was run.

### R2 — HIGH: scheduler recursion guard uses the larger limit and the wrong stack budget

- **Site:** `crates/ap-run/src/frame.rs:1185` (`limit.max(hard_cap)`), together with `1215-1221` (hard-coded 256 MiB native budget).
- **Trigger:** Python recursion from a `threading.Thread` target after lowering `sys.setrecursionlimit`, or deep recursion after raising it.
- **Evidence/caller trace:** `threading.rs:891-901` submits the target to the scheduler; `scheduler.rs:613,632-637` executes it on `PooledStack::new(gen_stack_size())` with a mounted task. `generators.rs:697-702` defaults that stack to 8 MiB. Every `call_value` runs `interp.enter_call()` (`interp.rs:6273-6275`), selecting the task branch. `depth > max(user_limit, hard_cap)` permits exceeding the smaller of both safeguards. A lowered user limit is ignored; a raised user limit defeats the native cap. Even changing max to min alone leaves a cap sized for a 256 MiB stack protecting an 8 MiB fiber.
- **Provenance:** `b60640eb5` (2026-11-22) introduces the task branch. Base `frame.rs:901-905` rejects when either the Python limit OR native cap is exceeded. The worker-fiber path is new within the window. This is distinct from known #79 (inline ExceptionValue growth on the main 256 MiB thread).
- **Fix direction:** enforce both limits, with the native budget derived from the currently executing stack/fiber, and account for non-Python native stack overhead. Differentially test a low limit on a worker; use fenced subprocesses for overflow tests, not in-process tests.
- **Verification:** guard failure and stack-budget mismatch are source-proven; a concrete crash depth is not measured. No live probe was run.

### R3 — HIGH: bytecode string iteration still calls the surrogate panic fence

- **Sites:** `crates/ap-run/src/bytecode_interp.rs:2247-2252` and duplicate miss path `2330-2335`.
- **Trigger:** a bytecode-eligible function iterating a string containing a lone surrogate.

```python
def f(s):
    n = 0
    for c in s:
        n += 1
    return n
print(f('\ud800'))
```

- **Evidence/caller trace:** `call_function` routes bytecode at `interp.rs:10715-10730`; GetIter (`bytecode_interp.rs:2118-2146`) registers the string through `register_iter_pub`; `PyIterator::of` creates `StrChars` (`iter.rs:174`). Both inline ForNext arms call `st.as_str()`, which explicitly panics for `StrRepr::Wtf8` (`ap-obj/src/value.rs:291-297`). The shared iterator implementation was correctly converted to byte/code-point iteration (`iter.rs:324-341`) but these duplicated fast paths were not. Expected Python result is `1`, not a Rust panic.
- **Provenance:** inline StrChars arms entered in `4d875c927` (2026-11-28); `1c54a871` (2026-11-29) added the explicit WTF-8 carrier/panic fence. Bytecode interpreter is absent at base. Not the already-reported frame/dict Name-lookup surrogate panic: this path requires no unusual dict keys or hash collision.
- **Fix direction:** share the iterator's code-point pull implementation, or mirror `as_bytes` + `wtf8::decode_at` in both arms. Pin both cached and table-lookup branches.
- **Verification:** no live probe was run.

### R4 — HIGH: bytecode helper errors bypass the active except/finally table

- **Sites:** `crates/ap-run/src/bytecode_interp.rs:2122-2124` (GetIter) and `2418` (Raise helper's raw `?`).
- **Triggers:** separately run these function-shaped cases in bytecode mode:

```python
def bad_iter():
    try:
        for x in 1:
            pass
    except TypeError:
        return 'caught'


def bad_raise():
    try:
        raise 1
    except TypeError:
        return 'caught'

print(bad_iter())
print(bad_raise())
```

- **Evidence/caller trace:** `lower.rs:549,551-570` accepts these For/Try/Raise shapes. GetIter's registration error exits the dispatch loop directly. `raise_op` calls `raise_from_value_pub` with `?` (`bytecode_interp.rs:683`); `raise 1` produces TypeError (`interp.rs:3359-3362`), then the raw `?` at `2418` exits `run_frame` before handler lookup and even before frame cleanup. Neither reaches the `hop!`/`raise_or_propagate!` table dispatch at `1046-1084`. Consequently the same-frame handlers (and same-frame finally side effects) are skipped. Python catches both errors.
- **Provenance:** GetIter direct exit originated in `c8f5257c5` (2026-11-26); it became incorrect when try/except bytecode execution was enabled by `97a9c49c` later that day. Raise raw `?` is present in `97a9c49c`. Blame currently attributes exception code to the `aa28888e5` tree-sync commit; `git show 97a9c49c` confirms the original implementation. Entire path absent at base.
- **Fix direction:** use the handler-aware propagation mechanism for every semantic helper error, including failures *constructing* an exception. Audit other raw `?` and `break Err` sites; add same-frame except and finally pins for each instruction family.
- **Verification:** no live probe was run.

### R5 — HIGH: a bytecode callee consumes its caller's parked exception state

- **Sites:** `crates/ap-run/src/bytecode_interp.rs:511-512`, `538-540`, `627-637`, and especially unconditional frame-exit `2507`.
- **Trigger:** invoke any bytecode function inside an except handler, then leave that handler and perform a bare raise.

```python
def helper():
    return 1

def f():
    try:
        raise ValueError('original')
    except ValueError:
        helper()
    try:
        raise
    except RuntimeError:
        return 'correct: no active exception'
    except ValueError:
        return 'wrong: old exception survived'
print(f())
```

- **Evidence/caller trace:** `exc_enter` puts the caller's park and previous exception into one TLS `Option`, not a frame/handler stack. `helper` enters `run_frame` without saving that slot, and its ordinary successful frame exit unconditionally `.take()`s the caller's slot at `2507`, while discarding the saved previous exception. Back in `f`, PopExc sees no saved park and does not restore `interp.current_exception`. Bare Raise reads that still-active ValueError at `661-681`. Nested handlers similarly overwrite the outer park. This is a deterministic same-thread ownership defect, not merely a concurrency concern.
- **Provenance:** `97a9c49c` fp-exceptions (2026-11-26), retained by `aa28888e5`; absent at base. Prior reports discuss JIT re-raise (#45/#69), not this bytecode per-frame state loss.
- **Fix direction:** frame-owned nested exception-state stack, explicit ownership on handler entry/exit, and unwind-safe restoration on every function exit. A child frame must not drain an outer frame's parked state.
- **Verification:** no live probe was run.

### R6 — MEDIUM: bytecode try handlers incorrectly catch exceptions raised in else

- **Sites:** `crates/ap-bytecode/src/lower.rs:840-850` and second copy `940-951`; consumer `crates/ap-run/src/bytecode_interp.rs:1054-1059`.
- **Trigger:**

```python
def f():
    try:
        pass
    except ValueError:
        return 'wrong: caught own else'
    else:
        raise ValueError('else failed')
print(f())
```

- **Evidence:** lower_try_handlers emits `t.body` AND `t.orelse` before recording `body_end`; the except table covers both. The with-finally variant repeats this. Dispatcher therefore sends an else error into the same try's except handlers. In Python those handlers protect only the try body. The tree path already distinguishes this at `interp.rs:2332-2341`.
- **Provenance:** `97a9c49c` (2026-11-26), confirmed in its source, later tree-sync blame `aa28888e5`; ap-bytecode path absent at base.
- **Fix direction:** end the handler-protected range before else; still protect else with the surrounding finally range where present. Add both with-finally and without-finally pins.
- **Verification:** no live probe was run.

### R7 — MEDIUM: bytecode return executes nested finally bodies outer-first

- **Sites:** `crates/ap-bytecode/src/lower.rs:519-526`, same forward-order loops at `540-541` and `601-602`; `fin_bodies` is documented innermost-last at `103-109` and pushed at `798`. Consumer returns immediately at `crates/ap-run/src/bytecode_interp.rs:2395-2399`.
- **Trigger:**

```python
def f(log):
    try:
        try:
            return 7
        finally:
            log.append('inner')
    finally:
        log.append('outer')
log = []
print(f(log), log)
```

- **Evidence:** during the return, fin_bodies contains outer then inner; code emits both in forward vector order before ReturnValue. Predicted list is `['outer', 'inner']`, instead of Python's `['inner', 'outer']`. If an emitted finally itself returns, its direct return can also prevent pending outer cleanup. This does not depend on exception matching or the single parked-exception slot.
- **Provenance:** `97a9c49c` fp-exceptions, confirmed in original source; current blame `aa28888e5`; absent at base.
- **Fix direction:** unwind innermost-to-outermost with pending exit state; distinguish finally bodies and loop boundaries rather than a single `inside_finally` boolean. Preserve mandatory outer cleanup when an inner finally overrides the exit.
- **Verification:** no live probe was run.

### R8 — MEDIUM: C-to-runtime dict constructor silently drops all arguments

- **Site:** `crates/ap-run/src/ce_bridge.rs:97-101`.
- **Trigger:** an attached extension calls `PyObject_Call((PyObject *)&PyDict_Type, args, kwargs)` with a one-element tuple containing a nonempty mapping, or with nonempty keyword arguments.
- **Evidence/caller trace:** exported `PyObject_Call` (`crates/ap-ce/src/exports.rs:901-919`) calls the installed `runtime_pycall` seam. The layout-cell dict branch returns a fresh empty dictionary before reading either `args` or `kwds`; argument conversion is only at `ce_bridge.rs:175-198`, which this branch skips. Thus `dict({'x': 1})` and `dict(x=1)` through C return `{}`. Even invalid arguments are silently accepted. This is a reachable exported-API data-loss surface, not a stub with no caller.
- **Provenance:** `e7e8de40c` (2026-12-01), new in the audited tail. Before this arm, static cells were refused; the change turns unsupported calls into apparently successful wrong values. ce_bridge.rs is absent at base.
- **Fix direction:** dispatch the real dict constructor with parsed positional and keyword arguments; if only zero-argument support is intentional, reject every unsupported nonempty argument form rather than succeeding with empty data.
- **Verification:** no live probe was run.

## Existing known findings rechecked — not new discoveries

### K1 — MEDIUM: #35 default expressions still bind at call time and mutable defaults are reminted

- **Sites:** `crates/ap-run/src/interp.rs:10990-10992`, `11010-11012`, `11244-11258`; defining-frame storage at `2232-2248`.
- **Trigger:** `fs=[];` then a loop defining `g(k=i)` and retaining each function; or repeatedly call `def f(acc=[]): acc.append(1); return acc`.
- **Evidence:** binder evaluates the original `p.default` expression on each omitted argument; eval_default reads the retained defining frame and calls eval_expr anew. There is no evaluated-default Value consulted in these paths. Late loop values and a fresh list per call remain the source-predicted behavior.
- **Provenance/status:** explicitly known #35 in prior correction plan/AGENTS. eval_default dates to `e532638dd` and `8ea414f62`, before base. #77's exec locals fix changes which frame namespace is visible; it does not implement definition-time evaluation. Not a new window regression.
- **Fix direction:** evaluate defaults once per function-object creation in the defining namespace; store and bind those Values, including keyword-only defaults and mutation/introspection semantics.
- **Verification:** no live probe was run.

### K2 — MEDIUM: previously reported Name-read surrogate panic remains in source

- **Sites:** `crates/ap-run/src/frame.rs:455,499`; `crates/ap-obj/src/dict.rs:427-438`; panic fence `crates/ap-obj/src/value.rs:291-297`.
- **Trigger:** a global/class namespace contains a lone-surrogate str key that lies in the probe chain of a subsequently read Python identifier.
- **Evidence:** Frame lookup uses the strict str probe; its Str-key arm calls `s.as_str()` before comparing. The known WTF-8 panic remains. A collision-specific live repro was not generated.
- **Provenance/status:** MED-1 in `prior-reports/2026-12-01-bughunt-week.md`; issue #66 fast-name routing widened reachability. Same known finding, not counted as new. Separate from R3's direct string iteration panic.
- **Fix direction:** `as_str_opt()`/byte-safe comparison with a correct abstention fallback; pin a forced colliding surrogate key.
- **Verification:** no live probe was run.

## Explicit coverage ledger

This was a bounded high-risk changed-code review, not a full-file clean audit. Files actually line/diff reviewed:

- `crates/ap-run/src/frame.rs`: full base-to-HEAD diff; frame constructors, lookup/delete, globals cache, recursion accounting.
- `crates/ap-run/src/interp.rs`: changed-hunk inventory; selected def/lambda and default/closure binding, try/raise, bytecode dispatch, comprehension/genexpr and yield-from execution, generator lifecycle/close, iterable registration/pull cache, exec namespace sections. Large unrelated expression/attribute/stdlib-dispatch portions were not fully reviewed.
- `crates/ap-run/src/classes.rs`: changed-hunk inventory; selected instance/class attribute and descriptor paths (roughly 3260-4219), not all construction/protocol arms.
- `crates/ap-run/src/iter.rs`: iterator variants, creation and next/collect/range-length sections (principally 145-515).
- `crates/ap-run/src/generators.rs`: resume lifecycle 380-676, body-entry/binding 200-264, stack sizing and fiber allocation/running registry 690-703 and 930-1059. Platform-specific assembly/stack implementations not fully reviewed.
- `crates/ap-run/src/bytecode_interp.rs`: entry/cache classification 1-455; exception helpers 498-785; dispatch setup/local loads 990-1199; attribute IC 1470-1644; iteration/raise/handler/frame-exit 2110-2636. Fused numeric and fused method-call arms were only partially read, not fully audited.
- `crates/ap-run/src/ce_bridge.rs`: runtime_pycall constructors/conversion/seam installation 61-260 and symbol/lock inventory; remainder not line-audited.
- `crates/ap-run/src/cell_slot.rs`: full base-to-HEAD diff.
- `crates/ap-run/src/jit_hook.rs`: full base-to-HEAD diff, dispatch/tier/iterator seams only; no backend correctness claim.
- `crates/ap-run/src/scheduler.rs`: targeted task-depth, mounted-task, worker-stack and fiber execution/cleanup sections (not full scheduler audit).
- `crates/ap-run/src/threading.rs`: targeted submit/worker-bootstrap caller slices and symbol search (not full threading audit).
- `crates/ap-bytecode/src/lower.rs`: 35-374, 470-625, 760-1009 for runtime reachability and exception/finally production; related execution producer, not a full compiler audit.
- `crates/ap-ce/src/exports.rs`: 900-994 to verify C-to-runtime caller; adjacent vectorcall code not audited as a separate finding.
- `crates/ap-obj/src/value.rs`: 280-374 for surrogate representation/panic contract.
- `crates/ap-obj/src/dict.rs`: 370-455 for known Name-read panic recheck.

Prior material read before/following source tracing: `2026-11-26-bughunt-report.md`, `2026-11-29-bughunt-opens-closeout.md`, `2026-12-01-bughunt-week.md`, `2026-11-30-workspace-red-fixes.md`, plus targeted searches across supplied prior reports for defaults, A9, generators, bytecode, recursion and related closure claims. Changed-files manifest was used to establish the runtime scope. Historical source, git blame and original commit diffs were used to distinguish origin from later tree-sync provenance.

Excluded builtins*, methods*, importer*, codecs were not line-audited. No target directories, credentials, dirty main-checkout files or unrelated worktrees were inspected. Unread files and unread parts of the files above have no clean verdict.
