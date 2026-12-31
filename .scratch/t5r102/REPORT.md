# R102 REPORT (fix/t5-r102, base a36209c60 = R101 tip = origin/main)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ROUND PLAN (from the R101 named stop)
1. Census the descr-identity repr band: what CPython's dtype('float32') %R
   render does (tp_repr on the descr), what our render walks, and the
   minimal face rendering descr identities as dtype('...') (oracle bytes
   first, no synthesis).
2. Census the float-row runtime fill: InitializeCasts @0xe9a60 disasm
   (fill loop), WHICH method numpy builds for float32 (+0x60), and land
   the runtime-mirror face so our float32 +0x60 carries the RIGHT-FAMILY
   method (probe-before-STORE, never-clobber, R94/R96/R97 pattern).
3. A/B each behind the fence; the wall error must advance (oracle-exact
   dtype names or the cast DECLINING).
4. Drive the all-faces-ON probe wave-by-wave toward NUMPY-OK; every wall
   named with exact bytes; land faces as needed (~2s runs).
5. On NUMPY-OK: >=10 clean probes; flip gates; full #600 chain table.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha 700142ac (re-verify below).
- Worktree /Volumes/tmp/apwt/t5r102, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r102
- APX_CE_* scrubbed before every probe/test run.
- DF at start: 34G free on /Volumes/tmp.

(append sections below as the round progresses)

## CENSUS D — the CURRENT all-faces-ON wall on the R102 tree (release, baseline rebuild)

- The advancing posture (R81_DESCRTOKEN + R84_CASTDICT/ERRMASK + R86_CASTFN +
  R88_CASTDICT + R92_IMPLLOOP + R94 + R96 + R97_GPTD/GPTDIDENT/SCALARTYPE/
  IKST + R98_GPTDMIRROR/OBTYPE + R99_CASTMETHOD) on the fresh R101-tip
  rebuild reaches numpy/__init__.py:821 `x = ones(2, dtype=float32)` ->
  `TypeError: Cannot interpret 'numpy.float32' as a data type` — a
  DIFFERENT, EARLIER wall than R101's :822 cast-rule wall (same wall class
  the R100 debug/release discrepancy recorded; the R101-fixed rule-string
  band is NOT reached because ones() fails first).
- A/B face additions on the baseline: R89_TNUMSEED no change;
  R85_SHELLTYNUM CHANGES THE WALL (the DNR-12 numeric_cast FromSpec band —
  keep OFF); R59_REWIRE SEGFAULTS (RC=139) — stays OFF (already ledgered).
