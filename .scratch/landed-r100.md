# R100 landed - the dot-result wall RE-TRACED: the receiver's wrap-meta
tnum was the loss point; TNUMFIX advances to the cast-rule wall
(2026-12-28, main @ 200c0a3e0)

Landed 200c0a3e0 (cherry-picked c58b5d59c, rebased over c749d7890,
fmt-clean, push verified). Verified: default posture rc=0 named-wall
(unchanged).

## The round's headline: the loss point byte-named and fixed
THE TRACE (live, new APX_CE_R100_TRACE arms): the caller's NULL is
array_dot's OWN NULL - the result never crosses to_value; the loss is
UPSTREAM. The receiver census: +08 = the REAL PyArray_Type static, +38
= the REAL float32 descr (type_num=0xb CORRECT), but descr->ob_type =
the float32 wrap-product meta whose tnum [+0x3b0] = 0x21 OUT OF RANGE
(oracle: 0xb) and scalar_type [+0x3b8] = 0 - numpy's dtype walk reads
the meta, sees the out-of-range tnum, answers OBJECT; the None-filled
object temp's dot loop multiplies Py_None*Py_None and array_dot answers
NULL.

THE FIX (APX_CE_R100_TNUMFIX, default-OFF): at the foreign-tpmethod
call boundary, when the receiver descr is real (type_num <= 0x14) but
its ob_type wrap-product meta's tnum is out-of-range, store numpy's OWN
descr->type_num into [meta+0x3b0] - writability-probed byte store,
never clobbers an in-range word, no synthesis. Live: [r100] TNUMFIX
3b0 0x21->0xb fired on the dot receiver.

A/B: OFF = standing NoneType*NoneType wall; ON = THE WALL CLEARED
(reproduced with R99_CASTMETHOD both ON and OFF), advancing to the next
named wall.

Also decoded: the 2 wall-moment gptd MISS rows cross with mp = a SERVED
layout dict != gptd_dict_word() - the R99 receiver gate CORRECTLY
declines (serving there re-created the R98 pc=0 fault); those are
GetCastingImpl casting-dict queries, not the dtype walk.

## NEW named wall + R101 priced
'TypeError: Cannot cast array data from <foreign> to <foreign>
according to the rule <str-bad>' (word0 = base+0xd12bd =
_float_common_dtype+0xa5, nm-verified). R101 priced: float-family
same-dtype cast impl (oracle dt_slots+0x60 = numeric_copy_or_byteswap)
+ the rule-string/%s render path.

Battery 108/0 serialized; .so stock 700142ac; fmt-clean; binary sha
verified. Cleanup done (36G free). Gates stay OFF (honesty rule: 0
clean all-faces-ON probes - the TNUMFIX wall is rc=1 TypeError).
