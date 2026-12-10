# NEXT-T5-SCALAR-R14 — the wave-2 clobberer IDENTIFIED: numpy's own late
# in-place legacy wrap over a prototype whose file word0 IS the immortal
# tag. Gated (three faces). Probe advanced: the R13 stop (PyArray_Pack+116
# blr-through-tag) is GONE; the new classified stop is set_typeinfo+7428
# null-walk (EXC_BAD_ACCESS address 0x1a8, rc=139 3/3 deterministic).
# Gate NOT met for commit: suites below baseline with the faces live
# (the faces crash the numpy import, so the differential probes segfault
# instead of reaching their pinned output). Baseline re-verified green
# after the stash: probe rc=0 3/3; strdtype 11/0, addtype 10/0,
# numpyexec 11/0, numpy189 10/0, detach 11/0, values 53/53.

Date: 2026-12-07. Branch fix-t5-r14 @ 0522cd85 (worktree
~/.git/worktrees/fix-t5-r14, CARGO_TARGET_DIR target-r14). All R14 work
(+ re-landed R13 faces) in stash@{0} at close.

## THE WATCHPOINT CAMPAIGN (lldb batch CLI; python scripting unusable)

Critical arithmetic correction first: LONG_Descr+0x3c8 = base+0x2F55E0,
NOT base+0x2f55d0 (the R12/R13 rounds watched 0x2f55d0 = LONG+0x3b8 — one
word off; the brief's offset inherited the same error). Every address in
this doc uses the corrected word.

1. WP armed at exec entry (bp PyInit__multiarray_umath, wp = $pc-0x135bcc
   +0x2f55e0): hit#1 (async) = our pre-exec wire value base+0x2ffd78
   (rebased _pylongdtype_slots, word0 = the rebased discover fn
   base+0xd1038 — live-read, dyld rebases the slots static correctly).
2. hit#2 (a real stop, stop reason = watchpoint): old = the wire value →
   new = a minted heap block (word0 = the immortal tag 0x50000c0000000,
   read live at the crashing Pack). Stop PC sampled at wrap+712 (async);
   the writer is numpy's own dtypemeta_wrap_legacy_descriptor IN-PLACE
   legacy-wrap arm — reached via __PyArray_MapPyTypeToDType from
   InitOperators' ufunc registrations, i.e. AFTER our pre-exec wire.
3. THE MECHANISM (file-byte ground truth): the in-place wrap memcpy's a
   1000-byte heap copy from the `dtypemeta_wrap_legacy_descriptor.
   prototype` static (base+0x302080) and points the descr tail at it —
   and the prototype's word0 IN THE FILE IS THE IMMORTAL TAG (direct .so
   read: 0x50000c0000000). Every wrap copy therefore carries the tag at
   word0 → Pack's ldr x8,[x23,#0x3c8]; ldr x8,[x8]; blr x8 blr's the tag.
   Real CPython never trips this because its wrap stores the real slots
   at the copy's +0x3c8 and its walks read the REAL dtypemeta, not the
   copy; on our image the dropped-store face leaves the walk on the copy.

## THE GATES (all in state.rs + ce_bridge.rs, stash@{0})

a. WIRE_ONCE: the bulk meta pass in wire_numpy_static_descr_tails is
   once-per-process (earliest call wins).
b. PROTOTYPE-WORD0 REPAIR: at the earliest wire, store the rebased
   discover fn (base+0xd1038) into prototype+0x0 when it holds the tag.
   Every later wrap copy is then a VALID dt_slots-shaped block and the
   Pack walk transfers into the real discover fn. This is the gate that
   KILLED the Pack tag-blr.
c. HARDENED SLOTS0 GATE: wire_dtypemeta_static_tail now rejects
   slots0 >= 2^48 (the immortal tag passed the old high-bits gate).
d. LONG_Descr REPAIR ARM: the FALLBACK arm re-asserts base+0x2ffd78 at
   +0x3c8 whenever the live word differs (was gated on ==0 only); every
   later wire call repairs the word.
e. ce_bridge: the per-event WIRE_DONE OnceLock removed — every
   identity-pack event re-runs the wire (bulk skipped by WIRE_ONCE,
   repair arm re-asserts).

## RESULT

- Pack+116 tag-blr: GONE (prototype repair verified live: trace prints
  "prototype word0 repaired: 0x…080 tag -> discover 0x…038").
- NEW CLASSIFIED STOP (3/3 deterministic): set_typeinfo+7428 —
  `ldr x8,[x8,#0x1a8]` with x8 = 0, EXC_BAD_ACCESS address 0x1a8. The
  chain: ldr x8,[x24+0xac8] (descr registry global) → [x8+0x8] →
  [x8+0x3c8] → +0x1a8 lazy-dict walk; the +0x3c8 word is 0 for a
  NON-LONG legacy descr (we only ever wired LONG). numpy's set_typeinfo
  lazy-PyDict_New path (bl PyDict_New; str x0,[x25]) follows the cbnz —
  the walk needs EVERY legacy descr's tail wired or the chain NULL-safe.
- Suites with faces live: strdtype 8/3, addtype/numpyexec/numpy189/
  detach fail at the numpy-import crash (rc=139). Baseline (faces
  stashed) re-verified: probe rc=0 3/3; all suites green; values 53/53.
- exports_containers.rs tuple regions untouched.

## NEXT stop (R15)

The set_typeinfo walk reads [descr+0x3c8] for EVERY registered legacy
descr and lazy-creates a dict inside whatever it points at. Two faces,
priced in order:
(a) Wire the tails of ALL static descrs (the full nm'd descr band
    0x2f5218..0x2f55d8, ~25 descrs) with base+0x2ffd78-style slots at
    the pre-exec seam — the R11 eager Bus-error came from wiring WRONG
    VALUES, not the phase; the prototype-word0 repair now makes the
    copy-value path safe, but the static band is set_typeinfo's read
    target BEFORE any wrap. Watchpoint the global at [x24+0xac8] to
    enumerate which descrs the walk touches and in what order.
(b) If (a) trips the R11 set_typeinfo Bus-error face, gate per-descr:
    wire only descrs whose walk order precedes the first wrap (the
    watchpoint gives the order).
Watchpoints armed at PyInit again (base+0x2f55e0 pattern generalizes:
$pc-0x135bcc+OFFSET). Batch-CLI quirks learned this round: wp creation
prints an async creation-time hit (NOT a real stop; the toy-model test
proves real hits stop with old/new values); -b batch auto-continues at
script end, so end the script at the arm and put follow-ups in -o
commands only for BREAKPOINT stops (they read stale state at wp stops).

## Files (stash@{0})

- crates/ap-ce/src/state.rs (WIRE_ONCE + prototype repair + hardened
  slots0 gate + repair arm + R14 ground-truth comments)
- crates/ap-run/src/ce_bridge.rs (per-event wire call, guard removed)
- crates/ap-ce/c/apx_shim.c, exports_dlopen.rs, exports_t5small.rs
  (re-landed R13 faces, unchanged)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R14.md (this file)
