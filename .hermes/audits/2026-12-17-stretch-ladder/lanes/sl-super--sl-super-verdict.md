# Leaf sl-super verdict — gh #481 zero-arg super() context loss at depth (2026-12-18)

Worktree /Volumes/tmp/apwt/sl-super (branch sl/super-481 @ e3dba4a5),
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-super. NO commits (owner handles
git); vendored_stdlib untouched. Fixed binary sha256
`3da2f0d94fe57173661c4f3c57d84f99b7ab024b9059473df608b4435716129e`.

## Hypothesis discrimination (probes BEFORE coding)
- **h-b CONFIRMED — the actual root cause.** `call_function` took
  `pending_super_ctx` AFTER `bind_params`, but `bind_params` EVALUATES
  default-parameter expressions (`eval_default -> eval_expr ->
  call_function` re-entrancy). The FIRST default-expr call steals the
  context staged for the enclosing method. In fastapi: `APIRouter.__init__`
  signature defaults `Default(...)` -> the plain-fn `Default` frame
  consumed the (APIRouter, self) ctx instantiate() had staged; the real
  `__init__` frame then ran with NO ctx above its sentinel -> every
  `super()` saw only `__plain_fn__` sentinels ->
  `RuntimeError: super(): no arguments` (routing.py:2714). APX_SUPERDBG
  witness on the fresh tip: `SUPER-CONSUME Default start=APIRouter` —
  staged ctx eaten by the callee's OWN default-expr evaluation.
  Standalone ladder (call-expr ctor defaults, depth 1..8) FAILED at
  EVERY depth >=1 pre-fix (not depth-dependent!) and passes post-fix;
  the sl-470 minis passed because they used CONSTANT defaults.
- **h-a (sentinel push/pop asymmetry) — CONFIRMED as two real secondary
  bugs** (pinned, fixed): (1) the late second `staged` push was popped
  only when the early take was ALSO Some — a staged-after-empty-take call
  leaked one entry/call; (2) the `lambda: (yield)` early-return route
  (start_generator) skipped ALL super_stack pops of the call.
- **h-c (tier difference) — REJECTED.** Tree/bytecode/jit arms all ride
  the same call_function push/pop; ladder green under APX_TIER 0/jit/
  bytecode (pinned `tier_arms_depth_ladder`).

## Fix (measured seam: interp.rs call_function)
1. Take `pending_super_ctx` BEFORE `bind_params` (ctx rides a local
   across re-entrant default evals; push placement unchanged:
   sentinel -> taken ctx -> late-staged ctx).
2. Track the late-staged push (`staged_extra: bool`); exit pops the
   EXACT set pushed, in LIFO order (old code popped sentinel first —
   wrong order when both extras present — and skipped the staged_extra
   pop unless the early take was Some).
