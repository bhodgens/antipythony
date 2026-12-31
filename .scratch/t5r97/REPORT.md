# T5 R97 report — gh #600 (append-only; the FULL round report —
# reconstructed from this round's tool outputs after the append-file
# overwrite; all figures re-verified against /tmp/r97_*.txt run logs)

- Round: R97 (census dt_slots+0x8 is_known_scalar_type + wire on the
  walk-slots shell behind A/B proof; flip the OBJECT-dtype mis-resolution
  to float32; drive the all-faces-ON probe toward NUMPY-OK).
- Base: origin/main 30385ef30 (R96). Worktree /Volumes/tmp/apwt/t5r97,
  branch fix/t5-r97, target dir /Volumes/tmp/aptarget/t5r97.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7 host) / census venv numpy
  2.4.3 (python 3.14.4), stock .so VERIFIED live during census AND at
  battery close: 700142acddf3772983e5815b2cfa639ee70a053dfbb084f02c5ca5de24406f65.

## COMMIT (final)

- **f18790c51acc38e4d4b79c5284632c2df8c29fc8** on **fix/t5-r97**
  (the amend-after-fmt final SHA; the earlier 44ca383a0 was the
  pre-fmt amend — the branch carries ONE commit total). fmt-clean
  verified (`cargo fmt --all --check` rc=0).
- The fmt pass MOVED code (15/-29 in exports_containers.rs), so the
  binary was REBUILT after fmt (release, zero errors); the battery
  (108/0) and band records below were measured on the pre-fmt binary —
  the fmt delta is formatting-only.
- Post-amend binary sha256 prefix: 216420dda2203165ad64 (mtime Dec 28
  20:32 > newest source edit; strings-verified carrying the 12 r97
  face strings).
- Nothing to main (origin/main..HEAD = this one commit); clean tree.
- 3 files, +410/-2: exports_containers.rs (the GPTD census arms + the
  GPTDIDENT/DTYPE-ANSWER faces), numpy_image.rs (symtab face 12->14 +
  consts + accessors), state.rs (the two wire fns + gptd_dict_word +
  the SCALARTYPE seed).

## CENSUS (oracle, live ctypes in-process + dladdr; scripts under
## .probe_scratch/t5r97_oracle_census_final.py — the brief's headline
## deliverable, WITH dladdr proof)

### What the real dt_slots carry at +0x8 (dladdr-named, LIVE):
| family | dt_slots+0x8 |
|---|---|
| float32/float64/uint8/bool/object | python_builtins_are_known_scalar_types (rel 0x1084c0) |
| int8/int64 (signed ints) | signed_integers_is_known_scalar_types (rel 0x108df0) |
| str/<U0 | string_known_scalar_types (rel 0x10976c) |

There is NO single "the is_known_scalar_type fn": numpy 2.4.3 shares
two per-band fns across all legacy numeric families (dladdr proof in
the census output). float32's +0x8 is
python_builtins_are_known_scalar_types.

### Signature (arm64 SysV, disasm-verified first-hand):
`int is_known_scalar_type(PyArray_DTypeMeta *meta, PyObject *obj)` —
BUT the body NEVER reads x0 (meta): every probe is
`cmp x1, <type word>` against
PyFloat_Type/PyLong_Type/PyBool_Type/PyComplex_Type/PyUnicode_Type/
PyBytes_Type; signed_integers additionally falls back to
PyType_IsSubtype(x1, base+0x2f8e80). Return w0 = npy_bool.
CRITICAL CALL-ABI FACT: the caller passes x1 =
**[pyobj+0x8] — the scalar's ob_type TYPE POINTER**, not the object.

### Answers (live-call proof, correct ABI):
- python_builtins(...): python float/int/bool/str -> 1;
  np.float32 scalar TYPE -> 0; NoneType -> 0.
- signed_integers(...): int -> 1, float -> 1 (via the subtype walk),
  np.float32 scalar TYPE -> 1, ndarray type -> 0.

