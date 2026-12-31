# gh #454 — ce marker-call kwargs forwarding (leaf sl-kwarg)

## What was lost and where
- e4914d55 (Plan 10.04 W6) landed the bridge contract: Python kwargs on
  ce calls ride a TRAILING dict positional (C reads it via the `kwd_dict`
  helper in tests/ce-s1/pydantic_core.c / _pydantic_core.c).
- fa6093c7 (S2-tier revert) dropped it as collateral in BOTH arms:
  1. `crates/ap-run/src/builtins.rs` — the dotted-marker dispatch block
     in `call_builtin` (`call_native_marker_impl(name, marker_obj, ...)`):
     the `__ap_ce__.` prefix check + PyDict build + append.
  2. `crates/ap-run/src/builtins_modules.rs` — the `call_native` catch-all
     `_ =>` arm into `ce_bridge::call_ce_module_fn` (pydantic-scoped).
  (The e4914d55 ce_bridge nested-name re-split + ext_seam_exists halves
  SURVIVED the revert — verified present at ce_bridge.rs:3120+/3455;
  755863d0 is an ancestor of HEAD, the deletion rode that WIP park.)

## Restore (adaptive, not blind cherry-pick)
- builtins.rs marker-call arm: restored verbatim shape, gated on
  `name.starts_with("__ap_ce__.") && !kwargs.is_empty()` — forwards the
  kwargs dict as the trailing positional into call_native_marker_impl.
  Call sites moved (block now ~9240-9310) but the arm is intact.
- builtins_modules.rs `call_native` `_ =>` arm: restored the
  `mod_name.contains("pydantic")` scope EXACTLY as e4914d55 landed it
  (diff fidelity; broadening it would change kwargs shape for every
  unregistered dotted module name that falls through the bridge).
- BoundMethod path (classes.rs binds `__ap_ce__.*` markers to the
  instance; interp routes func-marker calls back through
  builtins::call_builtin with self at args[0]) — covered by the same
  builtins.rs arm, no extra edit needed (proven by the RED->GREEN repro).

## RED evidence (pre-restore binary, sl-validator kwprobe pin shapes)
    init-nargs=0
    nargs=1 a0=dict        <- k.kw({'a':1}, self_instance=k): kw DROPPED
    nargs=1 a0=dict
    nargs=0                <- k.kw(x=5): kwargs-only SILENTLY dropped

## GREEN (post-restore) + differential
    init-nargs=0
    nargs=2 a0=dict a1=dict si=KT   <- self_instance reaches C via trailing dict
    nargs=1 a0=dict                 <- positional-only path UNCHANGED
    nargs=1 a0=dict                 <- (kwprobe driver rows)
New committed pin: tests/ce-s1/gh454_kw.c (+ gh454_kw_driver.py),
same-source dual-compile (CPython arm packs METH_KEYWORDS kwds into the
same trailing-dict position). antipythony vs CPython 3.14 oracle stdout
BYTE-EXACT. Rust gate: crates/ap-cli/tests/gh454_ce_kwargs_differential.rs.
kwprobe3/kwprobe4 (module-fn route, non-pydantic names) keep the
kwargs-less shape BY DESIGN (e4914d55 scope); pydantic_core module fns
forward.

## Positional-only unchanged
Existing ce batteries (ap-ce 185, t5_mphase, gh418/421, pdc_validate pin)
exercise positional paths; the forwarding only appends when
`!kwargs.is_empty()`, so zero-kwarg calls are bit-identical codepaths.

## Files
- crates/ap-run/src/builtins.rs (marker-call arm, +16)
- crates/ap-run/src/builtins_modules.rs (call_native ce fallback, +18)
- tests/ce-s1/gh454_kw.c, tests/ce-s1/gh454_kw_driver.py (new pin face)
- crates/ap-cli/tests/gh454_ce_kwargs_differential.rs (new gate)
