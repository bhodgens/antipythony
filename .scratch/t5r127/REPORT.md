# R127 report — fix/t5-r127 (worktree /Volumes/tmp/apwt/t5r127, commit 1466ac1ad)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r127 from origin/main @ 980f909c3 (fetched first; tip verified = R126 landed tip).
- Branch fix/t5-r127; commit 1466ac1ad (fmt-clean, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag, nothing pushed to main).
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r127 (fresh).
- Stock venv /Volumes/tmp/t5r64-venv numpy 2.4.3; _multiarray_umath.cpython-314-darwin.so sha256 700142acddf37729… re-verified FIRST-HAND pre- and post-run.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6) — absolute; ground truth first-hand (rt/oracle1.py, rt/probe3.py).
- RUNNER LESSON (round-critical): rt/runprobe.sh / rq.sh armed faces with EMPTY-STRING env assignments (env VAR= …) — an empty APX_CE_* var is is_some()==true, so every "gated OFF" face was secretly ON in those runs (the rc=139 band and the min/max foreign-object readings came from that full-arm posture). rt/cleanrun.sh is the corrected runner: -u for every face, only non-empty values armed. All verdict tables below are clean-runner.

## CENSUS (1) — THE SEED PATH INSIDE NUMPY'S OWN REDUCE (named with bytes)
- PyUFunc_ReduceWrapper disasm (otool -tvV, stock .so 700142ac, `_PyUFunc_ReduceWrapper` @0x1c653c):
  - 1c6a00 `ldr x8,[x20,#0x10]; ldr x1,[x8,#0x28]` — descr elsize; w0=1 →
    **_PyMem_Calloc(1, elsize)** @1c6a0c — THE SEED IS CALLOC'D ZERO.
  - identity branch: x22 vs `__Py_NoneStruct` @1c69e8; None → x28=0 (no seed write).
  - non-None: **_PyArray_Pack(descr, scratch, identity)** @1c6a28, or the
    dt_slots[+0x48] get_identity_value blr @1c6a50.
  - seed pushed to the operand: **_raw_array_assign_scalar** @1c6b2c (w7=4);
    inner loop via _PyArrayMethod_GetMaskedStridedLoop @1c6a94 / the dt_slots[+0x40] blr @1c6ac4, loop blr @1c6ba4.
- _DOUBLE_multiply @0x20d58c / _DOUBLE_add @0x20cd3c: add's identical-strides
  fast path ends in `_DOUBLE_pairwise_sum` + `fadd d0,d1,d0; str d0,[x19]`
  (writes the ACCUMULATOR); multiply's ends in fmul chains writing through the
  descriptor-triple pointers (x8/x9).

## CENSUS (2) — THE SEED-BY-SIGN EXPERIMENT (the decisive fact, first-hand)
| probe | product | oracle | reading |
|---|---|---|---|
| float mul.reduce([5.0]) | 0.0 bits 0x0 | 5.0 | single elem: seed==answer → the seed the LOOP saw was 0 |
| float mul.reduce([-1.0]) | -0.0 bits 0x8000000000000000 | -1.0 | IEEE 0.0*neg=-0.0: the loop RAN with seed 0 |
| float mul.reduce([-3,2]) | -0.0 | -6.0 | sign tracks the true product → loop ran fully, seed 0 |
| float mul.reduce([-2,3,-1]) | 0.0 | 6.0 | positive product → +0 |
| int mul.reduce([2,3]) | bits 0x6 | 6 | INT-band seed 1 LANDED |
| int mul.reduce([1]) | bits 0x1 | 1 | |
| bitwise_and.reduce([5,3]) (identity -1) | bits 0x1 | 1 | INT-band identity -1 landed |
| float add.reduce (identity 0) | exact everywhere | | calloc-zero IS correct for add |
| float min/max.reduce | exact (1.0/4.0) | | compare-select loops don't multiply the seed |
→ THE FLOAT-BAND IDENTITY PACK NEVER REACHES THE LOOP BUFFER; the int-band
pack lands. The entire mul/add/min/max exact-vs-zero matrix is THIS one seed.

## CENSUS (3) — THE ANSWER DECODE (the last decoder, named)
- The reduce scalar crosses to Python through the R121 tiny-alloc word2 arm:
  SCALARDEC-GATE block w0=0 w8=0 descr@+0x38=0 → SCALARDECODE-TINY w2=0x0 →
  Float 0.0. For add the same tiny block's w2 carries the REAL computed sum.
- R126's "raw bits 5e-323" mystery RESOLVED: int64 reduce loops compute
  exactly; the scalar mint reinterprets the int64 result word as f64
  (add.reduce([0,1,2,3]) → bits 0x6, mul.reduce([1,2,3,4]) → bits 0x18).
