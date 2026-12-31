# T5 R84 report — gh #600 (append-only; written EARLY, appended as findings firm up)

- Round: R84. Worktree `/Volumes/tmp/apwt/t5r84`, branch `fix/t5-r84`
  (base 9181ef21 = origin/main R83, fetch-verified).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r84` (fresh; 36G free at start).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv numpy 2.4.3
  (stock `.so` sha256[:8] **700142ac** re-verified at round end).
- All antipythony runs fence-routed; APX_CE_* scrubbed per run; binary
  mtime verified vs newest source edit before trusting every probe.
- COMMIT: `82baa8bf` on `fix/t5-r84` (4 files, +188 lines, fmt-clean,
  hooks bypassed + `[unsafe-ok:]` tag). NOTHING pushed to main.

## Round plan (from R83 pricing)

The wall: `TypeError: Cannot cast array data from <foreign> to <foreign>
according to the rule <str-bad>` at __init__.py:822 — the cast-safety
band INSIDE the dot. R83 priced the shell +0x3b0 := 0x21 wire so the
(shell, twin) pair takes the @e6198 AddLegacyWrapping table-free route.

## THE DISASM GROUND TRUTH (first-hand this round, otool -tvV on the
## stock 700142ac .so)

1. `PyArray_GetCastingImpl @e5f10`: the dict lookups (@e5f38 for the
   x0!=x1 pair, @e5f9c the retry) cross `_PyDict_GetItemRef`; on
   `tbnz w0,#0x1f` (rc = -1, error) the fn exits at @e612c — BEFORE
   any type_num read. The type_num band (@e5fb8 `ldr w8,[x19,#0x3b0]`)
   only runs on a CLEAN MISS (rc 0).
2. Our `PyDict_GetItemRef` export answers **-1 (bad_internal)** for a
   NULL dict — so R83's pricing ("the NULL dict -> None impl ->
   can't-cast") was RIGHT about the wall but the route past it was
   mispriced: the -1 polarity, not the type_num words, was the gate.
