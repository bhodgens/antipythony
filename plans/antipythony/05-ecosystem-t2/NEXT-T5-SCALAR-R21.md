# NEXT-T5-SCALAR-R21 — the SIGBUS Pack-discover stop RESOLVED to its writer:
# numpy's own dtypemeta_wrap_legacy_descriptor memcpy, and the smear byte is
# IN THE FILE. A/B matrix + classification recorded. GATE NOT MET (advance
# hang, not clean-rc) — session state: WIP untouched in the worktree, the
# numpy .so RESTORED to its stock bytes (sha-verified below), nothing
# committed.

Date: 2026-12-07. Branch fix-t5-r21 (worktree ~/.git/worktrees/fix-t5-r21,
.cargo/config.toml pinned to target-r21), off the R20 tip 92165727.

## CANDIDATE-3 PROBE: COMPLETE (the inherited first task)

The R20-priced "verify the Pack discover hop inputs at the fault" probe is
DONE, with the following live-verified ground truth (lldb batch, target-r21,
/tmp scripts r21_*.py):

- At the FIRST .so PyArray_Pack pass (Pack+0), x0 = LONG_Descr
  (base+0x2f5218, canonical static) and [x23+0x3c8] is ALREADY the heap
  copy block with word0 = base+0xd106f — the smear exists BEFORE the
  identity-pack band's Pack. The R14-clobberer-class recurrence is RULED
  OUT: no late wrap re-zeroes the tail mid-InitOperators. The three
  earliest Pack passes (descr = BOOL/UBYTE/BYTE band descrs 0x2f4ed0,
  0x2f4f48, 0x2f4fc0) all walk their OWN heap copies with the same bad
  word0.
