# R131 landed - the result descr identity census (R63-copy hypothesis
CLOSED source-level) + the explicit-initial kwargs fix (R131_KWPASS)
(2026-12-30, main @ 394b987cd)

Landed 394b987cd (cherry-picked ee7a9b978, linear, fmt-clean, battery
108/0 serialized, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the R63-copy hypothesis CLOSED source-level +
the kwargs fix A/B-proven
THE CENSUS (numpy v2.4.3 sources fetched from the tag + live traces):
the seed→result transfer passes dst=PyArray_DESCR(result),
src=op_dtypes[0] into the GDTF same-dtype fast arm (pointer identity +
byteorder/elsize words) → numeric_copy_or_byteswap → a PLAIN temp=*src;
*dst=temp store. The 0-d product crossing our seam carries w0=w1=0
descr@+0x38=0x0 (numpy's tiny-alloc shape - NOT a readable descr) while
the oracle's block carries the f64 singleton. THE R63-COPY HYPOTHESIS
CLOSED: the descr the GDTF reads is numpy's own iterator-allocated copy
inside one opaque C call never crossing our exports; the mul loop runs
on a ZERO accumulator (add's loop stores LAND - the SUM tiny block
carries 10.0 EXACT) and mul differs ONLY in the seed value (1 vs 0).
NO WRAPMIRROR re-point exists (no Rust-visible target - DNR-21 refusal
recorded).

## THE FIX (APX_CE_R131_KWPASS, default-OFF)
THE EXPLICIT-INITIAL KWARGS CROSSING named and fixed: the R109 module-fn
kwargs handoff never reached call_foreign_tpmethod (the marker seam
calls the bridge directly), so numpy's parser saw initial=_NoValue.
stage_tpmethod_kwargs/clear_tpmethod_kwargs thread-local + the
FASTCALL|KEYWORDS arm appends the kw value handles and passes a real
mint_pytuple_block names tuple with positional-count nargs. A/B: OFF
INIT5=0.0/INIT3=bits 0x2; ON INIT5=10.0 EXACT (5*1*2), INIT3=bits 0x6=6
EXACT (3*1*2) - the Pack path ran, the identity substitution gone.

Hazard ledger: do-not-co-arm KWPASS x R121_SCALARDECODE (3/20 rc=139 vs
1/20 alone; KWPASS-alone 55 consecutive clean).

## Named walls (R132 entry)
The inert-store verdict stands, source-pinned to a plain strided store
on an npy_alloc_cache-recycled 0-d result inside one opaque C call.
R132 entry: (a) the npy_alloc_cache seam via PyDataMem interception, (b)
the mul tiny-block w2 writer census, (c) the keepdims-shape wall (shape
None vs (1,)).

Battery 108/0 serialized; stock NUMPY-OK rc=0; dtypes 17==17; .so
700142ac; fmt clean. Gates stay OFF (honesty rule). Cleanup done.
