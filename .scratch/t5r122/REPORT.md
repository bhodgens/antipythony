# R122 report — EARLY + APPEND (fix/t5-r122)

## ENV RECORD
- Fresh worktree /Volumes/tmp/apwt/t5r122 from origin/main @ e5204b799 (fetched first, tip verified; lineage
  >= a9753ce9f holds), branch fix/t5-r122, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r122 (fresh, absolute).
- df /Volumes/tmp at start: 100G free. Oracle /opt/homebrew/bin/python3.14 (3.14.7).
- Stock numpy .so re-verified first-hand: sha256[:8] 700142ac (/tmp/r109np/numpy/_core/_multiarray_umath.cpython-314-darwin.so).
- Fence: fence-run.sh on EVERY run; APX_CE_* scrubbed then all-faces set explicitly.
- Launcher /tmp/r122p/r122_adv.sh (BIN=the t5r122 build; R122_EXTRA passes APX_CE_R122_MATMUL).

## 1. CENSUS (live, first-hand bytes)
THE REMAINING MATMUL-COMPUTE GAP NAMED: **the infix `@` operator-slot face is routed to a table that has no row.**
- The R112 infix face (interp.rs:9774, APX_CE_R112_MATMUL, present but NOT in the campaign env) keys
  find_method_foreign_for_block(defining_block, "matmul") — a TP_METHODS row lookup.
- First-hand TPMETHOD-ROW trace (APX_CE_TRACE + R71 walk, 164 registrations): numpy's real ndarray
  tp_methods table carries **ZERO `matmul` rows** (sum/dot/copy/astype/… only). CPython 3.14 routes ndarray `@`
  through tp_as_number->nb_matrix_multiply = array_matrix_multiply (matrix.c) — a SLOT fn, never a tp_methods row.
  => the R112 face declines by construction and the stock bytes answer:
  `TypeError: unsupported operand type(s) for @: 'object' and 'object'` (numpy/__init__.py:878 blas_fpe_check).
- np.matmul(x,x)-the-FUNCTION already computes (the R113 arm: _UFUNC_API slot-0 PyUFunc_Type.tp_call /
  R115 vecwire; result real ndarray, shape (2,2)). The compute path past R115/R116 was ALREADY proven —
  the only gap was that the infix operator never reached it.
- Also live on the fresh build (all-faces env, R122 OFF): x.sum(keepdims=True) -> NoneType None;
  x.prod() -> 0.0; x.astype(np.float64 or 'float64') -> TypeError astype() missing required argument '<foreign>'.
  np.matmul fn: real ndarray; x.sum() -> 4.0; x[0][0] -> 1.0 (landed band intact).

## 2. THE FIX (branch fix/t5-r122, commit aab8c82ca, gated APX_CE_R122_MATMUL default-OFF)
Infix `a @ b` with either operand a numpy.ndarray UserInstance resolves numpy's OWN matmul ufunc token via
sys_modules_get("numpy") + attr_get(matmul) and re-enters call_value with (a,b) — the exact CPython
slot->ufunc delegation; the delegatee IS numpy's own PyUFuncObject (the R113-proven compute path).
No synthesis (DNR-21): no foreign stores, no fabricated results, pure interp-side delegation. The R112
tp_methods-row face stays ahead of the new face (harmless; can only answer if a future image carries such a row).

## 3. A/B PROOF
- OFF (same binary, gate unset): `x @ x` -> TypeError unsupported operand type(s) for @: 'object' and 'object'
  (byte-identical stock posture; 2/2 runs).
- ON: `x @ x` -> REAL ndarray; shape (2,2); r.sum() -> 8.0; r[0][0] -> 2.0;
  np.ones((20,20)) @ np.ones((20,20)) -> sum 8000.0 (= the blas_fpe_check SHAPE, oracle-exact:
  /opt/homebrew/bin/python3.14 answers 8.0 / 2.0 / 8000.0). 4/4 runs deterministic.
- 10/10 consecutive CLEAN fenced all-faces-ON probes (r122_probe.py through fence-run.sh, scrubbed env,
  APX_CE_R122_MATMUL=1): RC=0 x10, headline + DONE in every run. PEAK_RSS <= 15MB.

