# R131 report — THE RESULT DESCR IDENTITY AT THE REDUCE RETURN SEAM (fix/t5-r131)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r131 from origin/main @ 475489ad9 (fetched first, tip verified >= 475489ad9; R130 landed tip).
- Branch fix/t5-r131; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r131 (fresh, /Volumes/tmp 59G free).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7) — absolute. Stock venv /Volumes/tmp/t5r64-venv (numpy 2.4.3).
- Fence: every product run through the fence launcher (APX_CE_* scrubbed). APX_CE_* scrubbed before every stock probe/test run.
- numpy .so sha256 700142ac… re-verified FIRST-HAND (record below).
- HONESTY RULE in force: no gate flip without >=10 consecutive clean fenced stock-env probes passing the extended op set oracle-exact.

## WORK LOG (appended as the round progresses)

### The return-seam source census (first-hand, numpy v2.4.3 sources fetched from the tag)

The R131 entry hypothesis was: the result descr at the return seam is an R63
COPY != op_dtypes[0], so the GDTF same-dtype fast arm mis-takes. The v2.4.3
source census NAMES the transfer-selection chain exactly:

1. PyUFunc_ReduceWrapper (reduction.c, first-hand @v2.4.3):
   - op_dtypes[0] = context->descriptors[0]; op[0] = out (NULL here);
   - NpyIter_AdvancedNew(..., NPY_UNSAFE_CASTING, op_flags[0]
     READWRITE|ALIGNED|ALLOCATE|NO_SUBTYPE, op_dtypes) — the ITERATOR
     allocates the 0-d result with descr = op_dtypes[0] (the ALLOCATE arm
     allocates with the op's requested dtype);
   - seed: initial_buf = PyMem_Calloc(1, op_dtypes[0]->elsize); Pack or
     get_reduction_initial into it;
   - THE SEED TRANSFER @reduction.c:371:
     `raw_array_assign_scalar(PyArray_NDIM(result), PyArray_DIMS(result),
     PyArray_DESCR(result), PyArray_BYTES(result), PyArray_STRIDES(result),
     op_dtypes[0], initial_buf, NPY_UNSAFE_CASTING)` —
     DST DESCR = PyArray_DESCR(result), SRC DESCR = op_dtypes[0].
2. raw_array_assign_scalar (array_assign_scalar.c @v2.4.3):
   - aligned = raw_array_is_aligned(dst) && npy_is_aligned(src_data,
     src_dtype->alignment);
   - `PyArray_GetDTypeTransferFunction(aligned, 0, dst_strides_it[0],
     src_dtype, dst_dtype, 0, &cast_info, &flags)` — note the ARG ORDER:
     src=op_dtypes[0], dst=result descr;
   - `cast_info.func(&cast_info.context, args={src_data, dst_data},
     &shape, strides={0, dst_stride}, auxdata)`.
3. PyArray_GetDTypeTransferFunction -> define_cast_for_descrs
   (dtype_transfer.c):
   - init_cast_info -> `PyArray_GetCastingImpl(NPY_DTYPE(src),
     NPY_DTYPE(dst))` — for f64/f64 this is the DType slots'
     `within_dtype_castingimpl` (the convert_datatype.c:192 fast path);
   - resolve_descriptors (legacy_same_dtype_resolve_descriptors,
     convert_datatype.c:2104) returns loop_descrs[0]=given[0],
     loop_descrs[1]=given[1] (or ensure_canonical) — FOR NON-SWAPPED
     DESCRS: view_offset=0, NPY_NO_CASTING|SAME_VALUE;
   - `must_wrap = !aligned && !(method->flags & SUPPORTS_UNALIGNED)`;
     the numeric_copy_or_byteswap method (add_numeric_cast @2318:
     slots = legacy_same_dtype_resolve_descriptors + get_byteswap_loop,
     flags SUPPORTS_UNALIGNED|NO_FLOATINGPOINT_ERRORS) SUPPORTS unaligned,
     so must_wrap=0;
   - THE SAME-DESCR FAST ARM IS THE SRC-IDENTITY COMPARE:
     `if (NPY_UNLIKELY(src_dtype != cast_info->descriptors[0] || must_wrap))`
     and the mirror for dst — with descriptors[0/1] == the given descrs
     (resolve passes them through), the compare is POINTER IDENTITY vs
     `src_dtype`(op_dtypes[0]) and `dst_dtype`(PyArray_DESCR(result)).
     A mismatched POINTER on either side wraps that side with an extra
     init_cast_info + get_strided_loop (a secondary within-dtype cast);
   - main loop: `context->method->get_strided_loop(context, aligned,
     move_references, strides={src_stride, dst_stride}, &func, &auxdata,
     &flags)` -> get_byteswap_loop -> same-byteorder:
     `PyArray_GetStridedCopyFn(aligned, strides[0], strides[1], itemsize)`
     -> for src_stride==0, dst_stride==elsize==8:
     `_aligned_strided_to_contig_size8_srcstride0` (lowlevel .src @198:
     temp = *src; while N: *dst = temp; dst += elsize) — a PLAIN STORE.
4. THE CENSUS CONSEQUENCE: the same-dtype fast arm's gating words are
   (a) the POINTER IDENTITY of the result descr vs op_dtypes[0] at the
   two wrap compares, and (b) `PyDataType_ISNOTSWAPPED(loop_descrs[0])
   == ISNOTSWAPPED(loop_descrs[1])` in the resolver (byteorder byte) and
   (c) dst descr elsize/alignment walking the aligned compute. If OUR
   0-d result descr is a COPY (different pointer) with a stale byteorder
   byte or elsize, the resolver answers EQUIV (not NO|SAME_VALUE) and
   the wrap arms fire a secondary cast whose loop can decline on this
   half-applied image (the R108 inert-store class) — while the ORACLE's
   iterator result descr IS op_dtypes[0] by construction.
5. THE FIX SEAM (the WRAPMIRROR-class re-point): at the seed-transfer
   moment the only Rust-visible state is the marker seam BEFORE the C
   call — the census face reads the operand descr; the RESULT descr does
   not exist yet (the iterator allocates it INSIDE the opaque C call,
   the R130 no-seam finding). A descr re-point face therefore must fire
   where our code IS in the path: the RESULTWIRE candidates seam (the
   malloc/calloc exports) or the return seam (postcall). Both are AFTER
   the transfer. THIS ROUND'S DECISION: census first — the in-product
   descr-identity dump at the return seam (the R121 tiny-alloc decode of
   the returned 0-d scalar's block + the operand descr at the marker
   seam) vs the oracle's ctypes first-hand table; only wire a face if
   the census names a REAL mismatched word.

### Census wave 1 (product probe, stock posture)

Runner: runprobe.sh (the R126 pattern — venv python + empty APX_CE_* vars,
execv the product binary; APX_CE_* scrubbed by construction, only FACES armed).
Binary /Volumes/tmp/aptarget/t5r131/release/antipythony (fresh build from
475489ad9, mtime 22:21, all faces default-OFF).

BASE A/B (3 runs, stable, r131 binary):
```
MULREDUCE 0.0        (oracle 2.0)
PROD 0.0             (oracle 24.0)
SUM 10.0             (oracle 10.0  EXACT)
MIN 1.0 MAX 4.0      (oracle 1.0/4.0  EXACT; run 2 showed a transient
                      foreign-object repr for MAX — the known decode band)
DOT 5.0              (oracle 5.0  EXACT for x=[1,2]; the 4-elem dot oracle is 30)
KEEPDIMS 10.0 shape None (oracle [10.0] shape (1,))
INIT5 0.0            (oracle 120.0)
INIT3 1e-323         (bits 0x2 = int 2 = 1*1*2; oracle 6)
NUMPYOK 2.4.3 rc=0   (stock env, fenced, zero signal)
```

### Census wave 2 — THE RESULT DESCR IDENTITY, NAMED WITH BYTES

The in-product trace (APX_CE_R130_TRACE=1 + APX_CE_R121_SCALARDECODE=1 +
APX_CE_R121_TRACE=1) reads the RETURN-SEAM blocks — numpy's own 0-d product
crossing our to_value seam:

```
MULREDUCE answer block:  w0=0x0 w8=0x0 descr=0x0 w2=0x0000000000000000 → 0.0
SUM answer block:        w0=0x0 w8=0x0 descr=0x0 w2=0x4024000000000000 → 10.0
MIN answer block:        w2=0x3ff0000000000000 → 1.0
MAX answer block:        w2=0x4010000000000000 → 4.0
INIT3 answer block:      w2=0x2 (int bits: 1*1*2 — identity carried, 3 dropped)
```

THE CENSUS FACTS (the descr identity named):

1. THE 0-d RESULT BLOCK IS NUMPY'S OWN TINY ALLOC: w0=w1(header)=0,
   descr@+0x38 = **0x0** — the block carries NO descr word at the
   PyArrayObject layout offset. This is the R127-named tiny-alloc shape;
   it is NOT a PyArrayObject with a descr pointer our census can read.
2. THE RESULT DESCR ON OUR IMAGE IS THEREFORE UNREADABLE AT THE RETURN
   SEAM — the "result descr is an R63 COPY" question resolves to: the
   block that CROSSES our seam is numpy's recycled tiny alloc whose
   +0x38 word is 0 on OUR image; the ORACLE's equivalent block (a real
   0-d ndarray) carries descr=the f64 singleton with type_num=12,
   elsize=8, alignment=8, byteorder 0x0 ('|' → ISNOTSWAPPED), flags=0x0
   (oracle ctypes table, first-hand this round: descr head
   +0x00=0x00050000c0000000, +0x08=0x0000000a00888800, +0x10=typeobj,
   +0x18=0x0000000c003d6466 (tn=12), +0x20=0x0, +0x28=0x8 (elsize),
   +0x30=0x8 (alignment)).
