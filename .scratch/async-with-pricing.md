# PRICING: async with (gh #495) - 2026-12-19

Verdict: DISPATCHABLE. Size M (one leaf, no VM mechanics required).

## Premise check (against d696125b, first-hand)

- `await` machinery EXISTS: `get_awaitable` at crates/ap-run/src/interp.rs:11987
  (PEP 492 GET_AWAITABLE, drives coroutines/async-gens, W110-5 __await__ faces).
- Sync `Stmt::With` executor EXISTS: interp.rs:1515, incl. the exception-flow
  handoff comment at interp.rs:2303 (Flow::Break/Continue through the With handler).
- IR already carries the async shape: `ast_bridge.rs:397` emits the "AsyncWith"
  name; `builtins_modules.rs:2344` lists it in the AST-node surface. What is
  missing is the executor arm: no SETUP_ASYNC/BEFORE_ASYNC_WITH handling
  anywhere (grep-verified empty), so AsyncWith nodes reach exec_stmt and fail.
- The issue's scope list matches: __aenter__/__aexit__ dispatch incl. inherited
  protocol, exception-in-block return-True swallow semantics, error-path texts,
  asynccontextmanager ride (probe which protocol anyio's BlockingPortal uses:
  __aenter__ direct vs acm-wrapped).

## Leaf shape

1. Extend the Stmt::With arm (or add Stmt::AsyncWith arm) to run __aenter__ via
   get_awaitable + drive, body, then __aexit__ via the same drive path, mirroring
   the sync arm's exception-flow structure.
2. Tier-0 first; bytecode-tier mirror per repo precedent (check how Stmt::With
   lowers in the bytecode tier - same posture).
3. Differential pins: p_acm minimal, __aexit__ exception dialects (swallow-on-
   True, re-raise-on-False, __aenter__-fail texts) byte-exact vs python3.14.7.
4. Acceptance per issue: T4 ladder TestClient GET 200 byte-exact, 2 stable runs
   -> T4 CLOSED (fastapi full chain). anyio BlockingPortal probe first.

## Risks

- The drive loop semantics inside a statement position (as opposed to expression
  await, which exists) - the driver at interp.rs:12093 is expression-position;
  statement-position driving needs the Flow::Return/Break/Continue plumbing that
  the sync With arm already solves (interp.rs:2303 pattern).
- asynccontextmanager's wrapped-generator protocol if BlockingPortal uses acm:
  one extra face (gen __aenter__ delegating into the wrapped generator).

Estimate: one M leaf + differential battery. Blocks: T4 close (fastapi chain).
