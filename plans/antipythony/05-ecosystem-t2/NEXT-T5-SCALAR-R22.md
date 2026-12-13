# T5 SCALAR ROUND 22 (RESUMED) — SESSION RECORD

Date: 2026-12-08/09 (MST). Worktree: fix-t5-r22 @ f1805ebf (fix-189 lineage).
Budget: ~150 min. VERDICT: GATE NOT MET (worktree stashed clean; no commit).

## WHAT WAS DONE

1. R20 STASH RECOVERED: `git fsck --dangling` found it — dangling commit
   **bd4d4fb08571c344d59c4ad3f4ed191ffacb3817** ("On fix-t5-r20: fix-t5-r20 WIP:
   SetItem-seam __common re-arm (2722 advanced 3/3, SIGBUS rc=138 successor…)").
   NOT in any stash list (the r20 worktree was deleted; the stash ref was lost).
   `git stash apply bd4d4fb0` re-applied cleanly: exports_containers.rs rearm
   (+138), exports.rs PyLong_AsLongLong (+16), exports_numpy.rs CheckSignals (+24).

2. THE WIP'S PROTO+0x80 GATE IS DEAD — LIVE-VERIFIED (owner-authorized):
   - Early-wire diag (APX_CE_TRACE): `proto+0x80 = 0x0` (base-relative offset
     0x302100). NOT the R21-documented `base+0xd106f`.
   - File bytes at the cited offsets (od on the LIVE numpy .so the runtime uses
     — ~/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so):
     0x302080 (proto word0) = `00 00 00 c0 00 00 05 00` (the immortal tag,
     stock, matches R14); file 0x302100 (proto+0x80) = all zeros; file 0x3080.. = zeros.
     NOTE: the OTHER .so copies on this host (autogenstudio venv etc.) are
     DIFFERENT builds — their 0x302080 word0 = 0x50000c0000000-tag variants; the
     runtime uses ~/.venv (R21's probe target).
   - lldb fault-time reads: PROTO80 still 0x0, proto base W0 = base+0xd1038
     (our repaired discover fn, intact). R21's "the memcpy source is proto+0x80"
     reading is WRONG for this image.

3. THE FAULT MECHANISM, RE-GROUNDED (lldb batch, multiple runs):
   - Fault: pc = base+0xd106f = **discover_descriptor_from_pylong + 55** (lldb
     symbol: start=0xd1038, size=120 — so 0xd106f is a MID-FUNCTION, unaligned
     relocated LABEL, not a smeared word), lr = PyArray_Pack+116, code=257.
   - [LONG_Descr+0x3c8] (0x2f5218) = a HEAP block (e.g. 0xaec964400) whose
     word0 = base+0xd106f, word8 = base+0x302468, +0x3a8 = LONG static,
     +0x3c8 = walk_slots-shaped chain. NOT a proto memcpy product (proto+0x80=0).
   - Writer identified: numpy's OWN **PyArray_NewLegacyWrappingArrayMethod**
     (fault bt: init_cast_info's sibling frame chain — get_initial_from_ufunc
     0x1c57ac <- PyArray_NewLegacyWrappingArrayMethod+0x2a0 0x1c5538 <-
     add_and_return_legacy_wrapping_ufunc_loop <- PyUFunc_FromFuncAndData... <-
     InitOperators+0x4b38 <- initumath <- _multiarray_umath_exec). The
     `dtypemeta_wrap_legacy_descriptor` name-bp hit was a REAL-entry bp resolving
     INTO the blr — no evidence that fn runs on this image.
   - Every walk-band descr (0x2f5a10.. band, 0x78-stride) carries the SAME
     wrapped block shape with word0 = base+0xd106f (lldb band dump: 0x2f5a10/
     a18/a20/a28 all d106f; a30 = d1073, +4 — a FAMILY of mid-fn labels).
   - Real numpy never blrs [descr+0x3c8]->[block+0] as code; OUR Pack walk
     (R13: Pack+96/100/116 ldr/ldr/blr) does. On a real CPython host those
     words are never transfer targets — they're relocated LABEL addresses
     numpy stores as data.

4. THE REPAIR FACE (implemented, live-gated):
   - `repair_numpy_long_descr_block(trace)` (state.rs): read [LONG+0x3c8] ->
     blk; if blk aligned/positive AND blk word0 == base+0xd106f EXACTLY ->
     store base+0xd1038 (the aligned discover ENTRY). Heap store, idempotent,
     exact-word gate.
   - `repair_all_numpy_descr_blocks(trace)` (state.rs): same repair across the
     24-cell walk band.
   - Wired at: the identity-pack seam (scalar_type_ctor_value, after
     wire_numpy_static_descr_tails), the LONG fallback arm, and the
     SetItem/Contains seam (rearm_numpy_common_cache).
   - LIVE-VERIFIED FIRING (trace): `LONG-tail heap block word0 repaired:
     blk=0xb6ff90c00 0x10db9906f -> discover entry 0x10db99038` +
     `walk-band block word0 repair: 6 blocks`.

## RESULT: THE SIGBUS ADVANCES TO A NEW STOP (rc still 138, NOT clean-rc)

With the repairs live, the probe no longer dies at Pack's blr-through-d106f.
New fault (lldb, post-repair):
- Chain: PyArray_Pack -> npy_cast_raw_scalar_item (0xd47b4) ->
  PyArray_GetDTypeTransferFunction (0x10fe9c) -> **init_cast_info+0x73c**
  (0x113344) — `blr x8` where x8 = [x22+0x38].
- x22 = a HEAP block whose +0x8 = t8, a block in OUR minted-scalar family
  (t8+0x0 = 0xffffffff = the packed-header word, t8+0x8 = t8 self-ptr —
  mint_pylong_layout_block / mint_layout_tuple product family).
- [x22+0x38] currently holds a pointer to the C-STRING "object…" (disasm at
  the target = `.long 0x656a626f` = "objec", udf #0x7463 = "tc") — a CString
  pointer leaked into a slot numpy's cast-info walk treats as a FUNCTION
  POINTER. init_cast_info blr's through the string pointer -> EXC (rc=138
  face again, 3/3 repro).
- NEXT STOP CLASSIFIED: **init_cast_info blr-through-CString-ptr** — the
  minted scalar block's payload words (the CeObject/CString region at +0x18
  and the +0x38 slot) leak into numpy's NEW (2.x) cast-info structure walk.
  The priced fix shape: seed the minted scalar block's +0x38 (and audit
  +0x18..+0x40) with noop-fn/code-shaped words, or mint the cast-info
  structure numpy expects (init_cast_info reads [x22+0x38](x0=x22, x1/x2
  stack slots) — a proper cast_info vtable face). This is R23's stop.