3. Yield-lambda early return now pops its own pushes before
   `start_generator` (the fiber's super_ctx rides pending, W112-T1).

## Same-chain walls cleared to reach the next stop (all T4 S4 blockers)
- `dict_keys - set` BinOp::Sub arm (pydantic/v1/class_validators.py:184)
  — mirror of the existing set - dict_keys arm.
- `dict | dict_keys` / `dict_keys | dict` BitOr arms
  (pydantic/v1/main.py:268 `fields | private_attributes.keys()`; oracle
  verified CPython answers a SET via KeysView.__ror__).
- slots-only-instance `__reduce_ex__` now emits the CPython protocol-2+
  two-part state `(None, slotstate)` (partition attrs by MRO slot names)
  — `copy.copy(FieldInfo)` (_generate_schema.py:145) no longer dies
  `AttributeError: 'FieldInfo' object has no attribute '__dict__'` in
  copy.py:264. Both `__ap_reduce_ex__` arms fixed; probe: slots ladder
  copy/deepcopy round-trips byte-match oracle.
- #469 flip (secondary task): `qualname_rewrite_pending_470` row updated
  to the oracle truth per its instructions; REQUIRED a small engine
  follow-through of #470: attr_miss_raise member-descriptor miss now
  renders `t.eff_qualname()` (was the dead `t.qualname` field) so
  post-`RW.__qualname__ = "REWRITTEN"` the AttributeError text matches
  CPython exactly. attrs_faces_differential 18/0 green with the flip.

## Pins (new: crates/ap-run/tests/super_depth_differential.rs, 16/0)
Depth ladder 2/6/12 x {plain methods, decorator-wrapped __plain_fn__
face (functools-wrapped ctors alternating levels)}, super-in-
comprehension / nested-fn / generator-method edges, genuine no-context
rows KEEP raising 'super(): no arguments' byte-exact, balance probe
(post-ladder unrelated super() still resolves = sentinel-leak guard),
tier arms {tree, bytecode, jit}. RED verified on the pre-fix binary
(sl-470 target: L1..L8 FAIL) / GREEN on fixed.

## Gates (all GREEN on the fixed tree)
lib 37 | proptype 31 | dict_rebind 24 | union_member_identity 13 |
union_fwdref 15 | gh456 20 | gh459 12 | nameerror 20 | add_note 22 |
tb suites 31 (bc_tb 16 + traceback_lifecycle 15) | method_surface 42 |
classes 37 | orig_bases 13 | attrs_faces 18 (flipped) |
super_depth 16 (new) | ap-cli stdlib 60.

## T4 LADDER FINAL — #481 CLOSED as the S4 super() wall; T4 NOT closed
Staging: sl-470's t4gate copy (NO APX_EXT_DIR, APX_GC_THRESHOLD=100000000).
Oracle arm: fully green S1->S5 `200 {'msg': 'pong', 'n': 1}` (rc 0).
Ours: S1/S2/S3 PASS, S4 reaches route-definition PAST routing.py:2714 —
the super(): no-arguments wall is GONE. 2 runs sha-stable
(out `025c46f3…daa83`, err `118729898…3c6c8f`), logs/final-{A,B}.*.

### NEXT-STOP bytes (the new sole T4 blocker — VENDORED-STUB wall)
```
File ".../fastapi/routing.py", line 1326, in APIRoute.get_route_handler
    effective_context = _effective_route_context_var.get()
File ".../vendored_stdlib/_contextvars.py", line 35, in ContextVar.get
    raise LookupError(f"no context value set for {self._name!r}")
LookupError: no context value set for 'fastapi_effective_route_context'
```
ROOT (measured): the vendored `_contextvars.py` STUB conflates
`ContextVar(name)` with `ContextVar(name, default=None)` — gh #248's
`self._default is not None` test makes `get()` on an explicit-None
default raise LookupError; CPython returns None (oracle: `ContextVar('t',
default=None).get() -> None`). fastapi:916 declares
`ContextVar("fastapi_effective_route_context", default=None)` and calls
`.get()` at routing.py:1326. FIX needs a module-level `_MISSING`
sentinel in `ContextVar.__init__` + `get()` returning `_default` when it
is not `_MISSING` (2-line stub change) — OFF-LIMITS for this lane
(vendored); dispatch as a vendored-stub successor leaf. It is the LAST
known S4 item on the ladder's failure chain (S5 TestClient untested
past it).

## Files changed (6)
- crates/ap-run/src/interp.rs — call_function take/pop discipline (the
  #481 fix), dict_keys Sub/Or arms, both __ap_reduce_ex__ slotstate arms
- crates/ap-run/src/classes.rs — attr_miss_raise eff_name/eff_qualname
  (#469 flip follow-through)
- crates/ap-run/tests/super_depth_differential.rs — NEW pins (16 rows)
- crates/ap-run/tests/attrs_faces_differential.rs — flipped row
- .scratch/probes/gh481_ladder.py, .scratch/redladder.py — probes/RED proof
