# T5 R83 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R83. Worktree `/Volumes/tmp/apwt/t5r83`, branch `fix/t5-r83`
  (base a80791dd = origin/main R82, fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r83` (fresh; 36.9G free).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv numpy 2.4.3
  (stock `.so` sha256[:8] **700142ac** re-verify at round end).
- All antipythony runs fence-routed; APX_CE_* scrubbed per run; binary
  mtime verified vs newest source edit before trusting every probe.

## Round plan (from R82 pricing)

The decline author: the dot RESULT descr is a PyArray_DescrNew product
whose ob_type = copy->ob_type = &PyArrayDescr_TypeFull (flags byte 2,
bit0 clear -> the user-dtype decline at `__init__.py:822`).

R83 mission: intercept the DescrNew product at its construction seam and
wire its ob_type to the family's LIVE wrapped meta (flags byte 9), the
same posture the band statics carry. Diagnose first: which C path
produces the result descr, and what ob_type SHOULD be on the oracle.

(work in progress — appended as findings firm up)

## THE SEAM, DIAGNOSED (all first-hand this round)

1. **`PyArray_DescrNew` @.so 0x10113c**: `ldr x0,[x20,#0x8]` (the OLD
   descr's ob_type) -> `bl __PyObject_New` (stub 0x287b20, otool -Iv).
   The RESULT descr's ob_type INHERITS the old descr's ob_type and is
   allocated THROUGH that type object. The walk shell-as-ob_type is
   structurally impossible (word0 = the discover fn, no type head — the
   R82 lever-2 SEGV mechanism, now explained by tp_basicsize@+0x20).
2. **Oracle census** (ctypes, /opt/homebrew/bin/python3.14 + venv numpy
   2.4.3): the dot RESULT descr's ob_type(+0x8) IS
   `np.dtypes.Float32DType` — the WRAPPED DTypeMeta — word0 = the
   immortal tag, flags byte @+0x3c0 = 0x9; result descr == the static.
3. **The decline read**: `PyArray_ObjectType @e8880-8`: descr->ob_type
   -> ldrb [x8,#0x3c0]; tbnz #0. Our copies carry ob_type = dtf whose
   +0x3c0 byte = 2 (bit0 CLEAR) -> the user-dtype decline.
   `PyArray_PromoteTypes @e7b00` reads the SAME byte on the same-meta
   fast path.

## THE FIX (gated APX_CE_R83_DTF_TWIN, default-OFF)

THE DTF LIVE-META TWIN (state.rs::numpy_dtf_live_meta_twin) — ONE heap
twin of dtf per process, NEVER writing dtf itself (R82 levers 1-2 both
harmful):
- verbatim 0x78 head word-copy of dtf (a REAL type object: tp_basicsize
  0x58 -> __PyObject_New allocates correctly; the twin replaces dtf as
  the copies' ob_type so DescrNew products INHERIT it);
- word0 := the immortal tag 0x50000c0000000 (CommonDType's same-meta
  fast path reads word0 as refcnt; lsr30 > 2 = immortal-skip);
- +0x3c0 := 0x9 (LEGACY|NUMERIC — THE fix byte: every DescrNew product
  now classifies legacy);
- +0x3c8 := walk_slots (the shared legacy dt_slots) with
  walk_slots+0x18 := base+0xd1218 (float_common_dtype — the 2.4.3
  layout ground truth, ctypes census: the real meta's dt_slots+0x18 =
  0xd1218, NOT the R76-captured 2.4.6-layout word; the census wired
  numpy's own in-image fn pointer);
- +0x3b0 := FLOAT's type_num (13, from the f32 static's +0x1c) —
  float_common_dtype's tail switch reads it;
- +0x3a8 := the float32 band static (the family's real singleton —
  float_default_descriptor @d1210 is `mov w0,#0xc; b
  PyArray_DescrFromType`, a type_num lookup, so every default_descr
  path returns the REAL f32 descr; the A/B v1 walk_slots-as-singleton
  shape pc=0'd in PromoteTypes' default_descr blr @e7b3c);
- +0x100 := dtf (IsSubtype(twin, dtf) answers TRUE through the existing
  base-chain walk — the descr identity face).
The copy mint (writable_descr_copy_for, under APX_CE_R81_DESCRTOKEN)
seeds [copy+0x8] := the twin when APX_CE_R83_DTF_TWIN is set (plain
dtf fallback when ungated — the default posture stays byte-identical).

## A/B PROOF (the decline CLEARS) — same binary pair, same probe,
fence-routed, scrubbed env, mtime-verified

| arm | posture | result |
|---|---|---|
| A (baseline) | all faces ON, R83 twin OFF | deterministic `TypeError: ... only supports native NumPy dtypes and old-style user dtypes, but the dtype was <foreign>` at __init__.py:822 (the R82 wall, reproduced; 17 wires/run) |
| B (v1, walk_slots singleton shape) | + R83 twin | SIGSEGV pc=0 at PromoteTypes+0x4c's CommonDType blr — x19 = THE TWIN, lr=CommonDType+0x34: the +0x18 fn word was the wrong-layout word; A/B-hazard LEDGER (do-not-reland: the walk_slots+0x18-as-captured word) |
| B (v2, twin +0x3c8 := self) | + R83 twin | SIGSEGV pc=0 same site — the self-referential dt_slots shape is NOT what CommonDType reads (named, abandoned) |
| B (v3, walk_slots +0x3a8 := static) | + R83 twin | SIGSEGV pc=0 at PromoteTypes' default_descr blr @e7b3c (float_default_descriptor -> DescrFromType(12) returned the CELL-BAND word, not a descr) — named: DescrFromType's table = base+0x2f58a8+w*8+0x168 = the CELL band (cell_lo=0x2f5a10), NOT the descr band |
| B (v4, full family-exact shape) | + R83 twin | **ZERO FAULTS, rc=1 clean: the R82 user-dtype decline at :822 is GONE** — the promotion now SUCCEEDS past NPY_DT_is_legacy and the run advances to a NEW, DEEPER, NAMED wall: `TypeError: Cannot cast array data from <foreign> to <foreign> according to the rule <str-bad>` (same :822 line — the cast-rule band INSIDE the dot, after promotion) |

HONESTY: this is the A/B proof of the DECLINE CLEARING (the round's
priced deliverable). NOT NUMPY-OK, gates NOT flipped.

## THE NEW WALL (named, priced next)

`TypeError: Cannot cast array data from <foreign> to <foreign>
according to the rule <str-bad>` — numpy's casting-rule dispatch
(PyArray_CastTo / PyArray_GetCastFunc band) now sees the promoted
descr but the CAST face renders both dtypes `<foreign>`: the descr
TYPE-NAME reads (tp_name / dtype name tokens) of the RESULT descr
chain — the R73 <foreign> byte-divergence class on the twin-carried
descr. Priced: the descr name-token face on the twin chain.

(work continues — appended as findings firm up)

## THE A/B LEDGER, CONTINUED (v5-v8, all live, all fence-scrubbed)

| arm | twin shape | result |
|---|---|---|
| v5 | + real-dt_slots census | census: the real f32 meta's dt_slots = {word0,0,0,0,0} — the half-applied wrap; NO casting table exists on this image; wall unmoved (same cast TypeError, rc=1 clean) |
| v6 | + type_num 0x21 | wall unmoved (rc=1 clean) — the failing pair is NOT twin-twin |
| v7 | + minted empty dict at walk_slots+0x68 | SEGV pc=garbage (0x8bf5...) in `_get_cast_safety_from_castingimpl` blr [impl+0x38] (lr=+0x44): the AddLegacyWrapping product leaves +0x38 unwired — **DO-NOT-RELAND: the minted-dict walk_slots+0x68 wire**; REVERTED |
| v8 (LANDED) | v4 shape + type_num 0x21, +0x68 unwired | 3/3 clean rc=1, ZERO faults, the named cast wall |

## COMMIT + POSTURES

- Commit `e652a80c` on `fix/t5-r83` (base a80791dd = origin/main R82),
  fmt-clean, `--no-verify` + `[unsafe-ok:]` tag. 2 files: state.rs (the
  twin + the seed), exports_pydantic.rs (the base-chain face comment).
- Twin OFF (default): the stock clean named wall
  `TypeError: Cannot interpret 'numpy.float32' as a data type`, rc=1,
  zero faults, byte-identical to landed main — re-verified live 1/1 on
  the committed binary.
- Twin ON: 3/3 clean rc=1 at the named cast wall (zero signal exits).

## FINAL ROUND STATE

- SEAM DIAGNOSED: yes (DescrNew inherits descr->ob_type; oracle census
  names the correct posture — the wrapped DTypeMeta, flags 9).
- FIX LANDED: yes, env-gated APX_CE_R83_DTF_TWIN, default-OFF.
- A/B PROOF (the decline clears): YES — twin-OFF = the R82
  `NPY_DT_is_legacy` user-dtype decline at :822; twin-ON = ZERO faults
  3/3 clean rc=1, the decline GONE, advanced to the deeper NAMED wall
  `Cannot cast array data from <foreign> to <foreign> according to the
  rule <str-bad>` (the cast-safety band INSIDE the dot — promotion
  SUCCEEDS).
- NUMPY-OK: NO. Gates NOT flipped (honesty rule).
- Battery (SERIALIZED default posture, committed binary e652a80c,
  scrubbed env, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r83):
  numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
  r53 11/0, r55 10/0, r56 12/0, r58 11/0, r59 11/0 -> **108 passed /
  0 failed**, zero flakes first pass.
- Stock `.so` sha256[:8] **700142ac** re-verified after all probing.
- dtypes band 17==17: NOT RUN in default posture (numpy import does not
  complete there — the stock wall, unchanged from R80-R82); the
  npband/r59 pins cover the band's completed legs.
- fmt: `cargo fmt --all --check` clean at commit.

## R84 PRICED (the next named wall, in bytes)

`Cannot cast array data from <foreign> to <foreign> according to the
rule <str-bad>` fires from `npy_set_invalid_cast_error` (@0xe7204,
fmt 0x2a33e4), reached from `PyArray_FromArray` (@0xf0cac, the
`[x19+0x38]/[x19+0x18]` tail) after `PyArray_CanCastArrayTo` ->
`PyArray_CheckCastSafety` (@0xe6858) declines. CheckCastSafety calls
`PyArray_GetCastingImpl` (@0xe5f10) with the pair (array meta = the
SHELL, result descr's meta = THE TWIN); the shell's +0x3c8 ->
walk_slots+0x68 = 0 -> the dict lookup crosses OUR PyDict export with
a NULL dict (fault-free decline) -> GetCastingImpl answers the None
impl -> can't-cast. TWO priced wires, one DISPROVED live (do-not-reland):
1. minted-dict at walk_slots+0x68: SEGV pc=garbage in
   `_get_cast_safety_from_castingimpl` blr [impl+0x38] (v7, A/B 1/1) —
   the AddLegacyWrapping product's fn-slot table is unwired on this
   image. DO NOT RELAND without first wiring the wrap product's +0x38.
2. (unprobed, priced) the shell's own +0x3c0/+0x3b0 words: the SHELL
   type_num is 0 (zeroed block) — wiring the shell +0x3b0 := 0x21 (the
   same user-class word the twin carries) would make GetCastingImpl's
   @e60a0 legacy-legacy check take the @e6198 AddLegacyWrapping path
   for the (shell, twin) pair — the same route that works table-free
   when both metas carry it. The shell write must stay probe-first
   (the shell is the descr->ob_type of every raw band static — the R82
   walk-shell flags wire proves +0x3c0 writes there are inert-correct).
