# T5 R86 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R86 (in-range type_num round). Worktree `/Volumes/tmp/apwt/t5r86`,
  branch `fix/t5-r86` (base 58213d5b = origin/main R85, fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r86` (rebuilt fresh after the
  disk event below; 11G+ free).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv
  `/Volumes/tmp/t5r64-venv` numpy 2.4.3, stock `.so` sha256[:8]
  **700142ac** re-verified at round start.
- All antipythony runs fence-routed; APX_CE_* scrubbed per run; binary
  mtime verified vs source edits before every probe.

## RISK LOG / ADJUSTED ROUND (disk event)

Mid-round, an EXTERNAL process ran `rm -rf /Volumes/tmp/aptarget` (pid 203,
owner unknown — not this session; it freed 45G). The first R86 build (the
pre-edit base binary) and every sibling target dir were destroyed by it.
This round rebuilt from scratch in its own target dir; every census and
probe below is on the rebuilt binary.

## ORACLE CENSUS — the 625-pair table walk (first-hand, stock .so)

Disassembled `PyArray_GetStridedNumericCastFn` (@0x3df10) and
`PyArray_InitializeCasts` (@0xe9608) from the stock numpy 2.4.3 `.so`:

1. `GetStridedNumericCastFn(w0=aligned, w1=x1, w2=x2, w3=from,
   w4=to)`: guard `cmp w3,#0x17; b.hi 0x428a8` (@0x3df14, x8=0 from
   0x3df10) — from > 0x17 → NULL. Nested guards on w4 (e.g. @0x3e404)
   with x8=0 — to > 0x17 → NULL. In-range: nested jump-table dispatch,
   every terminal a fn-pair + `cmp w0,#0; csel x8,x9,x8,eq` @0x428a0.
2. FULL 625-pair walk (0x00..0x18 × 0x00..0x18, all nested tables
   resolved): the ONLY NULL-class family is from=0x18 (VOID — numpy
   itself never registers it through this loop). Every pair with either
   leg = 0x15 resolves NON-NULL (0x15→{0x15,0x16,0x17} → 0x3e1ac
   strided-char-loads fns @0x770368/0x7703c0).
3. `InitializeCasts`' pair loop (@0xe9668-0xe96f4): outer w19 and inner
   w24 each skip 0x11..0x16 (`cmp #0x11; b.lo body; cmp #0x17; b.ne
   continue`), body for {0x00..0x10, 0x17}. BOTH legs are resolved via
   `_PyArray_DescrFromType(w)` (static table @0x2f58a8+8w) — the legs
   are numpy's OWN static descrs, and w3/w4 = `[descr->ob_type +
   0x3b0]` (@0xe9778/0xe97a0/0xe97c0/0xe97e0) are read off the LIVE
   metas. `GetStridedNumericCastFn` has EXACTLY 4 call sites (xref
   sweep: 0xe978c/0xe97b0/0xe97d4/0xe97f4, WSR 2/6/7/8), all inside
   InitializeCasts.
4. ORACLE VALUES (live, both interpreters): `dtype('S5').num == 18
   (0x12)`, `'U5' -> 19`, `'V5' -> 20`; byteorder 'S' for all three
   (numpy 2.4.3 venv AND 2.4.6 homebrew agree).

## LIVE STATIC-META CENSUS (transient APX_CE_R86_CENSUS face, post-exec seam)

Dumped all 24 static-band descrs' ob_type + [ob_type+0x3b0] fault-free
inside our runtime, all-faces-ON posture (full table in
.scratch/probe/census5.log): the metas are OUR REWIRED HEAP blocks
(0xb8e731000-class), and their type_nums read REAL values — k=0 → 0x0,
k=1..10 → 0x1..0xa, k=12..14 → 0xb..0xd, k=16..18 → 0xf..0x11,
k=21..23 → 0x12..0x14 — BUT k=11 reads **0x17**, and **k=15 and k=19
read 0x15** (the half-applied wrap's own rewrites, not ours — our
0x21/0x15 words live only on the walk-shell + the R63-copy twin).

## THE A/B — TYPE_NUM IS NOT THE LEVER (the round's headline result)

| arm | twin +0x3b0 | walk-shell +0x3b0 | all faces ON | result |
|-----|-------------|-------------------|--------------|--------|
| v1 (R85 posture) | 0x21 | 0x21 | ON | numeric_cast TypeError |
| v2 | 0x21 | **0x15** | ON | numeric_cast TypeError (IDENTICAL) |
| v3 | **0x15** | **0x15** | ON | numeric_cast TypeError (IDENTICAL) |
| v4 (committed) | 0x21 | 0x15 | ON | numeric_cast TypeError (IDENTICAL) |

The R85 pricing ("our 0x21 word is the out-of-range WSR-8 input") is
DISPROVED as the wall's mechanism: the wall is byte-identical with our
words in-range or not. InitializeCasts never reads OUR metas — its legs
are numpy's own static descrs' metas (the live census above), which are
all in-range (0x00..0x17) on this image.

## THE RE-ATTRIBUTED WALL (named to the instruction, next round's lever)

With all legs in-range, the NULL at [method+0x60] can only come from the
`cmp w0,#0; csel x8, x9, x8, eq` tail @0x428a0 answering the x8 FALLBACK
arm — i.e. the loop-existence probe (w0, built from x1/x2 = the f-table
words `x26/x27 = [[x23+0x3a8]+0x28]` @0xe9750-0xe975c) declines on the
half-applied image, where several real metas' +0x3a8 dt_slots are the
censured {word0,0,0,0,0} (R76 ground truth). On the from-leg class-cmp
cascade failure the dispatch falls to the `mov x8,#0x0` block @0x3e400,
whose own nested table then answers NULL. THE LEVER IS THE F-TABLE
REPAIR (wire [meta+0x3a8] → a plausible dt_slots-shaped singleton with a
real +0x28 fn-pair), NOT type_num.

