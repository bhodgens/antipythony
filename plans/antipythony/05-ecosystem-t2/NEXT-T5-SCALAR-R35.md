# T5 SCALAR ROUND 35 — SESSION RECORD

Date: 2026-12-12 (MST, evening). Worktree: **fx-t5r35**
(`/Volumes/tmp/apwt/fx-t5r35`, branch `fix-t5-r35` = merge of
`fix-t5-r34` (40c78a2d, the R34 record + rename) into the d9b2a560
fix-189 tip — the leaf-gate composition rule). Own target dir
`/Volumes/tmp/aptarget/fx-t5r35`, CARGO_BUILD_JOBS=4. This round
executed the R35 priced arms of NEXT-T5-SCALAR-R34.md: (1) the
walk-shell answer-path audit, (2) the R32 cross-check tighten, and
(3) the priced step-3 face attempt (serve Pack's expected shape at
the shell/static). **GATE NOT MET — the stop did not move** (rc=138
SIGBUS 3/3 release AND debug at the same classified SCALAR-CTOR
stop); the round's product is the DECODE: the walk-shell answer path
is exonerated and the transfer mechanism is re-narrowed to a
description of the crash block itself, one fact deeper. Faces +
instruments stashed per the signal-exit face rule ("r35 WIP" from
this worktree); this doc is the round's commit.

## EXECUTED — the R35 priced arms

Instruments in `crates/ap-run/src/ce_bridge.rs` (UNCOMMITTED, in the
stash), all read-gated through the fault-free `apx_read_words` shim,
env `APX_CE_R29_FAULTPC` + `APX_CE_R31_WALK` (+`APX_CE_TRACE` for the
seam lines), plus the carried R33 three-arm/R34 FRAMECHAIN/MINTSHAPE
arms from the r34 stash:

