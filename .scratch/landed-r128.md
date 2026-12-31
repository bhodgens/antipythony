# R128 landed - the astype descr-tail wire (default-OFF); the NEXT seam
named past it; keepdims census complete (2026-12-30, main @ ff693ff09)

Landed ff693ff09 (cherry-picked 6225c5643, linear, fmt-clean, battery
108/0 serialized, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the astype wire landed + the next seam named
THE CENSUS (disasm stock .so first-hand; R126's descr=NULL reading
corrected): the astype rc=139 is the _PyArray_CastDescrToDType
tail-call transferring through NULL - the dtype arg IS present, the DEAD
WORD is the descr's dt_slots-tail +0x3c8 whose +0x10 default_descr slot
is 0. The receiver chain is healthy (tn 0xc, flags 9); the dtype ARG
descr carries +0x3b0=0 +0x3c0=0 +0x3c8->block with +0x10=0. Oracle
ctypes ground truth: descr +0x1c tnum, +0x3c8 = the live DTypeMeta (tag
word0, flags 9, dt_slots with live +0x10/+0x30 fns), all legacy families
SHARE the dt_slots block.

THE FACE (R128_DESCRTAIL, default-OFF, writable_descr_copy_for): tnum
wire (+0x3b0), flags byte wire, dt_slots re-point probe-before-STORE
from the ob_type meta chain + the shared-legacy-slots 17-band fallback.
A/B: the wire FIRES and the copy carries a LIVE dt_slots - rc=139
PERSISTS. THE NEXT SEAM NAMED: the tnum head-read answers WRONG values
for non-band singleton statics (int64 crossing stat image+0x135998 reads
0x14) and the copy ob_type is the walk shell (default_descr tail lands
on the shell).

## KEEPDIMS-TINY census complete
The keepdims product blocks carry w2=f64(10.0) with NO inline (1,1) dims
pair in words 3..6 - the product shape is NOT in the tiny head; the true
(1,1) product block census is R129's task. R129 also: astype copy
ob_type/family identity.

Battery 108/0 serialized; stock NUMPY-OK rc=0; dtypes 17==17 3/3; .so
700142ac; fmt clean. Gates stay OFF (honesty rule: astype/keepdims/
prod/m00 remain RED). Cleanup done.
