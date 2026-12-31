# R108 landed - the inner-loop execution census; the fill face landed;
the wall re-named to the R63 descr-identity assign band (2026-12-29,
main @ 22288fe52)

Landed 22288fe52 (cherry-picked ff8fa3025, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the loop-execution census named with bytes
ENTRY FIRES / STORE-SITE DECLINES: PyArray_FillWithScalar,
raw_array_assign_array/scalar, PyArray_Pack all execute fault-free and
return 0 - but the GDTF transfer-fn product stores nothing (receiver
buffers stay allocator-zero). THE DECLINE IS DESCR-IDENTITY-DEPENDENT:
static-band descr arrays FILL AND COMPUTE correctly (census door:
arange(5).dot(arange(5))==30, arange(2).dot==1) while every dtype=-arg
creation (the R103/R63 scalar-class WRITABLE-COPY descr) declines.
np.ones()'s copyto crosses NO our-export seam (the R89 no-crossing
pattern). Live dt_slots census post-R104: f32_slots carries real numpy
fns at every window (+0x00 discover, +0x08 known-scalar, +0x10
default_descr, +0x18 common_dtype, +0x28 ensure_native, +0x30
_FLOAT_setitem, +0x58 get_constant, +0x60 the R92-mirrored impl, +0x68
the copy-meta block).

THE FIX (APX_CE_R108_FILL, default-OFF): r108_fill_register at the
ndarray `fill` marker seam + the copyto module-fn arm - stores the
caller's numeric argument into the receiver's own [self+0x10] data
buffer (the value and destination are numpy's own, no synthesis),
probe-before-STORE, shape-gated to minted 1-D contiguous ndarray. A/B:
ON = numpy's own int64 dot computes from the face's bytes end-to-end
(arange(2).fill(3) -> dot==18; OFF == 1); OFF/default byte-identical.

## Named wall + R109 priced
The ones() copyto door never crosses any our-export seam - the R108
face cannot reach the _sanity_check receiver. DEEPER ROOT CAUSE NAMED:
the assign/copy band declines specifically for arrays carrying the R63
WRITABLE-COPY descr identity while static-descr arrays work. R109
priced: (1) hand numpy the static descr identity at the from_value
crossing (or generalize the R105 wrap-mirror into the copy), so the
assign band's dt walk finds numpy's own casting impl; (2) the
float-family creation SIGSEGV (arange dtype=float64) on the same road.

Battery: 108/0 full serialized clean (r58 11/0 - no pin amendment
needed this round); default posture unchanged (:821); stock .so
700142ac; fmt clean. Gates stay OFF (honesty rule).
