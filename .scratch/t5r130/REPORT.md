# R130 report — THE NPYITER BUFFER-CHAIN CENSUS + THE RESULT-WIRE FACE (fix/t5-r130)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r130 from origin/main @ ff693ff09 (fetched first; tip verified >= ff693ff09; R128 landed tip).
- The R127 branch (fix/t5-r127, commit 1466ac1ad) was NOT on origin/main — cherry-picked onto this branch FIRST (f62df6213) so the SEEDWIRE face + in-flight bracket exist to build on.
- Branch fix/t5-r130; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r130 (fresh); every build mtime-verified.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6) — absolute. Stock venv /Volumes/tmp/t5r64-venv (numpy 2.4.3).
- Fence: every product run through runf.sh (APX_CE_* scrubbed, then only non-empty FACES armed). APX_CE_* scrubbed before every stock probe/test run.
- numpy .so sha256 700142acddf37729… re-verified FIRST-HAND pre- and post-round.
- LLDB LESSON (recorded): lldb-tracing the product binary (direct launch AND venv-python exec-follow, breakpoints pre-bound or not) deterministically breaks the numpy import band ("type object 's' has no attribute type" at _type_aliases.py:41) — the import wall under ptrace differs from the fence-runner wall. All live census this round is IN-PRODUCT (Rust-side trace faces), not lldb. Do not retry lldb on this product without a new face for the ptrace band.

## THE BUFFER CHAIN — NAMED WITH BYTES (source @v2.4.3 tag + disasm stock .so 700142ac)

PyUFunc_ReduceWrapper (reduction.c):
1. `NpyIter_AdvancedNew(2, [out, operand], it_flags, KEEPORDER, UNSAFE_CASTING, …)` @1c69a4
   it_flags = BUFFERED|EXTERNAL_LOOP|GROWINNER|ZEROSIZE_OK|REFS_OK|DELAY_BUFALLOC|
   DONT_NEGATE_STRIDES|COPY_IF_OVERLAP; op_flags[0] (result) =
   READWRITE|ALIGNED|ALLOCATE|NO_SUBTYPE — THE LOOP-VISIBLE ACCUMULATOR IS THE
   ITERATOR'S OWN ALLOCATED 0-d ARRAY (`result = NpyIter_GetOperandArray(iter)[0]`
   @1c69cc-1c69d0), not the user operand and not the seed scratch.
2. Seed selection @1c69d8-1c6a64 (disasm, exact):
   - initial==NULL → get_reduction_initial path: ldr x8,[x21+0x8] (context->method),
     ldr x8,[x8+0x48] (method->get_reduction_initial), cbz → skip; live →
     PyMem_Calloc(1, esize) @1c6a0c → blr x8 @1c6a50 → has_initial(w0)==0 →
     PyMem_Free + initial_buf=NULL; else keep.
   - initial==None → 1c6a64 (initial_buf=NULL).
   - initial==other → calloc @1c6a0c → PyArray_Pack(descr, buf, initial) @1c6a28.
   - THE SEED SCRATCH IS PyMem_Calloc'd, PACKED BY NUMPY'S OWN CODE, and freed
     (PyMem_Free @1c6a60 on has_initial==0, PyMem_FREE(initial_buf) on the success
     path — live-confirmed: SEEDWIRE-POST reads show the scratch consumed/reused
     at the return seam).
3. Seed → result: `raw_array_assign_scalar(nd, dims, descr, PyArray_BYTES(result),
   strides, op_dtypes[0], initial_buf, NPY_UNSAFE_CASTING)` @1c6b2c — the
   GetDTypeTransferFunction product (disasm @0xd8d24: GDTF then the strided-loop
   blr @0xd8e50). NpyIter_Reset @1c6b40 AFTER the seed assign.
4. THE LOOP: reduce_loop (ufunc_object.c) walks the iterator; with initial_buf !=
   NULL skip_first_count==0 → the inner strided loop multiplies ALL elements onto
   the result; with initial_buf==NULL → CopyInitialReduceValues (PyArray_CopyInto
   of operand[0]) + skip_first (first-visit skip) path.