## SUITE GATE (attempted; NOT MET — on the FULL tree):

- Probe: rc=138 3/3 (the new stop; the d106f SIGBUS is gone).
- strdtype: **8/3** (3 FAILED) — baseline 11/0. BISECTED: the regression is
  the **R20 exports_containers.rs re-arm faces THEMSELVES**, independent of
  every R22 repair (repairs fully disabled -> still 8/3; containers face
  reverted -> 11/0 even with everything else applied).
- numpyexec: 10/1 FAILED (numpyexec_import_gets_past_datetime_capi_stop);
  numpy189: 10/1 FAILED (family_differential) — on the R20-faces tree;
  detach 10/0 ok. addtype/values NOT run to completion (budget).
- Per the corpus-only-grows rule + the signal-exit face rule: NOTHING
  COMMITTED. Everything stashed.

## WORKTREE STATE

- Clean @ f1805ebf (baseline; the stash pop/re-apply cycle ended with
  `git stash push` of the full tree).
- The WIP lives in `git stash list` on this worktree:
  **"r22 WIP: R20 faces re-applied + LONG-tail/band word0 repair faces
  (d106f->d1038, gates verified live; strdtype regression traced to R20
  containers re-arm) — gate NOT met"**.
- Patches also saved: /tmp/r22_state.patch, /tmp/r22_bridge.patch,
  /tmp/r22_numpy.patch, /tmp/r22_exports.patch.
- NOTE: stash@{0}/@{1} on branch `main` (main-land worktree) belong to a
  SIBLING session — do not drop.
- The user's numpy install: untouched (~/.venv .so verified stock
  proto word0; all probing was in-memory/file-read only).

## NEXT (R23) — priced

1. Fix the R20 containers re-arm regression FIRST (strdtype 8/3): the
   SetItem/Contains re-arm changes the null-receiver contract those suites
   pin. Either gate the re-arm to the exact numpy image-signature the suites
   don't exercise, or re-classify which seam the re-arm may ride.
2. THEN the classified stop: init_cast_info's blr [x22+0x38] — seed the
   minted scalar block family's +0x38 with a code-shaped word (noop fn) or
   mint the cast-info vtable. The LONG/band word0 repairs (d106f->d1038) are
   a PREREQUISITE — they move the probe past the SIGBUS to this stop; keep
   them in the WIP.
3. The R21 "memcpy source = proto+0x80" narrative is FALSIFIED for this
   image (proto+0x80 = 0x0 live; the block is numpy's OWN wrap product).
   Correct the narrative in any future doc touching proto+0x80.