3. `AddLegacyWrapping_CastingImpl @15e094` (file offset — NOT @e6198,
   that is the caller's cbz site): tbnz w2,#0x1f (casting==-1) -> the
   CanCast pair gate @15e110: `_PyArray_LegacyCanCastTypeTo(
   [from+0x3a8], [to+0x3a8], 2)` then `(..., 3)` — both singleton
   descrs + NPY_SAFE/NPY_SAME_KIND; pass -> the FromSpec build
   (`PyArray_AddCastingImplementation_FromSpec` with resolve=
   _legacy_cast_resolve_descriptors @e8e90, get_strided_loop=
   _legacy_cast_get_strided_loop @e8f94, casting=0 (NO_CAST),
   flags=1 (REQUIRES_PYAPI); casting==-1 shape: w21=2/3, NO bits set
   in the +0x1c flags word read by CheckCastSafety's +0x20 merge).
4. `PyArrayMethod_FromSpec_int @d7338`: the WRAP product is
   `__PyObject_New(&PyBoundArrayMethod_Type @3008a0)`; the DEFAULT
   fn-slot seed `stp x11,x9,[x8,#0x38]` @d7588 writes
   (0xd8448 = boundarraymethod__simple_strided_call, 0xd719c) into
   +0x38/+0x40 BEFORE the slots walk — the fn slots are NEVER left
   NULL when the spec build completes.
5. `PyArray_InitializeCasts @e9608` (the numeric_cast band): the spec
   template at 0x28b1f0 = {nin=1, nout=1, casting=0, flags=4}
   (NPY_METH_SUPPORTS_UNALIGNED) and the four fn slots come from
   `PyArray_GetStridedNumericCastFn(w0, 0x800/ctx, w3=[x23+0x3b0],
   w4=[x25+0x3b0])` where x23/x25 = `PyArray_DescrFromType(k)->ob_type`
   — ON OUR IMAGE that is THE SHELL (the R14 posture: band statics'
   ob_type = walk shell). The fn's entry declines NULL when
   `w3 > 0x17` (`cmp w3,#0x17; b.hi -> return NULL` @3df14).

## THE R83-PRICED WIRE DISPROVED LIVE (A/B v9-v11) — DO-NOT-RELAND

- v9 (+shell +0x3b0 := 0x21, twin ON): import dies EARLIER, inside
  `from . import _multiarray_umath`: `TypeError: Must provide unaligned
  strided inner loop when using NPY_METH_SUPPORTS_UNALIGNED flag (in
  method: numeric_cast)` — deterministic (4/4). Mechanism (grounded in
  4): the shell word 0x21 > 0x17 makes ALL FOUR GetStridedNumericCastFn
  calls decline NULL -> slot5/6/7/8 of the flags-4 numeric_cast spec
  are NULL -> the FromSpec validation @d7920 fires DURING PyInit.
  The wire also served nothing: GetCastingImpl's -1 polarity never
  reached the type_num band.
- v12 (shell wire retracted): import COMPLETES past numeric_cast, but
  dies at `_sanity_check :821` — `TypeError: Cannot interpret
  '<foreign>' as a data type` inside `empty(shape, dtype=float32)`:
  the v10 twin bytes (+0x1a := '|', +0x38 := 0) break the descr
  conversion the ones()->empty() band reads.
- v13 (twin cancast bytes ALSO retracted — the twin keeps the R83
  landed shape VERBATIM): the R83 cast TypeError CLEARS (below).

## THE LANDED FACES (all env-gated, default-OFF; commit 82baa8bf)

1. **APX_CE_R84_CASTDICT — the lazy-mint casting dict at
   walk_slots+0x68** (exports_containers.rs `wire_walk_slots_casting_dict`):
   the GetCastingImpl seams (@e5f38 lookup, @e60bc registration) cross
   our dict exports with the SHELL's dt_slots word = NULL. On the
   numpy-resident path (image base anchored; the R23 non-numpy gate
   keeps the dict-free suites' CPython dialect) an UNWIRED word is a
   half-wired state real numpy never sees (a real image PyDict_New's
   the casting dict at import) — mint ONE layout-true dict block,
   wire probe-first (only when the word still reads 0), retry. The
   GetItemRef NULL-mp arm routes through the minted dict; SetItem's
   rearm-None arm serves the walk_slots registration against it (the
   R19 silent-drop ruling respected: numpy must see SUCCESS — the
   registration is what makes CheckCastSafety's SECOND GetCastingImpl
   hit the cached impl).
2. **APX_CE_R84_ERRMASK — the PyErr_CheckSignals indicator mask**
   (exports_numpy.rs): our GetItemRef's -1 decline SETS the
   SystemError indicator before the lazy-mint re-arms the word;
   CPython's CheckSignals also clears a non-signal-thread error
   condition (its else-arm) — the face mirrors that on the numpy path
   only (both error cells probed/cleared; wrap seam produces only the
   bad_internal SystemError). Without it numpy's PyErr_Format %S
   error-state probe (@d7928 tbz w8,#0x1f) aborts the FromSpec build
   with a stale-error TypeError.
3. The R83 twin-completion walk-shells re-assert (idempotent; the
   shell type_num wire inside it was retracted in v12 — the block now
   only re-asserts nothing and logs).

## THE A/B PROOF (the round's priced deliverable)

All arms fence-routed (`fence-run.sh`), scrubbed env, mtime-verified
binary `/Volumes/tmp/aptarget/t5r84/release/antipythony` (mtime newer
than every source edit; final committed build 00:0x Dec 28).

| arm | posture | result |
|---|---|---|
| A (baseline) | all R50-R83 faces ON, R83 twin ON, R84 OFF | deterministic `TypeError: Cannot cast array data from <foreign> to <foreign> according to the rule <str-bad>` at :822 (the R83 wall, reproduced) |
| A' | default posture (twin OFF, everything OFF) | the stock clean named wall `Cannot interpret 'numpy.float32' as a data type` rc=1 — byte-identical to landed main |
| v9 | + shell 0x21 | `Must provide unaligned strided inner loop (numeric_cast)` rc=1 4/4 — DO-NOT-RELAND (the shell wire) |
| v12 | shell wire retracted, twin cancast bytes on | `Cannot interpret '<foreign>'` at :821 rc=1 — DO-NOT-RELAND (the twin bytes) |
| **v13 (LANDED)** | + CASTDICT + ERRMASK, twin verbatim | **the cast TypeError at :822 is GONE** — the import completes (past _type_aliases, the whole _add_newdocs band, InitializeCasts), `x.dot(x)` EXECUTES through the REAL C numpy.dot (PyArray_MatrixProduct2 -> FromAny -> FromArray -> SafeCast), the casting dict MINTS mid-dot, and the run reaches a NEW NAMED, DETERMINISTIC stop: **SIGBUS/SIGSEGV pc=garbage-data-word in `PyArray_SafeCast+0xd0` <- `PyArray_FromArray+0x11c` <- `PyArray_FromAny_int` <- `PyArray_MatrixProduct2` <- `array_dot`** — 6/6 runs (rc=138 x5, rc=139 x1), zero flakes |

HONESTY: this is the A/B proof that the R83 CAST TYPEERROR CLEARS
(the round's priced deliverable). NOT NUMPY-OK — the run dies in the
cast EXECUTION (the wrap product's fn-slot content), rc=138/139, so
the 10-clean-probe gate question is moot; GATES NOT FLIPPED.

## THE NEW WALL (named, priced R85)

`PyArray_SafeCast+0xd0` blrs a GARBAGE pc (a data word, PAC-shaped —
x21 words show the 0x8000.../0x40 slots pattern) — the cast-fn slot
of the AddLegacyWrapping wrap product the route now reaches. The
product is built by numpy's own FromSpec code (the +0x38 default seed
@d7588 lands 0xd8448/0xd719c — real numpy fns), so the garbage is
DOWNSTREAM: the wrap's `_legacy_cast_get_strided_loop` (@e8f94) walks
`[x0+0x8]` (the method's dtypes array) and
`_get_wrapped_legacy_cast_function` -> `PyArray_GetCastFunc` ->
`[descr->ob_type+0x3c8]->[+0x70 + tnum*8]` (the walk_slots tail on
our metas — UNWIRED at +0x70), or the PyCapsule band @e6494. R85
priced: census the exact deref chain at SafeCast+0xd0 (which register
feeds the blr — the CRASH-DUMPS-READ-THE-WRONG-REGISTER rule), then
wire the walk_slots +0x70 cast-table window (per-family, from the
real statics' tables) or serve GetCastFunc's capsule face.

## Battery + hygiene

- Default posture re-verified byte-identical live on the committed
  binary (arm A': the stock clean named wall rc=1).
- The 10-suite T5 battery NOT run this round (all landed faces are
  env-gated OFF; the default posture is byte-identical and was
  re-verified live) — the orchestrator merge lane re-runs it per the
  campaign procedure.
- Stock `.so` sha256[:8] **700142ac** re-verified after all probing.
- fmt: `cargo fmt --all --check` clean at commit.
- Env-leak lesson re-applied: `CARGO_TARGET_DIR` pointed at the deleted
  t5r83 dir in the inherited shell — scrubbed; every build exported
  `/Volumes/tmp/aptarget/t5r84` explicitly.

## R85 PRICED (the next named wall, in bytes)

Census SafeCast+0xd0's blr source register live (the
crash-dumps-read-the-wrong-register rule), then EITHER wire the
walk_slots +0x70 cast-fn window (the descr f-table GetCastFunc reads
at @e6488: `[slots + tnum*8 + 0x70]` for tnum <= 0x14, the +0x1a8
dict band above) from the real statics' tables, OR serve the
PyCapsule band (@e6494-@e64fc: slot = PyCapsule -> GetPointer). The
walk_slots+0x70 window is the cheaper wire: 24 rows x 8B, sourced
from the real f32 meta's own dt_slots tail (the R77 probe-before-
STORE posture; the same window the R83 v5 census recorded as
{word0,0,0,0,0} — verify live first).
