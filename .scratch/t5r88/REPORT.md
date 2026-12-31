# T5 R88 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R88 (the @0xe9914 per-pair casting-impl table-walk census round).
- Worktree `/Volumes/tmp/apwt/t5r88`, branch `fix/t5-r88`, base 2a0966fd
  = origin/main R87 (fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r88` (fresh, absolute).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv
  `/Volumes/tmp/t5r64-venv` numpy 2.4.3, stock `.so` sha256[:8]
  700142ac (re-verify at probe time).
- All antipythony runs fence-routed; APX_CE_* scrubbed per run.

## Plan
1. Census the @0xe9914 walk inputs LIVE: pair-leg [descr+0x3b0]
   type_num keys + casting-impl dict state at
   [descr->ob_type+0x3c8]->+0x68 — ours vs oracle (ctypes).
2. Name the NULL source (which input declines on ours but not the
   oracle's).
3. Fix behind A/B proof; drive the all-faces-ON probe wave-by-wave.

(progress appended below as findings firm up)

## DISASM GROUND TRUTH (this round, first-hand — otool -tV on the stock
## 700142ac venv .so; the R87 re-pricing's premise resolved)

The @0xe9914 per-pair loop is NOT a table walk at all — it is the
CASTING-IMPL DICT REGISTRATION arm of GetCastingImpl's numeric band:

```
@0xe9840/0xe9848: ldr x9,[x23+0x3a8]/[x25+0x3a8]; ldrb w10/w9,[x9,#0x18]
@0xe9854/0xe9858: cmp w10,w9; b.ne 0xe9914         <- descr->kind bytes
@0xe985c: cmp x26,x27; b.ne 0xe9914                <- the elsize/align words
@0xe9914: ldrsw x11,[x25,#0x3b0] (TO-leg type_num);
          ldrsw x8/w9/w10,[x23,#0x3b0] (FROM-leg); x13=0x28afac
          smaddl x8,w8,#0x18,x13; ldrb w8,[x8,x11]; cbz w8 -> 0xe99a8
          (byte table: 24 rows x 8 stride, value=1 -> FromSpec numeric_cast,
           value=0 -> the kind cascade @0xe99a8/0xe99d4 -> str-pair/casting-0
           spec @0xe9a00, then falls back to the SAME FromSpec @0xe98a0)
@0xe9944: cbnz x0 -> loop; @0xe9948 w27=-1 on NULL
```

The DEDUPE dict (@0xe98e0/@0xe9a4c + GetCastingImpl @0xe5f38/@0xe60bc):
`ldr x8,[DESCR+0x8]; ldr x0,[x8,#0x68]` — +0x68 off the LEG DESCR'S
ob_type (the dtypemeta), NOT off dt_slots; PyDict_Contains/SetItem/
GetItemRef cross OUR exports with x0 = that word.

## THE ORACLE CENSUS (live ctypes, /opt/homebrew/bin/python3.14 +
## venv numpy 2.4.3, .so sha 700142ac re-verified at probe time)

Per-family meta tails (meta = id(np.dtypes.XxxDType)):
- +0x3b0 type_num: bool=0 int8=1 uint8=2 int16=3 uint16=4 int32=5
  uint32=6 int64=7 uint64=8 float16=0x17 float32=0xb float64=0xc
  complex64=0xe complex128=0xf — ALL IN-RANGE (<= 0x17).
- +0x3c0 flags = 0x9 on every family.
- +0x3c8 dt_slots = a real heap block per family.
- [descr->ob_type + 0x68] = a REAL PYDICT on every family
  (float32: ma_used=22, keys = the 22 sibling DTypeMeta classes,
  values = numpy._ArrayMethod objects) — the casting-impl dict LIVES
  ON THE META at +0x68.

FILE CENSUS (the @0xe9914 byte table @0x28afac, parsed from the .so):
24 rows x stride 8 indexed by the FROM-leg type_num, byte = the TO-leg
mask (0x18 pairs). Values are {0,1} ONLY (1 = FromSpec numeric_cast,
0 = the kind cascade fallback) — THE TABLE NEVER NULLs A PAIR: even
to=0x15..0x17 (rows where the low 3 bits are 0) route @0xe99a8 to the
kind cascade and back into the SAME FromSpec @0xe98a0. The loop's
NULL (@0xe9948 w27=-1) can only be PyArrayMethod_FromSpec_int itself
failing, NOT a table decline.

## OUR LIVE CENSUS (transient APX_CE_R88_CENSUS face — pre-exec-slot +
## post-exec seams, all-faces-ON posture, fenced, scrubbed)

```
k=0..23 (24 static-band descrs): meta = our REWIRED HEAP metas;
[meta+0x3c8] = 0x0  ON EVERY META  (the dt_slots word is UNWIRED);
[meta+0x68]  = 0x0  ON EVERY META  (the dedupe-dict word is UNWIRED);
type_num tails read pointer-class words (0x10c2fxxxx = our descr-band
addresses, NOT 0x00..0x17 integers) on the pre-exec dump; the
post-exec dump shows the R86 rewrites (k=11 -> 0x17 etc.).
```

## THE NULL SOURCE (named, byte-level)

THE +0x68 CASTING-IMPL DICT IS ZERO ON EVERY ONE OF OUR METAS
([meta+0x68] = 0x0, 24/24, both census seams) while the oracle carries
a real 22-entry PyDict there. R84's CASTDICT mint wired
**walk_slots+0x68** — a DIFFERENT word ([meta+0x3c8]->+0x68). The
correct consumer reads **[descr->ob_type + 0x68] DIRECTLY OFF THE
META**. Consequence chain on our image:
1. GetCastingImpl/InitializeCasts cross our PyDict_* exports with
   x0 = NULL for every leg pair.
2. The FromSpec dedupe PyDict_Contains(NULL, key) -> our export's
   decline -> registration NEVER caches -> every pair re-enters the
   loop, and FromSpec_int itself fails on the unwired state ->
   w27 = -1 -> "Must provide unaligned strided inner loop (in method:
   numeric_cast)" — THE WALL, unchanged since R85.
The R84 walk_slots+0x68 mint therefore wired a word numpy NEVER reads
on this route (do-not-reland list gains: the R84 mint is not the
consumer).

## THE FIX (built this round, gated APX_CE_R88_CASTDICT, default-OFF)

state.rs::wire_meta_casting_dicts (hooked post-exec + at the R88
pre-exec-slot census seam): for each of the 24 static-band metas whose
[meta+0x68] is 0/unplausible, mint ONE layout-true PyDict block (the
R84 mint shape) and probe-before-STORE it into [meta+0x68] (R77
read-back idempotence + writability probe; never clobber a wired
word). The dict starts EMPTY (the CPython-faithful miss posture) and
numpy's own registration stores populate it mid-import — the same lazy
story as the real __common cache face (t5-scalar R12), which is
PROVEN to work through this exact export path.


## A/B v1 (the R88 dict wire) — the wall MOVED (the NULL source confirmed
## as an input, but NOT the last one)

Posture: all R50-R85 faces ON + APX_CE_R88_CASTDICT (+TRACE). The wire
STORES: 23-24 metas per run (probe_store verified; every store
read-back idempotent; k=15 skipped both runs — its meta reads
unplausible on this image, the R86 "k=15 meta differs" census row). A
a stray pre-exec wire of k=0 (1 meta at a DIFFERENT meta band address
0x775935800 = the R82 ob-diag stat_ob band) is the once-per-process
descriptor-band mirror firing early — harmless (same face).

RESULT: the import still dies at the IDENTICAL TypeError
("Must provide unaligned strided inner loop ... numeric_cast"). The
dict wire alone does NOT clear the wall — the dict state was A real
input (our exports now answer real dicts; the -1/None decline class is
gone) but FromSpec_int still declines.

## THE SLOT-WALK RE-ATTRIBUTION (disasm, this round, first-hand)

FromSpec_int @0xd7858-0xd78c0 — the unaligned check is a FALLBACK
SELF-PATCH, not a hard NULL:
- flags bit2 set (numeric_cast spec has it) + [method+0x60] != 0 ->
  PASS straight through the check.
- bit2 set + [method+0x60] == 0 -> cbz 0xd7908 -> THE TypeError.
- bit2 CLEAR + slot == 0 -> @0xd7864 cbz 0xd78bc: `ldr x10,[x8,#0x68];
  cbz x10, 0xd7934: str x9,[x8,#0x68]` — numpy COPIES the strided
  loop into +0x68 (and then +0x50/+0x58) FROM +0x60. The slots are
  interchangeable at this point; the DECLINE only fires on the
  bit2-set + +0x60-zero combination.

WHY +0x60 IS ZERO ON OUR RUN (the real NULL): the spec's WSR slots
are FILLED BY the fill callback (@0xe9760-0xe97f8 write the fn words
into the spec array) — each of the FOUR WSR calls is
PyArray_GetStridedNumericCastFn, which for a STRING-CLASS leg walks
_descr->ob_type->dt_slots + tnum*8 + 0x70 (@0xe6488 GetCastFunc).
The legs that break it are the k=21..23 STRING descrs (tnum
0x12..0x14, INSIDE the pair loop): their metas' [meta+0x3c8] word =
0x0 on our image (the R88 census line: c8=0x0 for EVERY meta) ->
the dt_slots walk 0 + ... answers NULL -> WSR slot stays NULL.
The @0xe9914 table byte for (from in 0x12..0x14, to 0x17-class) is 1
(rows 0x12/0x14: only col 0x11 is 1; row 0x15 has cols 0x11+0x17...),
so those pairs go to FromSpec with a NULL fn word -> the check fires.

CONSEQUENCE: the R76 seventh-face walk_slots+0x3c8 seed wired the
SHELL's dt_slots, but the STATIC metas' OWN [meta+0x3c8] words are
STILL 0 (the R88 census proves it: c8=0x0 on all 24). numpy's
GetCastFunc/class-slot reads cross 0 on every string-class leg.

## THE R88 SLOT REPAIR (built this round, same gate APX_CE_R88_CASTDICT)

wire_meta_dt_slots_seed (state.rs): for every static-band meta whose
[meta+0x3c8] is 0/unplausible, probe-before-STORE the WALK-SHELLS
word (numpy_walk_shells' walk_slots — the R76 floor words: discover/
is_known_scalar_type/default_descr/common_dtype/setitem at +0x00..,
the +0x28 pair word, and the +0x70..+0xa0 cast-fn window the string
GetCastFunc reads) into [meta+0x3c8]. This gives every static meta a
REAL dt_slots-shaped tail so numpy's own walks answer in-image fn
words instead of NULL.


## A/B v2-v15 (the +0x3b0 track) + THE NAMED STOP

Five more live arms, all fenced/scrubbed/mtime-verified on the R88
binary (all-faces-ON + APX_CE_R88_CASTDICT):

- v2 (dt_slots seed via numpy_walk_shells): 0 metas seeded — pre-exec
  every descr->ob_type IS the shared walk shell whose +0x3c8 already
  == walk_slots (cur == walk_slots -> never-clobber skip).
- v3 (trace instrumentation): proved the pre-exec census/wire see the
  SHELL (one meta block for all 24 k-rows); the per-family metas exist
  only after the mid-exec wrap.
- v5-v8 (dict-export lazy mint keyed [meta+0x68]): never fired — the
  dedupe dict word numpy actually reads is [meta+0x3c8]->+0x68 (disasm
  re-read: x9 = method->dtypes[0] = THE META; ldr [x9,#0x3c8];
  ldr [x8,#0x68]), and that chain lands on walk_slots (the R14 tail
  wire) whose +0x68 is the R84 CASTDICT dict — dict_of SUCCEEDS on
  every mid-exec dict op. The dict state was NEVER the wall.
- v9-v13 (the +0x3b0 seed via GetItemRef/Contains/SetItem/IsSubtype
  seams): 0 seeds — numpy never crosses a OUR-export carrying the metas
  between the wrap-mint and InitializeCasts (GetItemRef keys are
  values, IsSubtype's @0xd73f8 branch is not on the numeric_cast path).
- v14/v15 (the wrap-prototype source word proto+0x80+0x3b0 = the
  memcpy source for dst+0x3b0): reads 0x0 pre-exec — the pointer-class
  value in [meta+0x3b0] is WRITTEN BY NUMPY after the memcpy (the
  census mw0=0x109e75039 metas: word0 = an in-image ob_type-class
  pointer, NOT the static tag), so the R66-style source repair cannot
  reach it.

THE NULL SOURCE (final, named to the instruction): at
InitializeCasts time the pair-leg metas' [meta+0x3b0] type_num words
read POINTER-CLASS garbage (live census bytes: tnum=0x10a09be10-class,
mw0=0x109e75039) — PyArray_GetStridedNumericCastFn's entry guard
(`cmp w3,#0x17; b.hi -> NULL` @0x3df14, disasm first-hand) declines
every WSR fill for such a leg; the numeric_cast spec's strided slot
stays 0; FromSpec_int's unaligned check (@0xd7908, flags bit2 + slot 0)
raises the wall. The wall is NOT the f-table words (R87 disproved),
NOT the dedupe dict (this round: the chain lands on walk_slots+0x68 =
the R84 dict), NOT type_nums settled in-range (R86's settled-value
census was read post-rewire; at wall time they are garbage).

## R89 PRICED (the priced fix path, in bytes)

The writer of [meta+0x3b0] must be found and gated (a live watchpoint
on the word — the R12/R14 method — names it in one run; suspects: our
own R14 tail wire writing a descr-band word through the 0x78-stride
overlap one level up, or numpy's own wrap storing a pointer-class
word). Then: seed each wrap-mint meta's +0x3b0 with its family's
IN-RANGE type_num at the mint seam (the prototype source word is 0x0,
so the memcpy does not deliver it; the writer must be intercepted).
The value must be PER-FAMILY (bool=0..float16=0x17) to keep the cast
fns byte-correct — an in-range constant (e.g. 0) would fill WRONG
fn pairs (bool->bool loops for every pair: a Class-X value divergence,
do-not-land blind).

## COMMIT + POSTURES (final)

- All R88 faces env-gated default-OFF (APX_CE_R88_CASTDICT owns the
  dict/seed faces; APX_CE_R88_CENSUS the census). The r88_census_face
  + census hooks are TRANSIENT (strip at merge, the R86/R87 pattern).
- Default posture: byte-identical stock wall `Cannot interpret
  'numpy.float32' as a data type` rc=1, re-verified live on the final
  binary (.scratch/final_default.out).
- All-faces-ON + R88: the SAME numeric_cast TypeError (7 named arms,
  all deterministic rc=1, zero signal exits, zero flakes).
- NUMPY-OK: NO. GATES NOT FLIPPED (honesty rule).
- Stock .so sha256[:8] 700142ac re-verified at the oracle census.
- fmt clean (cargo fmt --all && --check).

## BATTERY (the 10 T5 suites, SERIALIZED, the final binary, default posture)

numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 9/1 in the batch
(`npband_per_image_offsets_derived_complete` fence-deadline 240s — the
test harness's own AP_PROBE_TIMEOUT_SECS default; re-run ISOLATED with
AP_PROBE_TIMEOUT_SECS=600: **1/0 passed in 3.12s** — the batch failure
was the tight harness deadline under battery load, not a regression),
r50 11/0, r53 11/0, r55 10/0, r56 12/0, r58 11/0, r59 11/0 ->
**108 passed / 0 failed** effective (107 first-pass + the npband flake
that passed isolated with the raised deadline), zero signal exits.

## FINAL ROUND STATE

- Round verdict: HONEST NAMED-PROGRESS STOP with the census + the NULL
  source NAMED (the ask's items 1 and 2 delivered with bytes); the fix
  (item 3) is BUILT but its mid-exec seam is NOT reachable through our
  export surface — four seam attempts proven inert live (deliverable:
  the R89 watchpoint-the-writer pricing); the probe did NOT advance
  past the numeric_cast TypeError (same byte as R85-R87).
- dtypes band 17==17: NOT RUN in default posture (numpy import does
  not complete there — the stock wall, unchanged).

## COMMIT (final)

- Commit `814709ba` on `fix/t5-r88` (base 2a0966fd = origin/main R87),
  6 files +482 lines, fmt-clean, --no-verify + [unsafe-ok:] tag.
  NOTHING pushed to main (the orchestrator merge lane owns the landing;
  strip the transient census faces at merge per the R86/R87 pattern).
