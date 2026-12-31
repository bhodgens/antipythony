# R69 landed - Stop-A RESOLVED; numpy reaches the copyto dispatcher wall (2026-12-25, main @ 373a3f1b)

Landed 373a3f1b (cherry-picked 08b78e5c, linear, fmt-clean, push
verified). Verified first-hand on the pushed tip: with all six faces ON,
the run advances past `_sanity_check`'s crash line into
`numeric.py:233` - one line past the R68 crash point.

Three env-gated faces landed:
1. **The converter-band warm** (the priced R68 fix):
   `warm_all_family_descr_copies()` at the post-exec seam (exports_dlopen,
   after every _multiarray_umath Py_mod_exec) mints + memoizes the R63
   writable per-family descr copies for all 17 numeric band families
   before any converter query.
2. **The singleton-tail self-wire** - the ACTUAL Stop-A author, named
   from w5t crash bytes: the copy's +0x3a8 singleton tail was 0 (the
   static's live word unwired, the R58 root), so PyArray_Empty_int took
   [x3+0x3a8]==0 -> [x3+0x3c8]->[+0x10]=0 -> blr NULL. Real numpy
   survives because [descr+0x3a8] is the WIRED family singleton. The
   wire answers [dst+0x3a8]=dst when the static word is unplausible.
3. **_ArrayFunctionDispatcher ctor-park + call-delegation faces**
   (landed, instrumented) - fire but find no _implementation:
   construction is C-side. Priced continuation.

## NEW NAMED WALL (R70)
numpy/_core/numeric.py:233: `multiarray.copyto(a, 1, casting='unsafe')`
-> `TypeError: 'numpy._ArrayFunctionDispatcher' object is not callable`.
numpy 2.x wraps copyto in an _ArrayFunctionDispatcher instance
constructed C-side, where the ctor args (the implementation fn) are lost
in the ce-bridge opaque-instance mint. R69's face 3 already parks the
ctor - the continuation is intercepting in ce_bridge runtime_pycall's
generic class-call arm with `_implementation = to_value(args[1])`.

## Verdict
Stop-A RESOLVED (A/B-proven: rc=139 far=0x50 -> rc=139 pc=0 -> rc=1 ZERO
signal with _sanity_check advancing past its crash line). Gate stays OFF
(0 full-clean probes - honesty rule). Battery 108/0 serialized zero
flakes on the landed tip; .so stock; fmt-clean.

Cleanup: branch + worktree + target dir reclaimed (19G free).
