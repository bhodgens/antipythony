# R128 report — EARLY + APPEND (fix/t5-r128)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r128 from origin/main @ 980f909c3 (fetched first; tip verified).
- Branch fix/t5-r128; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r128 (fresh).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6) — absolute. Stock venv /Volumes/tmp/t5r64-venv (numpy 2.4.3).
- Fence: every product run fenced (runf.sh scrubs APX_CE_* before the venv-python execv launch); APX_CE_* scrubbed before every stock probe/test run.
- numpy .so sha256 700142ac… re-verified FIRST-HAND pre- and post-round.

## HEADLINE
NO gate flip (honesty rule). The round's deliverable is the named-progress stop:
the astype wall was re-anchored FIRST-HAND and priced ONE SEAM DEEPER with exact
bytes (a new fix face landed, gated default-OFF), and the keepdims tiny-alloc
route was censused live with the dims bytes (the face shape priced, not landed).
Both remaining walls are named below with bytes; R129 starts at the copy
ob_type-identity seam (astype) and the keepdims product-block layout census.

## GATES (faces default-OFF everywhere; commit on fix/t5-r128)
- STOCK-ENV import (zero APX_CE_*, direct binary + ANTIPTYHONY_PATH only):
  NUMPY-OK 2.4.3 RC=0 (first-hand, this branch's binary).
- dtypes band: **17 == 17 oracle-exact, 3/3 stock runs** (dtband3.py).
- numpy .so 700142ac re-verified post-run.
- The 10 T5 suites SERIALIZED, stock posture: see the table appended below.
- Stock posture remains the standing wall set: m.sum() NameError
  numpy.ufunc.reduce (the R126-named reduce wall) — unchanged, honest.

## CENSUS (1) — ASTYPE RC=139 RE-ANCHORED FROM THE DISASM (named with bytes)
- Reproduced live: MARK1 (pre-astype) prints, nothing after — the crash is
  INSIDE y.astype(np.int64); zero-face (= stock) crashes identically, so this
  is the standing R126 wall, not a face interaction.
- Stock .so 700142ac disasm, first-hand this round:
  - `array_astype` @0x12ebac: `_npy_parse_arguments` then
    `PyArray_AdaptDescriptorToArray` (+236 = 0x12ec98, the .ips return site).
  - `PyArray_AdaptDescriptorToArray` @0xd4f30: dtype arg non-NULL, out NULL →
    INCREF (the immortal-tag lsr30 guard skips) → `find_descriptor_from_array`.
  - `find_descriptor_from_array` @0xd50ac: `ldrb w8,[x1,#0x3c0]` (dtype flags
    byte); bit2 clear → `ldr w8,[x22,#0x3b0]` (type_num) → `cmp #0x15` (VOID)
    → not-equal → `bl _PyArray_CastDescrToDType` (return site +100 = 0xd5110 —
    the .ips frame1).
  - `_PyArray_CastDescrToDType` @0xe72cc: `ldr x0,[x19,#0x8]` (array descr's
    ob_type) vs the dtype arg; `ldrb w8,[x1,#0x3c0]`; then
    **`ldr x8,[x1,#0x3c8]; ldr x1,[x8,#0x10]; …; br x1`** — the tail-call
    through `[dtype_descr+0x3c8] -> [+0x10]`.
- THE .ips (antipythony-2026-12-30-182436) frame0 = pc 0x0: **the `br x1`
  transfers through NULL** — [dtype_descr+0x3c8] points at a block whose +0x10
  word is 0. R126's "descr=NULL arg" reading is corrected: the dtype arg is
  present; the DEAD WORD is the descr's dt_slots-tail slot +0x3c8.
- LIVE CENSUS ([r100] tpmethod-recv + [r128] COPY-TAIL, this round): the astype
  receiver's descr chain is HEALTHY (descr type_num 0xc, meta flags 0x9, meta
  dt_slots wired). The dtype ARG descr is the sick block: its +0x3b0 (tn) and
  +0x3c0 (flags) read 0, and its +0x3c8 points at a block with +0x10 = 0.
- ORACLE GROUND TRUTH (ctypes, 3.14.7): np.dtype(np.int64) descr carries
  type_num @+0x1c = 7, +0x3a8 = self-singleton, +0x3c8 = the live DTypeMeta
  (word0 = the immortal tag, +0x3c0 flags = 9, +0x3c8 = dt_slots whose +0x10
  default_descr and +0x30 setitem are image fns); the meta carries
  +0x3b0 = 7, +0x3c0 = 9. The descr's OWN tail +0x3b0/+0x3c0 also read 0 on
  the oracle — the load-bearing words are +0x1c (head tnum) and +0x3c8 (+0x10
  live fn).

## FIX (1) — R128_DESCRTAIL (state.rs writable_descr_copy_for, gated
## APX_CE_R128_DESCRTAIL, default-OFF) — WIRED BUT THE WALL IS ONE SEAM DEEPER
- At every R63 copy mint: (1) wire [copy+0x3b0] := the static's live tnum
  ([stat+0x3b0] when ≤0x17, else the descr-head [stat+0x1c]); (2) wire the
  flags byte [copy+0x3c0] := [stat+0x3c0] when the live byte is 0x1/0x5/0x9;
  (3) when [copy+0x3c8]'s block has a dead +0x10, re-point it (probe-before-
  STORE) from the descr's ob_type meta's live dt_slots, with a
  shared-legacy-slots fallback scanning the 17 band statics' ob_type metas for
  the first live +0x3c8/+0x10 (oracle-verified economy: every legacy family
  shares the same dt_slots block).