5. THE COPY-OUT: npyiter_copy_from_buffers @0x13e174 → PyArray_TransferStridedToNDim
   @0x13e310 (NpyIter_Deallocate) — moves each op's BUFFER back onto the real op
   arrays. The copy-out's SOURCE is the accumulator the loop wrote — it is NOT
   where the wall sits (R127's hypothesis corrected).
6. Legacy ArrFuncs = the dt_slots+0x70 REGION (disasm _PyDataType_GetArrFuncs
   @0x109f0c: ldr x8,[x0+0x8]; ldr x8,[x8+0x3c8]; add x0,x8,#0x70; ret — the
   ADDRESS of slots+0x70 is returned, not a pointer stored there). Live census
   (R130 DTSLOTS/ARRFUNCS): ours reads +0x70..+0xf8 ALL ZERO — and the ORACLE
   ctypes table reads the SAME zeros: the region is zero on a HEALTHY oracle too,
   so the ArrFuncs region is NOT the wall (my first reading of it as a pointer
   was corrected; the second as a live region: zero on both sides = inert).

## THE DECISIVE A/B MATRIX (oracle /opt/homebrew/bin/python3.14; 3 runs/posture, stable)

| posture | mul.reduce x[1,2] | m.prod | m.sum | min/max | x.dot(x) |
|---|---|---|---|---|---|
| oracle | **2.0** | **24.0** | 10.0 | 1.0/4.0 | 5.0 |
| compute-7 | 0.0 | 0.0 | 10.0 | 1.0/4.0 | 5.0 |
| +SEEDWIRE (R127) | 0.0 | 0.0 | 10.0 | 1.0/4.0 | 5.0 |
| +RESULTWIRE (R130) | 0.0 | 0.0 | 10.0 | 1.0/4.0 | 5.0 |
| explicit initial=5.0 | oracle 10.0 / ours **0.0** | | | | |
| int initial=3 | oracle 6 / ours **2** (bits 0x2) | | | | |

## THE WALL — NARROWED TO ONE STEP, WITH THE PROOF CHAIN

1. The R127 sign matrix ([-1.0] → -0.0) proves the mul loop RUNS COMPLETELY on a
   ZERO accumulator, and m.sum 10.0 exact proves the loop's own stores into the
   iterator's result block LAND on our image.
2. SEEDWIRE byte-confirms numpy's identity (1.0) lands in the seed scratch — and
   the answer stays 0.0 ⇒ the seed→result transfer @1c6b2c is the broken step.
3. explicit initial=5.0 takes the PACK path (initial!=None, Pack @1c6a28) —
   answer still 0.0 ⇒ BOTH identity sources (Pack and getinit) end with the
   result at zero: the transfer store into the iterator's 0-d result is INERT
   (the R108-named class: the GDTF-dispatched loop fn runs fault-free but its
   store never lands; the receiver stays allocator-zero).
4. int initial=3 → ours = 2 = 1*1*2: the int-band transfer lands but carries the
   identity 1, NOT the explicit 3 — the explicit-initial crossing ALSO drops
   (the kwargs crossing; recorded, separate face).
5. min/max exact: their identity is None → no seed path (CopyInto + skip_first).
   add exact: identity 0 == calloc-zero. The WHOLE matrix is this one transfer.

## THE FIX ATTEMPT — R130_RESULTWIRE (landed default-OFF; INERT, honestly recorded)

- Face shape (APX_CE_R130_RESULTWIRE, default-OFF): the PyMem_Malloc export
  records size-8 blocks while the reduce bracket is in flight
  (r130_result_malloc_candidate); the seed calloc seam (r127_seedwire_fill) then
  wires numpy's own identity bytes (the R126 decode — no new decode, no
  synthesis) into the most recent candidate — the loop-visible accumulator —
  probe-before-STORE. numpy's own inert assign then runs on the same block (its
  store never lands → our bytes survive) and the loop multiplies onto the
  identity. int band inert-equal (transfer lands with the same value); add
  inert-equal; min/max no seed path.
- LIVE VERDICT (trace): **zero malloc(8) events inside the reduce window** —
  numpy allocates NOTHING through PyMem_Malloc/RawMalloc in-window (the 0-d
  result data comes from numpy's own npy_alloc_cache free list — recycled blocks
  never re-enter our exports). The wire declines no-candidate. OFF == ON
  byte-identical 3/3. GATE STAYS OFF (honesty rule).
