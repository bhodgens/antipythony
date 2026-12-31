# R125 report — EARLY + APPEND (fix/t5-r125)

## ENV RECORD
- Fresh worktree /Volumes/tmp/apwt/t5r125 from origin/main @ 89d32d532 (fetched first; tip verified = the NUMPY-OK milestone).
- Branch fix/t5-r125; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r125 (fresh; 92G free at start).
- COMMIT: 1beb5ec34 on fix/t5-r125 (nothing to main). fmt-clean; ALLOW_UNSAFE_COMMIT posture with [unsafe-ok:] tag.
- Fence: fence-run.sh on EVERY run; APX_CE_* scrubbed via the stockrun wrapper (env -u list).
  LESSON (this round): the wrapper's `env -u APX_CE_*` list strips ALL APX_CE_* vars — arming
  runs must go through fence-run.sh DIRECTLY with the env inline; the first Wave-A pass through
  the wrapper was void (numbers re-taken).
- Stock venv: /Volumes/tmp/t5r64-venv numpy 2.4.3, _multiarray_umath.so re-verified 700142ac
  FIRST-HAND (start AND post-run).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6) - absolute.

## THE COMPUTE CENSUS (stock-env minimal-11 set, default-ON, zero APX_CE_*, per-op isolated fenced processes)
`import numpy` + `np.array` ctor clean (RC=0). Per-op:

| op | stock result | oracle (3.14.7) |
|---|---|---|
| x+1.0 | TypeError: unsupported operand type(s) for +: 'numpy.ndarray' and 'float' | array([2., 3.]) |
| x.sum() | NameError: name 'numpy.ufunc.reduce' is not defined | np.float64(3.0) |
| m.sum() | NameError: name 'numpy.ufunc.reduce' is not defined | np.float64(10.0) |
| m.sum(keepdims=True) | NameError (same) | array([[10.]]) |
| m.prod() | NameError (same) | np.float64(24.0) |
| m[0][0] | TypeError: 'object' object is not subscriptable | np.float64(1.0) |
| x.astype(np.float32) | **RC=139 SIGSEGV 3/3 deterministic** | dtype('float32') |
| x.mean() | NameError (same) | np.float64(1.5) |
| x.max() | NameError (same) | np.float64(2.0) |
| x.argmax() | ValueError: attempt to get argmax of an empty sequence | np.int64(1) |

Reading: all reduce-family ops are numpy-Python wrappers that call np.ufunc.reduce; the ufunc
reduce METHOD band is not wired stock (the ufunc OBJECT exists via R113). m[0][0] needs the
R121_ROWVIEW face (dropped from the minimal set). astype crashes in the dtype-operand decode
band (the R121b-named wall, unchanged). argmax reaches numpy-Python logic but the iteration
face is absent.

## THE TWO ROOT WALLS NAMED WITH BYTES (wave A/B, live traces)
WALL 1 — THE SEQUENCE-INPUT CTOR SHAPE: np.array([1.0,2.0]) mints shape (0,), size 0,
nbytes 0 (itemsize 8 correct — from the descr). TUPLE input np.array((1.0,2.0)) mints (2,)
CORRECT; np.zeros(3) (3,), np.empty((2,3)) (2,3) CORRECT. Mechanism: Value::Tuple in
from_value mints the real CPython-layout tuple block (R116_SHAPEWIRE, default-ON) so numpy's
sequence-discovery macros read ob_size/ob_item inline; Value::List crossed as the plain
CeKind::List CeObject (PayloadSlot RwLock@0x10, no ob_item) — ob_size reads 0.
WALL 2 — THE FLOAT ITEM DATA: even shape-correct arrays answer sum 0.0 (or 5.3e-315-class
garbage): numpy's copy loop reads PyFloat_AS_DOUBLE INLINE at +0x10 off our payload-slot
float CeObject (the RwLock discriminant word, not a double).

