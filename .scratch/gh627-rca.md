# gh #627 RCA — nested-fiber await wedge (async_with suite fenced-timeout)

Status: FIXED on main by 075f4aa8 (PR #633, `fix(run) gh #627: eval_await forwards
task-cancel throws into the awaited fiber`). This document is the consolidated
static-analysis writeup: the wedge mechanism, what the fix changed, the arm
asymmetries that remain, and named residual risks with file:line (all refs at
main 7ffe27c9).

---

## 1. The wedge mechanism 075f4aa8 fixed

Face: `async_with_differential` cancel/timeout faces parked at the 240s test
fence on linux (9/15 cascade, gh #591 family signature — per-thread dump
evidence via `wedged_child_diag`, crates/ap-run/tests/common/mod.rs:617).

Reproduction shape: `main -> m -> slow -> sleep`, i.e. cancel at nested-fiber
depth >= 2: a Task-cancel throw lands while the outermost coroutine is
suspended INSIDE an `await delegation` (its `eval_await` relay loop is driving
an inner awaited fiber, which itself is suspended on `sleep`).

The handshake chain that must deliver a Task cancel (CPython semantics,
vendored task.py mirrors it):

1. `asyncio.timeout._on_timeout` (vendored_stdlib/asyncio/timeouts.py) calls
   `task.cancel()` -> `__step(exc=CancelledError)` -> `coro.throw(exc)`.
2. `Task.__wakeup` (vendored_stdlib/asyncio/tasks.py:409) re-throws the
   awaited future's exception into `__step` -> `coro.throw`.
3. The throw must be observed at the INNERMOST suspended frame (PEP-492
   delegation transparency), then unwind through the inner frames' except /
   finally / `async-with __aexit__` blocks, so `Timeout.__aexit__`
   (timeouts.py:2832) sees CancelledError at its frame and converts it to
   `TimeoutError`.

Pre-fix behavior (the wedge): in `eval_await`'s relay loop, the inner fiber's
`gen_yield(y)` relay returned the throw as `Err(Flow::Raise)` from the resumer
(crates/ap-run/src/generators.rs:206 `gen_yield` maps `GenInput::Throw` to
`Err(Flow::Raise(e))`). The old code unwound that Flow directly out of the
OUTER coroutine — PEP-380/492 delegation was opaque to throw. Consequences:

- The awaited INNER fiber stayed suspended forever in `interp.generators`
  (never resumed, never closed, never retired) — none of its except/finally /
  `__aexit__` blocks ran.
- `asyncio.timeout.__aexit__` never saw CancelledError at its frame, so no
  `TimeoutError` conversion; the suite's wait-for-timeout assertion never
  completed.
- Every cancel/timeout iteration leaked one suspended fiber; the differential
  suite accumulates leaks until the loop wedges inside the 240s fence. The
  child looks alive but is parked on a fiber that will never be driven —
  exactly the fenced-timeout signature `wedged_child_diag` dumps.

## 2. The fix (075f4aa8, current main)

`eval_await` (crates/ap-run/src/interp.rs:20175), fiber arm relay loop,
lines 20218–20286: when the relay of an inner yield comes back
`Err(Flow::Raise(ev))`, the fix mirrors the `Expr::YieldFrom` (PEP-380)
delegation contract — it forwards the exception INTO the awaited fiber via
`resume_live(id, GenInput::Throw(ev))` (interp.rs:20241–20246) BEFORE anything
unwinds the outer frames:

- inner catches + yields again (`Ok(Some(next_y))`, :20247) -> re-suspend
  via `gen_yield(next_y)` and keep driving; a throw arriving during the
  re-suspension propagates and is forwarded again on the next loop pass;
- inner completes having handled it (`Ok(None)`, :20262) -> its return value
  is the await expression's value (PEP-492 StopIteration(value) at the
  delegation point);
- inner does not catch it (`Err(f)`, :20275) -> the exception unwinds from
  THIS await expression, but the inner fiber has already run its cleanup
  blocks — the whole point.

With cleanup guaranteed, the CancelledError reaches `Timeout.__aexit__` at
the right frame, converts to TimeoutError, and the faces complete.

## 3. Arm asymmetries that remain

(a) Throw-forwarding exists ONLY in the Fiber arm. The `AwaitTarget::Generic`
arm (interp.rs:20310–20346) relays yields with `let _ = relay?;` (:20328) — a
throw relayed while suspended on a plain-iterator `__await__` unwinds the
outer frames with the underlying state never told; no cleanup forwarding.

(b) `relay2?` (:20260) re-suspension arm: a Flow that is NOT
`Flow::Raise` (e.g. a `Flow::Return`/other control flow surfacing during the
re-suspension) hits the `Err(other) => return Err(other)` arm of the OUTER
relay match via `?`, bypassing any forward — same class of gap, one frame
shallower.

(c) `Err(Flow::Raise)` arm at :20306 (and the `StopAsyncIteration` arm at
:20302): a raise arriving from the inner fiber's own body (not via relay
re-suspension) returns directly — correct — but note it shares the same
`Err(f) => return Err(f)` exit the fix relies on; any future arm added to this
match must preserve the forward-first invariant or the wedge re-opens.

## 4. Residual risks (named)

R1 — Generic-iterator await arm has no throw-forwarding.
crates/ap-run/src/interp.rs:20328 (`let _ = relay?;` inside
`AwaitTarget::Generic`). An `await` on a `__await__` that returns a
non-fiber iterator (the `register_iter` fallback at :20085–20095) is still
opaque to throw: a Task cancel arriving during that suspension unwinds the
outer coroutine without informing the iterator, and any cleanup behind it
never runs. Same wedge mechanism as gh #627, one protocol layer down. Not
exercised by async_with_differential today; the first suite that cancels
inside a plain-iterator await re-opens it.

R2 — `coro_close` vs `gen_close` asymmetry: no "ignored GeneratorExit" guard.
crates/ap-run/src/interp.rs:19795 (`coro_close`) absorbs a post-throw yield
silently, while `gen_close` (:19636) raises `RuntimeError('generator ignored
GeneratorExit')` (:19679, gh-187/A7 contract). A coroutine that catches
GeneratorExit during close and yields again ends "cleanly" per coro_close —
a dangling fiber that a later `Task` teardown would consider closed. Silent
leak class, not a wedge; surfaces only under loop-shutdown cancel paths.

R3 — Forward-once-per-pass handshake can drop a throw delivered exactly at
re-suspension boundaries. The `relay2` arm (interp.rs:20247–20261) relies on
the resumer re-raising and "the next loop pass forwards again" (comment
:20250–20254). That invariant holds only while every relay pass routes
through the `Err(Flow::Raise)` arm; a `GenInput::Close` arriving at
`gen_yield` (crates/ap-run/src/generators.rs:228 — maps to a fresh
GeneratorExit) during the re-suspension produces a GeneratorExit that
propagates via `Err(other)`-shaped exits rather than being forwarded as the
original cancel. Convergence is guaranteed only for the
cancel->throw->forward chain, not for close-during-cancel; the mixed
cancel+close interleaving is untested territory.

Evidence references: per-thread wedge dumps via `wedged_child_diag`
(crates/ap-run/tests/common/mod.rs:617); pre-fix face data in gh #627
comments (2026-12-24/25 linux CI: 3 consecutive wedges -> consistent after
#631 run green).
