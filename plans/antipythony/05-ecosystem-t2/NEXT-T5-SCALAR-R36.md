# T5 SCALAR ROUND 36 — SESSION RECORD

Date: 2026-12-13 (MST). Worktree: **fx-t5r36** (`/Volumes/tmp/apwt/fx-t5r36`,
branch `fix-t5-r36` = merge of `fix-t5-r35` (48ac3f39, the R35 record) into
the d9b2a560 fix-189 tip — the leaf-gate composition rule). Own target dir
`/Volumes/tmp/aptarget/fx-t5r36`, CARGO_BUILD_JOBS=4. This round executed the
R36 priced arms of NEXT-T5-SCALAR-R35.md: (1) THE PC-BLOCK PROVENANCE (the
primary), (2) the mint-seam address comparison (the sharpened step-3), and
re-derived the SCALAR-CTOR stop under the corrected (non-mint) block
classification. **GATE NOT MET — the stop did not move** (rc=138 SIGBUS 3/3
release AND debug at the same classified SCALAR-CTOR stop); the round's
product is the DECODE, and it CORRECTS the R35 decode in one direction and
REFUTES it in another.

## EXECUTED — the R36 priced arms

Instruments in `crates/ap-run/src/ce_bridge.rs` + `crates/ap-ce/src/
{exports_pyfunc,state}.rs` (UNCOMMITTED, in the stash), all read-gated
through the fault-free `apx_read_words` shim, env `APX_CE_R29_FAULTPC` +
`APX_CE_R31_WALK` + `APX_CE_TRACE`, plus the carried R33 three-arm /
R34 FRAMECHAIN/MINTSHAPE + the R35 mirror face/tighten from the r35 stash
(applied to this worktree and carried into the r36 stash):

- **ARM 1 — THE PC-BLOCK PROVENANCE** (priced step 1): a new crash-handler
  arm (`R36 PROVENANCE`) compares the faulting pc against EVERY registered
  pylong layout block (exact-window hit + nearest neighbors, new accessor
  `pylong_block_provenance`) AND against the full 5454-entry mint snapshot
  (nearest registered mint below/above, new accessor `mint_snapshot_
  neighbors`). Result (3/3 instrumented release runs + 3/3 debug runs):
  **the pc is an EXACT registered mint address** (`mint-neighborhood:
  below=pc above=pc`, delta 0 both sides — the snapshot hit is exact, not
  a gap) while NO pylong layout block ever owns or neighbors it (the
  nearest pylong mint sits 0x924060–0x18d12c0 away, a different heap
  region every run). The pc block is therefore a LIVE `new_handle`
  CeObject mint of ours — not the pylong scalar mint, not a freed/reused
  region.
- **ARM 2 — THE MINT-SEAM ADDRESS COMPARISON** (the sharpened step 3):
  `mint_pylong_layout_block` now prints its block address at mint time
  (env `APX_CE_R36_MINTTRACE`). Result (3/3): the crash pc is NEVER this
  run's scalar mint (deltas +0x18d12c0 / +0x12ad1c0 / +0x18c71a0 / +0x924060
  — distinct per run, always far above the mint). The R35 doc's
  hypothesis "the pc IS our minted scalar block blr'd through an
  uninstrumented slot" is **REFUTED**.
- **THE PC-BLOCK BYTES, re-read under the new light**: release pc window
  = `{5, heap-ptr, 0, 0xffffffffffffff00}`; debug pc window =
  `{5, heap-ptr, 0, 0}`. word1 is UNREGISTERED heap (the snapshot classifies
  only the block address), and it is NOT a numpy image word and NOT the
  scalar type.

## THE DECODE (new ground truth, all first-hand this round)

- **THE R35 ADDRESS-COLLISION RECLASSIFICATION IS REFUTED.** The R35
  tighten (`w0==1 || small-nonzero || immortal-band`) reasoned from
  "a real new_handle mint always answers word0 == 1". But `ce_newref`
  INCREMENTS `ob_refcnt` — a live mint that has been reffed 4 times
  legitimately reads word0 = 5. The pc block's word0=5 is therefore
  refcnt-class after all; the "(live)" classification was CORRECT and
  the "foreign-shaped bytes w0=5 => address-collision" decode was the
  artifact. The lifetime pin's guarantee ("a registered address always
  names live bytes of ours") HOLDS — no collision.
