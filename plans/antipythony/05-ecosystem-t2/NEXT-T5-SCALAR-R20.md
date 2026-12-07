# NEXT-T5-SCALAR-R20 — the SetItem-seam __common anchor re-arm: 2722 ADVANCED
# PAST 3/3, but the successor stop is a SIGNAL EXIT (rc=138 SIGBUS at numpy's
# discover_descriptor_from_pylong) — the signal-exit face rule: the WIP faces
# are STASHED, nothing committed but this doc. GATE NOT MET (clean-rc required;
# a probe that advances but crashes is stashed with the faces).

Date: 2026-12-07. Branch fix-t5-r20 (worktree
~/.git/worktrees/fix-t5-r20, .cargo/config.toml pinned to target-r20, off
the fix-189 tip = the R19 commit 7d4b4acd incl. the R19 doc).

## THE FACE THAT WAS BUILT (in the stash, fix-t5-r20@WIP)

1. THE SETITEM-SEAM RE-ARM (exports_containers.rs rearm_numpy_common_cache):
   when PyDict_SetItem/PyDict_Contains' receiver is NULL/non-dict AND the
   numpy image base is known, read base+0x32c9c8 (the __common cache word):
   if the word holds our dict block already, hand it back; else mint a fresh
   identity-stable dict block (the R12 mint_layout_dict face) INTO the word
   and retry the operation against it. The 2722 bad_internal stays the
   fallback for non-cache receivers (the CPython contract unchanged for
   correct programs). Contains stays MISS-shaped (0) — the R19 gate
   contract unchanged; the re-arm runs before the MISS answer so the
   register path that follows stores into a LIVE anchor.
   RESULT: the 2722 SystemError stop is GONE 3/3 (clean-rc ImportError
   marker replaced) — the exec advances into InitOperators' ufunc band.
2. PyLong_AsLongLong block face (exports.rs): the mint_pylong_layout_block
   product's BLOCK START is not a minted CeObject — route registered
   pylong blocks through pylong_block_payload -> as_i64 first.

## THE NEW STOP (classified, 3/3, rc=138 SIGBUS — NOT clean-rc)

- Crash: EXC_ARM_DA_ALIGN at image+0xd106f, pc = lr = 0xd106f (unaligned,
  mid-instruction — a RETURN to a smeared lr), lr = PyArray_Pack+0x74
  (d49b4, the `blr x8` discover return slot), called from
  get_initial_from_ufunc+420 (1c57a8 -> PyArray_Pack, InitOperators'
  identity-pack for the add ufunc). Frame chain: initumath ->
  PyUFunc_FromFuncAndDataAndSignatureAndIdentity ->
  add_and_return_legacy_wrapping_ufunc_loop -> PyArray_NewLegacyWrapping-
  ArrayMethod -> get_initial_from_ufunc -> discover_descriptor_from_pylong.
- Registers: x23 = x0 = LONG_Descr (base+0x2f5218, the canonical static),
  x20 = UBYTE_Descr, x19/x21/x22 = the scalar-block/identity heap words,
  x8 = pc = 0xd106f.
- MECHANISM (decoded this round, all offsets live-verified): Pack's
  discover hop is `ldr x8,[descr+0x3c8]; ldr x8,[x8]; blr x8` (d49a0..b0).
  [LONG_Descr+0x3c8] = the walk_meta shell, [walk_meta+0x0] =
  base+0xd1038 = discover_descriptor_from_pylong (the R16 shell). The
  discover ran (the trace: GATE0 callable minted=false ob_type=0x0 ->
  SCALAR-CTOR signed-block minted n=0 with ob_type = the RAW
  PyLongArrType_Type static), answered PyLong_AsLongLong, took the
  ll==-1 -> PyErr_Occurred arm, and the NEXT bl's return landed at
  d106f — i.e. an lr one grain past d106c. The face is the R19-doc's
  FACE-2 band itself, now reached from the re-arm path: numpy's
  `__prime_global_pytype_to_type_dict` re-arms (we now serve it a live
  dict), the dedupe registers, and InitOperators walks FURTHER than any
  prior round — into the identity-pack Pack whose LONG_Descr discover
  chain transfers through a smear-prone seam on this image.
