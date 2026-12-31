# T5 R77 report - fault-free destination probes + the Pack band (gh #600)

Round: R77. Worktree: /Volumes/tmp/apwt/t5r77, branch fix/t5-r77 (base f54f4653 = origin/main).
Target dir: /Volumes/tmp/aptarget/t5r77. Oracle /opt/homebrew/bin/python3.14 (3.14.7, 2.4.3 venv twin).
Fence/direct runs on every probe; APX_CE scrub before every run; binary mtime-verified
(final: /Volumes/tmp/aptarget/t5r77/release/antipythony, built 05:36 from the R77 sources).

## ROUND VERDICT: NAMED-PROGRESS STOP (valid deliverable per the brief)

The round's TARGET — fault-free destination probes on every R76 store —
is LANDED and LIVE-VERIFIED. The Pack-band fault is RE-ATTRIBUTED with
fresh ground truth: it is numpy's IMPORT-TIME InitOperators crash
(dtypemeta_wrap_legacy_descriptor / PyArray_Pack during `import numpy`),
NOT a x.dot(x)-time crossing — the dot NEVER executes under faces ON in
R76 or R77; the earlier rounds' "dot advances" readings were import-depth
advances. The all-faces-ON probe advances no further than R76 left it
(import completes 17/17 family mints + the two warm passes, then dies in
the InitOperators band), and a NEW second hole is NAMED with exact bytes.
No gate flipped (honesty rule holds; 0 clean all-faces-ON probes).

## WHAT LANDED (the round's target fix)

1. crates/ap-ce/c/apx_shim.c — `apx_dest_writable(addr, len)`: the shim
   WRITABILITY map probe, platform-split, platform-neutral section AFTER
   the gh #89 band:
   - Apple: mach_vm_region(VM_REGION_BASIC_INFO_64) answers the region
     containing addr + its CURRENT protection; 1 iff VM_PROT_WRITE and
     the 8-byte store stays inside the region (no straddle). A map
     query, never faults.
   - Linux: /proc/self/maps scan, 1 iff the containing region has +w.
   - Contract: 0 = unmapped / read-only / straddling / query-failure
     => the caller SKIPS the store.
2. crates/ap-ce/src/exports_pyfunc.rs — `apx_foreign_dest_writable(addr,
   len)`: dlsym(RTLD_DEFAULT) face (the gh #642 posture; resolution miss
   answers false = decline). Symbol verified present in the linked
   binary (nm: `T _apx_dest_writable`).
3. crates/ap-ce/src/state.rs — `probe_store_u64` / `probe_store_u32`:
   the store helpers EVERY in-image R76 store routes through. Read-back
   idempotence first (current word == want => success without touching
   the page); then the writability probe; store only when verified
   writable; APX_CE_R77_TRACE names every skip in bytes.

Store census (all routed; nothing in-image writes unprobed anymore):
- METAFACE in-block: meta flags@0x3c0 := 0x9; meta word0 := the immortal
  tag; meta +0x3a8 := self-singleton; meta +0x3c8 := walk_slots seed;
  static-band +0x3c8 mirror (face 8); Pack-band rescan seed (face 7);
  type_num@0x3b0 (u32 variant); descr kind@0x18/type@0x19/byteorder@0x1a
  (u8 x3, probed via the containing aligned word).
- DESCR-HANDOUT walk (face 9): flags, tag, self-singleton, walk_slots.
- numpy_walk_shells() stores write OUR OWN alloc_zeroed blocks
  (provably writable; left as-is). The R63 copy memcpy writes OUR
  allocation (left as-is).

## A/B GROUND TRUTH (all fenced/direct, APX_CE scrubbed)

| run | posture | result |
|---|---|---|
| default | all OFF | RC=1 clean named wall "Cannot interpret 'numpy.float32'" — BYTE-IDENTICAL to landed main (re-verified on the final 05:36 binary) |
| faces ON (02:14 binary, pre-fix baseline) | R63+R76 | RC=139, 17/17 mints + warm x2 complete, zero .ips |
| faces ON + R77 probes (final binary) | R63+R76+R77 | RC=139, IDENTICAL trail: 17/17 mints + warm x2, skips=0, 6/6 deterministic |

## THE PACK BAND — RE-ATTRIBUTED (ground truth this round)

Fresh .ips captures (the reporter worked in the 02:21-02:29 window):