- Census face landed: r130_reduce_seed_census (APX_CE_R130_TRACE, read-only,
  capped 12) — the operand descr → meta → dt_slots full word window + the
  IMPL60/CASTDICT blocks at the marker seam. Result: the f64 dt_slots on our
  image are STRUCTURALLY IDENTICAL to the oracle ctypes table (setitem +0x30 =
  0x6528 live, +0x58/+0x60/+0x68 live heap blocks; +0x48 getinit NULL on BOTH —
  the +0x48 slot is on the DType's dt_slots, NOT the ufunc method; the method
  block's getinit is a different structure, live by the calloc-fire proof).

## WHY THERE IS NO SEAM (the honest statement)

The broken store is executed by numpy's OWN compiled code (the GDTF-built
strided transfer inside raw_array_assign_scalar @0xd8e50's blr) on numpy's OWN
buffer (the iterator-allocated result), with the RESULT block never crossing
any of our exports: PyMem_Malloc/RawCalloc/RawMalloc in-window = zero events
(live census), the descr slots are structurally faithful vs the oracle, and the
transfer fn is selected by numpy at runtime from the same live blocks the
oracle uses. The R108 fix could bypass numpy because the FILL band crosses OUR
method-call seam BEFORE the C call; the reduce seed transfer runs INSIDE one
opaque C call with no Rust-visible state between calloc and decode. Any face
that answers a non-zero prod/mul.reduce value today would be synthesizing
numpy's answer — refused (DNR / no-synthesis standing rule).

## GATES (commit on fix/t5-r130; faces default-OFF everywhere)

- STOCK-ENV import (zero APX_CE_*, fence-runner): NUMPY-OK 2.4.3 rc=0.
- dtypes band: **17 == 17** (product; oracle 17==17).
- numpy .so 700142ac re-verified post-round.
- The 10 T5 suites SERIALIZED (fresh binary, this branch):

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

ALL GREEN — 108 tests, zero failures, zero signal exits in stock posture.

## VERDICT (honesty rule applied)

NO gate flip. The extended compute set does NOT pass mul/prod oracle-exact
(0.0 vs 2.0/24.0). The round's deliverable is the named-progress stop:
- the NpyIter buffer chain named end-to-end with bytes (AdvancedNew flags,
  seed-selection arms @1c69d8-1c6a64 with all three branches, seed scratch
  calloc/Pack/free, the @1c6b2c transfer, Reset, reduce_loop skip_first vs
  seeded arms, the copy-out @13e174→13e310);
- the wall re-anchored from "copy-out" (R127 hypothesis) to the seed→result
  transfer (raw_array_assign_scalar), proven by the explicit-initial A/B
  (5.0→0.0) and the int initial crossing (3→2);
- the ArrFuncs hypothesis CLOSED (zero on both oracle and ours — inert region);
- the DType dt_slots + IMPL60 + CASTDICT structural parity vs oracle proven;
- the lldb-inproduct-breaks-import lesson recorded;
- two faces landed default-OFF with an honest inert A/B (RESULTWIRE + the
  census face).

## NEXT ROUND (R131 entry)

The transfer fn's selection: census the GDTF call INSIDE raw_array_assign_scalar
by arming a census read of the RESULT block's descr identity vs op_dtypes[0] at
the return seam (the SEEDWIRE-POST pattern extended: dump [result descr] and
[result data] words at postcall — the result PyArrayObject block is reachable
through the tiny-block decode chain in REVERSE: the tiny block IS the result).
If the result descr on our image is an R63 COPY (≠ op_dtypes[0]), GDTF's
dst-dtype==src-dtype fast arm mis-takes → wrong transfer class → inert store.
A face that re-points the result descr to op_dtypes[0] (probe-before-STORE,
the R105 WRAPMIRROR class) would be the first fixable seam. Also named: the
explicit-initial kwargs crossing drop (int 3 → identity 1 observed).

## FILES
- crates/ap-ce/src/state.rs — R130_RESULTWIRE (candidates ring + fill face),
  r130_reduce_seed_census (DTSLOTS/IMPL60/CASTDICT/ARRFUNCS/SEEDCENSUS).
- crates/ap-ce/src/exports_method_mem.rs — the PyMem_Malloc candidate hook.
- crates/ap-run/src/interp.rs — the census call at the reduce marker seam.
- /Volumes/tmp/apwt/t5r130/{runf.sh,probe_ops.py,probe_mul.py,probe_init.py,
  probe_numpyok.py,probe_dtband.py,lldbrun*.sh (superseded),build130*.log,
  suites130.log} — probes and gates.
- .scratch/t5r130/REPORT.md — this file.

## APPEND (post-commit verification)
- IMPL60 words identified by symbol (stock .so nm): +0x38 = _legacy_same_dtype_resolve_descriptors
  (@0xe8e90), +0x40 = _get_byteswap_loop (@0xe9194) — the same fns the oracle carries (heap-copied at
  its slots, image fns at ours — structurally identical, one more no-diff datum).
- Post-commit verification: fresh binary (mtime 22:08) answers stock NUMPY-OK 2.4.3 rc=0; tree clean
  (only untracked build/probe logs); commit 195c419ae on fix/t5-r130 (2 commits: R127 cherry-pick
  f62df6213 + the R130 commit).
- Worktree/target retained for R131: /Volumes/tmp/apwt/t5r130, /Volumes/tmp/aptarget/t5r130.