- A/B: parent tip (7d4b4acd) stops at the 2722 SystemError 3/3 (clean);
  the WIP reaches this SIGBUS 3/3. The advance is REAL; the exit is NOT
  clean. Per the signal-exit rule (a signal exit hides the next stop and
  may corrupt an overlapped neighbor), the faces are stashed, not
  committed.

## TRIED AND REVERTED (this round)

- PyErr_CheckSignals returned 0 => the caller's `if (x == NULL)` shape.
  Re-pointed the answer to -1 + err_set (CPython's "signal handler
  raised" rc contract). Did NOT change the crash — the faulting seam is
  the Pack discover transfer, not CheckSignals (kept in the stash; the
  -1 contract is the CPython-correct one and worth re-landing with the
  fix).

## NEXT (R21) — priced candidates

1. The unaligned-pc seam: find WHO smears lr by +3 into d106c ->
   d106f. Candidates: our _PyErr_Occurred/_PyErr_Clear answer path
   (both are real prologue'd fns, verified disassembly) or a corrupted
   GOT slot (slots verified: d1068->0x2f41a8=_PyErr_Occurred,
   d1070->0x2f4168=_PyErr_Clear, d104c->0x2f42b8=_PyLong_AsLongLong,
   d1078->0x2f42d8=_PyLong_AsUnsignedLongLong — all nm-present in the
   binary at 8-aligned addresses). Instrument: APX_CE_TRACE prints in
   _PyErr_Occurred + a one-shot watch on the walk_meta word0.
2. The scalar-type static chain: the mint's ob_type = the RAW static
   (PyLongArrType_Type, unwrapped: [static+0x8]=0 on this image) makes
   numpy's PyLong-family Check on the block walk a dead tp chain.
   Candidate: seed the static's wrap words the way numpy's own
   dtypemeta_wrap would ([static+0x8] = the Int64 DTypeMeta — the R12-era
   ground truth face) BEFORE the identity-pack, or mint the block with an
   ob_type whose chain is wired. CAUTION (R14): per-word stomps on the
   descr band have 0x78-stride overlap — gate any store against the band
   extent and A/B on the parent first.
3. Verify the Pack discover hop inputs at the fault (lldb batch CLI works
   on small-scope stops): read [x23+0x3c8] and [[x23+0x3c8]+0] at the
   Pack entry bp and confirm they are walk_meta / d1038 at THAT moment —
   the R14 clobberer class (a late in-place legacy wrap re-zeroing the
   tail mid-InitOperators) would show a different word pair.

## GATE (attempted; NOT MET)

- Probe (/tmp/t5r19_cause.py, release, target-r20): run1-3 rc=138
  (SIGBUS) — ADVANCE but signal exit, NOT clean-rc. The 2722
  SystemError marker is GONE from the flow.
- Suites NOT run (the commit gate is already failed by rc=138; suites
  gate a commit, and no commit of code is claimed).
- Worktree: ~/.git/worktrees/fix-t5-r20, CARGO_TARGET_DIR target-r20
  (env -u for builds; fresh release, mtime-verified each probe run).
- exports_containers.rs tuple regions untouched (only the SetItem/
  Contains bodies + the new rearm helper; exports.rs PyLong_AsLongLong;
  exports_numpy.rs PyErr_CheckSignals).

## FILES (in the stash: stash@{0} "fix-t5-r20 WIP: SetItem-seam re-arm...")

- crates/ap-ce/src/exports_containers.rs (rearm_numpy_common_cache +
  SetItem/Contains seam wiring)
- crates/ap-ce/src/exports.rs (PyLong_AsLongLong pylong-block face)
- crates/ap-ce/src/exports_numpy.rs (PyErr_CheckSignals -1+err_set)
- .cargo/config.toml (target-r20) — committed with the doc