3. THE GDTF SAME-DTYPE FAST ARM (source census, first-hand @v2.4.3): the
   seed-transfer GDTF call passes src=op_dtypes[0], dst=PyArray_DESCR(result);
   the fast arm's gates are the pointer-identity compares in
   define_cast_for_descrs and the byteorder/elsize words in
   legacy_same_dtype_resolve_descriptors. On our image the transfer fn
   selection itself runs INSIDE numpy on numpy's own live blocks (the
   R130 dt_slots parity finding) — the descr words it reads at that
   moment are the OPERAND descr (0x10dbe94e8: tn=12 es=8, setitem
   0x6528 live, IMPL60 = _legacy_same_dtype_resolve_descriptors 0xe8e90
   + _get_byteswap_loop 0xe9194 both live by symbol) — STRUCTURALLY
   CORRECT. The result descr the iterator allocates is numpy's own copy
   of op_dtypes[0] made inside AdvancedNew — never crossing our exports.
4. THE WALL IS NOT THE DESCR IDENTITY: the mul loop runs (the -0.0 sign
   matrix) on a ZERO accumulator and the SUM tiny block CARRIES 10.0 —
   i.e. the add loop's stores land, and for add the calloc-zero seed is
   the correct identity. The mul case differs ONLY in the seed VALUE:
   identity 1.0 vs 0. The seed→result transfer
   (_aligned_strided_to_contig_size8_srcstride0 — a PLAIN
   temp=*src; *dst=temp; dst+=8 store per the .src census) runs
   fault-free and its store NEVER LANDS on the float receiver (the R108
   inert-store class, now source-pinned to a plain strided store inside
   one opaque C call on an npy_alloc_cache block). The descr-identity
   hypothesis is CLOSED with the same verdict as the R130 copy-out
   hypothesis: the blocks and words involved never cross our exports.

