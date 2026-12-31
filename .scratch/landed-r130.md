# R130 landed - the NpyIter buffer chain named end-to-end; the copy-out
EXONERATED; the wall re-anchored to the seed→result transfer; the
no-seam statement recorded (2026-12-30, main @ 475489ad9)

Landed 475489ad9 (cherry-picked f62df6213 + 195c419ae, linear, fmt-clean,
battery 108/0 serialized, gh650 15/0 + gh655 20/20 re-verified, push
verified).

## The round's headline: the buffer chain named end-to-end; NO SEAM
THE CENSUS (source @v2.4.3 + disasm stock 700142ac): NpyIter_AdvancedNew
@1c69a4 with op_flags[0] READWRITE|ALLOCATE - THE LOOP-VISIBLE
ACCUMULATOR IS THE ITERATOR'S OWN ALLOCATED 0-d RESULT (GetOperandArray[0]),
not the seed scratch and not the user operand. Seed arms: initial==NULL
→ method getinit → PyMem_Calloc(1,esize) → blr; initial==None → no seed;
initial==other → calloc + PyArray_Pack. Seed→result =
raw_array_assign_scalar @1c6b2c (the GDTF product) before NpyIter_Reset.
The copy-out (npyiter_copy_from_buffers → TransferStridedToNDim) SOURCE
IS the loop accumulator - THE COPY-OUT IS NOT THE WALL (the R127
hypothesis corrected).

THE WALL RE-ANCHORED: the seed→result transfer (the R108 GDTF
inert-store class at the reduce seam) - PROOF: explicit initial=5.0 (the
Pack path) still answers 0.0; int initial=3 answers 2=1*1*2 (identity
carried, explicit dropped - the kwargs crossing also named); min/max
exact, add exact, mul 0 = inert assign + loop onto zero - THE WHOLE
MATRIX IS ONE TRANSFER.

## THE NO-SEAM STATEMENT (recorded)
THE RESULTWIRE face (APX_CE_R130_RESULTWIRE, default-OFF): PyMem_Malloc
records size-8 in-flight blocks and the seed calloc seam wires numpy's
own identity into the accumulator. LIVE VERDICT: ZERO malloc events
in-window (the 0-d result data is an npy_alloc_cache recycled block
never re-entering our exports) → the wire declines no-candidate, OFF==ON
3/3. NO SEAM statement: the broken store is numpy-own code on numpy-own
buffer never crossing our exports - a non-zero prod answer today would
be synthesis, REFUSED (DNR-21).

## R131 entry named
Census the result descr identity at the return seam (R63 COPY vs
op_dtypes[0] → GDTF same-dtype fast-arm mis-take → a WRAPMIRROR-class
descr re-point would be the first fixable seam), plus the explicit-
initial kwargs drop. LLDB lesson recorded (tracing the product breaks
the import band - all census in-product).

Battery 108/0 serialized; stock NUMPY-OK rc=0; dtypes 17==17; .so
700142ac; fmt clean. Gates stay OFF (honesty rule). Cleanup done.