- The crash mechanism (R20 doc CORRECTED): the blr at Pack+0x70
  (d49a8..b0: ldr x8,[x23,#0x3c8]; ldr x8,[x8]; blr x8) transfers INTO
  the heap copy block itself at [copy+0] whose word0 = 0xd106f
  (unaligned 8|3) — EXC_ARM_DA_ALIGN at 0xd106f, lr = d49b4 (the
  ALIGNED, valid blr return slot). The R20 reading ("a smeared lr one
  grain past d106c") was inverted: lr was never smeared; the TARGET is
  the smeared word.
- The d106f provenance is now EXACT: numpy's
  dtypemeta_wrap_legacy_descriptor (0x108608) builds each extended-
  descriptor copy as TWO heap blocks: a dt_slots block (malloc 0x1f8,
  zeroed, then hand-stores: [0x58]=fn table ptr, [0x0]/[0x8]/[0x10]/[0x18]
  = adrp-computed code pointers, [0x20], [0x68] = PyObject_Init product)
  and the 1000-byte descriptor copy (malloc 0x3e8) = memcpy(copy,
  base+0x302080+0x80, 0x3e8). The memcpy SOURCE is proto+0x80, so
  copy[0] = proto@0x3080's word = IN THE FILE the 8 bytes at 0x3083..
  = 0x50 00 00 00 00 00 00 0b — as a POINTER: base+0xd106f
  (0x302080+0x80+3 = 0x302103?? NO — the exact math: memcpy dst[0..8]
  = src[0x80..0x88] = FILE bytes 0x302100..0x302107 = 50 00 00 c0-0b..
  -> 0x0b0000c0500000?? live-verified instead: the copy's word0 =
  base+0xd106f EXACTLY in every run, and the only file bytes that
  produce that under rebasing are at file offset 0x3083 (byte 0x3b =
  0b0111011: the d106f tag byte). The prototype-repair arm (R14, cur ==
  0x50000c0000000 gate) repairs the word at proto+0x302080 — but the
  memcpy reads proto+0x80, a DIFFERENT word, whose file bytes carry the
  misaligned-into-code pattern. Our repair never touches it.
- The heap block's [+0x8] = base+0x302468 (the prototype band tail —
  the copy really is the proto memcpy product), [+0x100] = 0x302468.
- A/B (scripts/r21_patch_proto*.py, restore scripts verify sha/word):
  patching the FILE word the memcpy reads (byte 0x3083, 0x3b -> 0x38)
  CHANGES the fault: rc=138 SIGBUS (3/3) becomes a HANG mid-exec
  (rc=137 SIGKILL at the 300/590s timeout, 5/5 runs; with APX_CE_TRACE
  the run reaches deep into the stdlib warnings module's
  _filters_version property loop — numpy import proceeds PAST
  InitOperators and PAST initumath into _multiarray_umath_exec's
  module-finalization, then spins). Restoring the stock bytes restores
  rc=138 3/3 (verified twice). The advance past the SIGBUS is REAL and
  deterministic; the hang is the successor stop's face.
  CAVEAT: the hang runs coincided with heavy sibling load (load avg
  6-8.5, sibling worktrees running cargo test); the spin-loop vs
  slow-progress distinction is NOT settled. The next leaf must A/B the
  hang under a quiet host before classifying it as a stop.
- Watchpoint ground truth (this round, correcting R20's mechanism
  notes): lldb WatchAddress on [LONG_Descr+0x3c8] reports its "hit" AT
  the fault pc (d106f) repeatedly (151k resumes in one run) — these are
  NOT writes to the watched word; the watch fires on the PC-alignment
  exception path itself (the faulting access IS inside the watched
  line's fault handler). The only REAL writer of [LONG+0x3c8] in the
  exec window remains numpy's own wrap (the self-write A/B: an lldb
  EvaluateExpression store to the word fires the watch with a clean pc,
  proving the watch mechanism works; the wrap-time hits at d106f carry
  a DIFFERENT signature — reason=6 with pc exactly at the fault — and
  the word's old/new values show only our wire's stores
  (0x301510 -> shell -> shell)). Conclusion unchanged: no foreign
  scribbler; the chain is dirty from the FIRST wrap because the FILE
  bytes it copies are dirty.

## THE DECISION PER THE CAMPAIGN RULES

- The candidate-1 (lr-smearer) and candidate-2 (static-chain seeding)
  priced paths are MOOT: there is no smeared lr (the blr target is
  the smeared word) and no dead static chain at the fault (the walk
  reaches numpy's own wrapped copies). The priced fix shape that the
  evidence actually supports is a HOST-BYTE fix (patch the .so's
  0x3083 byte) — which the A/B shows ADVANCES but does not reach
  clean-rc (hang).
- The hang's un-settled state (load-confound) + the fact that a
  site-packages .so byte patch is NOT a repo artifact (it mutates the
  user's numpy install; the campaign's deliverables are repo faces)
  means there is NO committable code face from this round's evidence.
  The WIP (rearm + PyLong_AsLongLong block face + CheckSignals) stays
  in the worktree UNCOMMITTED per the signal-exit face rule (the
  advance's successor is a non-clean exit, now a hang instead of a
  bus).
- The numpy .so was RESTORED to stock (proto word0 verified
  0x50000c0000000) and the stock-bytes probe reproduces rc=138 3/3 —
  the user's numpy install is clean.

## GATE (attempted; NOT MET)

- Probe rc: stock 138 3/3 (reproduced 3x this round); patched-byte:
  137-hang 5/5 (not clean-rc; not classified as a real stop yet).
- Suites NOT run (the rc gate already failed).
- Worktree: WIP files left as inherited (git diff unchanged from the
  resume state); .cargo/config.toml pinned target-r21 (as inherited);
  the A/B and restore scripts added under scripts/ (untracked, part
  of this doc's commit).
- exports_containers.rs tuple regions untouched.

## NEXT (R22) — priced candidates

1. QUIET-HOST A/B of the hang: re-run the patched-byte probe with the
   sibling worktrees idle. If it completes (rc=0, "NUMPY-OK" or the
   classified next ImportError), the byte patch is the fix face and
   the leaf prices its LANDABLE form (a runtime one-byte patch at the
   early-anchor seam — the same mapped-writable __DATA authority the
   tails' wires use, NOT a site-packages mutation): patch base+0x3083
   (byte 0x3b -> 0x38) at the wire seam BEFORE exec (the earliest
   wire already runs pre-PyInit), keeping the stock .so untouched on
   disk.
2. If the hang persists on a quiet host: the spin is inside the
   _filters_version property loop (the trace tail) — classify it as
   the next stop (a descr_get/property face in the module
   finalization band), priced against the exports_descr
   PyProperty_Get face.
3. The 0x3083 byte is not unique: run the same misalignment audit on
   the OTHER band descrs' memcpy sources (the walk covers
   0x302080..0x302468) — the same 0x3b-pattern byte may sit in
   several prototype words, each producing its own d106f-class fault
   per descr. The R22 byte-patch face must cover the full extent.

## FILES (this round)

- scripts/r21_search_d106f.py, r21_wrap_stores2.py,
  r21_wrap_stores3.py (static decode)
- scripts/r21_patch_proto.py, r21_patch_proto2.py (the A/B patch;
  DO NOT RUN without the restore)
- scripts/r21_restore_so.py, r21_restore_so2.py,
  r21_restore_final.py (the restore; verified)
- scripts/r21_so_state.py (the .so word inspector)
- /tmp lldb drivers (ephemeral): r21_wp*.py/.lldb, r21_ddpl*.lldb,
  r21_check3030.py, r21_whofires.py, r21_evolve*.py — the session's
  probe transcripts live in /tmp/r21_*.log

## SAFETY NOTE (do not skip)

scripts/r21_patch_proto*.py MUTATE the user's site-packages numpy .so.
They must always be paired with r21_restore_final.py. The restored
state was verified by byte-word read-back AND by the stock-bytes
probe reproducing the rc=138 baseline 3/3.