## RISK LOG / DO-NOT-RELAND

- (unchanged from R83/R85) minted-dict at walk_slots+0x68 (v7
  pc=garbage); the shell+0x3b0 wire STAYS (harmless; consumer unknown —
  NOT InitializeCasts).
- type_num-based fixes for the numeric_cast wall: PROVEN INERT 3 ways
  (v1/v2/v3 byte-identical TypeError). Do not re-price a type_num lever
  for this wall.

## COMMIT + POSTURES (final)

- Commit `22d35fba` on `fix/t5-r86` (base 58213d5b = origin/main R85),
  fmt-clean, --no-verify + [unsafe-ok:] tag. 4 files: state.rs (the 0x15
  walk-shell experiment + re-attribution comments; twin restored to
  0x21), lib.rs + r86_census_face.rs (the transient census face — STRIP
  CANDIDATE at merge, kept for the R87 continuation), exports_dlopen.rs
  (the census seam hooks).
- Default posture: byte-identical stock wall `Cannot interpret
  'numpy.float32' as a data type` rc=1 (re-verified live on the
  committed binary).
- All faces ON + R86: rc=1 at the SAME numeric_cast TypeError wall —
  NO ADVANCE, NO REGRESSION vs R85 (the import reaches the identical
  byte).
- NUMPY-OK: NO. Gates NOT flipped (honesty rule).

## BATTERY (the 10 T5 suites, SERIALIZED, this binary)

First pass: 9 suites green; `t5_npband` FAILED 1/10 in the batch run.
Re-run in ISOLATION (the serialized-battery rule): **10 passed / 0
failed** — the batch failure was a cross-suite flake (the shared flock
gate under a loaded box), not a regression.

Final: numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0
(isolated re-run), r50 11/0, r53 11/0, r55 10/0, r56 12/0, r58 11/0,
r59 11/0 → **108 passed / 0 failed** (107 first-pass + 1 flake that
passed isolated).

## FINAL ROUND STATE

- COMMITTED as `22d35fba` (fix/t5-r86). Round verdict: HONEST
  NAMED-PROGRESS STOP — the asked-for fix (in-range type_num) was built,
  A/B'd live, and PROVEN INERT; the wall is re-attributed to the f-table
  words with the next lever priced in bytes.
- TYPE_NUM LEVER: DISPROVED with a 3-arm live A/B (the headline
  deliverable; the R85 pricing was wrong about the consumer).
- THE WALL RE-NAMED to the instruction level: the WSR-8 NULL comes from
  the csel FALLBACK arm (@0x428a0) / the 0x3e400 `mov x8,#0x0` block,
  reached when the from-leg class-cmp cascade fails on GARBAGE f-table
  words (x26/x27 = [[meta+0x3a8]+0x28] on the half-applied image).
- NUMPY-OK: NO. Gates NOT flipped (honesty rule). The import stops at
  the identical byte as R85.
- Stock `.so` sha256[:8] 700142ac re-verified. fmt clean at commit.
- dtypes band 17==17: NOT RUN in default posture (numpy import does not
  complete there — the stock wall, unchanged); the npband/r59 pins
  cover the band's completed legs.

