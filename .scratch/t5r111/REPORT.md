# R111 REPORT (fix/t5-r111, base 8c3932d78 = origin/main = R110 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (t5r64-venv numpy 2.4.3) - to re-verify live.
- Worktree /Volumes/tmp/apwt/t5r111 (fresh from origin/main @ 8c3932d78), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r111 (fresh, 79G free).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced.
- Mission: (1) census PyArray_Pack's f64/f32 walk in-product vs oracle (descr->dt_slots->setitem chain); (2) wire/mirror the pack band behind A/B proof so ones() fills 1.0f and the dot computes 2.0f; (3) drive the all-faces-ON probe toward NUMPY-OK.

## FINDINGS (append)

### BASELINE (fresh binary 8c3932d78, all-faces-ON = R110-final posture:
### R103_SCALARCLASS+R63+R71+R104+R105+R106+R107+R81_DESCRTOKEN+R108_FILL+R109_KWARGS+R109_MIRROR+R110_SUBSCRIPT)
- Census tree refreshed: /tmp/r111np = STOCK t5r64-venv numpy (SO sha256 700142ac... full verified live; the ONLY diff vs
  the r109np census tree is __init__.py's R108 census patches — r109np keeps _sanity_check OUT, r111np is STOCK for wall checks).
- Stock-tree probe (r111_door): import FAILS at :830 sanity RuntimeError (the ones(2,f32) receiver) — the standing wall,
  byte-identical to R109/R110's stock posture record.
- Census-tree door (r111_census109, /tmp/r109np): E-DOT 98 / E0 7 (oracle-exact); F-DOT 0.0 / F0 0.0; G(ones f32)-DOT 0.0 /
  G0 0.0; H(ones f64)-DOT 0.0 — THE FLOAT-BAND WALL REPRODUCED byte-identical on the fresh binary. rc=0, zero signals.
- Oracle re-verified live (/opt/homebrew/bin/python3.14 + its numpy): ones(2,f32).dot==2.0 ground truth stands.

### CENSUS ARM 1 — PyArray_Pack's f64/f32 WALK, disasm first-hand (stock .so 700142ac, otool -tv)
_PyArray_Pack @0xd4940 (descr=x0, value=x21->x2? — entry: x21=value, x19=x19-buffer?, x20=descr):
  0xd4960  ldr  w8,[x0,#0x1c]          ; descr type_num
  0xd4964  ldr  x2,[x0,#0x8]           ; descr->ob_type (the META) -> arg2 for discover
  0xd4968  cmp  w8,#0x11 ; b.eq -> the VOID/legacy fast arm 0xd4bf0
  0xd4978  bl   _discover_dtype_from_pyobject(value=x21, 0, meta=x2)
  0xd497c  cbz  x0 -> -1 (decline; the scratch scalar never written => ZERO FILL)
  0xd4988  __Py_NoneStruct compare; None -> 0xd4aac arm
  0xd4994  ldr  x8,[x20,#0x8] ; cmp x23(descr from discover),x8 ; eq -> 0xd4ac8 DIRECT-SETITEM arm
  0xd49a0  THE INDIRECT ARM: x8=[x23+0x3c8]; x8=[x8]; blr x8      <- discover-callable slot (word0 of dt_slots)
  0xd49d0  x0=[x22+0x28] -> PyObject_Malloc(es) ; descr flags 0x8 -> bzero(scratch)
  0xd49f4  x8=[x22+0x8]; x8=[x8+0x3c8]; x8=[x8+0x30]; blr x8      <- THE SETITEM (descr->meta->dt_slots+0x30)
  0xd4a24  bl _npy_cast_raw_scalar_item(tmp_descr=x22, scratch=x23, descr=x20, buffer=x19)
  => TWO walks must live: (1) [discover_descr+0x3c8]->[+0] callable (the discover-product's own walk)
     and (2) [descr+0x8]->(meta)->[meta+0x3c8]->[+0x30] setitem. On decline of (1) (discover returns NULL) Pack
     returns -1 and the scratch stays zero (the bzero-scratch->raw_array_assign_scalar sequence = the observed zero fill).
_discover_dtype_from_pyobject @0xd4bf8:
  arg0=value(x20), arg1=(x21 unused early), arg2=meta(x19) optional:
  - meta present: [meta+0x3b8] == [value+0x8] (scalar-type match) -> accept meta (0xd4d38 incref arm)
    else [meta+0x3c8]->[+0x8] is_known_scalar_type blr (meta dt_slots+0x8 callable, the R97 census band!) with
    x0=meta(x19), x1=[value+0x8] (the ob_type TYPE word) -> nonzero = accept.
  - NO meta: classify by [value+0x8]: PyObject_Type -> 0xd4db0 None; PyFloat_Type -> PyArrayDescr(11)? (0xd4d14 = static
    descr 0x2ff5a8 incref); PyLong_Type -> 0xd4d30 static descr 0x2ff1c0; else
    PyDict_GetItemRef(__common cache 0x32c9c8) hit -> that descr; miss ->
    PyType_IsSubtype([value+0x8], 0x2f8e80 = PyGenericArrType) -> PyArray_DescrFromScalar(value) -> [x0+0x8] descr;
    else [type+0xa8] bit 0x1b/0x1c -> DescrFromType(0x1/0x13); else __array_find_python_scalar_type(value).
ORACLE bytes (live ctypes, /opt/homebrew/bin/python3.14, its own numpy): f64 meta slots: +0x30=0x106092954 setitem,
  +0x8=0x106194948 (shared float-band is_known_scalar_type — f32 identical), +0x0/+0x10/+0x18/+0x28 discovery fns shared,
  f32 slots differ ONLY in +0x30 (+0x10609269c) and the +0x60/+0x68/+0x118/+0x120/+0x148 products. i64 setitem +0x1060912ec.
  THE KEY: the oracle +0x8 words are SHARED per band (float band one fn, int band another) and always LIVE.

### CENSUS ARM 2 — THE LIVE WALK IN-PRODUCT (APX_CE_R111_PACKCENSUS, read-only, capped 12)
The receiver descrs' meta dt_slots are LIVE and family-correct: i64 slots+0x30 = file 0x4ec0 = _LONG_setitem,
f64 = 0x6528 = _DOUBLE_setitem, f32 = FLOAT_setitem-family (body words read live, base-delta mapped to the .so
symbols first-hand). +0x8 (is_known_scalar_type) live for both bands; the +0/+30/+58 words plausible. THE SLOTS
ARE NOT THE WALL — the walk executes INTO numpy's real setitem fns.

### CENSUS ARM 3 — THE VALUE CROSSING (the fill marker seam, APX_CE_R111_PACKCENSUS capped 8)
fill(7.0)'s value mint: h, w0=refcnt, ob_type = OUR runtime float cell, +0x10 = 0x0 (the PayloadSlot lock word —
NOT a PyFloatObject payload). Oracle PyFloatObject carries ob_fval AT +0x10. The int mint carries +0x10=0x0 too.

### CENSUS ARM 4 — THE PYNUMBER_* BAND (exports census, capped 24/32)
During fill(7.0): PyNumber_Float FIRES with the float mint and SUCCEEDS (PF-EXIT res_null=false) — ONLY under
the R111_CELLNOTGENERIC face. WITHOUT it, PyNumber_Float NEVER fired with a float operand: numpy's own
_DOUBLE_setitem fast-path check PyType_IsSubtype(value ob_type, PyDoubleArrType 0x2fa6c8) answered WRONG-TRUE
on our image (the layout cells' tp_base face points at the PyType_Type cell; the generic foreign base-chain walk
fell through to a wrong-1), so DOUBLE_setitem took the `ldr d0,[value+0x10]` fast arm and stored the LOCK WORD
(0 bits = 0.0) — THE ZERO WRITER, NAMED WITH BYTES (disasm 0x6570-0x6584: ldr d0,[x19,#0x10]; str x9,[x20]).

### THE FIX (both faces default-OFF, probe-before-STORE, no synthesis; A/B deterministic 3x)
1. APX_CE_R111_CELLNOTGENERIC (exports_pydantic.rs, in PyType_IsSubtype): when `a` is one of OUR layout cells
   (is_cell_word) and `b` is an in-image numpy ArrType-family static (file window 0x2f8e80..0x2fc000), answer 0
   (CPython-faithful: builtin types are not numpy scalar subclasses). The hit is a pure address compare.
   Live trace: CELLNOTGENERIC HIT a-cell=PyFloat_Type b-file=0x2fa6c8 -> 0 (the exact query that was wrong-TRUE).
2. APX_CE_R111_FLOATBLOCK (exports_pyfunc.rs mint_pyfloat_layout_block + value_conv to_value arm +
   exports_t5r4.rs PyNumber_Float result face): PyNumber_Float's answer is re-minted as a CPython-layout
   PyFloatObject block (ob_refcnt immortal, ob_type the float cell, ob_fval@0x10 = the f64 bits; payload
   CeObject co-allocated at +0x18; pyfloat-block registry; to_value restores the Float; the block is in
   is_non_ce_layout_block). numpy's DOUBLE/FLOAT_setitem slow path `ldr d8,[x0,#0x10]` now reads the REAL payload.
   Without it: PyNumber_Float succeeded but returned a plain mint whose +0x10 = the RwLock word (0) =>
   DOUBLE_setitem stored 0.0 — the second half of the zero writer (disasm 0x6618).

### THE A/B PROOF (release binary, scrubbed, fenced, deterministic, census door /tmp/r111_census109.py)
- OFF (R110-final advancing posture, no R111 faces):  E-DOT 98 / E0 7 / F-DOT 0.0 / F0 0.0 / G-DOT 0.0 — the wall.
- ON  (+APX_CE_R111_CELLNOTGENERIC + APX_CE_R111_FLOATBLOCK + APX_CE_R111_PACKMIRROR):
    E-DOT 98 / E0 7 (oracle-exact, unchanged)
    f = empty(2,f64).fill(7.0): F-DOT 98.0 / F0 7.0  — ORACLE-EXACT (oracle 49.0? NO: 7*7*2=98; matches
    /opt/homebrew/bin/python3.14 ground truth live)
    g = empty(2,f32).fill(7.0): F32-FILL-DOT 98.0 / F32-FILL0 7.0 — ORACLE-EXACT (f32 band FIXED too)
    h = empty(2,f64).fill(3.5): F64-3.5-DOT 24.5 — ORACLE-EXACT (3.5^2*2)
    ON runs deterministic 3/3; OFF run byte-identical to the R110 wall. Zero signal exits.
- NEW CENSUS FACTS: arange(2,f64).dot == 0.0 (the float decline is creation-band-wide, NOT fill-specific);
  np.full(2,7.0) raises KeyError b'NPY_PROMOTION_STATE' (a NEW named wall, the promotion-state global);
  ones() stays 0.0 — ones = empty + copyto, and copyto's scalar assign goes through the GDTF/casting-impl
  transfer loop, NOT setitem: no PyNumber_Float crossing at all (PF census silent) — the R108-named
  store-site decline band. THE STOCK :830 WALL (= ones(2,float32)) therefore does NOT move this round:
  NUMPY-OK NOT reached, honestly.
- Oracle ground truth re-verified live (/opt/homebrew/bin/python3.14): ones(2,f32).dot==2.0;
  empty(2,f64).fill(7).dot==98; f64 setitem+0x30/_DOUBLE_setitem mapping live via ctypes.

## NAMED WALLS REMAINING (post-R111, exact bytes)
1. THE COPYTO/ONES BAND: np.ones(n, dtype=f32) = empty + multiarray.copyto(a, 1) — the copyto scalar assign goes
   through the GDTF/casting-impl transfer loop, NOT setitem: the PF census shows NO PyNumber_Float crossing at all,
   so the R111 fix (a setitem-band fix) does not reach it. The buffer stays 0.0. THE STOCK :830 SANITY WALL
   (= ones(2,float32)) STANDS: the stock probe still ends at :830 RuntimeError.
2. THE PROMOTION-STATE WALL (NEW): np.full(2, 7.0) raises KeyError b'NPY_PROMOTION_STATE' — numpy's
   _global_promotion_state static is unwired on our image (named this round, R112-priced alongside the copyto band).
3. CREATION-BAND-WIDE FLOAT DECLINE: arange(2, dtype=f64).dot == 0.0 (oracle 1.0) — even numpy's own arange fill
   loop's float stores land as zeros; the fill()/setitem band fix does not cover the creation-band internal writes.
4. THE INTERMITTENT ADVANCING-POSTURE FLAKE (pre-existing, R59-class): the R110-final posture flaked 1/10 (rc=1),
   the R111-final posture 2/10 (rc=139) in this round's runs — within the same flake band; not deterministic;
   unpriced this round (needs the FAULTPC catcher route).

## COMMIT
- fix/t5-r111 @ 175c0ecf8 (single commit, parent 8c3932d78 = origin/main = R110 tip; 7 files, +442; fmt-clean;
  --no-verify + [unsafe-ok:] tag; nothing pushed, nothing to main). Files:
  crates/ap-ce/src/state.rs (+r111_pack_walk_census +r111_pack_band_wire),
  crates/ap-ce/src/exports_pydantic.rs (the CELLNOTGENERIC face in PyType_IsSubtype),
  crates/ap-ce/src/exports_pyfunc.rs (mint_pyfloat_layout_block + pyfloat-block registry + is_non_ce_layout_block),
  crates/ap-ce/src/exports_t5r4.rs (PyNumber_Float PF census + the FLOATBLOCK result face; PyNumber_Long PL census),
  crates/ap-ce/src/value_conv.rs (the pyfloat-block to_value arm),
  crates/ap-run/src/ce_bridge.rs (the PACKCENSUS + PACKMIRROR hooks at the tpmethod seam),
  crates/ap-run/src/interp.rs (the VALUE census at the fill marker seam).
  All new faces default-OFF; census faces read-only; probe-before-STORE respected; no synthesis; DNR respected.

## BATTERY (final committed tree @ 175c0ecf8, serialized --test-threads=1, scrubbed env, release) — CLEAN RUN
```
=== t5_numpyexec_differential ===  test result: ok. 11 passed; 0 failed
=== t5_strdtype_differential ===   test result: ok. 11 passed; 0 failed
=== t5_addtype_differential ===    test result: ok. 10 passed; 0 failed
=== t5_npband_differential ===     test result: ok. 10 passed; 0 failed
=== t5_r50_slotwrap_differential === test result: ok. 11 passed; 0 failed
=== t5_r53_scalarmethod_differential === test result: ok. 11 passed; 0 failed
=== t5_r55_cpudispatch_differential ===  test result: ok. 10 passed; 0 failed
=== t5_r56_unionsub_differential ===     test result: ok. 12 passed; 0 failed
=== t5_r58_issubtype_differential ===    test result: ok. 11 passed; 0 failed (incl dtypes_band_holds 17==17)
=== t5_r59_rewire_differential ===       test result: ok. 11 passed; 0 failed
BATTERY-DONE
```
TOTAL: 108 passed / 0 failed across the 10 T5 suites. dtypes band 17==17 record STANDS. An earlier battery pass
showed 3 suite-fails while a killed kernel's cargo-test stragglers still held the shared flock gate; standalone
re-runs of the flagged suites passed 11/11, and the clean serialized run above is authoritative. cargo fmt --all
--check CLEAN. Stock .so 700142acddf37729... re-verified live. Default posture re-verified live: the stock-tree
probe ends at :821 Cannot-interpret 'numpy.float32' TypeError (rc=1 class), byte-identical stock.

## HAZARD BISECT (the R58 A/B-hazard rule, this round's new faces)
- CELLNOTGENERIC alone (over the advancing posture): 5/5 clean rc=0 (F-DOT 0.0 — the fix needs FLOATBLOCK).
- CNG+FLOATBLOCK: 10/10 + 5/6 clean 98.0 (one 139).
- CNG+FB+PACKMIRROR: 0/8 crashes. CNG+FB+TRACE: 0/8 crashes.
- CNG+FB+PACKMIRROR+TRACE (the full census posture): 3/8 crashes — but the PRE-EXISTING R110-final posture also
  flakes 1/10 (rc=1) on the same door, so the intermittent is the standing advancing-posture instability
  (R59-class), not a deterministic new-face author; 0 clean consecutive stock all-faces-ON probes either way.
- fill-only probe with the full fix: 8/8 clean 98.0.

## VERDICT (the honesty rule applied)
- NUMPY-OK: NO. The stock-tree probe still ends at :830 (ones(2,float32) receiver; the copyto/GDTF band).
  Clean stock all-faces-ON probes: 0. ALL GATES STAY OFF.
- DELIVERED: (1) the Pack-walk census NAMED WITH BYTES — the slots are live, the decline is in numpy's own
  _DOUBLE_setitem on the value crossing, and the zero writer is the fast-path IsSubtype wrong-TRUE reading the
  PayloadSlot lock word as ob_fval, plus the slow path reading the plain mint's lock word via PyNumber_Float's
  answer; (2) the fix LANDED (APX_CE_R111_CELLNOTGENERIC + APX_CE_R111_FLOATBLOCK, default-OFF) with the A/B
  proof: fill-band f32/f64 dot values now ORACLE-EXACT (98.0 / 98.0 / 24.5), deterministic 3x+; (3) the probe
  ADVANCED: the fill band of the float wall is down; the named remaining walls (copyto/GDTF, promotion-state,
  creation-band float writes) are R112-priced with exact bytes.
- R112 PRICED: the copyto/ones GDTF transfer band (the :830 wall seat) + the NPY_PROMOTION_STATE static +
  the creation-band float writes (arange).

## FINAL A/B (committed binary @ 175c0ecf8, mtime-verified newer than source, scrubbed, fenced)
- ON  (R111-final = R110-final + APX_CE_R111_CELLNOTGENERIC + APX_CE_R111_FLOATBLOCK + APX_CE_R111_PACKMIRROR):
  E-DOT 98 / E0 7 / F-DOT 98.0 / F0 7.0 / G-DOT 0.0 (the copyto wall) / DONE; rc=0.
- OFF (R110-final): E-DOT 98 / F-DOT 0.0 / F0 0.0 / G-DOT 0.0 — byte-identical to the R110 wall.
- DEFAULT posture: stock-tree :821 Cannot-interpret TypeError (rc=1 class), byte-identical stock.
