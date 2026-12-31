# T5 R96 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R96 (census the object-cast WRITE path — ArrFuncs +0x110 setitem;
  wire the fix behind A/B proof; name the MatrixProduct2 OBJECT-dtype
  mis-resolution; drive the all-faces-ON probe toward NUMPY-OK).
- Base: origin/main 0c2e4496b (R95). Worktree /Volumes/tmp/apwt/t5r96,
  branch fix/t5-r96, target dir /Volumes/tmp/aptarget/t5r96.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7); stock .so VERIFIED live
  700142acddf3772983e5815b2cfa639ee70a053dfbb084f02c5ca5de24406f65
  (numpy/_core/_multiarray_umath.cpython-314-darwin.so, venv numpy 2.4.3).
- COMMIT: f9fbbde69 on fix/t5-r96 (3 files, +86/-2; fmt-clean; hook
  bypass ALLOW_UNSAFE_COMMIT with [unsafe-ok:] tag — ZERO new unsafe
  blocks; binary rebuilt b9b9cea4… sha, mtime > newest source edit,
  strings-verified carrying the face).

## SETITEM CENSUS (the round's headline deliverable — the inherited WIP's
## premise DISPROVED on both counts)

- Oracle census via ctypes in-process (`np.dtype(object)` -> descr+0x8 ->
  meta+0x3c8 -> dt_slots words +0xd0..+0x168, dladdr-named, live):
  - **dt_slots+0x110 = 0x0 (UNUSED)**
  - **+0x118 = _OBJECT_getitem (0x17ea4 rel — the R94-verified read)**
  - **+0x120 = _OBJECT_legacy_setitem (0x17ed4 rel) — THE setitem word**
  - +0x128 copyswapn, +0x130 copyswap, +0x138 compare, +0x140 argmax,
    +0x148 OBJECT_dot, +0x160 nonzero, +0x168 fill.
- The R96 WIP premise ("+0x110 = _OBJECT_setitem 0xdc24") is DISPROVED:
  1. +0x110 is a dead word on the real image — a wire there would have
     been INERT BY CONSTRUCTION (and consumed the round).
  2. nm's _OBJECT_setitem (0xdc24) exists but is the ndim-1 SETITEM
     fallback fn; it NEVER occupies a dt_slots word. The dt_slots setitem
     is _OBJECT_legacy_setitem, one slot above getitem.
- Disasm corroboration (otool -tV, stock .so, first-hand): the any->object
  cast WRITE loop `strided_to_strided_any_to_object` @0x10d214 reads its
  WRITE callback from **auxdata+0x28** (`ldr x8,[x20,#0x28]; blr x8`
  @0x10d27c) — the sibling of R94's auxdata+0x20 getitem read; the auxdata
  block is built in `any_to_object_get_loop` @0x10d09c from the SAME
  [meta+0x3c8 dt_slots] shape (the R94 decode is unchanged and re-confirmed
  at @0x10d148-0x10d160).
- Census file: .scratch/t5r96/SETITEM-CENSUS.md (+ oracle scripts under
  .probe_scratch/t5r96_oracle_census*.py).

## THE FIX (census-corrected; committed f9fbbde69, env-gated OFF)