- **Corollary (classification-hazard post-mortem)**: the loose R32 gate
  (`w0 < 0x1000`) and the tightened R35 gate are BOTH refcnt-class-correct
  for a mint whose refcount has been bumped; neither gate can distinguish
  "foreign-shaped" from "reffed" without the full 4-word shape. The
  discriminator this round lands in the doc (not code): a live
  `new_handle` CeObject mint reads `[refcnt, kind-cell, rwlock-state…, …]`
  — word1 is the KIND CELL address (our binary's `__DATA`), and the
  release-shape word3 `0xffffffffffffff00` is RwLock-internal state, not
  a malloc sentinel. Both pc windows this round fit that shape exactly.
- **THE TRANSFER SOURCE IS STILL UNNAMED, and the walk shell + the scalar
  static remain exonerated**: the R35 mirror face fires again this round
  (`R35 scalar-static dt_slots mirrored: st=… +3c8 0x…2f4 -> walk_meta`)
  and the stop does not move; ARM A/A2 carry over unchanged (at the crash
  `[x0+0x3c8]` = walk_meta_shell, word0 = discover, x23 == x0 == LONG_Descr,
  both chains healthy). So SOME register/stack word in the faulting frame
  still carries the mint ADDRESS where code is expected — but it is none
  of: `[x23+0x3c8]`, `[walk_meta+0x0]`, the descr-band cells, the scalar
  static, the saved-x30 slots instrumented in R33/R34, or the pylong
  mint. The transfer word is one uninstrumented live slot deeper.
- The `r36logs/` evidence (probe .err/.out, suite logs, build logs) stays
  untracked in the worktree, same posture as r34logs//r35logs/.

## GATE RULING: **NOT MET** (probe rc=138 3/3 release AND debug at
the same classified SCALAR-CTOR stop; signal-exit face rule — NO crashing
state committed, the instruments + carried faces are stashed as "r36 WIP"
from this worktree; this doc is the doc-only commit)

## SUITES (sequential, own target dir, fresh binaries, mtime-verified)

- probe rc **138 3/3** release (54MB binary, Dec 13 12:14) + **138 3/3**
  debug (214MB binary, Dec 13 12:19), both fresh-built after the last tree
  flip
- BASE A/B: the r35 worktree binary (no r36 arms) rc=138 3/3, same stop —
  the R36 arms are behaviorally neutral on rc
- strdtype **8 passed / 3 failed** (baseline 8/3)
- numpyexec **10 passed / 1 failed** (baseline 10/1)
- numpy189 **10 passed / 1 failed** (baseline 10/1)
- stdlib_modules **60 passed / 0 failed** (baseline 60/60)
- values **53/53 PASS** (probes/values_corpus_gate.py, AP_VALUES_BIN =
  fresh release bin)
- numpy .so sha256 **700142ac** stock verified BEFORE and AFTER all runs.

## EXIT: doc-only commit + stash (signal-exit discipline)

The R36 instruments (PROVENANCE + mint-neighborhood + MINTTRACE + the
carried r35 arms/face/tighten) are stashed from THIS worktree as
**"r36 WIP: …"**. This doc is the doc-only commit. `r36logs/` stays
untracked (probe evidence).

## NEXT (R37) — priced

1. **THE KIND-CELL IDENTIFICATION (primary)**: the pc block's word1 is the
   KIND CELL address — read the cell's identity (the reverse cell-address
   map, `kind_of_word`) at the crash and NAME the mint's kind. A
   FunRec/pycfunc-shaped kind would name the mint numpy blr'd directly;
   an Opaque/Str kind narrows the producer set to the conversion mints.
   One line of catcher code; the answer picks the producer.
2. **THE MINT-PRODUCER CENSUS at the band**: log (env-gated, one line)
   every `note_minted_tag` between the identity-pack seam and the crash,
   with addresses, and diff against the crash pc — the producer of the pc
   mint falls out directly (the snapshot tag says only `new_handle`; the
   tagged variant carries the origin string).
3. **THE UNSCANNED-SLOT WALK**: every holder word instrumented so far
   reads healthy at the crash — sweep the FULL faulting frame
   (`[sp..sp+frame-size]`, not just the R33 tails) classifying each word
   against the mint snapshot; the slot whose value EQUALS the pc is the
   transfer source (one candidate remains by definition).