- antipythony-2026-12-27-022103.ips + 022331.ips: pc=0x50000c0000000
  (the immortal tag low half), lr=PyArray_Pack+0x74, stack
  initumath -> InitOperators -> PyUFunc_FromFuncAndDataAndSignatureAndIdentity
  -> add_and_return_legacy_wrapping_ufunc_loop ->
  PyArray_NewLegacyWrappingArrayMethod -> get_initial_from_ufunc ->
  PyArray_Pack — reached during IMPORT (the _multiarray_umath_exec
  frame is in the stack). InitOperators runs inside import; the
  x.dot(x) statement NEVER executes.
- DISASM (otool, stock .so, first-hand): Pack @0xd49a0
  `ldr x8,[x23,#0x3c8]; ldr x8,[x8]; blr x8` — slots[0] blr'd;
  the tag word0 got INTO a slots block via the wrap memcpy (proto+0x80
  file word0 IS the tag — read from the .so first-hand).
- antipythony-2026-12-27-022811.ips + 022933.ips (with the R77b repair
  ON): the wall moves EARLIER — dtypemeta_wrap_legacy_descriptor+0x15c
  (0x108764 `ldr w9,[x8]` with x8=[x21+0x10] = descr->typeobj = 0;
  far=0x0), called from set_typeinfo. THE SECOND HOLE: the band
  statics' TYPEOBJ word (+0x10) is 0 on this image, and numpy's wrap
  INCREFs [typeobj] unconditionally.

## THE R77b FACE (landed OPT-IN, default-inert)

`repair_wrap_proto_blocks` + `repair_one_dt_slots_block` (state.rs):
walks the 24-cell band descrs' metas AND the statics' own +0x3c8
slots; when a +0x3c8 points at a readable block whose word0 is the
EXACT tag, rewrites word0 := discover and seeds +0x30 := setitem (the
R39 posture), all probe-before-deref/store. Invoked from the
identity-pack seam ONLY when APX_CE_R77_PROTOBLOCK is set — the A/B
proved turning it on default exposes the typeobj hole (the wall moves
earlier into the wrap), so it stays opt-in until the typeobj hole is
fixed. `dt_slots_word0_plausible` (the wired-clause reseed helper) is
present with the R76 ==0 seed semantics RESTORED inline (the widened
seed A/B is priced next round; the R76-exact posture is what ships).

## WHY THE FACE PAIR IS THE PRICED NEXT WAVE

The import-time InitOperators crash needs BOTH fixes in sequence:
1. THE TYPEOBJ HOLE: wire the band statics' descr->typeobj (+0x10) to
   a walkable block whose word0 refcnt-class passes the wrap's
   `lsr #30 <= 2` INCREF probe (the oracle's live value is the real
   PyArrayDescr_TypeFull; our image has 0). Exact bytes: wrap
   0x108760 `ldr x8,[x21,#0x10]`; 0x108764 `ldr w9,[x8]` (fault here,
   far=0x0); 0x108768 `lsr w10,w9,#30`; 0x10876c `cmp w10,#2`.
2. THEN the R77b tag-word0 repair (already landed, opt-in) clears the
   Pack blr-through-tag with the typeobj hole no longer masking it.

## FILES

- Branch fix/t5-r77 (worktree /Volumes/tmp/apwt/t5r77):
  crates/ap-ce/c/apx_shim.c — apx_dest_writable (the shim probe)
  crates/ap-ce/src/exports_pyfunc.rs — apx_foreign_dest_writable
  crates/ap-ce/src/state.rs — probe_store_u64/probe_store_u32,
  dt_slots_word0_plausible, repair_wrap_proto_blocks/
  repair_one_dt_slots_block (opt-in), every R76 store routed through
  the probe, the R76 ==0 seed semantics restored.
- Probe artifacts (worktree): ab_r77_v1*.log, r77_ctl.*, r77_d1..6.*,
  r77_eq.*, r77_ab*.{out,err}, r77_v3.*, r77_i1.*
- Crash reports cited: 022103 / 022331 (Pack blr-through-tag at
  import), 022811 / 022933 (wrap typeobj NULL deref with R77b ON).

## BUDGET/HONESTY (final)

- Gate flip: NO. 0 clean all-faces-ON probes; all faces stay OFF by
  default; default posture byte-identical to landed main (RC=1 named
  wall, re-verified on the final binary).
- dtypes band 17==17: NOT RUN (import does not complete under faces ON).
- 10 T5 suites: NOT RUN on this branch (the battery is meaningless for
  a faces-OFF-only branch; the default posture is byte-identical to
  landed main, which carries the green battery).
- venv numpy .so: READ-ONLY all round (otool/nm/ctypes reads only).
- Named-progress stop: VALID per the brief — the probe fix landed and
  is live-verified; the Pack band is re-attributed to import time with
  two exact-byte holes named; the continuation's first probe is priced
  above.