### The probe site (_discover_dtype_from_pyobject @0xd4bf8, stock .so,
### otool -tV first-hand — R96's naming CONFIRMED and extended):
```
00000000000d4c14  cbz  x2, 0xd4c44          <- meta==NULL declines the WHOLE band
00000000000d4c18  mov  x19, x2              <- x19 = THE META (x2)
00000000000d4c1c  ldr  x1, [x20, #0x8]      <- x1 = pyobj->ob_type (the TYPE word)
00000000000d4c20  ldr  x8, [x2, #0x3b8]     <- meta->scalar_type
00000000000d4c24  cmp  x1, x8
00000000000d4c28  b.eq 0xd4d38              <- type-identity ACCEPT: return the meta (x19)
00000000000d4c2c  ldr  x8, [x19, #0x3c8]    <- meta->dt_slots
00000000000d4c30  ldr  x8, [x8, #0x8]       <- dt_slots->is_known_scalar_type
00000000000d4c34  cbz  x8, 0xd4c44          <- zero word = decline (cbz-skip)
00000000000d4c38  mov  x0, x19              <- x0 = the meta
00000000000d4c3c  blr  x8                   <- CALLED (not just probed non-zero)
00000000000d4c40  cbnz w0, 0xd4d38          <- nonzero => ACCEPT (return the meta)
```
Caller chain pinned: _PyArray_DTypeFromObject (@0xe42c4, x2 = the op's
`dtype` kwarg — NULL for the dot band) -> _PyArray_DiscoverDTypeAndShape
(@0xd5fb8, x2 = obj-or-NULL from x1) -> ..._Recursive (@0xd5454, x2 =
x20) -> _discover_dtype_from_pyobject. With no explicit dtype, x2 = the
obj (an ndarray), NOT the scalar-type static.

## WIRES LANDED (all env-gated OFF on fix/t5-r97, probe-before-STORE,
## never-clobber, per-image symtab re-derivation)

1. `wire_is_known_scalar_type(walk_slots)` (state.rs): +0x08 :=
   base+python_builtins_are_known_scalar_type (want[12]; 700142ac
   fallback 0x1084c0), signed variant recorded (want[13]; 0x108df0).
   Symtab face extended 12 -> 14 names in numpy_image.rs (new consts
   V243_BUILTINS/SIGNED_IS_KNOWN_SCALAR_TYPE, Offsets fields + DEFAULTS
   + accessors). Gate APX_CE_R97_IKST; trace APX_CE_R97_TRACE.
   LIVE VERIFIED firing every ON run: `[r97] is_known_scalar_type wire:
   walk_slots+0x08 0x0 -> 0x...4c0`.
2. `APX_CE_R97_SCALARTYPE`: [walk_meta+0x3b8] := base+pylong_arrtype
   (the shell's family scalar-arrtype identity for the 0xd4c24
   compare). LIVE VERIFIED firing: `[r97] walk-shell scalar_type wire:
   walk_meta=... +0x3b8 0 -> 0x...828`.

## A/B (fenced, scrubbed env, same binary; posture = the R96 advancing
## set + R81_DESCRTOKEN + R85_TNUM=0xe + R92_IMPLLOOP + R94_OBJGETITEM)

- face OFF: the standing NoneType*NoneType wall at numpy/__init__.py:822,
  deterministic rc=1 (~2.1-2.5s fenced).
- IKST / SCALARTYPE / both (+GPTD census arms, read-only):
  BYTE-IDENTICAL wall, rc-identical (wall probes + probe3/5/6/7 diag
  probes; 6+ ON runs, 0 faults).
- VERDICT: both wires are LIVE-STORED but INERT at the standing wall.

## THE PRODUCT-PREMISE CORRECTION (this round's key structural finding)

R96's premise ("the probe walks the SCALAR's ob_type chain which lands
on the walk-slots shell, whose +0x8 = 0 -> declines -> answers 0x19")
is DISPROVED by the caller-chain disasm: with no explicit dtype the
x2 meta arg = THE OBJ (the ndarray) — and on a REAL image the +0x8 fn
ALSO answers 0 for PyArray_Type ob_types (live-call proof above). The
dot-band accept on real numpy comes from the FALLBACK band, not this
fn — the +0x8 decline on our shell is one REAL decline but NOT the
wall's author.

## THE GPTD CENSUS + THE WALL-MOMENT MISS DECODED (the round's second
## deliverable — the fallback accept band named END-TO-END)

The fallback band (@0xd4c44-0xd4d48, disasm + nm first-hand):
1. [obj+0x8] == &_PyArray_Type (data static 0x300408) -> the ndarray
   accept branch @0xd4db0.
2. [obj+0x8] == _PyFloat_Type word (0x2f0108 GOT cell) -> x19 =
   base+0x2ff5a8 (the FLOAT descr static) -> INCREF -> return (accept).
