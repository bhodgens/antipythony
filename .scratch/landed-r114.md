# R114 landed - the gufunc re-entry named to the exact word; the
TNUMWIRE face landed (live-verified, proven insufficient-alone);
R115 prices the loop-selection re-census (2026-12-29, main @ 80911a63e)

Landed 80911a63e (cherry-picked 04d851351, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the re-entry named to the exact word
THE CENSUS (APX_CE_R114_RECEN, read-only, capped): numpy's own
ufunc_call re-calls the matmul token with the SAME two ndarray operands
(1000+ deterministic crossings) through runtime_pycall (the C->Rust
PyObject_Call seam). OPDUMP/DESCRDUMP pin the defect word: the operand
descr IS the float64 band static (kind/type 'f'/'d', elsize/alignment
8/8 - all correct) whose [descr+0x1c] type_num reads 0xc=NPY_FLOAT ->
matmul loop selection takes the float32 path -> OBJECT-loop fallback ->
the token re-call (the R95/R100 descr-mis-resolution class, now
byte-named).

## THE FIX (APX_CE_R114_TNUMWIRE, default-OFF)
r114_operand_tnum_wire derives the ABI type_num from the descr's OWN
kind/type bytes (numpy's own registration identity - no synthesis) and
stores it into [descr+0x1c] probe-before-STORE when the live word
disagrees; read-only static declines to the R63 swivel path. Live:
'[r114] OPERAND-TNUM-WIRE 0xc->0xd' fires once and persists.

HONEST VERDICT: the wire alone does NOT fell the wall - the
RecursionError stands, so the type_num disagreement is real-and-named
but not the (only) re-entry author. R115 prices the loop-selection/cast
band re-census with the wire ON, plus the untouched np.dot 3-tuple
IDISPATCH result crossing and AR-F arange fill.

Battery 108/0 serialized (r53 first-run 1-fail = leaked-env flake, re-run
green); dtypes band 17==17; stock .so 700142ac; fmt clean; default
posture byte-identical. Gates stay OFF (honesty rule). Cleanup done.
