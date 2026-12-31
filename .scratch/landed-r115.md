# R115 landed - the re-entry author named (_PyVectorcall_Call on our
image vs the token's own vectorcall member); the shapeless-operand wall
named for R116 (2026-12-29, main @ fe7853005)

Landed fe7853005 (cherry-picked 422560263, linear, fmt-clean, battery
108/0 serialized, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the recursion author named with bytes
WITH TNUMWIRE ON (gated APX_CE_R115_TAB, read-only, oracle-cross-checked):
(1) PyUFunc_Type.tp_call (+0x80) = _PyVectorcall_Call ON BOTH IMAGES -
the oracle reads the same slot live. So the R113 arm blrs OUR OWN
_PyVectorcall_Call (antipythony+0xb9d70), which re-enters runtime_pycall
with the same token+operands - THAT IS the recursion author.
(2) The token carries its OWN vectorcall fn at the type's declared
tp_vectorcall_offset (+0x38 = 0xa0): [tok+0xa0] =
_ufunc_generic_vectorcall (so+0x1c7ca8) - the fn CPython reaches and our
arm never did.

## THE WIRE (APX_CE_R115_VECWIRE, default-OFF)
Re-walks _UFUNC_API for PyUFunc_Type, reads the type's own
tp_vectorcall_offset, reads the token's vectorcall fn at that offset,
dladdr-owner-verifies it lives in _multiarray_umath (never our seam),
then calls the vectorcall ABI. A/B: OFF = RecursionError; ON = SIGSEGV
inside numpy's own code - census-verified identity route, NOT
wall-clearing, honestly recorded.

## THE NEXT DEFECT WORD (R116 wall) - the operand blocks are SHAPELESS
The operand ndarray blocks carry nd=0 (@+0x18 u32), dims=NULL (@+0x20),
strides=NULL (@+0x28): shapeless 0-d shells with correct ob_type (real
PyArray_Type) + correct descr (post-TNUMWIRE 0xd) + valid data. The R71
park resolves to the same shapeless identity (mint-time park of a 0-d
temp, shape never filled). numpy's generic_vectorcall walks them and
SIGSEGVs.

## R116 priced (two fixes)
(a) fix the park - R71/R107 insertion-order park records a 0-d temp
identity; park post-shape-fill; or (b) shape-wire the block
probe-before-STORE from the runtime ndarray's own shape/strides - then
re-run the VECWIRE A/B: generic_vectorcall on shape-correct numpy-owned
operands is the exact CPython compute path for x @ x.

Battery 108/0 serialized; stock .so 700142ac; fmt clean; default posture
byte-equal to origin/main (403 gated-only insertions). Gates stay OFF
(honesty rule). Cleanup done.