- The %R render at this wall is NOT the foreign-fallback: the arg renders
  as the plausible tp_name text 'numpy.float32' (a minted scalar-class
  face). The DECLINE is numpy's own _convert_from_any
  (@0x101654 stock 700142ac disasm, first-hand):
  identity cmps against the ArrType statics + TypeCheck
  (PyNumberArrType_Type @base+0x2f8e80... band) all decline on our minted
  class face; the final fallback PyArray_DiscoverDTypeFromScalarType
  (@0xd468c) looks up __global_pytype_to_type_dict ([base+0x32c9c8], filled
  by __PyArray_MapPyTypeToDType @0xd44e0 <- set_typeinfo @0x8f1c during
  PyInit) — our minted np.float32 class face is NOT a dict key (the keys
  are numpy's REAL statics; the mint carries its own identity) => NULL =>
  'Cannot interpret %R'.

## CENSUS E — the DESCR-IDENTITY REPR face (the brief's deliverable 1)

- ORACLE (stock 700142ac, disasm first-hand): PyArrayDescr_Type.tp_repr =
  _arraydescr_repr @0x1026ec: imports "numpy._core._dtype"
  (@0x2a6f72 __cstring), gets "__repr__" (@0x2a6f85), calls it with the
  descr as the single 'O' arg (_PyObject_CallMethod fmt="O" @0x2a24a3).
  The PYTHON fn (numpy/_core/_dtype.py __repr__) builds f"dtype({arg_str})"
  where arg_str for the 17-band = dtype.name ('float32','int32',...).
  Live oracle bytes: repr(np.dtype('float32')) == "dtype('float32')".
- The descr IDENTITY fields (oracle ctypes live census, float32 descr):
  +0x10 typeobj = base+PyFloatArrType_Type-band word; +0x18 packed
  kind/type/byteorder/flags = 'f','f',0x00 (bytes 66 66 3d 00); +0x1c
  type_num = 0x0b (u32); int32: 'i','i',0,0 tnum 0x05; datetime64:
  'M','M',0,0 tnum 0x15; <U8: 'U','U',0,0 elsize 8 @+0x28.
  So the name = _kind_to_stem[kind] + str(itemsize*8) for the numeric band
  (the same _dtype.py mapping) — NO synthesis needed beyond numpy's own
  fields.
- OUR render: apx_render_obj -> apx_errtb_classified=0 -> 
  apx_errtb_foreign_text -> foreign_type_name -> tp_name walk -> '<foreign>'
  for the R63 writable descr copies (their +0x18 is the kind/type packed
  word, NOT a tp_name pointer — the walk misreads the descr layout: a
  descr block is not a type block).


## CENSUS F — THE FLOAT-ROW RUNTIME-MIRROR BAND (live, [r86census] ds60 dump + decline trace, this round)

- NUMPY'S OWN RUNTIME FILL WORKS ON OUR IMAGE for the 24-entry band
  statics: every numeric band row ds+0x60 carries a heap ArrayMethod
  with +0x38 = base+0xe8e90 (_legacy_same_dtype_resolve_descriptors)
  and +0x40 = base+0xe9194 (_get_byteswap_loop) — the right-family
  numeric copy/byteswap product (census rows k=5 int32, k=7 int64,
  k=12 float32 byte-identical shape); the OBJECT rows carry
  +0x38 = base+0xeb718 (_object_to_any_resolve_descriptors).
- THE R101 ATTRIBUTION DISPROVED (Section-3 class): the R99 repair's
  seed ([base+0x32d6a0], commented "object_to_any_cast") carries
  r38o=0xe8e90 + r40o=0xe9194 — the RIGHT-FAMILY same-dtype/byteswap
  words, NOT the object family. The [r102] floatrow decline trace
  printed the seeded rows' words directly: r38o=0xe8e90 r40o=0xe9194,
  byte-identical to numpy's own float32 band row. THE FLOAT ROWS ON
  OUR IMAGE WERE ALREADY RIGHT-FAMILY — there was nothing to mirror.
- FACE B (APX_CE_R102_FLOATROW) is LANDED as a guard: at the R99
  repair_sweep seam it mirrors the band static's runtime row onto any
  ds+0x60 that carries the TRUE Object-family resolve word (0xeb718)
  for a numeric-t_num meta (probe-before-STORE, never clobbers a
  right-family row). On the current image it correctly never fires
  (the live decline trace names every row's words).

## CENSUS G — THE CURRENT ALL-FACES-ON WALL (the named stop, exact bytes)

- Advancing posture (R81_DESCRTOKEN + R84/R86/R88/R92/R94/R96/R97/R98/
  R99 set) on the R101-tip release binary reaches numpy/__init__.py:821
  `x = ones(2, dtype=float32)` -> `TypeError: Cannot interpret
  'numpy.float32' as a data type` — DETERMINISTIC 5/5 runs, rc=1, zero
  signal exits. This is EARLIER than R101's recorded :822 reach (the
  R100 report already recorded the debug/release + face-set sensitivity;
  R101's preserved FIXED binary on THIS probe fails earlier still, at
  vendored_stdlib/typing.py:2708 inside numpy.lib import — a
  binary-specific posture divergence, recorded verbatim).
- THE [r102fmt] WALL CENSUS (env APX_CE_R101_FMTDIAG, the new
  Cannot-interpret arm): the %R arg is a TYPE-shaped block (w0=1
  refcount — NOT the immortal tag; w1 = a PyType_Type-shaped cell
  whose ob_type word points at itself; w3 = a heap tp_name pointer
  rendering 'numpy.float32'). The DECLINE is numpy's own
  _convert_from_any (@0x101654 stock disasm): the TypeCheck against
  _PyGenericArrType_Type (@0x2f8e80) walks the minted class face's
  MRO and misses; the fallback _PyArray_DiscoverDTypeFromScalarType
  (@0xd468c) queries __global_pytype_to_type_dict ([base+0x32c9c8],
  filled by __PyArray_MapPyTypeToDType @0xd44e0 <- set_typeinfo
  @0x8f1c during PyInit with numpy's REAL static type objects as
  keys) — our minted np.float32 class face is not a dict key -> NULL
  -> 'Cannot interpret %R'.
- NEXT PRICED FACE (R103): the scalar-CLASS identity band — either
  (a) the MapPyTypeToDType SetItem tail serves BOTH numpy's static key
  AND the minted class face crossing the same seam (an identity mirror
  at the dict seam, the R92/R98 pattern), or (b) the TypeCheck walk
  face on the minted scalar-class MRO. The descr-repr face (FACE A)
  becomes exercisable the moment ones() passes (the :822 cast wall
  renders %R on descr blocks).

## THE FACES LANDED (fix/t5-r102, both env-gated default-OFF)

1. APX_CE_R102_DESCRREPR — the descr-identity repr face
   (crates/ap-ce/src/r102_descr_faces.rs descr_repr_text + the gate in
   apx_errtb_foreign_text): a descr-shaped block (ob_type ==
   base+descr_type_full AND the +0x18 kind byte in b"buifcmMOSUV")
   renders dtype('<name>') from numpy's OWN fields — kind->stem +
   itemsize*8 for numerics, 'bool'/'datetime64'/'timedelta64'/'object',
   flexible as the .str form ('<U8'). Census ground truth: oracle
   repr(dtype('float32')) == "dtype('float32')"; descr layout
   +0x18='f','f',0,0 packed, +0x1c tnum 0xb, +0x28 elsize 4 (ctypes
   live, oracle). No synthesis — numpy's own identity bytes.
2. APX_CE_R102_FLOATROW — the runtime-mirror guard
   (r102_descr_faces::mirror_family_cast at the repair_sweep seam +
   plausible_row_marker helper in r99_castmethod.rs).
3. Census arms: [r102fmt] Cannot-interpret arm (apx_shim.c, FMTDIAG-
   gated) + [r86census] ds60 column (r86_census_face.rs).
4. apx_np_image_base accessor (numpy_image.rs, census support).


## BATTERY (final; release binary on fix/t5-r102 @31c326fd3, serialized, scrubbed env)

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

EFFECTIVE 108/0, zero signal exits. DTYPES BAND: oracle 17 == 17.
Stock .so sha256[:8] 700142ac re-verified. Default posture byte-identical
post-commit (rc=1, the same Cannot-interpret wall, scrubbed env, fenced,
PEAK_RSS 16MB). fmt --check rc=0; tree clean; 1 commit on fix/t5-r102
(31c326fd3), nothing pushed to main.

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0 (the posture raises
  the scalar-class Cannot-interpret wall at numpy/__init__.py:821 —
  rc=1, zero signal exits, but not OK). **ALL GATES STAY OFF** — no
  flip without the >=10-consecutive-clean proof.
- DELIVERED this round:
  1. THE CENSUS: the descr-identity repr band (oracle tp_repr chain +
     live identity-field bytes); the float-row band CENSUS CORRECTION
     (the R101 wrong-family attribution DISPROVED — our float rows
     already carry numpy's own right-family runtime words
     r38o=0xe8e90/r40o=0xe9194, byte-identical to the band statics);
     the current wall named in bytes (the scalar-CLASS identity band:
     _convert_from_any TypeCheck miss + gptd dict decline on the
     minted np.float32 face).
  2. THE FACES on fix/t5-r102 (env-gated default-OFF): FACE A
     APX_CE_R102_DESCRREPR (dtype('name') renders from numpy's own
     fields, no synthesis); FACE B APX_CE_R102_FLOATROW (the runtime-
     mirror guard, correctly inert on the current image).
  3. THE A/B: the advancing posture is byte-stable across face
     toggles (DESCRREPR/FLOATROW ON = the same wall bytes as OFF —
     the faces are inert at THIS wall because the wall's %R arg is
     the scalar CLASS, not a descr; FACE A becomes exercisable the
     moment ones() passes).
  4. THE BATTERY: 108/0 + dtypes band 17==17 + default posture
     byte-identical.
- NAMED STOP (R103 priced): the scalar-CLASS identity band — the
  minted np.float32 face must identity-match numpy's real static in
  (a) the TypeCheck MRO walk or (b) the __global_pytype_to_type_dict
  lookup (the MapPyTypeToDType SetItem-tail identity mirror, the
  R92/R98 seam pattern). Exact bytes: arg w0=1 (not the immortal tag),
  w1 = self-referential PyType_Type-shaped cell, w3 = heap tp_name
  'numpy.float32'; oracle contrast: np.float32 w0=0x50000c0000000.