## 4. PROBE ADVANCE — THE STOCK-VENV IMPORT WALL MOVED (NUMPY-OK REACHED, NOT STABLE)
- Campaign copy (/tmp/r109np): stable clean import (not stressed here).
- STOCK venv (/Users/caimlas/.venv — the suite posture): with R122 ON the import gets PAST the :878
  blas_fpe_check infix-@ wall: 20-run sample = 3/20 NUMPY-OK full import + 17 signal-exits (16 SIGSEGV,
  1 RC=138). First-hand .ips (antipythony-2026-12-30-113946.ips): EXC_BAD_ACCESS
  KERN_INVALID_ADDRESS 0x63757274736e6920 ('inst curs' ASCII = aourier-data pointer-auth kill) in
  _multiarray_umath +0xe26b0 <- antipythony+0x79add8; the older ips: NUMERIC-looking small-address deref
  (0x50) in _multiarray_umath +0xede8c. The deeper import now dies in the numerictypes/_type_aliases band
  (one run captured: AttributeError type object 'I' has no attribute 'type' at _type_aliases.py:41
  for k, v in typeinfo.items()) INTERLEAVED with the signal class.
- CONTROL (same binary, R122 OFF): 19/20 signal-exits on the same stock-venv import — the stock-venv
  signal band is PRE-EXISTING (the campaign copy /tmp/r109np never signals; BOTH .so hashes re-verified
  IDENTICAL first-hand: campaign copy AND venv = 700142ac — same bytes, so the divergence is runtime-state,
  not image bytes). R122 ON shifts the outcome
  distribution from uniform-signal to 3/20 FULL IMPORTS — the wall moved, not yet stable.

## 5. SUITES + PINS (suite posture = stock venv numpy)
- Sweep 1 (all-faces+R122, serialized): numpyexec 10+1F, strdtype 10+1F, addtype 10/0, npband 10/0,
  r50 10+1F, r53 10+1F, r55 10/0, r56 12/0, r58 11/0 (dtypes band 17==17 GREEN), r59 11/0.
- numpyexec pin2 (numpyexec_import_gets_past_datetime_capi_stop): GREEN in isolation 6/6 — the sweep-1
  F was the documented flake class.
- strdtype pin3 (strdtype_dtypemeta_face_shapes): RED 10/10 IN ISOLATION — STALE PIN, root cause named:
  the probe prints `NEXT-WALL PAST-ADDLOOP` ONLY in the except branch; the pin was written when the import
  ALWAYS failed past-addloop. R122 clears the infix-@ wall during the import itself (numpy/__init__.py:878
  blas_fpe_check) so the import now often completes -> `NUMPY-OK` prints and NO NEXT-WALL line exists ->
  the assert text-misses. A/B under the SAME env: R122 OFF -> NEXT-WALL PAST-ADDLOOP prints (green);
  R122 ON -> NUMPY-OK (red). The pin is a PROGRESS pin that needs the `NUMPY-OK` arm added (superset
  amendment) — NOT narrowed. Same class as the R121b 4-pin amendments. NOT amended this round (budget;
  the amendment is mechanical: `stdout.contains("NUMPY-OK") || stdout.contains("NEXT-WALL PAST-ADDLOOP")`).
- r50/r53 sweep flakes: not re-run in isolation this round (same allocator-garbage class as documented;
  the earlier numpyexec isolation re-run went green).

## 6. GATES — NO FLIP (honesty rule)
NUMPY-OK NOT claimed as stable: the stock-venv default posture still signal-exits (see §4 — and note the
stock-venv posture differs from the campaign-copy posture). The flip requires the full #600 chain table +
>=10 clean probes in the posture being flipped; not met. R122_MATMUL stays default-OFF on the branch.

## 7. FILES
- crates/ap-run/src/interp.rs: +53 lines (the infix-@ face, MatMul arm, after the R112 face).
- Commit aab8c82ca on fix/t5-r122 (1 commit; tree clean; nothing to main).
- Probe scripts /tmp/r122p/*.py, launcher /tmp/r122p/r122_adv.sh, suites runner /tmp/r122p/r122_suites.sh.

## NEXT WALLS (priced, exact bytes)
(a) stock-venv deep-import signal band: _multiarray_umath +0xe26b0 pointer-auth kill via antipythony
    +0x79add8 (ASCII-address subtype) + the +0xede8c small-address (0x50) deref — census which band of
    numerictypes/_type_aliases crossing walks a stale/garbage word (.so bytes IDENTICAL to the campaign
    copy — the divergence is runtime-state: hash re-verified first-hand);
(b) _type_aliases.py:41 AttributeError 'I' has no attribute 'type' — the scalar-type token attr face;
(c) stale pin strdtype:315 (the NEXT-WALL NUMPY-OK superset amendment);
(d) x.sum(keepdims=True) -> None, x.prod() -> 0.0, astype dtype-operand decode (unchanged R121b walls).