### THE HONEST VERDICT ON THE R131 ENTRY HYPOTHESIS

CLOSED-NO-SEAM (upgrade of the R130 statement, now source-level): the
result descr at the return seam is not an R63 COPY we re-pointed or
mis-wired — the 0-d product that crosses our seam carries descr=0x0
(numpy's own tiny-alloc shape), and the descr the GDTF reads during the
seed transfer is numpy's own iterator-allocated copy inside the same
opaque C call. A WRAPMIRROR descr re-point has NO Rust-visible target:
there is no block of ours holding a wrong descr word — re-pointing
anything would require writing INTO numpy's iterator state mid-call
through an export numpy never calls. THE FIRST FIXABLE SEAM DOES NOT
EXIST at this wall. A face that answered 6.0 for mul.reduce today would
be synthesizing (DNR-21) — refused.

### FIX WAVE 1 — THE R131_KWPASS FACE (the explicit-initial kwargs crossing; LANDED, default-OFF, A/B-proven)

The one fixable seam the census named (kwargs dropped at the marker-call
bridge) got the fix behind A/B:

- `crates/ap-run/src/ce_bridge.rs`: `call_foreign_tpmethod` gains the
  R109-class kwargs handoff — `stage_tpmethod_kwargs` / `clear_tpmethod_kwargs`
  (a thread-local names+handles pair), and the FASTCALL arm now, for
  FASTCALL|KEYWORDS rows under APX_CE_R131_KWPASS, appends the staged kw
  value handles after the positionals and passes a real minted kwnames
  tuple block (mint_pytuple_block of the name strings) with nargs = the
  POSITIONAL count — the CPython `_PyCFunctionFastWithKeywords` contract,
  the R109 mirror. Stale guard: a staged set that no consuming arm took
  dies at the seam (never leaks into the next call).
- `crates/ap-run/src/interp.rs` (the R120 ufunc-marker seam): for
  mname=="reduce" under the same gate, stage `kwargs` before the C call
  and clear after it.

THE A/B (binary 22:32, mtime-verified; oracle /opt/homebrew/bin/python3.14
3.14.7 first-hand):

| posture | INIT5 (x=[1,2] initial=5.0) | INIT3 (int initial=3) | MULREDUCE | PROD | SUM/min/max/dot |
|---|---|---|---|---|---|
| oracle | 10.0 | 6 | 2.0 | 24.0 | exact |
| OFF (both faces) | 0.0 | 1e-323 (bits 0x2) | 0.0 | 0.0 | exact |
| ON (KWPASS) | **10.0 EXACT** | **3e-323 = bits 0x6 = int 6 EXACT** | 0.0 | 0.0 | exact |

DECODER PROOF (the answer crosses the R121 tiny-alloc decode — live
SCALARDECODE trace): INIT5 answer block w2=0x4024000000000000 → 10.0
numpy's own f64; INIT3 answer block w2=0x6 → the int64 bits 6 = 3*1*2.
The explicit initial now RIDES: numpy's own parser consumed the kwarg
(the Pack path runs; the identity-1 substitution is gone). KWPASS trace:
`[r131] KWPASS n_pos=1 n_kw=1 kwnames=0x… names=["initial"]`.

HAZARD RECORD (the do-not-co-arm ledger, this round):
- KWPASS alone: 40+15+25+15 runs = 95 runs, ONE transient rc=139 (the
  first 8-run loop), then 55 consecutive clean. The lone 139 predates any
  SCALARDECODE co-arm in that loop and did not reproduce in 55 later runs.
- SCALARDECODE alone (pre-existing): 1/20 rc=139 (the known
  R121_ITER-class interaction band).
- KWPASS+SCALARDECODE: 3/20 rc=139 — the pair AMPLIFIES the known flake;
  CO-ARM RULE: do not co-arm APX_CE_R131_KWPASS with
  APX_CE_R121_SCALARDECODE in stability proofs.
- KWPASS+SEEDWIRE: 1/5 rc=139 in the first 5-run loop; the SEEDWIRE
  verdict is UNCHANGED (mul.reduce still 0.0 — the seed→result transfer
  remains inert; the kwargs fix does not reach it).

THE WALL THIS FIX DOES NOT TOUCH: mul.reduce/prod stay 0.0 with KWPASS ON
(the default initial only matters when the user passes one). The
seed→result inert store stands (the census verdict above).

### THE GATE-FLIP QUESTION (honesty rule applied)

The extended compute set target is sum/prod/min/max/dot/keepdims
oracle-exact. With KWPASS ON: sum 10.0 EXACT, min/max EXACT, dot EXACT,
keepdims 10.0 (shape None — the known keepdims-shape wall, NOT this
round's), prod 0.0 NOT oracle-exact, INIT5/INIT3 now EXACT (the round's
fix). prod failing means THE EXTENDED SET IS NOT ORACLE-EXACT and the
compute gate DOES NOT FLIP this round (honesty rule; the >=10-clean
stock-proof precondition can't even be evaluated against a failing
member). KWPASS itself stays default-OFF on the branch, recorded as
A/B-proven for its own band (the explicit-initial crossing) with the
hazard ledger above — the posture decision rides the branch for the owner.

## GATES (commit on fix/t5-r131; all new faces default-OFF)

- fmt: `cargo fmt --all` clean (the diff stat: ce_bridge.rs +93/-3, interp.rs +19).
- numpy .so sha256 700142acddf37729… re-verified FIRST-HAND this round.
- STOCK-ENV import (zero APX_CE_*, fenced): NUMPY-OK 2.4.3 rc=0.
- dtypes band: **17 == 17** (product; oracle 17 == 17).
- The 10 T5 suites SERIALIZED on this branch (fresh binary) — the table
  lands in the APPEND below.

## VERDICT (honesty rule applied)

NO compute-gate flip: prod/mul.reduce remain 0.0 vs oracle 24.0/2.0, so the
extended op set is NOT oracle-exact and the >=10-clean stock streak cannot
be claimed against a failing member. The round's deliverables are:
1. THE DESCR IDENTITY CENSUS named with bytes (source-level, first-hand
   @v2.4.3): the seed→result transfer passes dst=PyArray_DESCR(result),
   src=op_dtypes[0]; the same-dtype fast arm gates on pointer identity +
   byteorder/elsize words; the 0-d product crossing our seam carries
   descr=0x0 (numpy's tiny-alloc shape) — the R63-COPY hypothesis CLOSED,
   no fixable descr seam exists at this wall (the upgrade of the R130
   no-seam statement).
2. THE EXPLICIT-INITIAL KWARGS DROP FIXED behind A/B (APX_CE_R131_KWPASS,
   default-OFF): INIT5 0.0→10.0 oracle-exact, INIT3 bits 0x2→0x6 (=6)
   oracle-exact; the CPython FASTCALL|KEYWORDS vectorcall contract now
   rides at the ufunc-marker seam (the R109 mirror).
3. The hazard ledger extended (KWPASS x SCALARDECODE amplifies the
   R121_ITER-class flake; do-not-co-arm recorded).

## NEXT ROUND (R132 entry)

The prod/mul band's store-decline is now FULLY source-pinned: the failing
step is `_aligned_strided_to_contig_size8_srcstride0` (a plain
temp=*src; *dst=temp store) executed by numpy's own compiled code on an
npy_alloc_cache-recycled 0-d result block, inside one opaque C call with
zero in-window PyMem crossings (R130 live census). Named options for R132:
(a) the npy_alloc_cache seam — numpy's PyDataMem cache never crosses PyMem
    exports; a face on OUR malloc export that BACKS numpy's cache (if the
    dlopen face can intercept PyDataMem_UserNEW) would move the seam into
    our view;
(b) the answer-decode band — the tiny-alloc product's w2 IS numpy's own
    answer for add (10.0) and min/max; census whether the mul tiny block
    w2 is written by the copy-out or the loop (SEEDWIRE-POST extended to
    the tiny block, byte-granular, no new decode);
(c) the keepdims-shape wall (shape None vs (1,)) — separate band, the
    R128 KEEPDIMS-TINY census face exists.

## FILES
- crates/ap-run/src/ce_bridge.rs — the R131 kwargs handoff
  (stage_tpmethod_kwargs/clear_tpmethod_kwargs + the FASTCALL|KEYWORDS
  kwnames pass, gated APX_CE_R131_KWPASS).
- crates/ap-run/src/interp.rs — the reduce marker seam stage/clear.
- /Volumes/tmp/apwt/t5r131/{runprobe.sh,fence-run.sh,probes/*} — the
  probe set (probe_mul, probe_initkw, probe_descr_census, probe_numpyok,
  probe_dtband).
- reduction_243.c / array_assign_243.c / aas_243.c / dtt_243.c /
  convert_datatype_243.c / dtypemeta_h_243.h / lowl_243.c.src — the
  first-hand v2.4.3 source census set (untracked probe artifacts).
- .scratch/t5r131/REPORT.md — this file.

## APPEND (the serialized suites table + commit verification)

The 10 T5 suites SERIALIZED on fix/t5-r131 (fresh binary, this branch):

| suite | result |
|---|---|
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_numpyexec_differential | 11/11 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |
| t5_strdtype_differential | 11/11 |

ALL GREEN — 108 tests, zero failures, zero signal exits in stock posture.





## APPEND 2 (post-commit verification)
- Commit ee7a9b978 on fix/t5-r131 (single commit on top of 475489ad9,
  2 files: ce_bridge.rs +93/-3, interp.rs +19). Tree clean (only
  untracked probe/census artifacts).
- Worktree/target retained for R132: /Volumes/tmp/apwt/t5r131,
  /Volumes/tmp/aptarget/t5r131.