- A/B (live, this round): the wire FIRES (trace rows: tnum wires 0x0→0x10/0x14/
  0x15/0x16, dt_slots re-points to blocks with live +0x10 fns) and the copy the
  astype dtype arg crosses carries a LIVE dt_slots — **rc=139 persists**. THE
  NEXT SEAM (named): the fired tnum values are WRONG for their families (the
  int64 crossing's stat descr at image+0x135998 is NOT a band static; its head
  +0x1c reads 0x14/0x15/0x16 — the singleton statics' head layout differs from
  the band statics), and the copy's ob_type (+0x8, the verbatim static word)
  is the walk shell — numpy's default_descr tail-call lands on the shell and
  faults inside the next frame. R129 STARTS HERE: resolve the correct family
  identity for the singleton-static copies (type_num from the registry/name,
  not the head word) and the copy ob_type seed (the R83 dtf-twin face shape)
  at THIS seam.
- DO NOT RELAND the tnum head-read for non-band statics: it fires with wrong
  values (0x14 for int64) — the face is default-OFF and stays OFF until the
  family-resolution fix lands.

## CENSUS (2) — KEEPDIMS TINY-PRODUCT BLOCK (named with bytes, face priced)
- Live ([r121] SCALARDEC-GATE + the new [r128] KEEPDIMS-TINY census, capped
  12): the keepdims=True product collapses via the R121 tiny-alloc word2 route
  exactly as R126 recorded — block words w0=0x0 w8=0x0 descr=0x0, w2 =
  0x4024000000000000 (f64 10.0, numpy's own computed sum) — answered Float
  10.0 BEFORE the nd gate (type(k) is float).
- THE NEW BYTES: TWO tiny blocks 0x20 apart decode to 10.0; their words 3..6
  are w3=0x0/w4=0x3/w5=0x1/w6=0x31 and w3=w4=w5=0x0/w6=0x4024000000000000 —
  NEITHER carries an inline (1,1) dims pair. The keepdims product's shape is
  NOT stored in the tiny-alloc head words 0..7; the shape either lives beyond
  word6, in a separately-allocated dims array, or these two blocks are reduce
  internals and the REAL (1,1) product block is a third allocation that never
  reaches this guard. THE R129 CENSUS TASK: dump the FULL block window (w0..w15
  plus the registry of minted tags at the crossing) and identify which
  allocation is the true product before any face keys on dims bytes.
- FIX SHAPE (priced, not landed): answer the R119-style ndarray instance
  token for keepdims-shaped products — data = numpy's own computed value (the
  tiny block's w2 bits), nd=2, dims=[1,1], strides=[8,8], descr = the f64
  family descr identity (the same R63 copy the receiver band serves),
  registered through the existing heaptype-instance note (the R121 ROWVIEW
  mint shape). NEVER key the face on dims bytes until census (2) names the
  true product block — a mis-keyed face hijacks the 0-d sum wall (the R121b
  lesson).

## m[0][0] + R121_ITER interaction
- Unchanged from R121/R126 (the named wall: the row-view + iter face
  interaction RC=139). Not touched this round; probe_k/probe128 crash inside
  the keepdims/astype band before the m[0][0] line, so no new evidence.

## THE APX_LAUNCH LESSON (operations, this round)
- The venv-python execv launcher only finds numpy when ANTIPTYHONY_PATH is in
  the environment; a run without it dies ModuleNotFoundError 'numpy' and a run
  WITH the wrong face set dies rc=139 at import — three distinct failure
  signatures. Record: every probe run must carry
  ANTIPTYHONY_PATH=<venv site-packages> AND the scrub; the runprobe/runf
  scripts in the worktree do both.

## VERDICT (honesty rule applied)
NO gate flip. R128_DESCRTAIL stays default-OFF (it fires but does not clear
the wall — and its tnum head-read is WRONG for non-band statics). The round's
deliverable: the astype fault re-anchored to the exact `br [dtype+0x3c8]->+0x10`
tail-call with the dead-word seam named; the wire face landed with the A/B
naming the NEXT seam (family identity + copy ob_type); the keepdims tiny
block censused live (dims NOT inline — the face shape priced pending the
product-block census); stock NUMPY-OK + dtypes band 17==17 ×3 re-verified
on this branch's binary. R129 starts at: (a) astype copy ob_type/family
identity, (b) the keepdims product-block census, (c) then the R126 prod-seed
pack decline.

## SUITE TABLE (10 suites SERIALIZED, stock default posture, fresh build of this branch)
| suite | result |
|---|---|
| t5_numpyexec_differential | 11/11 |
| t5_strdtype_differential | 11/11 |
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |

ALL GREEN — 108 tests, zero failures.

## FILES
- crates/ap-ce/src/state.rs — the R128 DESCR-TAIL wire + census faces
  (writable_descr_copy_for), the KEEPDIMS-TINY census (r121_scalar_from_block).
- /Volumes/tmp/apwt/t5r128/runf.sh — the fenced filtered runner (env scrub +
  stderr log).
- /Volumes/tmp/apwt/t5r128/probe128.py, probe_k.py, probe_a.py,
  probe_numpyok.py — the op battery, keepdims, astype, import probes.
- .scratch/t5r128/REPORT.md — this file.
