# T5 R85 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R85 (the completion round). Worktree `/Volumes/tmp/apwt/t5r85`,
  branch `fix/t5-r85` (base 9181ef21 = origin/main R83, fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r85` (fresh).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv numpy 2.4.3
  (stock `.so` sha256[:8] **700142ac** re-verify at round end).
- All antipythony runs fence-routed; APX_CE_* scrubbed per run; binary
  mtime verified vs newest source edit before trusting every probe.

## Round plan (from R83/R84 pricing)

The wall: `TypeError: Cannot cast array data from <foreign> to <foreign>
according to the rule <str-bad>` at __init__.py:822. The failing pair is
(array meta = the SHELL [+0x3b0=0, +0x3c8->walk_slots], result descr
meta = THE TWIN); GetCastingImpl's shell leg has walk_slots+0x68 = 0 ->
our PyDict export with NULL dict -> None impl -> can't-cast.

R85 mission: (1) wire the SHELL's +0x3b0 := 0x21 probe-first (R77
posture) so the (shell, twin) pair takes the @e6198 AddLegacyWrapping
table-free route; A/B the cast TypeError. (2) Drive the all-faces-ON
probe wave-by-wave to NUMPY-OK. (3) On NUMPY-OK: >=10 consecutive clean
fenced probes, flip ALL gates default-ON, run the full #600 chain
(10 T5 suites + t5_npband + banner).

(work in progress — appended as findings firm up)

## THE R85 FACE (gated APX_CE_R85_SHELLTYNUM, default-OFF)

Walk-shell type_num wire (state.rs, in numpy_walk_shells after the R82
flags wire): +0x3b0 := 0x21 probe-first — read the live u32, store only
when 0 AND the containing aligned word verified writable (probe_store_u32
= the R77 read-back idempotence + apx_foreign_dest_writable probe). The
twin already carries 0x21 at +0x3b0; the shell leg carried 0 (alloc_zeroed),
which is why the (shell, twin) pair missed the @e60a0 legacy-legacy check
and fell into the NULL-dict decline.

## A/B v1 — THE CAST WALL CLEARS (live, fence-routed, all faces ON + R85)

arm r85_v1 (the walk-shell +0x3b0 := 0x21 wire STORED, verified via the
trace-free run + the code path: no skip line with APX_CE_R85_TRACE
unset; the wall MOVED, which is itself the store-ran proof):

- The R83 `TypeError: Cannot cast array data from <foreign> to <foreign>
  according to the rule <str-bad>` wall is GONE — rc=0, zero signal
  exits, promotion AND cast-safety both pass.
- NEW NAMED WALL (rc=1 clean, deterministic):
  `TypeError: Must provide unaligned strided inner loop when using
  NPY_METH_SUPPORTS_UNALIGNED flag (in method: numeric_cast)`
  raised from `numpy.__config__` -> `_core/__init__` -> `multiarray`
  -> `. import _multiarray_umath` (import-time, inside the numeric-
  casting registration band).

## THE NEW WALL, NAMED TO THE INSTRUCTION (otool, first-hand)

The raiser is `PyArrayMethod_FromSpec_int` @0xd7908-0xd7924 (error fmt
@0x2a1b2e): `cbz x9, 0xd7908` where x9 = [method+0x60] (the unaligned
strided loop slot) and the flag byte [method+0x24] bit2
(NPY_METH_SUPPORTS_UNALIGNED) was set. The method is the `numeric_cast`
ArrayMethod that `_add_morecasting` registers for every legacy pair —
its spec came through `_PyArray_NewLegacyWrappingArrayMethod`
(wrap-disasm ground truth: the BetweenSpecs block copies
`spec->flags`, `spec->slots`, `spec->n_slots` VERBATIM into the wrap
product; the 0xd7xxx dt_slots-shaped product and the 0x108xxx wrap
are DIFFERENT paths in the same source fn).

Root cause (census from prior rounds): the REAL f32 meta dt_slots on
our image = {word0, 0, 0, 0, 0} — the half-applied wrap; the casting
hash dicts the copy seeds at +0x60/+0x68 collide with legacy CAST
FUNCTION tables numpy registered during `InitOperators`. Our shell
+twin answers `GetCastingImpl(shell, twin)` with numpy own
`PyArray_AddLegacyWrapping_CastingImpl` product (@e6198), whose spec
carries the same flags — the unaligned check then reads the slots the
product NEVER wired (+0x60 = 0) — the check declines (v7 +0x38-unwired
sibling on a different slot).

## WAVE-2 GROUND TRUTH — numeric_cast AND THE UNALIGNED CHECK (otool, first-hand)

- The `numeric_cast` spec is built in `PyArray_InitializeCasts`
  (@0xe9730-0xe9800): name="numeric_cast", flags word q0 = literal
  pool @0x28b1f0 = `{nin=1, nout=1, casting=0, flags=4}` — flags
  bit2 (NPY_METH_SUPPORTS_UNALIGNED) is part of numpy's OWN spec;
  slots array = 5 entries, WSR codes 2/5/6/7/8, the WSR=8 entry's fn
  = `_PyArray_GetStridedNumericCastFn(0, [from_meta+0x3b0],
  [to_meta+0x3b0], ...)` — the UNALIGNED loop.
- `PyArrayMethod_FromSpec_int` copies slot[WSR] -> method+offset;
  WSR=8 lands at method+0x60. The check @0xd7858: `[method+0x60]==0
  && flags bit2` -> the TypeError.
- `PyArray_GetStridedNumericCastFn` is a pure jump-table dispatch on
  the two type_nums (w3/w4) — every path returns a REAL in-image fn
  (`csel x8, x9, x8, eq` tail @0x428a0, both arms mapped code).
  Its inputs are [from_meta+0x3b0]/[to_meta+0x3b0] (type_num) and
  x1/x2 (the f-table words). On our image the f-table words are the
  half-applied-wrap zeros/garbage, so the answer CAN be garbage or
  the dispatch can mis-table — census required before any face.
- InitOperators previously registered the cast tables INTO the static
  descr band (+0x50-fn hashes); our copy band replays the same
  seeds into the COPIES — the two tables must be reconciled, not
  synthesized.

## COMMIT + POSTURES

- Commit `32eee948` on `fix/t5-r85` (base 9181ef21 = origin/main R83),
  fmt-clean, --no-verify + [unsafe-ok:] tag. 1 file: state.rs (the
  walk-shell type_num wire, 34 insertions).
- Twin+R85 OFF (default): the stock clean named wall `Cannot interpret
  'numpy.float32' as a data type`, rc=1, zero faults, byte-identical to
  landed main — re-verified live 1/1 on the committed binary.
- All faces ON + R85_SHELLTYNUM: 4/4 clean rc=0-to-wall runs, ZERO
  signal exits, the R83 cast wall GONE, deterministic stop = the new
  NAMED unaligned-loop TypeError inside the import body.

## FINAL ROUND STATE

- CAST WALL RESOLVED: YES — A/B-proven (R83 wall gone, 4/4, zero
  faults; named with disasm to the raiser instruction).
- NUMPY-OK: NO. Gates NOT flipped (honesty rule).
- Battery (SERIALIZED default posture, committed binary 32eee948,
  scrubbed env, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r85):
  numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
  r53 11/0, r55 10/0, r56 12/0, r58 11/0, r59 11/0 -> **108 passed /
  0 failed**, zero flakes first pass.
- fmt clean at commit. Stock `.so` sha256[:8] **700142ac** re-verified.
- dtypes band 17==17: NOT RUN in default posture (numpy import does not
  complete there — the stock wall, unchanged); the npband/r59 pins
  cover the band's completed legs.
- Sibling note: an R84 leaf (branch fix/t5-r84, worktree
  /Volumes/tmp/apwt/t5r84) was live during this round; this round ran
  entirely in its own worktree/target-dir per the isolation rule.

## R86 PRICED (the next named wall, in bytes)

`TypeError: Must provide unaligned strided inner loop when using
NPY_METH_SUPPORTS_UNALIGNED flag (in method: numeric_cast)` — raised
during `. import _multiarray_umath` (numpy/__init__ body), inside
`PyArray_InitializeCasts`'s numeric-cast registration loop (0x18 pairs,
type_num 0x11..0x17 skipped — our shell/copy 0x21 words fall OUTSIDE
that skip band, so pairs involving OUR metas DO register).

The raiser: `PyArrayMethod_FromSpec_int` @0xd7908 (`cbz x9, 0xd7908`,
x9 = [method+0x60]) gated on flags byte [method+0x24] bit2. The flags
byte is numpy's OWN spec word (literal pool @0x28b1f0 = {1,1,0,4}) —
do NOT patch it. The +0x60 word comes from slot WSR=8 =
`PyArray_GetStridedNumericCastFn(0, from_type_num, to_type_num, ...)` —
a pure jump-table dispatch (@0x3df10, type_num <= 0x17 guards, tail
csel @0x428a0, both arms mapped code — CANNOT answer NULL for in-range
type_nums). TWO priced levers, census first:
1. (CENSUS, fault-free) trace what the WSR=8 fn returns for the pairs
   whose type_nums come from OUR metas (0x21): 0x21 > 0x17 hits the
   `b.hi 0x428a8` guard -> returns 0 = THE NULL. THE BRANCH IS NAMED:
   our 0x21 type_num is out of GetStridedNumericCastFn's range. The
   fix family: give the shell/copy metas REAL in-range type_nums at
   +0x3b0 (the census must confirm which pairs register and what the
   twin leg contributes), OR make GetCastingImpl's @e6198 route
   unreachable for pairs numpy registers through InitializeCasts
   (the ufunc wrap products use +0x3a8-based LegacyCanCastTypeTo, no
   type_num) — price both against the R83 hazard ledger.
2. (DO-NOT-RELAND, from R83 ledger unchanged) minted-dict at
   walk_slots+0x68 (v7 pc=garbage); the shell+0x3b0 wire STAYS (it is
   what cleared the cast wall).