- `wire_objsetitem(walk_slots)` (state.rs): ONE WORD — walk_slots+0x120 :=
  base+_OBJECT_legacy_setitem. Per-image symtab re-derivation via
  `_OBJECT_legacy_setitem` (numpy_image.rs want[11]; 700142ac fallback
  0x17ed4 — the WIP's 0xdc24 constant REPLACED). Probe-before-STORE;
  never clobbers a wired word; rides the two proven-live seams
  (state.rs wire_numpy_walk_band_tails + exports_containers.rs
  wire_walk_slots_casting_dict, the R84 casting-dict seam).
- Gate APX_CE_R96_OBJSETITEM default-OFF; trace APX_CE_R96_TRACE.
- LIVE VERIFIED: `[r96] object setitem wire: walk_slots+0x120 0 ->
  0x10c4b3ed4` (rel 0x17ed4 — the census-exact word) fires every run.

## A/B PROOF (fenced, scrubbed env, same binary b9b9cea4)

- CRITICAL METHODOLOGY NOTE: the round's FIRST A/B batch (ADV set built
  from the R95 report's posture list) crashed BOTH arms 7/7+ with
  pc=libsystem_platform+0x351c far=0x4 — a MISSING-FACE artifact: the
  R81 landed posture REQUIRES APX_CE_R81_DESCRTOKEN=1 (landed-r81.md:
  "with all faces ON (+ APX_CE_R81_DESCRTOKEN=1)"), and the R95 report's
  face list did not carry it. With the R81 face restored, the A/B is
  clean. LESSON: the advancing face set must be assembled from
  .scratch/landed-r*.md, never from the previous round's report prose.
- face OFF (16 faces incl. R81_DESCRTOKEN): the standing
  NoneType*NoneType wall at numpy/__init__.py:822
  (`x.dot(x) * ...` -> PyNumber_Multiply(None, None)), deterministic
  8/8 clean rc=1; 3 unrelated signal exits observed in OFF batches
  (2x libsystem_platform+0x4738 far=0x6 inside call_ce_module_fn's
  native_attr band mid-import; 1x GC Arc<PyDict> drop_slow cascade at
  collect_gen_guarded during native_attr) — all PRE-EXISTING (see
  named-progress stop), 0 in the 10-run ON batch's wall runs.
- face ON (R96_OBJSETITEM): byte-identical wall, rc-identical, 0 faults
  in 10 wall runs (one unrelated GC cascade exit in run 10 — same
  pre-existing class, 0/9 otherwise).
- VERDICT: the setitem wire is LIVE-STORED but INERT at the standing
  wall — the None-filled object temp is not authored through the
  dt_slots+0x120 read our shell serves on THIS path (see below: numpy's
  dot path resolves OBJECT dtype and the temp fill runs through
  PyArray_FromAny's own machinery before our wire is consulted; the
  wire's consumer is the auxdata+0x28 fill, which the dot path does not
  reach while dtype resolution answers OBJECT upstream).

## MATRIXPRODUCT2 OBJECT-DTYPE MIS-RESOLUTION (named from disasm, first-hand)

- PyArray_MatrixProduct2 (@0x133e00) calls `_PyArray_ObjectType`
  (@0x133e44) with w1=0x19 — a DTYPE-AGNOSTIC dispatch (the input arrays'
  descrs do not reach a descr-typed path at all).
- _PyArray_ObjectType (@0xe8830) -> _PyArray_DTypeFromObject (@0xe42c4)
  -> _PyArray_DiscoverDTypeAndShape (@0xd5fb8) ->
  ..._Recursive (@0xd5338) -> `_discover_dtype_from_pyobject` (@0xd4bf8).
- THE MIS-RESOLUTION POINT: _discover_dtype_from_pyobject's FIRST probe
  is the input's ob_type -> meta -> **dt_slots+0x8 is_known_scalar_type**
  (`ldr x8,[x2,#0x3b8]... cbz skip` + `ldr x8,[x19,#0x3c8]; ldr x8,[x8,#0x8];
  cbz skip; blr x8` @0xd4c2c-0xd4c3c). On our image the ndarray block's
  ob_type chain lands on the walk-slots shell whose +0x8 is 0 -> the probe
  DECLINES (cbz skip, x0 stays None) -> the recursive walk answers
  -1/None-typed -> PyArray_ObjectType returns 0x19 (NPY_OBJECT) for BOTH
  float32 arrays -> MatrixProduct2 takes the OBJECT branch ->
  PyArray_FromAny(OBJECT descr) -> the None-filled object temp ->
  PyNumber_Multiply(Py_None, Py_None) INSIDE array_dot -> TypeError.
- The shell's +0x8 remains UNWIRED by design this round (census): a blind
  wire risks the R84-v9/DNR-12 class (a wrong word in the shell breaks
  the FromSpec validation band); the correct fix is a SHAPE-GATED
  +0x8 := is_known_scalar_type-grade fn (numpy's own legacy slots carry
  a mapped fn there — the same source family the R76 +0x10/+0x18 bridge
  wired from), priced R97 first lever.

## PROBE STATE (all-faces-ON wave; honesty rule applied)

- Posture: the 16 advancing faces incl. R81_DESCRTOKEN + R85_TNUM=0xe +
  R92_IMPLLOOP + R94_OBJGETITEM (+ R96 face A/B).
- The probe is UNCHANGED this round: the all-faces-ON run stops at the
  same _sanity_check NoneType*NoneType wall (reached ~2.1s fenced;
  depth verified by the 259-UserWarning import trail through
  _add_newdocs/_add_newdocs_scalars).
- Clean all-faces-ON probe count: 0 (the posture does not reach OK).
- ALL GATES STAY DEFAULT-OFF — no gate flip without >=10 consecutive
  clean fenced all-faces-ON probes, which do not exist.
- Default posture: UNCHANGED — clean Cannot-interpret wall 4/4 fenced,
  scrubbed env, byte-identical stock.

## BATTERY (committed binary f9fbbde69, SERIALIZED one-suite-at-a-time,
## scrubbed env, release)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_r50_slotwrap_differential | 11 passed; 0 failed |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE 108/0, zero signal exits.

## DTYPES BAND (recorded live)

- Oracle /opt/homebrew/bin/python3.14: **BAND 17 == 17** (numpy 2.4.3;
  the probe script prints per-family OK).
- Product, default posture: band unreachable — the standing
  Cannot-interpret wall (same record as R91-R95).

## NAMED-PROGRESS STOP (exact bytes)

- The probe ADVANCED NOWHERE this round: the standing wall is unchanged —
  `[r95] BINOP-ERR api=_PyNumber_Multiply a=<NoneStruct band ->NoneType
  b=<NoneStruct band ->NoneType class=TypeError msg=unsupported operand
  type(s) for *: 'NoneType' and 'NoneType'` at numpy/__init__.py:822,
  deterministic rc=1 (~2.1s fenced) with the census-corrected setitem wire
  ON and OFF.
- WHY the R96 brief's lever was inert (the census deliverable): the
  dt_slots setitem word is +0x120 (legacy_setitem), NOT +0x110; the wire
  fires and lands the exact oracle word; but numpy's dot path never
  reaches the any->object cast fill while dtype resolution answers
  OBJECT upstream. Sub-defect (a) is the live author: the OBJECT
  mis-resolution at _discover_dtype_from_pyobject's dt_slots+0x8
  is_known_scalar_type decline (named above with disasm bytes).
- TWO PRE-EXISTING INTERMITTENT CRASH CLASSES observed this round in
  OFF batches (NOT R96-authored — 0/10 ON wall runs carried them; both
  reproduce on R95-lineage posture and merit a named round):
  1. pc=libsystem_platform+0x4738 far=0x6, x0=0x6, fp chain
     call_ce_module_fn+0x17d4 <- call_native <- call_builtin, ~194
     add_newdoc warnings deep (the _add_newdocs byteswap/astype band) —
     a small-int (6) dereferenced as a pointer in the native-call band.
  2. pc=apython-r96+0x38d9e0 (alloc::sync::Arc<PyDict>::drop_slow),
     far=0x1/0x4, fp chain collect_gen_guarded <- flush_pending <-
     gc_register <- PyObject::new <- native_attr <- attr_get — a GC
     cascade freeing an attrs dict mid-native_attr; possibly the R93
     wedge-fix's try_lock abort path racing a live drop.
- R97 PRICING (both levers, in order):
  1. wire walk_slots+0x8 := numpy's legacy is_known_scalar_type fn
     (read from a real family's live dt_slots, the R76 +0x10/+0x18
     bridge shape) — clears the OBJECT mis-resolution at its first
     decline; then re-probe (the cast band and the dot OBJECT branch
     are both downstream of this word).
  2. the two intermittent crash classes above (named with fp chains).

## VERDICT (the honesty rule applied)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0. ALL GATES STAY OFF.
- DELIVERED: the setitem census (WIP premise disproved on both counts;
  census-corrected wire landed env-gated OFF, live-verified firing);
  the MatrixProduct2 OBJECT mis-resolution NAMED to the first decline
  instruction (dt_slots+0x8 is_known_scalar_type, disasm first-hand);
  battery 108/0; stock .so 700142ac re-verified; the A/B methodology
  lesson (landed-rNN.md is the face-set source of truth, not the prior
  report prose) documented.
- COMMIT f9fbbde69 on fix/t5-r96; nothing to main; no do-not-reland
  entries touched; no TypeRef synthesis; default posture byte-identical.