## R87 PRICED (in bytes)

Wire the f-table: for the REAL static metas whose +0x3a8 chain reads
0/garbage on the live image (identify with the census face — extend it
to dump [meta+0x3a8] and [[meta+0x3a8]+0x28]), wire a plausible
dt_slots-shaped singleton whose +0x28 carries a REAL fn-pair (source:
the same family's band static words, the R76 floor). The face must be
probe-before-STORE and must NOT touch metas whose chains already read
plausible code pointers (never clobber a wired word). Success criterion:
the numeric_cast TypeError clears; the import advances past
_multiarray_umath.

## R86 CONTINUATION ROUND (this leaf, later the same day; worktree recreated)

- WORKTREE EVENT: /Volumes/tmp/apwt/t5r86 was DELETED mid-round by the same external
  rm-rf class as the risk log above (the dir vanished between calls; sibling worktrees
  fastpath/fix579-eval appeared). Recovered: branch fix/t5-r86 recreated from the
  committed 22d35fba, fresh target dir, full rebuild. The deleted tree's untracked
  census probes were lost; everything below re-derived.
- MERGE: origin/main (b00ac97a = R84's CASTDICT/ERRMASK faces) merged INTO the branch
  first (merge commit 190db175) — R84's faces are required for the SafeCast band.

### THE CENSUS (the brief's deliverable #1 — all first-hand, fault-time)

1. SafeCast garbage-pc crash REPRODUCED on the merged tree (all faces ON incl R84,
   SHELLTYNUM OFF): pc=0xfc8d02b33ab3b384-class (PAC-shaped data word), esr=0x8a000000
   (instruction fetch from unmapped), lr=SafeCast+0xd0-class. DECODED: the crash pc
   attributes to SafeCast+0xd0 because that is the RETURN of SafeCast's bl into
   __get_cast_safety_from_castingimpl (@e6dac->e6db0); the REAL faulting blr is
   @e6700 INSIDE get_cast_safety: `ldr x8,[x0,#0x38]; blr x8` — [impl+0x38] is the
   get_strided_loop slot (slide-verified: lr 0x...704 - 0xe6704 = page-aligned slide).
2. FAULTPC arms extended (x0/x1 128-byte word dumps + mint_origin_of(x0) + walk_slots
   band +0x60..+0x90): the impl block = mint-origin **new_handle** — OUR re-mint, with
   word0=1, +0x8/+0x18/+0x28/+0x50 real mapped pointers and +0x30/+0x38/+0x40/+0x48
   GARBAGE (PAC-shaped per run). walk_slots band: +0x68 = the R84-minted casting dict
   (LIVE), +0x70..+0x90 = ALL ZERO (the cast-fn window UNWIRED on the current stack —
   the R83 v5 census re-verified live).
3. ROOT CAUSE NAMED: numpy registers the wrap impl into the casting dict through
   PyDict_SetItem (@e60bc: `ldr x0,[x19,#0x3c8]->[+0x68]; mov x1,x20; bl PyDict_SetItem`
   — the KEY IS THE TO-META OBJECT, not a tuple). Our SetItem stores the value as a
   runtime Value; the R23 foreign-dict identity registration is gated on
   apx_foreign_cpython_object(item)==1 and the wrap impl FAILS that discriminator on
   this image (trace: SetItem entry fired, NO register line) — so the NEXT
   GetCastingImpl lookup (GetItemRef) RE-MINTS (mint-origin=new_handle) a fresh
   CeObject whose fn-slot window is payload/stack junk; numpy blrs [junk+0x38].

### THE FIX (deliverable #2) + THE A/B PROOF (deliverable #3)

- PyDict_SetItem: register the ORIGINAL item block UNCONDITIONALLY when the receiver
  is the walk_slots casting dict (mp == [walk_slots+0x68]); pydict_setitem_served
  (the R84 rearm arm) registers unconditionally.

- A/B (3/3 deterministic, fence-routed, scrubbed env, mtime-verified binary):
  SetItem register line -> 3x GetItemRef hits answering the ORIGINAL block -> the
  SafeCast garbage-pc crash is **GONE in 3/3 runs**. THE BRIEF'S A/B DELIVERABLE:
  **the PyArray_SafeCast garbage-pc crash CLEARS.**

### THE PROBE ADVANCE (deliverable #4 — wave-by-wave)

- NEW deterministic stop (named + FPCHAIN + disasm): **pc=0 (NULL fn slot) at
  raw_array_assign_array+0x23c** <- PyArray_AssignArray <- PyArray_FromArray <-
  PyArray_FromAny <- PyArray_MatrixProduct2 <- array_dot. The blr @d9b04 loads x8
  from the cast_info struct at [sp+0x30] — the strided-loop chain (init_cast_info ->
  get_cast_safety -> the wrap product -> _legacy_cast_get_strided_loop ->
  _get_wrapped_legacy_cast_function -> gldcf -> PyArray_GetCastFunc) answers rc=0
  with a NULL out-fn when GetCastFunc's row is empty (gldcf @10ead8 stores xzr into
  the out slots and returns 0 — a SUCCESS-shaped NULL). One band deeper than the
  SafeCast wall; the import reaches further into the dot than any prior round.

### THE +0x70 WINDOW CENSUS + WIRE (the brief's named lever)

- DISASM (otool first-hand, stock 700142ac .so): GetCastFunc @e6460:
  [descr->ob_type+0x3c8] then tnum<=0x14 -> [slots+tnum*8+0x70], tnum>0x14 -> the
  +0x1a8 PyCapsule dict band (@e6494; ob_type==&PyCapsule_Type check @e64e4-64f4 →
  PyCapsule_GetPointer). An empty row + empty dict = "No cast function available."
  TypeError — NOT a crash; the crash class needs a NONZERO-junk row.
- dtypemeta_wrap_legacy_descriptor @10878c: `add x0,x22,#0x70; mov x1,x23 (the
  legacy descr); mov w2,#0x178; bl memcpy` — the window is a VERBATIM 0x178-byte
  copy of the legacy descr's own tail. Source words = descr[0x70+t*8] in-file.
- LIVE CENSUS (wire arm with per-row diagnostics): walk_slots rows 0 (all), the
  static-band source rows: tnum1 = the 0x50000c0000000 immortal TAG (not a fn),
  tnum2/3 = real mapped fns (0x10e6e9510/0x10e6e1d08-class), tnum4..16 = 0/junk —
  numpy fills the legacy cast table only on the HEAP wrapped copies at import; the
  STATIC descr tails are empty in-file. wire_castfn_window (APX_CE_R86_CASTFN,
  probe-before-STORE, our own alloc_zeroed walk_slots only) wired 1 mapped row
  (tnum13 = 0x1072d09d8) — correct-by-construction but insufficient: **the shared
  walk_slots window is PER-FAMILY on a real image** (every meta carries its own
  dt_slots; our image routes ALL descrs through the ONE walk shell), so the full
  repair needs per-family slot children.
- DEADLOCK LESSON (landed): the first wire form called numpy_walk_shells() inside
  the get_or_init closure — the process DEADLOCKED in OnceLock::initialize at the
  dlopen seam (sampled live, 797/798 samples in the once-queue). Fixed: the param
  form wire_castfn_window(walk_slots) takes the resolved address; called from the
  closure AND wire_walk_slots_casting_dict AND wire_numpy_walk_band_tails.

### COMMIT + GATES + BATTERY

- COMMIT: 31a0b0f4 on fix/t5-r86 (on top of the 190db175 merge of origin/main;
  fmt-clean; ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag). NOTHING pushed to main.
- DEFAULT POSTURE: byte-identical stock wall `Cannot interpret 'numpy.float32' as a
  data type` rc=1, re-verified live on the final binary (1/1).
- BATTERY: 10 T5 suites SERIALIZED, **108/0, zero flakes first pass** (numpyexec 11,
  strdtype 11, addtype 10, npband 10, r50 11, r53 11, r55 10, r56 12, r58 11,
  r59 11). dtypes band: venv numpy **2.4.3** (recorded); stock .so sha256[:8]
  **700142ac** re-verified at round end. Zero signal exits in the default posture.
- NUMPY-OK: NO. GATES NOT FLIPPED (honesty rule: the run does not print NUMPY-OK;
  the raw_array_assign_array NULL-fn stop remains). A named-progress stop with
  exact bytes.

### R87 PRICED (in bytes)

Per-family dt_slots children: give each family's descr its own slots block (child
of the walk shell) so GetCastFunc's [slots+0x70+t*8] is family-exact; source rows
from the HEAP wrapped descrs AFTER import (the wrap memcpy fills the heap copies'
windows from the same statics — the heap copies are the populated ones on a real
image; on our image the populate pass needs serving through OUR SetItem/arm faces).
Then the NULL-fn stop at raw_array_assign_array @d9b04 (cast_info.fn from
GetDTypeTransferFunction) is the next named consumer.
