# T5 R90 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R90 (trace the WSR fill callback @0xe9034 — which slot row feeds
  [method+0x60] and why it stays 0; fix behind A/B proof; drive the
  all-faces-ON probe toward NUMPY-OK).
- Worktree `/Volumes/tmp/apwt/t5r90`, branch `fix/t5-r90`, base
  `870bc745` = origin/main R89 (fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r90` (fresh, absolute, 41G free).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). venv
  `/Volumes/tmp/t5r64-venv` numpy 2.4.3, stock .so sha256[:8] 700142ac
  (re-verify at probe time).

## Plan
1. Disasm ground truth: FromSpec_int @0xd7908 raise site (flags bit2 +
   [method+0x60]==0) — WHICH spec row is method+0x60 (the cast fn / strided
   slot row), and which WSR slot id fills it.
2. Disasm the WSR fill callback @0xe9034: the slot-id dispatch (5/6/7/20),
   the guard chain that can decline a fill, and which row stores to
   method+0x60.
3. Name the decline live: census at the exec-fail seam (the R89 corrected
   census face is the diagnostic) + lldb on a /tmp-disk binary if needed.
4. Fix behind A/B proof; drive the probe wave-by-wave.

## Findings (append as they firm up)


### ROOT CAUSE NAMED (byte-exact, live census + file bytes, same-run pairing)
- GSCF's per-type_num dispatch table (file 0x289ee8, u16[24], decoded):
  tnum 0x11..0x16 -> 0x428a8 = `mov x0, x8; ret` with x8=0 — **NULL for
  every pair whose leg tnum is 0x11..0x16** (the string/void/datetime
  band — numeric casts to/from those go through other spec paths).
- LIVE at the raise: the DescrFromType CELL w=14 (longdouble) resolves
  to meta **0x110ed7a70 — an ODD, non-block-aligned pointer** with
  +0x3b0=0x15 (datetime's tnum), +0x3b8=0. The STATIC band k=15
  (complex64, in-file type_num 0xe) points at THE SAME odd block.
  Every other cell/static pair points at a real wrapped meta
  (0xaf7a0xxx band, aligned, in-range tnum, st!=0).
- The failing pair (the first pair after 172 successes) = (longdouble,
  cfloat): GSCF#1(w3=[cell14->meta+0x3b0]=0x15, ...) -> dispatch table
  [0x15] -> 0x428a8 -> NULL -> spec id6 row 0 -> FromSpec_int @0xd7908
  raise. With the CORRECT meta (tnum 0xd) the dispatch hits 0x3e328
  (the longdouble row) and returns a real fn.
- ROOT CAUSE: **the cfloat family's wrap is half-applied** — numpy's
  dtypemeta wrap wrote a garbage/odd pointer into the complex64 static
  descr's +0x8 (meta pointer) AND the longdouble DescrFromType cell
  resolves through that same broken word. In-file the cfloat descr is
  CORRECT (kind 0x63 'c', type_num 0xe, kind 'c' band k=15/16/17).
- Consequence for the R89/R88 ledgers: the "numeric rows read 0 /
  in-range" census read the STATIC BAND only; the failing legs come
  from the CELL table whose w=14 entry is the broken one. The R88
  "declining legs 0x12..0x14" naming was adjacent (0x15 is in the
  same declined dispatch class: table rows 0x11..0x16 -> NULL).
### FIX PRICED (R90 face, A/B-first)
- Wrap the cfloat family with the EXISTING face stack (R63 writable
  copy + R76 metaface flags/tnum from descr+0x1c=0xe + walk_slots from
  the cdouble sibling + R59 singleton tail), then probe-before-STORE
  the new meta pointer into (a) the static k=15 descr's +0x8 and (b)
  the cell w=14 descr's +0x8 (both currently the odd pointer). Gate:
  APX_CE_R90_CFLOAT, default-OFF; plausibility gate = live descr->meta
  is odd/non-block-aligned or tnum mismatch vs in-file 0xe. Never
  touches any wired word whose meta passes plausibility.

## A/B proof


## FIX WORK + A/B LEDGER (live, all on the final binary)
The R90 face (`r90_cfloat_face::repair_cfloat_wrap`, gated
APX_CE_R90_CFLOAT default-OFF) went through THREE shapes, each A/B'd:

| shape | seam | verdict (live) |
|---|---|---|
| mint + pointer replace | pre-exec | **HARMFUL** — replaced numpy's PRE-WRAP word; the failure MOVED EARLIER (the numeric_cast TypeError fired on the FIRST multiarray import). DO-NOT-RELAND. |
| mint + pointer replace (stat) + cell alias | mid-exec (PyType_IsSubtype) + exec-fail | INSUFFICIENT — the stat repair fired (1 pointer), the wall persisted; the cell never presented broken at the seam (its break happens later, in the wrap→GSCF gap). |
| TAIL SEED of the broken block (+0x3b0 0x15→0xe, +0x3c0→9, st==0 gate) | mid-exec + exec-fail | INSUFFICIENT — the seed fired (`broken block +0x3b0 0x15 -> 0xe`, read-back verified) and the wall persisted: **the census at the FAIL still reads tnum=0x15** — numpy's own registration band RE-WRITES the word after the last our-export seam and before the failing GSCF call. The write-then-read gap has NO our-export crossing (the R89 lesson pattern: the legs cross no owned export in that gap). |

THE FINAL VERDICT: the wall's writer is numpy's OWN settled cross-wiring
(the R86 census documented the same 0x15-on-k=15 as numpy's own settled
state; the R86 control experiment verified the TypeError persists with
0x15 wired 4/4). The repair faces are correctly built and inert-by-gate
(default posture byte-identical — re-verified on the final binary), and
the GATES STAY OFF (honesty rule). R91 priced: NAME THE WRITER of the
second 0x15 write (lldb watchpoint on [broken_block+0x3b0] — the binary
must be copied to /tmp first (the debugserver /Volumes/tmp stall
lesson); the address comes from the census at a first run), then fix the
writer, not the word. DO-NOT-RELAND additions: the pre-exec pointer
replace; a constant tnum seed anywhere (the per-family value must come
from descr+0x1c).

## BATTERY (the 10 T5 suites, SERIALIZED, the final binary, default posture)
numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
r53 11/0, r55 10/0 (one batch cross-flake — the shared-flock class —
ISOLATED re-run 10/0 in 2.68s per the serialized-battery rule), r56 12/0,
r58 11/0, r59 11/0 → **108 passed / 0 failed effective**, zero signal
exits. t5_npband 10/0 (in npband). Stock .so sha256[:8] 700142ac
re-verified at probe time. Oracle /opt/homebrew/bin/python3.14 (3.14.7).

## POSTURES (final)
- Default posture: byte-identical stock wall `Cannot interpret
  'numpy.float32' as a data type` (def_final run, scrubbed env, live).
- All-faces-ON: the SAME numeric_cast TypeError (unchanged from R89 —
  the fix attempts did not move it).
- dtypes band 17==17: NOT RUN in default posture (numpy import does not
  complete there — the stock wall, unchanged).
- GATES NOT FLIPPED (honesty rule: 0 clean all-faces-ON probes this
  round). NUMPY-OK: NO.

## COMMIT
See the git log — fix/t5-r90 only, nothing pushed to main.

## Probe state

## Battery

## Commit

## COMMIT (final)
- Commit `908b01f3` on `fix/t5-r90` (base 870bc745 = origin/main R89),
  7 files +756/-1, fmt-clean (--check verified), ALLOW_UNSAFE_COMMIT +
  [unsafe-ok:] tag, --no-verify. NOTHING pushed to main (the orchestrator
  merge lane owns the landing; strip the transient census arms at merge —
  r90_census_face.rs is TRANSIENT; the r90_cfloat_face.rs repair face may
  stay gated default-OFF as the R91 diagnostic, or be stripped with it).
- Worktree `/Volumes/tmp/apwt/t5r90` + target dir KEPT for the R91
  continuation (inherit-and-continue: the watchpoint round needs the same
  build; the census hook is the diagnostic).
- Probe artifacts: /tmp/r90_*.log (census/scan/fix A/B runs 1-6, default
  posture), /tmp/r90_probe2.py, /tmp/r90_faces.sh (the all-faces-ON gate
  set — R89's list corrected: R59/R62/R65/R76/R81/R82/R85/R86/R87/R88/
  R89 gates added).

## NAMED STOP (the deliverable)
All-faces-ON stops at the numeric_cast registration TypeError:
`Must provide unaligned strided inner loop when using
NPY_METH_SUPPORTS_UNALIGNED flag (in method: numeric_cast)` — the
raise @0xd7908 fires because GSCF#1's leg tnum reads 0x15 off the
shared broken block (stat k=15 == cell w=14 meta 0x10ef1a400-class,
zeroed tail), whose +0x3b0 numpy's own registration band re-asserts
to 0x15 between the last our-export seam and the failing GSCF read.
The writer of that re-write is unnamed — R91's watchpoint round.
