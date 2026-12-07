# NEXT-T5-SCALAR-R13 — post-exec tail wire + early __common cache anchor; the wave-2 clobberer

Leaf fix-t5-r13 @ 45b47829 (worktree fix-t5-r13). All code in stash@{0} (5 files, +842 lines).
Gate NOT met: probe rc=139 3/3 (PyArray_Pack+116, x23=LONG_Descr, tag-blr) — no advance past the
R12 classified stop. Baseline re-verified green after revert (probe rc=0 3/3; strdtype 11/0,
addtype 10/0, numpyexec 11/0, numpy189 10/0, detach 10/0).

## Face (b) — EARLY __common cache anchor: DONE and verified
- dladdr-based `apx_image_base_of` shim face (apx_shim.c +37) + `anchor_numpy_common_cache_early`
  (state.rs): fires between dlopen and PyInit, BEFORE the first MapPyTypeToDType.
- Verified 3/3 live: cache word goes old=0x0 -> our minted dict block at exec entry and stays ours.
- R12's later anchor (at the signed-block face) was TOO LATE: MapPyTypeToDType INSIDE exec reads
  the cache — every later anchor leaves pre-anchor readers on the junk receiver.

## Face (a) — static-descr tail wire: implemented, survives exec, clobbered before Pack
- Pre-exec placement (R13 lldb ground truth: post-exec wire was TOO LATE — Pack-entry x23+0x3c8
  still held the pre-wire word). Wire = the CORRECT real-CPython values: rebased numpy
  `_pylongdtype_slots` (base+0x2ffd78, word0 0xd1038 = the discover fn) at +0x3c8,
  LONG_Descr(self) at +0x3a8, meta at +0x8. Post-exec dump proves the wire survives exec.
- TWO TRAPS documented (both cost iterations):
  1. FILE +0x3c8 value = &PyArrayDescr_TypeFull — image-internal, passes range/align gates, but
     word0 IS the immortal tag. Plausibility gates must reject image-internal pointers.
  2. Minted-block dt_slots (recorded metas) have word0 = the immortal tag — every "borrow the
     meta's slots" face blr's the tag. Only numpy's own file static is correct.

## THE WALL — the wave-2 clobberer
With the wire live, Pack still reads a minted word at LONG+0x3c8: SOME writer clobbers it
between our post-exec wire and Pack entry. All OUR writers are provably gated off (R13 audit).
The clobberer is unidentified within budget.

## Next stop (R14)
Watchpoint LONG_Descr+0x3c8 (base+0x2f55d0) at EXEC ENTRY (the R12 watchpoint pattern works —
lldb batch CLI confirmed usable; python scripting is CPython-3.9-broken on this host). Catch the
wave-2 write, identify the face, gate it or order it. Once the clobberer is dead, re-landing the
stash should push Pack past +116 for the first time — toward IMPORT COMPLETES.

## Pre-existing (out of scope)
gh #261 issue176_wrapped_values_never_yielded — fixed by the #261 leaf (a036c50c, merged).
