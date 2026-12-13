# T5 SCALAR ROUND 30 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: **fix-t5-r30** branched at 5e24d1a4
(the R29 doc tip = doubly-fixed gh#328+#329 lineage). The repo-global r29
stash applied BY NAME (subject-verified "On fix-t5-r29: r29 WIP:" =
stash@{0}; applied NOT popped; entries r22..r28 all intact).
CARGO_TARGET_DIR pinned explicitly on every cargo call; both profiles
rebuilt (release antipythony + dev ap-run-eval); df checked (26G free
at round start). numpy .so sha256 700142ac verified stock before AND
after all runs. Budget: ~150 min.

VERDICT: **GATE NOT MET** — probe rc unchanged, suites unchanged
(strdtype 8/3 + numpyexec 10/1 + numpy189 10/1 + stdlib_modules 60/60 +
values 53/53) — but TWO decisive ground-truth results landed:

1. **THE R29 MACHINE-STATE DECODE WAS MISREAD (instrument debt deeper
   than priced)**: the arm-F handler read the WRONG WINDOW. On this
   host, `uc_mcontext` is a POINTER at uctx+0x30 (sys/_types/
   _ucontext.h), NOT an embedded struct at 0xb8. Empirically pinned
   first-hand (/Volumes/tmp/r30_probe/mcprobe.c: deliberate SEGV, the
   correct offsets verified live): es.far @mc+0x0, es.esr @mc+0x8,
   ss.x[i] @mc+0x10+i*8, fp @0xF8, lr @0x100, sp @0x108, pc @0x110.
   The R29 handler's fixed uctx+0xb8/0x150 windows read ucontext/stack
   words — a cross-check in mcprobe shows uctx+0x150 reads a
   CONSTANT-shaped stack garbage word (0x100001000 in the probe) —
   the R29 "pc=0x120001000 = brk #0x62 pc-splat" decode was that
   misread. The R29 "w1 = mint+0x20 exact" decode is equally suspect
   (its "far" slot was actually x1 at the WRONG base).

2. **THE TRUE CRASH SHAPE (corrected catcher, 10+ instrumented runs)**:
   signum=10, **pc == far == a per-run HEAP address** (different every
   run: 0xaf41b8780 / 0xcb412a080 / 0x7061c1cc0 / 0xc1dcb7d40 …),
   esr = 0x8200000f (EC=0x20 Data Abort same-EL, IL set),
   **x0 = base+0x2f5218 = the LONG_Descr static** (EXACT in every run),
   w8 = 0xc0000000 (the immortal tag's low word), lr == pc.
   pc==far==heap = the classic blr-THROUGH-a-heap-word shape (transfer
   target itself is the unmapped heap VA), with the LONG_Descr static
   live in x0 — NOT a compiler brk, and NOT the mint block as x0.
   Disassembly re-verified this round: Pack+0x4b0 (0xd4df0, raw bytes
   0x37f80088) is `tbnz w8,#31 -> 0xd4e00` and 0xd4e00 is a plain
   `ret` — an inline Py_DECREF that SKIPS dealloc on the immortal
   bit; **there is NO brk anywhere in _PyArray_Pack** in this .so
   (only two brk #0x1 at 0x2027e4/0x202ba4, outside Pack). The R29
   "Pack rejects word0 via brk #0x62" premise is machine-refuted.

3. **NUMPY'S LIVE SCALAR WORD0 ENCODING (the priced face's premise,
   now measured first-hand)**: stock CPython 3.14 + numpy 2.4.3,
   ctypes read of id(obj)->[0x0]: **a real heap np.int64(1) carries a
   PLAIN refcnt word0 = 0x4** (all of int64/float64 fresh instances);
   numpy's STATICS (the scalar type object, the descr singleton) carry
   0x50000c0000000 — the SAME value as our PY_IMMORTAL_SHARED_REFCNT
   (also confirmed from CPython 3.14 headers:
   _Py_STATIC_IMMORTAL_INITIAL_REFCNT = (3<<30)|((4|1)<<48) =
   0x50000c0000000, bit-exact with ours).

## WHAT WAS DONE

1. WORKTREE + STASH: as briefed (fix-t5-r30 from 5e24d1a4; r29 WIP
   applied by name, applied-not-popped; stash chain intact).
2. INSTRUMENT DEBT — FIXED AND THEN SOME: the priced x0-clobber fix
   became a FULL handler rewrite: uc_mcontext pointer deref first,
   x0 captured before any format work, correct pinned offsets for
   pc/far/esr/sp/lr/fp + full x0..x28 GPR dump, SIG_DFL + re-raise
   (signal-exit discipline preserved; rc unchanged in every run).
3. ARM L (APX_CE_R30_LIVEWORD, reads only): numpy's live scalar-type
   static word0 AT THE SEAM = 0x50000c0000000 == our encoding
   (equal=true, 3/3 runs).
4. THE FACE (APX_CE_R30_FACE, gated WRITE): rewrites the mint word0
   to the live encoding read from numpy's own static word, gated
   (a) on the mint's current word0 == our PY_IMMORTAL_SHARED_REFCNT
   (never clobbers a foreign word), (b) on the live word's class
   (immortal-band or small plain refcnt). FIRED as a NO-OP on this
   image (live == ours, 3/3) — the priced face is structurally
   correct but its premise (numpy's encoding differs from ours) is
   FALSE on this host: our encoding IS numpy's static encoding.
5. ARM B (APX_CE_R30_PLAIN, gated WRITE): the heap-class differential
   — mint word0 -> 0x4 (what a REAL heap np.int64 carries under stock
   CPython). Fires 3/3; crash IDENTICAL (same signum, same pc==far
   heap shape, same x0=LONG_Descr). **The word0 encoding is NOT the
   rejected quantity** — A/B evidence at machine level.
6. BASELINE + A/B ALL rc IDENTICAL: base 3/3 rc=-10 (this host
   delivers SIGBUS here as 10/-10; attribution by rc + corrected
   machine-state per brief), poison 3/3, face 3/3, plain 3/3 — all
   the same stop.
7. SUITES (env-scrubbed): strdtype 8/3, numpyexec 10/1, numpy189
   10/1, stdlib_modules 60/60, values 53/53 (release binary, expected
   triples compared) — ALL baseline-matched. Advance markers NOT
   re-pinned (corpus-only-grows; no gate pass).

## RESULT: GATE NOT MET (exact counts)

- The priced mint-block object-precondition face LANDED and GATED
  correctly, but cannot advance the probe on this image: numpy's live
  static encoding EQUALS ours (the gate stays a no-op), and the
  heap-class differential (word0=0x4) crashes identically — the
  crash does not read the mint word0 at all.
- The R29 decode corrections are findings, not regressions: with the
  corrected catcher the stop is a per-run heap blr-through (pc==far),
  x0 = LONG_Descr — the R30 wall is now "WHO blrs through which heap
  word" (the LONG_Descr +0x3c8 tail chain the repair faces wire is
  the prime suspect: it holds our heap walk/shell blocks).
- No crashing state committed: the R30 arms are env-gated and OFF in
  clean runs; the handler prints and re-raises (rc unchanged).

## NEXT (R31) — priced

1. **THE HEAP-BLR SOURCE FACE (primary)**: the corrected machine
   state says pc==far==heap, x0=LONG_Descr. Capture the SOURCE
   register: dump lr (already have) and walk [fp] frames — plus a
   pc-anchored disassembly of the crashing transfer using the REAL
   per-run pc: map the crash pc's page (vm_region) and read the 4
   words around it to name the target block's content class (our
   walk-shell? the seeded +0x38 guard block? the __common dict
   block?). Price: reuse the catcher, add a far-page word dump
   (read-gated) — one run names the block class.
2. **THE LONG-TAIL WALK AUDIT (secondary)**: x0 = LONG_Descr at the
   stop means Pack/discover walks the LONG_Descr tail INTO a heap
   block whose word is being blr'd. Audit the LIVE +0x3c8 chain at
   the seam (the R22/R16 repair faces already maintain it): dump
   [ld+0x3c8] -> [blk] -> [blk+0x0/+0x8/+0x38] with the corrected
   catcher installed; the block whose +0x0/+0x38 equals the crash pc
   is the transfer source.
3. **KEEP**: the corrected catcher (permanent), arm L, arm B, arm P
   (the one-digit differential pattern stays decisive — it just
   proved the NEGATIVE this round).
4. LLDB stays walled. GuardMalloc class stays the sibling's.

Marker state: exec_gets_past_ctor_wall / legacy_band_still_registered
/ dtypemeta_face_shapes remain pinned at their R28 values (NOT
re-pinned; corpus-only-grows).
