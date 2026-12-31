# gh #451 F2 — disposition of the "vendored traceback.py print_exc header" divergence

## Verdict: NOT vendored-owned. No edit to vendored_stdlib/traceback.py is needed.

The #441 residual note ("vendored_stdlib/traceback.py module renderer
(print_exc of a freshly-caused link) shows a header where CPython omits
it") reproduced, but A/B proof shows the divergence is ENGINE-SIDE in the
`__traceback__` read path, and the vendored file is already correct.

## Evidence (staged env, real module import)

Probe: `.scratch/451/f2_fromnever.py` (raise X from ValueError('y') — the
fresh, never-raised cause):

- CPython 3.14 oracle: `ValueError: y` section has NO
  "Traceback (most recent call last):" header (its `__traceback__` is
  None; traceback.py renders `exc.stack` only when non-empty —
  vendored_stdlib/traceback.py:1541-1544 `if exc.stack:`).
- Pre-fix AP (both tiers): rendered a header + the CURRENT exception's
  frames for that section.
- Root cause, engine side: `exception_instance` materializes the fresh
  cause and Writes `__ap_tb__ = []` (W112 unconditional write), then the
  `__traceback__` read arms (interp.rs Exception-kind arm ~24666 and the
  UserInstance arm) treated EMPTY entries as "fall through" and answered
  the interpreter-wide tb_frames deque (`classes::traceback_value`) —
  fabricating frames for an exception that never propagated. The engine
  then handed traceback.py a NON-None tb, so the vendored renderer
  correctly emitted the header it was asked for.

## Engine-side fixes landed in this leaf (pins: bc_tb_propagation_differential)

1. interp.rs / classes.rs `__traceback__` read arms: a PRESENT-but-EMPTY
   `__ap_tb__` now answers `None` (CPython: fresh link has no tb).
   Absent `__ap_tb__` keeps the legacy deque/minimal-chain floors
   (W112 pluggy relay + T2 pytest `is not None` pins untouched).
2. builtins.rs `sys.exception()`: route through `exception_instance_pub`
   and record the in-flight EV's own tb as `__ap_tb__` (mirrors the
   `sys.exc_info()` arm) — kills the deque-tail leak that made a
   handler-body `print_exc()` show the PREVIOUS caught exception's
   frames (f2_printexc tree leg).
3. interp.rs Exception-kind `__cause__`/`__context__`/`__suppress_context__`
   read arm: hard-coded `None` replaced with "honor a materialized attr,
   default None" — the raise arms write the chain onto the carried
   instance; the strict arm shadowed those writes so the bytecode-tier
   handler-body `sys.exception().__context__` read answered None and
   print_exc dropped the chained section (f2_seq bc leg).

NOTE: an earlier candidate fix (restore the pre-try current_exception at
the bc frame-exit park-discard) was REVERTED — the BC_PARKED_EXC slot is
thread-local and a callee frame-exit was taking the CALLER's park,
nulling the outer in-flight exception on probe_j (gh #441 gate
bytecode_tier_outer_frames_match_tree went RED: SystemError ResumeUnwind).
The f2_seq/f2_printexc shapes are fixed by (1)-(3) without it.

Post-fix, f2_fromnever / f2_ctxnever / f2_fresh_pexc / print_exc shapes
are oracle byte-exact in BOTH tree and forced-bytecode legs with the
vendored file UNTOUCHED (`git status vendored_stdlib/` = clean) — A/B
proves the header gate needed no vendored change.

## Residual bc-tier divergence (documented, NOT vendored)

`f2_seq.py` (print_exc, then a chained handler raise, print_exc again,
ALL inside one bc-dispatched frame): the bytecode tier's second section
loses the `__context__` link — `sys.exception().__context__` reads None
on the bc leg because bc's `raise_op` materializes chain attrs on
`e.instance` only when `e.instance` is Some, and the
nested-handler-raise EV riding `break Err(...)` out of a frame that
already PARKED an exception loses the context on the parked-copy clone
path. This is bytecode_interp.rs territory (raise_op/park interaction),
same seam family as F1 — left open as a follow-up note rather than
half-fixed here; the differential pins above cover every shape that is
now oracle-exact.

## If a vendored leaf is still wanted upstream

None is. The frozen-tag + provenance gate should NOT be spent on
traceback.py for this issue.
