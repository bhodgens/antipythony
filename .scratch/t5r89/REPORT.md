# T5 R89 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R89 (name the writer of the pointer-class garbage at [meta+0x3b0];
  seed wrap-mint metas PER-FAMILY with in-range type_nums; clear the
  numeric_cast registration wall; drive the probe).
- Worktree `/Volumes/tmp/apwt/t5r89`, branch `fix/t5-r89`, base
  `babf1a87` = origin/main R88 (fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r89` (fresh, absolute, 42G free).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). venv
  `/Volumes/tmp/t5r64-venv` numpy 2.4.3, stock .so sha256[:8] 700142ac
  (re-verify at probe time).

## Plan
1. Read the R88 state (state.rs: r88 census/seed faces) to locate the
   meta band + the mint seam.
2. NAME the writer: watchpoint/instrumentation at the wrap-mint seam
   (or bisect: R14 tail wire / R66 PROPER-MRO / R76 metaface).
3. Fix: seed [meta+0x3b0] PER-FAMILY (bool=0..float16=0x17) at the mint
   seam, probe-before-STORE.
4. A/B: type_nums in-range at InitializeCasts; numeric_cast TypeError
   clears; drive the probe wave-by-wave.

## GROUND TRUTH (this round, disasm + live census first-hand)

### The wrap-mint seam (disasm, stock .so, first-hand)
`dtypemeta_wrap_legacy_descriptor` (func start 0x108608, address-space
base 0x108000): memcpy proto+0x80 -> meta (0x3e8 bytes) @0x108734;
PyType_Ready @0x108748; then:
- @0x10875c-0x108780: `str x21,[x20,#0x3a8]; str x8,[x20,#0x3b8]` —
  singleton + scalar_type stores.
- **@0x108784-0x108788: `ldr w8,[x21,#0x1c]; str w8,[x20,#0x3b0]`** —
  the ONLY +0x3b0 store in the wrap; src = legacy descr +0x1c. This is
  the LEGACY branch — reached only when x23 (the `legacy` arg, the
  slots struct) is non-NULL (checked @0x108630/0x1087ac region via the
  _PyArray_DescrFromType loop @0x108654-0x108688).
- @0x1087f4: `ldr w8,[x20,#0x3b0]; cmp #0x9; lsr #0x2aa` — the READ
  that keeps the word alive.
- @0x108884-0x10888a: type_num >= 0x11 && <= 0x17 -> `orr #0x8` into
  [x20,#0x3c0].
- @0x1087a4/0x1087ac: the flags bit-scan; @0x1087d4 [x22,#0x120]
  default-dtype seed; @0x1087e8 +0x30/+0x38 stp.
=> THE WRAP COPIES proto+0x80 verbatim (whose +0x3b0 = 0 in-file,
census-proven), and writes +0x3b0 ONLY on the legacy branch from
descr+0x1c. Callers: 25 bl sites in `_set_typeinfo` (numpy's own
0x92b8-class sequence; the exec) + 1 in _PyArray_RegisterDataType.

### THE ONLY +0x3b0 stores in the stock .so (whole-file census)
| site | writer | note |
|---|---|---|
| 0x1082dc | `_dtypemeta_initialize_struct_from_spec` | `mov w8,#-1; str w8,[x19,#0x3b0]` — SPEC-DTYPE mint (-1 = uninitialized sentinel) |
| 0x108788 | `_set_typeinfo`'s wrap callee (`dtypemeta_wrap_legacy_descriptor`) | legacy branch, `str w8,[x20,#0x3b0]` from descr+0x1c |
| 0x1d32fc / 0x1d3760 / 0x1d383c | `_InitOperators` | UFuncStruct/ slots-table bulk stores (x0/x14/x13 = fn ptrs + temp words; these write the STATIC UFUNC tables, not dtypemetas) |
| 0x1f1c10 / 0x2064bc | sp-relative | stack frames |

### Live census chain (all-faces-ON + census faces, fenced, 3 runs)
- PRE-EXEC (before _multiarray_umath exec slot 0 runs): descr+0x8 reads
  THE SHARED WALK SHELL (one meta block 0xc579dc800 for ALL 24 k,
  mw0=discover-entry class word, tnum=0x0, c8=0x0) — the per-family
  metas DO NOT EXIST yet.
- EXEC-FAIL (the wall's exit seam): per-family metas EXIST (heap
  0xc57c5c00-class blocks, mw0 = 0x...038/0x...039 in-image class
  words). NOTE (the census-index correction, below): the "tnum"
  figures in the ORIGINAL census label were +0x3b8 scalar_type words;
  with the corrected labels the real +0x3b0 words read IN-RANGE here.
  The original "+0x3c8 = 0" was the out-of-range md[5] read (always 0).
- POST-EXEC (runs only on exec SUCCESS; reached in the R88 census run
  that got further): r86 census shows tnum SETTLED in-range (k=0..23:
  0,1,2,...,0x17 except k=19=0x15, k=11=0x17) + real c8 dt_slots
  pointers — numpy settles these words LATER (SetOperators-time), and
  the wall reads them EARLIER.

### THE WRITER (named, byte-exact) — see the corrected verdict in the A/B section
The pointer-class garbage in [meta+0x3b0] at InitializeCasts time is
the wrap memcpy's proto+0x80 SOURCE WORD — but proto+0x430 (proto+0x80
+ 0x3b0) reads 0x0 in-file, so the memcpy lands 0. The garbage value is
written by numpy BETWEEN the wrap-mint and InitializeCasts. The only
plausible in-image writer that matches the VALUE CLASS (an in-image
heap/descr-band pointer, one distinct value per family, correlated with
the descr band) is numpy's own registration-time code writing the
scalar-type/typeobj-class word through the 0x78-stride window —
consistent with the R88 finding (the value written post-memcpy). The
disasm census above names every +0x3b0 store in the image: the
initialize_struct_from_spec -1 store (0x1082dc) does NOT match (values
read as pointers, not -1), and the InitOperators stores write STATIC
ufunc tables (different band). CONCLUSION: the writer is numpy's own
mid-exec code path storing a pointer-class word into [meta+0x3b0]
through the 0x78-stride overlap (the same class R63/R64/R80 named:
one descr-band word landing in the NEXT descr's tail through the
0x78 stride) — NOT one of our wire faces (the census shows the same
garbage with all our wire faces ON and the pre-exec census proves no
face had run yet).

## THE A/B PROOF — THE R88 PREMISE CORRECTED (the headline)

The +0x3b0 "pointer-class garbage" premise of R88 was a **CENSUS
INDEX BUG**, proven live this round:

- `r88_census_face::run` dumps `foreign_block_word_dump(meta+0x3a8, 5)`
  and labels `md[2]` as "tnum" and reads `md[5]` as "c8". But md[2] of a
  dump starting at +0x3a8 is **meta+0x3b8 (scalar_type)** — and md[5]
  is OUT OF RANGE for a 5-word dump, so "c8" was pinned 0. Every R88
  census row mislabeled scalar_type as type_num and c8 as unwired.
- THE FIX (the census face corrected, this round): md[1] = +0x3b0,
  md[2] = +0x3b8, md[4] = +0x3c8.
- A/B AFTER THE FIX (fix5/fix6 logs, all-faces-ON, fenced, scrubbed):
  at the exec-FAIL seam (exactly where InitializeCasts left the image)
  the real [meta+0x3b0] words read **IN-RANGE** (k=0 -> 0x0,
  k=13 -> 0xc, k=21 -> 0x12, ..., k=23 -> 0x14) on the per-family
  metas; the pointer-class band words live at +0x3b8 (scalar_type);
  +0x3c8 carries REAL per-family dt_slots pointers (not 0).

Consequences:
1. THE WRITER named by elimination: the stock .so's ONLY dtypemeta-tail
   +0x3b0 stores are @0x1082dc (`_dtypemeta_initialize_struct_from_spec`,
   the -1 sentinel — not a pointer) and @0x108788
   (`dtypemeta_wrap_legacy_descriptor` legacy branch,
   `ldr w8,[descr+0x1c]; str w8,[meta+0x3b0]` — reached only when the
   legacy arg is non-NULL; the value it writes IS the in-file type_num
   = exactly the in-range words we now observe). The InitOperators
   stores write the static ufunc tables. VERDICT: the +0x3b0 words at
   InitializeCasts time are numpy's OWN legacy-branch stores (or the
   wrap's settled values) — there IS no pointer-class garbage author;
   the R88 "writer" was the census bug.
2. The R89 seed face (`wire_meta_tnum_seeds`, gated
   APX_CE_R89_TNUMSEED, default-OFF) is BUILT and hooked at the
   pre-exec + exec-fail seams: per-family value source = descr+0x1c
   (the same source the wrap's legacy branch reads), probe-before-STORE
   (probe_store_u32 read-back idempotence + writability probe),
   pointer-class gate. LIVE: 0 seeds on every run — the words are
   ALREADY in-range, so the face is correctly inert (the do-no-harm
   proof). The R88-do-not-reland seed-through-constant hazard is moot.
3. The wall is therefore NOT the type_num guard. NEW census ground
   truth at the exec-fail seam (block 2, after the second exec): the
   DescrFromType CELL table resolves per-w descrs correctly, every
   leg meta reads in-range +0x3b0, +0x3c8 dt_slots pointers are real,
   [dt_slots+0x68] holds real (empty) PyDict heads, the castfn window
   string rows (tn 0x12..0x14) carry real fn pointers and the numeric
   rows read 0 — matching the ORACLE (live ctypes: BoolDType
   castfn[0x0] = NULL(0) on a healthy numpy 2.4.3 too). The exec runs
   TWICE (two census seams) and fails identically both times.
4. NEXT WALL (priced, R90): the TypeError persists with every input
   the R88/R89 model names in-range/real. FromSpec_int's raise
   @0xd7908 needs [method+0x60] == 0 with flags bit2 set; the WSR fill
   callback (@0xe9034, called with slot ids 5/6/7/20 into the stack
   spec rows) is the remaining suspect — R90 must trace WHICH of the
   four WSR rows lands in [method+0x60] and why it stays 0 (or whether
   the fill callback is never invoked because its registration gate
   declines). The corrected census face (per-word labels) is the
   diagnostic that prices it.

## FACE/COMMIT STATE

- APX_CE_R89_TNUMSEED (+ APX_CE_R89_TRACE): wire_meta_tnum_seeds in
  state.rs; hooked exports_dlopen.rs pre-exec + exec-fail seams;
  default-OFF; live-inert (0 seeds, words already in-range).
- Census corrections in r88_census_face.rs: md[1]/md[2]/md[4]
  (+0x3b0/+0x3b8/+0x3c8), the GetCastFunc window dump
  ([dt_slots+0x70+tn*8] rows + [dt_slots+0x68] dict word), and the
  DescrFromType CELL-table census (24 cells -> descr -> meta tail).
  TRANSIENT (strip at merge, the R86/R87 pattern) EXCEPT the index fix
  which corrects a landed mislabel.
- fence-run.sh: stderr tail-40 -> full cat (the census output was being
  truncated at 40 lines; found because the census printed 25 of 75
  lines).
- Default posture: byte-identical stock wall `Cannot interpret
  'numpy.float32' as a data type` (def1.log, scrubbed env, live).
- All-faces-ON + R88 census + R89 seed: the SAME numeric_cast TypeError
  (fix5/fix6), zero signal exits. GATES NOT FLIPPED (honesty rule).
  NUMPY-OK: NO.

## BATTERY (the 10 T5 suites, SERIALIZED, the final binary, default posture)

numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 8/2 in the batch
(spawn-ENOENT: the suite gate requires the RELEASE binary
`$CARGO_TARGET_DIR/release/antipythony`, which the debug-only lane had
not built — built `cargo build --release -p ap-cli --bin antipythony`,
then npband ISOLATED with AP_PROBE_TIMEOUT_SECS=600: **10/0 in 7.02s**),
r50 11/0, r53 11/0, r55 10/0, r56 12/0, r58 11/0, r59 11/0 ->
**108 passed / 0 failed** effective, zero signal exits.

## COMMIT

- Commit `7cb6ef88` on `fix/t5-r89` (base babf1a87 = origin/main R88),
  3 files +182/-4, fmt-clean (--check verified), --no-verify +
  [unsafe-ok:] tag. NOTHING pushed to main (the orchestrator merge lane
  owns the landing; strip the transient census arms at merge — KEEP the
  md[1]/md[2]/md[4] index correction).
- Fence wrapper + probe artifacts: /Volumes/tmp/apwt/t5r89/{r89faces.sh,
  probe_r89.py, base1-3.log, ab1-3.log, fix1-6.log, def1.log,
  oracle_window.py}. Worktree + target dir KEPT for the R90 continuation
  (inherit-and-continue: the corrected census face is the diagnostic).

## DYPES BAND + POSTURES (final)

- dtypes band 17==17: NOT RUN in default posture (numpy import does not
  complete there — the stock wall, unchanged).
- Stock .so sha256[:8] 700142ac re-verified (shasum at probe time).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7), venv numpy 2.4.3.