- The 0-d result buffer between the loop and the tiny block is
  numpy-internal (NpyIter/PyDataMem): OPERAND-POST bytes == PRE byte-exact
  (3.0, 7.0 untouched — the loop is buffered, not in-place), and the ONLY
  calloc inside the reduce window is the 1×8 seed itself (CALLOC-IN-FLIGHT
  census: exactly one event).

## FIX (1) — R127_SEEDWIRE (default-OFF) + the in-flight bracket
- state.rs: R127_IN_FLIGHT atomic; r127_reduce_in_flight_begin/end called at
  the R120 marker-call seam for mname=="reduce"; r127_seedwire_fill hooked
  from the PyMem_Calloc export: when in flight and the shape is the
  ReduceWrapper seed (1, elsize≤8), decode the ufunc's identity through the
  R126 face (tag@0x1c / identity_value@0xd0, probe-before-deref) and store
  numpy's own identity value into the fresh scratch (ident 0 and None store
  nothing).
- Byte-verified: `[r127] SEEDWIRE ptr=… es=8 iv=1 ufunc=… LANDED` — exactly
  one hit per reduce, the store lands.

## A/B VERDICT (clean runner; honesty rule applied)
| posture | m.prod | mul.reduce a | m.sum | min.reduce | max.reduce |
|---|---|---|---|---|---|
| OFF (extended-6), 10 runs | 0.0 | 0.0 | 0.0 | 1.0 OK | 4.0 OK |
| ON (SEEDWIRE), 10 runs | 0.0 | 0.0 (4/5; 1/5 foreign-object transient) | 0.0 | 1.0 OK | 4.0 OK |
- The face is byte-confirmed load-bearing (the store lands) but
  INERT-to-noisy for the wall: the seeded scratch is NOT the loop-visible
  accumulator (numpy's NpyIter buffer indirection sits between). NOT
  oracle-exact → **GATE STAYS OFF**. The face lands default-OFF with the
  census documentation in the source.

## HAZARD RECORD (the ledger entry)
- A census arm that ran from_value(operand) at the marker seam (since
  removed) introduced a nondeterministic SIGSEGV inside numpy's reduce walk
  (rc=139 between OPERAND-PRE and MARKER-CALL). Also observed 1/5 on the
  R126 binary under direct env — the R121_ITER-class interaction band, not
  a new regression from the landed code. Removed; recorded.

## NOT FIXED (named, R128 entry)
- m.prod/mul.reduce float band: the loop buffer copy-out / cast transfer at
  reduce completion (the NpyIter buffer → 0-d result transfer). One face
  there fixes mul AND the [None,None] tolist outputs (ndarray results)
  together — the same transfer class.
- keepdims repr band, m[0][0] + R121_ITER, astype RC=139 (descr singleton
  legacy-flags tail +0x3b0): unchanged from R126.
- np.dot(g,g) via the np.dot band returns a (arr, arr, None) tuple — wrong
  arity decode, recorded.

## GATES (commit 1466ac1ad, faces default-OFF)
- STOCK-ENV import (clean -u runner): NUMPY-OK 2.4.3 rc=0.
- dtypes band: **17 == 17** (product; oracle 17==17).
- numpy .so 700142ac re-verified.
- FULL #600 CHAIN, 10 suites SERIALIZED (fresh build of this branch):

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
NO compute flip, NO gate flip. The round's deliverable is the named-progress
stop: the reduce seed path named end-to-end inside numpy's own reduce with
bytes (calloc @1c6a0c → Pack @1c6a28 / get_identity blr @1c6a50 → assign
@1c6b2c → buffered loop → 0-d result → tiny-block w2 decode), the int-vs-
float band asymmetry proven by the sign-by-IEEE matrix, the answer decode
named, the R126 raw-bits mystery resolved, and the R127_SEEDWIRE face landed
default-OFF behind a clean-runner A/B that shows it inert-to-noisy (gate
stays OFF). R128 starts at the NpyIter buffer copy-out / cast transfer.

## FILES
- crates/ap-ce/src/state.rs — the R127 seedwire block (in-flight cell, fill
  face, postcall dump, ident_to_i64).
- crates/ap-ce/src/exports_method_mem.rs — the PyMem_Calloc hook.
- crates/ap-run/src/interp.rs — the in-flight bracket at the marker-call seam.
- .scratch/t5r127/REPORT.md — this file; CENSUS-NOTES.md — the append-only
  census log (notes 1–19).
- /Volumes/tmp/apwt/t5r127/rt/ — probe scripts (probe1/2/3.py, p_*.py,
  cleanrun.sh, lldb*.sh, cmp126*.sh, ab126.sh).