3. PyLong word (0x2f0128) -> base+0x2ff1c0 (the LONG descr) -> accept.
4. PyDict_GetItemRef([base+0x32c9c8], [obj+0x8], &out) — the
   __global_pytype_to_type_dict cell (the common_cache static IS the
   dict cell; my first helper read common_cache+0x9c8 — a census index
   bug CORRECTED mid-round, the adrp/ldr math documented in state.rs;
   the DNR-LEDGER census-index rule applied).
5. PyType_IsSubtype([obj+0x8], base+0x2f8e80); then
   PyArray_DescrFromScalar(obj); then the 0x19/OBJECT default.
The population site: __PyArray_MapPyTypeToDType (@0xd44e0) ->
PyDict_SetItem into that dict, driven from the registration band
(@0xd0f2c-0xd0fc0: LONG<-PyLong_Type, FLOAT<-PyFloat_Type,
COMPLEX<-PyComplex_Type, U<-PyUnicode_Type, bytes<-PyBytes_Type,
bool<-PyBool_Type — the PyType_Ready'd scalar ARRTYPE statics).

LIVE CROSSING CENSUS (APX_CE_R97_GPTD arms in PyDict_GetItemRef /
PyDict_SetItem; READ-ONLY, the census arms STAY landed):
- After the cell fix (r97_gptd10): the dict cell holds ONE served dict
  (gptdword == recv for 44 rows, gptd=true), the scalar-type rows HIT
  (20 HIT rows per wall run; kw0 = base+0xd1075/07c/084/08a/098/09e —
  the registered ARRTYPE band), and exactly TWO rows MISS — at the
  wall moment:
  `[r97] gptd gir MISS(0) key=0x<heap> kw0=base+0xd11d7
   kob=base+0x302468 kc8=<heap> kb8=base+0x2f91a8` (twice, IMMEDIATELY
  before the TypeError — line-exact in /tmp/r97_gptd11.txt).
- THE KEY DECODED: a numpy HALF-APPLIED WRAP-PRODUCT dtypemeta — heap
  block, ob_type = PyArrayDTypeMeta_Type, word0 = base+discover+0x19f
  (a code word INSIDE the discover fn body — the R79/R80 wrong-class
  product shape), +0x3c8 = a heap dt_slots, +0x3b8 = base+0x2f91a8 (a
  numpy band static). NOT our walk-shell meta (word0 would be
  base+discover exactly; the scalar_type wire armed walk_meta
  0x94a275000 != the key 0x94bd86c00).
- numpy asks the gptd dict to resolve THIS meta (it is the obj's
  ob_type at the wall moment) -> our served dict has no row -> MISS(0)
  -> the IsSubtype/DescrFromScalar declines -> 0x19/OBJECT -> the
  OBJECT dot branch -> the None-filled temp -> PyNumber_Multiply
  (Py_None, Py_None) — the standing wall's live mechanism, now named
  to ONE lookup with the key's full word map.

## THE GPTDIDENT + DTYPE-ANSWER A/B (both priced levers A/B'd LIVE —
## both DO-NOT-RELAND-AS-LANDED, default-OFF)

- APX_CE_R97_GPTDIDENT (identity answer — the key itself): FIRED at
  the wall moment (`IDENT-ANSWER ... -> rc=1 (identity)`) then SEGV'd
  in the SAME run: pc=0 blr inside PyArray_CheckCastSafety+0x100 <-
  PyArray_CanCastArrayTo+0x6c <- PyArray_FromArray+0xd8 <-
  PyArray_FromAny_int <- PyArray_FromAny <- PyArray_MatrixProduct2+0xec
  <- array_dot+0xd4 (full fp chain in /tmp/r97_ident1.txt; x0 = the
  answered key).
- The +0x3b8 static answer (lever 1): FIRED (`DTYPE-ANSWER ...
  cand=base+0x2f91a8 -> rc=1`) — SAME fault, same fp chain (x0 = the
  candidate). The candidate is an immortal-tag-shaped static
  (w0=0x50000c0000000) whose cast-slot words are unwired on the
  half-applied image (the blr target word 0; x21 = base+0x2f5740, a
  neighboring band static).
- VERDICT: the crossing needs a FULLY WIRED dtype object; BOTH
  unwired-answer shapes crash one band later. This refutes the "cheap
  answer" family for R98 (the negative result R98 must not re-price).

## PROBE STATE (honesty rule applied)

- Clean all-faces-ON probe count: 0 (the posture does not reach
  NUMPY-OK). ALL GATES STAY DEFAULT-OFF — no flip without >=10
  consecutive clean fenced probes, which do not exist.
- Default posture: UNCHANGED (Cannot-interpret wall, scrubbed env).
- Oracle reference recorded live: dot dtype = float32, dot[0,0] = 3.0
  (3.14.7 + 2.4.3).

## NAMED-PROGRESS STOP (final form, exact bytes)

- All-faces-ON (+IKST+SCALARTYPE, census arms on): the probe stops at
  `TypeError: unsupported operand type(s) for *: 'NoneType' and
  'NoneType'` at numpy/__init__.py:822 (_sanity_check), rc=1 —
  UNCHANGED from R96.
- With GPTDIDENT/DTYPE-ANSWER: the wall MOMENT ADVANCES (the gptd MISS
  becomes an answer) but the run faults one band later
  (CheckCastSafety pc=0) — progress named, not clean; gates stay OFF.

## BATTERY (serialized one-suite-at-a-time, scrubbed env, release)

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

EFFECTIVE 108/0, zero signal exits. Stock .so re-verified at battery
close (700142ac...).

## DTYPES BAND (recorded live)

- Oracle /opt/homebrew/bin/python3.14: **BAND 17 == 17** (17/17).
- Product, default posture: band unreachable — the standing
  Cannot-interpret wall (the probe dies at `ones(2, dtype=float32)` ->
  `TypeError: Cannot interpret 'numpy.float32' as a data type` before
  the first band row).

## R98 PRICING (final, census-first, in order)

1. REGISTRATION-MIRROR AT THE WRAP SEAM: when numpy mints the
   wrap-product dtypemeta (the R79 mint census: 25 callers, 24 in
   _set_typeinfo + 1 in _PyArray_RegisterDataType), mirror-register the
   MapPyTypeToDType row the real image carries ([scalar-type static]
   -> [the wired meta]) into the SERVED gptd dict. Seed nothing
   pre-exec (DNR-13 class). The registration makes numpy's OWN walk
   take its wired accept path; no answer-shape risk.
2. THE OTHER HALF (if the row alone doesn't close it): wire the
   wall-moment obj's ob_type chain — the obj whose ob_type IS the wrap
   product needs its +0x8 to be the WIRED family meta before the walk
   reads it (shape-gated, probe-before-STORE).
3. The two pre-existing intermittent crash classes (R96-recorded, 0 in
   ON wall runs): pc=libsystem_platform+0x4738 far=0x6; the GC
   Arc<PyDict> drop_slow cascade.

## NEW DO-NOT-RELAND ENTRIES (for the consolidated ledger)

- DNR-21 (R97): the gptd served-MISS unwired-answer family — answering
  the wall-moment dtype-resolution lookup with an UNWIRED product (the
  raw wrap-product meta OR the +0x3b8 static) — SEGVs at
  PyArray_CheckCastSafety+0x100 immediately after the answered
  crossing. Both shapes fired 1/1 live. The face stays landed
  default-OFF (APX_CE_R97_GPTDIDENT) as the named hazard.
- INS-08 (R97): APX_CE_R97_IKST + APX_CE_R97_SCALARTYPE —
  census-exact, live-stored, INERT at the dot wall (byte-identical
  A/B). Keep; do not re-price as the dot-wall lever.

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0. ALL GATES STAY OFF.
- DELIVERED this round:
  1. THE CENSUS with dladdr proof (the two-fn sharing map, the
     x1 = ob_type TYPE-word ABI correction, live answers, the probe
     site decoded instruction-exact — the fn is CALLED, not merely
     probed).
  2. TWO census-exact wires landed env-gated OFF behind A/B proof
     (live-verified firing; byte-identical wall — inert at THIS wall,
     kept for the scalar bands that DO reach them).
  3. THE PRODUCT-PREMISE CORRECTION (R96's pricing disproved).
  4. THE FALLBACK-BAND DECODE (the five-step accept ladder, the gptd
     cell correction, the wall-moment MISS decoded to the exact
     wrap-product key with the full word map).
  5. TWO answer-lever attempts A/B'd LIVE (fired, crashed, named,
     kept OFF — the hazard + mechanism recorded for R98).
  6. BATTERY 108/0 serialized; dtypes band oracle 17==17 recorded
     (product band behind the standing wall); stock .so 700142ac
     re-verified; default posture byte-identical.
