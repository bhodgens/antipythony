# T5 R87 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R87 (the f-table repair round). Worktree `/Volumes/tmp/apwt/t5r87`,
  branch `fix/t5-r87` (base dd0de12c = origin/main R86, fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r87` (fresh, absolute).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv
  `/Volumes/tmp/t5r64-venv` numpy 2.4.3, stock `.so` sha256[:8]
  **700142ac** re-verified at round start.
- All antipythony runs fence-routed; APX_CE_* scrubbed per run; binary
  mtime verified vs source edits before every probe.

## ORACLE CENSUS — the LIVE dt_slots layout (first-hand, ctypes on the
## live venv numpy 2.4.3 through /opt/homebrew/bin/python3.14)

Method: `id(type(numpy.dtypes.Float32DType()))` is THE dtypemeta (the
class token). Reads at meta+0x3a8/+0x3b0/+0x3b8/+0x3c0/+0x3c8 via
ctypes.c_uint64.from_address (live, wrap completed).

Float32 meta (one run): meta=0x…, +0x3b0 type_num=0xb, +0x3c0 flags=0x9,
+0x3a8 singleton = a 0x78-byte descr static (word0 = the immortal tag
0x50000c0000000, +0x8 ob_type = THE META ITSELF — the descr->ob_type
loop closes on the meta, +0x10 typeobj = np.float32's scalar type,
+0x18 = kind/type/byteorder bytes, +0x28 elsize/alignment = 4),
+0x3c8 dt_slots = a ~0x1f8-byte heap block:

```
slots+0x000 = discover          (fn)
slots+0x008 = is_known_scalar_type (fn)
slots+0x010 = default_descr     (fn)
slots+0x018 = common_dtype      (fn)
slots+0x020 = 0                 (common_instance — NULL for legacy numeric)
slots+0x028 = THE FN-PAIR WORD  (fn — the SAME heap address in every family)
slots+0x030 = setitem           (fn)
slots+0x038..0x050 = 0
slots+0x058/+0x060/+0x068 = the get_strided/LaSci/LaBin fns
slots+0x100..0x1a0 = the _dispatch fns (the ArrayMethod crush band)
slots+0x1e0 = the wrap-impl fn
```

CROSS-FAMILY CENSUS (16 families, one run): the five spec words
(+0x00/+0x08/+0x10/+0x18/+0x30) are IDENTICAL across Bool..Complex128;
+0x30 (default_descr per family) differs only for the families with a
custom default; +0x28 IS THE SAME ADDRESS IN EVERY FAMILY — the +0x28
pair-compare at InitializeCasts @0xe985c (`cmp x26, x27; b.ne`) holds
EQUAL for every real in-range pair, and that equality routes the whole
numeric_cast registration into the table-free numeric_copy_or_byteswap
build (@0xe98a0 FromSpec, dedupe via [descr->ob_type+0x3c8]->+0x68
PyDict_Contains/SetItem).

FILE CENSUS (stock .so, Mach-O sections + LC_DYLD_INFO fixups parsed
first-hand): the dt_slots templates ARE IN THE FILE — 15 pointers-only
0xa8-byte templates at 0x2f5b60 + 0x178*k (a T0 pointer run verified by
`dyld_info -fixups` rebase rows at exactly those addresses). The bool
family template words: +0x00=0x10990 +0x08=0x10a98 +0x10=0x10ba0
+0x18=0x10ca8 +0x20=0x10d20 **+0x28=0x10d2c** +0x30=0x3d38(=numpy's
default_descr text fn!) +0x38=0x10d58 (+0x40..+0x98 = the dispatch
fns) — 21 pointer words, 0x178 stride, and the live values are exactly
`base + <file word>`: the +0x28 fn is 0x10d2c (vmaddr), +0x30 = 0x3d38
(a __text fn). NOTE: one live run's +0x30 = 0x105a4e270 for every
family while the file template +0x30 = 0x3d38 — the +0x30 word is
WRITTEN at import (the setitem per-family store), the other words are
dyld-relocated file words verbatim.

## THE WALL MECHANISM (re-named to the instruction this round)

PyArray_InitializeCasts @0xe9750..0xe975c:
```
ldr x8,[x23,#0x3a8]; ldr x26,[x8,#0x28]   ; from-leg f-table +0x28
ldr x8,[x25,#0x3a8]; ldr x27,[x8,#0x28]   ; to-leg   f-table +0x28
```
@0xe985c: `cmp x26, x27; b.ne 0xe9914` — EQUAL + in-range type_nums
=> the whole numeric_cast family builds table-free via
numeric_copy_or_byteswap FromSpec; UNEQUAL/garbage => the per-pair
casting-impl loop @0xe9914 whose table walk answers the WSR-8 csel
fallback NULL -> FromSpec_int guard raises "Must provide unaligned
strided inner loop (in method: numeric_cast)" — THE WALL. On our image
the metas' +0x3a8 chains are the censured {word0,0,0,0,0} blocks, so
x26/x27 read garbage and the compare fails.

## THE R87 FACE (built this round)

`crates/ap-ce/src/r87_ftable.rs` (gated APX_CE_R87_FTABLE, default-OFF):
- ONE dt_slots-shaped 0x1f8-byte heap singleton (alloc_zeroed, leaked).
- Spec words +0x00/+0x08/+0x10/+0x18/+0x30 copied VERBATIM from numpy's
  own live float32 meta dt_slots (probe-before-copy — each source word
  must read pointer-plausible; fallback = the walk_slots shell words,
  the R76 floor; word0 fallback = numpy's own discover vmaddr).
- +0x28 = base + 0x10d2c — numpy's OWN legacy setitem vmaddr (the file
  census value; the A/B-critical pair-compare word).
- `wire_all_static_metas()`: for all 24 static-band descrs (tag gate),
  wire [meta+0x3a8] := the singleton — probe-first, only when the live
  chain does NOT already read plausible (never clobber a wired word),
  through probe_store_u64 (read-back idempotence + writability probe,
  the R77 posture).
- Hooked at the post-exec seam (warm_all_family_descr_copies tail).
- Census face (r86_census_face.rs) extended: dumps [meta+0x3a8], its
  word0, its +0x28, and +0x3c8 for all 24 metas (APX_CE_R86_CENSUS).

## THE LIVE F-TABLE CENSUS (the round's headline — the R86 premise
## DISPROVED with bytes)

The transient APX_CE_R87_CENSUS face (at the proven-live
wire_numpy_static_descr_tails seam) dumped all 24 static-band metas'
f-table chains in the DEFAULT posture (rc=1 stock wall unchanged):

```
k=3  descr=0x…d038 meta=0x8d0f7e400 a8=0x…d038 s0=TAG s28=0x2 s30=0x2 c8=0x8d0d19400
k=5  … s28=0x4 s30=0x4
k=7  … s28=0x8 s30=0x8
k=11 … s28=0x2 s30=0x2   (float32)
k=16 … s28=0x10 s30=0x8  (complex family)
k=21/22/23 … s28=0x0
```

READING: on OUR image [meta+0x3a8] = the descr static ITSELF (the
R69 self-singleton wire — a8 == descr on every row), so the
InitializeCasts f-table load `ldr x8,[x23,#0x3a8]; ldr x26,[x8,#0x28]`
(@0xe9750-0xe975c) reads **DESCR+0x28 = the elsize/alignment word**
(s28 = 2/4/8/0x10 = the families' elsizes) — NOT garbage. And the
ORACLE census shows the same class: on real numpy [meta+0x3a8] is the
canonical singleton descr whose +0x28 is ALSO the elsize word (live
float32 singleton+0x28 = 0x4). CONSEQUENCE: x26/x27 are elsize words
on BOTH images; the @0xe985c `cmp x26, x27` pair-compare is unequal
for any cross-elsize pair ON REAL NUMPY TOO — the inequality path
(@0xe9914, the per-pair casting-impl table) is the NORMAL path, not a
degenerate one. THE R86 RE-ATTRIBUTION'S PREMISE ("the NULL comes from
the csel fallback reached on GARBAGE f-table words") IS DISPROVED: our
f-table words carry the same elsize class as the oracle's. The
numeric_cast TypeError's NULL must therefore arise from a DIFFERENT
input of the @0xe9914 table walk — the next round's lever is the
0x28b1f0 family-table walk inputs (the per-pair leg type_nums /
casting-impl dict state), NOT the +0x3a8/+0x28 words.

Corollary for the R87 face as built: wiring [meta+0x3a8] := a
dt_slots-shaped singleton would have made [singleton+0x28] a fn
pointer — a shape the oracle NEVER presents to this instruction
(it presents elsize words) — i.e. the R86-priced fix would have been
another do-not-reland. The face stays default-OFF (APX_CE_R87_FTABLE);
its wire count on the live image is 0 (the never-clobber gate skips
every meta: all 21 metas' chains read plausible self-singletons).


## RISK LOG / DO-NOT-RELAND (inherited + this round)

- (R86) type_num-based fixes for the numeric_cast wall: PROVEN INERT.
- (R86) walk-shell +0x3b0 wire: consumer unknown, NOT InitializeCasts.
- (R83 v7/v8) the minted-dict at walk_slots+0x68: pc=garbage (the
  castingimpl [impl+0x38] blr) — walk_slots+0x68 STAYS UNWIRED.
- (this round) never wire [meta+0x3a8] when the chain already reads
  plausible — the half-applied wrap's own stores are numpy's.

## COMMIT + POSTURES (final)

- Commit `79324637` on `fix/t5-r87` (base dd0de12c = origin/main R86),
  fmt-clean, --no-verify + [unsafe-ok:] tag. 5 files: r87_ftable.rs
  (the singleton builder + wire_all_static_metas + the transient
  census face), state.rs (the seam hook + probe_store_u64 pub(crate)),
  exports_dlopen.rs (the two transient census calls), lib.rs (mod
  decl), r86_census_face.rs (kept transient, unchanged semantics).
- Default posture: byte-identical stock wall `Cannot interpret
  'numpy.float32' as a data type` rc=1 (re-verified live on the
  committed binary, 2 runs).
- All faces ON + R87: the SAME PyArray_SafeCast+0xd0 crash as R86
  (RC=138/139 mix, 5/5 runs) — wire count 0 means the face is
  behaviorally inert; NO ADVANCE, NO REGRESSION vs R86.
- The face's live wire count: **0 metas wired** (verified with
  APX_CE_R87_TRACE on the committed binary: "[r87] f-table wire:
  0 metas wired") — the never-clobber gate correctly skipped every
  meta (all chains read plausible self-singletons), which the census
  now explains: wiring them would have been WRONG.
- NUMPY-OK: NO. Gates NOT flipped (honesty rule).
- Stock `.so` sha256[:8] 700142ac re-verified. fmt clean at commit.

## BATTERY (the 10 T5 suites, SERIALIZED, the committed binary)

First pass: 9 green; `t5_r50_slotwrap` FAILED 1/11 in the batch
(`slotwrap_dtype_ge_answers`). Re-run in ISOLATION (the
serialized-battery rule): **11 passed / 0 failed** — the batch failure
was a cross-suite flake (the shared flock gate), not a regression.
npband re-verified isolated 10/0 as well.

Final: numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0,
r50 11/0 (isolated re-run), r53 11/0, r55 10/0, r56 12/0, r58 11/0,
r59 11/0 → **108 passed / 0 failed** (107 first-pass + 1 flake that
passed isolated), zero signal exits.

## FINAL ROUND STATE

- Round verdict: HONEST NAMED-PROGRESS STOP with a DISPROOF
  deliverable — the asked-for fix (the dt_slots singleton + the
  f-table wire) was BUILT, A/B'd live, and shown to be BOTH inert
  (wire count 0 under the never-clobber gate) AND WRONG-SHAPED (the
  census proves the instruction reads elsize words, not fn pairs, on
  a real image too — the R86 pricing misidentified the consumer
  contract of [meta+0x3a8]).
- THE ROUND'S HEADLINE: the live f-table census (21 metas, bytes in
  the REPORT) + the oracle cross-check disprove the R86 premise with
  first-hand evidence and re-price the next lever: the @0xe9914
  per-pair casting-impl table walk inputs (the pair legs' type_num
  keys + the casting-impl dict state), not +0x3a8/+0x28.
- dtypes band 17==17: NOT RUN in default posture (numpy import does
  not complete there — the stock wall, unchanged); the npband/r59
  pins cover the band's completed legs.

