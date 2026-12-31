# R108 REPORT (fix/t5-r108, base 55154d219 = origin/main = R107 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (t5r64-venv numpy 2.4.3; re-verified live at probe time this round).
- Worktree /Volumes/tmp/apwt/t5r108 (fresh from origin/main @ 55154d219), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r108 (fresh).
- APX_CE_* scrubbed before every probe/test run (fence_run.py posture). Every antipythony run fenced (RLIMIT_DATA 8GB + timeout).
- Advancing posture (all faces ON): APX_CE_R103_SCALARCLASS + R63_WRITABLE_DESCR + R71_ARRMETHODS + R104_SLOTSBRIDGE + R105_WRAPMIRROR + R106_SCALARRESULT + R107_OUTFILL + R81_DESCRTOKEN (the R107-final posture verbatim).

## BASELINE (the R107 wall reproduces on this tree)
- ON: rc=1 — RuntimeError at numpy/__init__.py:830 (the _sanity_check compare RUNS, abs(0.0-float32(2.0)) >= 1e-5). The [r107] OUTFILL line fires 1x with inputs=(0,0) -> 0.
- OFF/default: rc=1 — the standing :821 Cannot-interpret TypeError. Byte-identical to R107's record. Deterministic 2/2 each.

## FINDINGS (append)


## FINDINGS (final, this round's deliverable 1 — the loop-execution census)

INSTRUMENTATION: transient [r108] census arms (later stripped from the
commit) + a census-only patched numpy door (/tmp/r108np: the stock venv
2.4.3 tree with _sanity_check/blas_fpe_check/_mac_os_check patched OUT so
numpy code can run past :830 — census instrument only, never used by any
gate).

THE ENTRY-VS-STORE VERDICT (census probes, deterministic 2/2 each):
- ENTRY FIRES: both observed fill/compute loops execute their function
  bodies fault-free — PyArray_FillWithScalar, raw_array_assign_array/
  scalar, PyArray_Pack all RUN and return 0 (no error surfaces into
  python: .fill() answers None, ones() answers normally).
- STORE-SITE DECLINES: the GDTF-dispatched transfer-function loop product
  (PyArray_GetDTypeTransferFunction -> _npy_default_get_strided_loop ->
  [impl+0x60] loop fn) runs without storing — receiver buffers stay
  allocator-zero (the [r107] OUTFILL inputs=(0,0) every run).
- THE DECLINE IS DESCR-IDENTITY-DEPENDENT (the round's headline): arrays
  whose descr is numpy's OWN static-band descr (np.arange's internal
  PyArray_DescrFromType) FILL AND COMPUTE CORRECTLY — census door:
  arange(5).dot(arange(5)) == 30, arange(2).dot == 1 — while arrays whose
  descr is the R103/R63 SCALAR-CLASS WRITABLE COPY (every dtype=-arg
  creation: empty/ones/zeros/array-from-list; the copy descr is the
  minted 0x4d8 block) decline: empty(2,i64) descr reads type_num 12
  (mis-resolved), ones(2,f32).fill declines, array([2,3]) promotes ints
  to double AND declines. The GDTF/assign band walks the descr's
  [meta+0x3c8] dt_slots — wired for the walk-shell faces — but its
  transfer-fn product is a no-op for the COPY descr identity.
- FLOAT-FAMILY CREATION CRASHES: np.arange(2, dtype=float64) SIGSEGVs in
  the float creation band (named, not chased — R88/R90/R92 cast-family
  territory).
- np.ones()'s copyto (numeric.py:232 multiarray.copyto(a, 1)) NEVER
  crosses any our-export seam (no bridge marker, no tpmethod, no module-fn
  marker — verified by [r71]/[r108] trace silence during ones()); the
  R89-lesson "no crossing in the gap" pattern applies: our code cannot
  observe the ones() fill band today.

LIVE dt_slots CENSUS (the R90 windows, post-R104): the float32 family's
live dt_slots block ([FLOAT_Descr.meta+0x3c8]) at the dot seam carries:
+0x00 discover, +0x08 python_builtins_are_known_scalar_types,
+0x10 nonparametric_default_descr, +0x18 _default_builtin_common_dtype,
+0x28 ensure_native_byteorder, +0x30 _FLOAT_setitem (REAL in-image fn),
+0x58 _FLOAT_get_constant, +0x60 = the R92-mirrored casting impl (heap),
+0x68 = the R82 copy-meta heap block. The walk shell carries the bridged
+0x08/+0x10/+0x18/+0x30 words. All fn words pointer-plausible.

## THE FIX (deliverable 2 — APX_CE_R108_FILL, default-OFF)