## THE EXTENDED COMPUTE SET (A/B-proven, all default-OFF on the branch)
- **R125_LISTWIRE** (NEW, state.rs from_value List arm → mint_layout_list): OFF = shape
  (0,); ON = (2,) / nested (2,2). The R118 ob_item invariant honored (ob_item@0x18 real
  slot array, existing face — zero new mint logic).
- **R111_FLOATBLOCK** (EXISTING default-OFF face): the data face. With it ON:
  **x.sum 3.0, m.sum 10.0 oracle-EXACT; np.ones(3).sum/mean/max = 3.0/1.0/1.0 exact.**
- The compute env: {R125_LISTWIRE + R111_FLOATBLOCK + R120_UFUNCCALL + R120_NOVAL +
  R121_METHODSELF + R121_SCALARDECODE} — 6 faces, every wall crossed named above.

## NOT FIXED (named, the successor walls)
- **m.prod 0.0** (oracle 24.0; ones.prod 0.0, oracle 1.0): multiply-band reduce. Census:
  np.add.reduce oracle-exact while multiply.reduce answers 0.0 even with initial=2.0; the
  identity i32 @+0x1c reads PyUFunc_IdentityValue (-3) for EVERY ufunc — the real value
  lives in the build-private identity_value field (no synthesis, declined); the
  getter-delegation face (R125_UFUNCIDENT: numpy's own tp_getset identity getter off the
  walked PyUFunc_Type block, new api.rs ufunc_type_image_block helper) FIRES but is not
  load-bearing AND carries an interaction hazard (a later m.sum crossing flips to
  foreign-object repr with it armed) — **gate stays OFF**.
- **keepdims**: value-exact (10.0) but repr band answers flat (tuple-shape decode later band).
- **m[0][0]**: row-view face declines ('object' not subscriptable); with the full env +
  R121_ITER the battery RC=139s (interaction — recorded).
- **astype**: RC=139 deterministic, the dtype-operand decode wall unchanged.
- **x.argmax / len(x) / x+1**: the ndarray seq-protocol surface stock absent.

## GATES (18:44 binary, faces default-OFF)
- STOCK-ENV import: NUMPY-OK 2.4.3 RC=0 (minimal-set flip holds on this branch).
- dtypes band: **17 == 17 oracle-exact, 3/3 stock runs** (+oracle 17), probe
  .scratch/t5r125/dtband3.py (canonical 25-name hasattr band; NOTE my first two hand-band
  attempts were truncated lists reading 12 — corrected against the suite's own BAND const).
- numpy .so 700142ac re-verified pre- and post-run.
- FULL #600 CHAIN, 10 suites SERIALIZED, stock default posture:

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/11 |
| t5_strdtype_differential | 11/11 |
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |

ALL GREEN, 108 tests, zero failures.

## VERDICT (honesty rule applied)
NO gate flip claimed. The stock-env >=10-clean probe bar is for ALL target ops
(m.sum/m.prod/m[0][0]/astype/keepdims); m.prod/astype/m[0][0]/keepdims-repr remain RED.
What IS proven: the census (every wall named with bytes), the two root walls (shape-wire +
float-data), and the extended 6-face set making sum/mean/max oracle-exact under the A/B env.
The named-progress stop is the deliverable; R126 starts at the multiply-reduce band
(identity_value field offset via numpy's own getter on a CLEAN process, then loop selection)
and the astype dtype-operand decode.

## FILES
- crates/ap-ce/src/state.rs — the R125_LISTWIRE face (from_value List arm, gated default-OFF).
- crates/ap-ce/src/api.rs — ufunc_type_image_block() helper (walked-rows base_block lookup).
- crates/ap-run/src/interp.rs — the R125_UFUNCIDENT identity face (getter delegation +
  census arm, gated default-OFF; interaction hazard recorded, gate OFF).
- .scratch/t5r125/{REPORT.md,census.py,stepwise.py,dtband3.py,stockrun.sh}