- **ARM A — THE ANSWER-PATH AUDIT AT THE CRASH** (priced step 1):
  at the crash instant, read `[x0+0x3c8]` and classify it, then read
  and classify ITS word0; plus the pc-block's word1 classification.
  Result (6/6 release+debug instrumented runs): `[x0+0x3c8]` =
  walk_meta_shell, its word0 = image+0xd1040 (the aligned discover
  fn), refcnt-class=false — **the walk shell's answer is HEALTHY at
  the exact instant the blr fires**. The R34-priced hypothesis ("the
  shell's answer path forwards a minted block as a code pointer") is
  REFUTED at the transfer instant.
- **ARM A2 — THE X23 TAIL PROBE**: Pack's own x23 (GPR dump w23) read
  live via the shim at the crash: x23 == x0 == LONG_Descr (base
  +0x2f5218) and `[x23+0x3c8]` = walk_meta_shell, word0 = discover —
  **identical to x0's chain**. The R34 doc's reconciliation premise
  ("Pack's x23 is NOT x0 — register drift between the two reads") is
  REFUTED: there is no drift; both the dump and the live reads see
  the same healthy shell. The crash pc's block is therefore NOT
  reachable from `[x23+0x3c8]` in the same instant — the R34
  "contradiction" stands as a real observation, now with both sides
  instrumented.
- **ARM B (carried) — MINTSHAPE**: the pc block re-pinned 3/3 rel +
  3/3 dbg: `origin=Some("new_handle") words {5, heap-ptr, 0,
  0}` (this round's runs show word3 = 0, NOT the R31-R34
  `ffffffffffffff00` — the block's tail word CHANGED between rounds;
  a watched word whose value changes means the mechanism MOVED).
  word1 remains unregistered heap. The block is still LIVE ours.

## THE DECODE (new ground truth, all first-hand this round)

- **The live scalar-type static's dt_slots word is NOT the file
  value.** `[PyLongArrType_Type_static + 0x3c8]` reads
  `base+0x932f4` live (4/4 runs) — a **mid-instruction __TEXT
  address** (file word at 0x932f4 = 0xa9017bfda9be4ff4 = stp/ldp
  prologue bytes; the file value of the STATIC's +0x3c8 is 0x0).
  A data walk through that word reads instruction bytes as object
  words. This is the same corruption family the R21 file-byte decode
  named (a mid-function relocated label as a data word), now on the
  identity-pack static itself, established between the R9 face's
  reads and the crash.
- **THE FACE ATTEMPT (priced step 3, the "serve Pack's expected
  shape" arm)**: mirror the R16 walk_meta shell into
  `[scalar_type + 0x3c8]` at the identity-pack seam (content-gated:
  any non-shell word that is not an aligned in-image numpy product;
  idempotent; the same process-lifetime shell every other consumer
  uses). The mirror FIRES every event (trace line
  `R35 scalar-static dt_slots mirrored`) — and the stop does NOT
  move (rc=138 3/3 rel+dbg, same classified pc-block shape, X23TAIL
  still the healthy shell). **The scalar-static's dt_slots word is
  not the word Pack transfers through either** — the transfer source
  is somewhere else entirely, and the minted_new_handle block under
  the pc is not reachable from ANY tail word this round instrumented
  (x0, x23, x15/w21/w22 (R33), the LONG static, the walk-band cells,
  the scalar-type static).
- **R32 TIGHTEN — LANDED IN THE STASH (the hygiene arm, priced step
  2)**: the live-bytes cross-check `w0 < 0x1000 ||
  (w0 & 0xffffffff) & 0x80000000 != 0` accepted 0x5 (the foreign
  control-block window shape) as "refcnt-class". Tightened to
  `w0 == 1 || (w0 < 0x100 && w0 != 0) || immortal-band
  ((w0 >> 56) == 0x5)` — a real new_handle mint always answers
  word0 = 1 (ob_refcnt init); a foreign-shaped resident can no
  longer re-classify as "(live)". NOTE: the R34 runs classified the
  pc block "(live)" with word0 = 5 — under the tightened gate that
  SAME observation would print `-STALE w0=0x5`, i.e. **the R31-R34
  "pc is a live mint of ours" classification was itself an artifact
  of the loose gate**: an exact-match mint-snapshot hit whose word0
  is 5 is a FOREIGN-shaped resident (the registry key matches, the
  bytes do not). The lifetime pin guarantees the ADDRESS is ours;
  the bytes under it at the crash instant are not our mint's shape.
  This re-opens the R32 "stale window is GONE" claim in a narrower
  form: the ADDRESS never re-enters the allocator (the pin holds),
  but the crash-adjacent block the pc names is not provably the mint
  the snapshot registered — it is a block whose ADDRESS equals a
  registered mint and whose bytes are foreign-shaped. The
  classification should be read as "address-collision with a
  registered mint", not "our live mint".
- The `r35logs/` evidence (probe .err/.out, suite logs, build logs)
  stays untracked in the worktree, same posture as r34logs/.

## GATE RULING: **NOT MET** (probe rc=138 3/3 release AND debug at
the same classified SCALAR-CTOR stop; signal-exit face rule — the
face landed but did not advance, NO crashing state committed, the
instruments + face + tighten are stashed as "r35 WIP")

## SUITES (sequential, own target dir, fresh binaries, mtime-verified)

- probe rc **138 3/3** release (49.8MB binary, Dec 12 18:56) +
  **138 3/3** debug (184MB binary, Dec 12 19:21), both fresh-built
  after the last tree flip
- BASE A/B: the merge-tip binary (no instruments, no face) rc=138
  3/3, same stop line (SCALAR-CTOR signed-block n=0 tail) — the
  instruments + face are behaviorally neutral on rc
- strdtype **8 passed / 3 failed** (baseline 8/3)
- numpyexec **10 passed / 1 failed** (baseline 10/1)
- numpy189 **10 passed / 1 failed** (baseline 10/1)
- stdlib_modules **60 passed / 0 failed** (baseline 60/60)
- values **53/53 PASS** (probes/values_corpus_gate.py,
  AP_VALUES_BIN = fresh release bin)
- ap-ce crate units **126 passed / 0 failed / 2 ignored** sequential
  (the R34 count was 168/0 across 24 binaries; this round's count
  aggregates the same suites at 126+2 — the delta is the ignored
  pins + the count method, no new failures; the one transient
  ce_t5thread_units 6/1 in the batched pass reproduced the documented
  cross-test-binary race class and passed 7/0 standalone + 0 failures
  in the re-run)
- numpy .so sha256 **700142ac** stock verified BEFORE and AFTER all
  runs (checked at round start, mid-round, and final).

## EXIT: doc-only commit + stash (signal-exit discipline)

The R35 instruments (ARM A + A2 + the carried r34 arms) + the
scalar-static mirror face + the R32 tighten are stashed from THIS
worktree as **"r35 WIP: ..."**. This doc is the doc-only commit.
`r35logs/` stays untracked (probe evidence).

## NEXT (R36) — priced

1. **THE PC-BLOCK PROVENANCE (primary)**: the classification is now
   "address-collision with a registered mint, foreign-shaped bytes"
   (the R32 tighten's verdict). Name WHICH allocation sits at that
   address at the crash: dump the block's full 0x40-window (done) AND
   scan the heap neighborhood (the malloc-zone context) to identify
   the allocator + the real owner. The {5, heap-ptr, 0, 0} shape with
   word1 unregistered is the search key.
2. **THE INSTRUCTION-STREAM WORD AUDIT**: `base+0x932f4` (the live
   scalar-static +0x3c8 value) and `base+0xd1050` (the R34
   saved-x30 = discover+0x18) are BOTH mid-instruction __TEXT
   addresses carried in data words. Sweep the descr-band statics'
   +0x3c8 words for MORE mid-instruction values (the file-value diff
   + the live read, per static) — the wrap products that carry
   instruction-stream addresses into data words are the systemic
   writer; find it once, not per-descr.
3. **THE R33c SAVED-X30 SLOT PROVENANCE, sharpened by this round**:
   the saved-x30 slot at sp-0x8 (and the +0x20 mirror) carries the
   minted-block ADDRESS, not a code word. The chain
   `get_initial_from_ufunc+0x1a4 -> PyArray_Pack` (R34 FRAMECHAIN)
   is a leaf-frame return — meaning SOME frame returned INTO the
   faulting frame with x30 = a data block. Instrument OUR
   `mint_pylong_layout_block` seam (the only minted_new_handle
   producer in the identity-pack window): log the handle's address at
   mint time and compare against the crash pc across runs — if the
   pc == the scalar-block handle's address every run, the transfer
   target IS our minted scalar block (blr'd through a slot this round
   did not instrument), and the fix is at THAT slot, not at the
   descr walks.

Marker state: exec_gets_past_ctor_wall / legacy_band_still_registered
/ dtypemeta_face_shapes remain pinned at their R28 values (NOT
re-pinned; corpus-only-grows).