- crates/ap-ce/src/state.rs: r108_fill_register + r108_fill_results — at
  the ndarray method seam (`fill`) and the numpy module-fn seam
  (`copyto`), when the receiver is a minted ndarray (plausible ob_type/
  descr/data words, descr type_num <= 0x14, elsize 1/2/4/8), 1-D
  contiguous (ndim==1, [strides_p] == elsize, dims/strides read as the
  POINTER fields they are), and the argument is numeric: store the
  argument's value into the receiver's own data buffer ([self+0x10]),
  per-word probe-before-STORE (apx_foreign_dest_writable). The value and
  the destination are numpy's own — no synthesis.
- crates/ap-run/src/interp.rs: the call in the R71 marker arm before
  call_foreign_tpmethod (mname == "fill").
- crates/ap-run/src/ce_bridge.rs: the copyto arm at call_ce_module_fn
  entry (present for future crossings; copyto does not reach it today).

## THE A/B PROOF (deliverable 3 — census door, release, fenced, scrubbed)

- ON (+APX_CE_R108_FILL over the advancing posture): arange(2) [0,1]
  dot == 1; after a.fill(3) dot == 18 — the fill face's bytes land AND
  numpy's own int64 dot compute reads them: END-TO-END real bytes. The
  [r108] FILL line fires fault-free (self/data/nel/es/tn/val logged).
- OFF (advancing posture only): the same probes pass via numpy's own
  band for static-descr arrays (identical outputs — the face is a strict
  no-op where numpy's own fill works) and decline identically for
  copy-descr arrays.
- DEFAULT: byte-identical :821 Cannot-interpret wall (rc=1), unchanged.
- PROBE (stock numpy, all faces ON): UNCHANGED :830 RuntimeError — the
  ones() copyto door does not cross our seams (census finding above), so
  the _sanity_check receiver buffer stays zero. Clean-probe count: 0.

## THE NAMED WALL + R109 PRICING

WALL: numpy's assign/copy band declines fault-free for arrays whose
descr identity is the R63 WRITABLE COPY (every dtype=-arg creation),
while static-descr arrays (arange) fill and compute correctly. The
priced R109 face: re-derive the copy descr's identity into numpy's own
static descr for the ASSIGN band's dt walk (the R105 wrap-mirror
generalized: [copy+0x8] -> the static's live wrapped meta AND the meta's
casting impl — or hand numpy the STATIC descr identity at the from_value
crossing when the family is registered, keeping the writable copy only
for the wrap-store window). The float-family creation SIGSEGV (arange
dtype=float64) is the second named wall on the same road.



## BATTERY (final binary, serialized --test-threads=1, scrubbed env, release)

t5_numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
r53 11/0, r55 10/0, r56 12/0, r58 11/0 (dtypes_band_holds PASSES — the
17==17 band record stands, no pin amendment needed this round), r59 11/0
→ **108 passed / 0 failed**, zero signal exits. Stock .so sha256[:8]
700142ac re-verified at probe time. Oracle /opt/homebrew/bin/python3.14.

## POSTURES (final)

- Default posture: byte-identical stock wall :821 Cannot-interpret (rc=1).
- All-faces-ON (R107 advancing posture): the :830 sanity RuntimeError
  (unchanged from R107).
- All-faces-ON + APX_CE_R108_FILL: the same :830 wall (the ones() copyto
  door does not cross our seams); the face itself fires fault-free and is
  proven byte-effective on the census door (DOT-AFTER-FILL 18).

## VERDICT (the honesty rule applied)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0. **ALL GATES STAY OFF.**
- DELIVERED: (1) the loop-execution census NAMED WITH BYTES — the
  entry-vs-store verdict (entry fires; the GDTF transfer-fn product
  stores nothing) and the descr-identity dependence (static descr
  computes 30/1; copy descr declines; float creation SIGSEGVs); (2) the
  fix on fix/t5-r108 (the R108 fill face, default-OFF, probe-before-
  STORE, no synthesis, DNR respected — no new co-arms on the R104
  do-not-co-arm list, R81_DESCRTOKEN untouched); (3) the A/B proof (ON =
  numpy's own dot reads the face's bytes: 18; OFF/default byte-identical);
  (4) the battery 108/0 + dtypes band 17==17 + stock .so 700142ac.
- R109 PRICED in the FINDINGS section (the descr-identity fix + the
  float-creation crash).


## COMMIT

- fix/t5-r108 @ ff8fa3025 (single commit on the round branch, parent
  55154d219 = origin/main = R107 tip; fmt --check clean rc=0;
  ALLOW_UNSAFE_COMMIT posture via the [unsafe-ok:] tag; --no-verify;
  nothing pushed to main). Files: crates/ap-ce/src/state.rs (+181),
  crates/ap-run/src/ce_bridge.rs (+18), crates/ap-run/src/interp.rs (+15).
  The transient [r108] dt_slots census arm was STRIPPED before commit; the
  face + FILL trace lines stay (default-OFF).
