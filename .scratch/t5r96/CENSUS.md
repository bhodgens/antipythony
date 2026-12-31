# R96 setitem census — oracle ground truth + product live census plan

## What R96 must produce (per brief)
1. setitem census: the object-cast WRITE path — the OBJECT DType's
   dt_slots +0x110 (setitem) word. R94 wired +0x118 (getitem). The
   object cast temp (any->object cast product array) has elements
   Py_None — the WRITE path (setitem at +0x110) is the priced author.
2. MatrixProduct2 OBJECT mis-resolution naming.

## Disasm facts (stock 700142ac, nm first-hand)
- _OBJECT_getitem = 0x17ea4 (the R94 wire source; matches V243_OBJECT_GETITEM).
- _OBJECT_setitem = 0xdc24.
- _PyArray_MatrixProduct2 = 0x133e00; _array_matrixproduct = 0x137fcc;
  _cblas_matrixproduct = 0x1ba2c8; _OBJECT_matmul = 0xad8bc.

## dt_slots struct (numpy 2.4.x dtypemeta.h; R94-verified offsets)
+0x00 discover, +0x08 is_known_scalar_type, +0x10 default_descr,
+0x18 common_dtype, +0x20 common_instance, ...
+0x110 setitem, +0x118 getitem  (the PyArray_ArrFuncs tail mirror —
dtypemeta slots embed the ArrFuncs band; R94's disasm proved +0x118 =
_OBJECT_getitem on the real image via the auxdata fill chain).

NOTE: in numpy 2.x the ArrFuncs (getitem/setitem/cast/...) live in
PyArray_ArrFuncs reached via NPY_DT_slots; the R94 decode PROVED the
image layout: [descr+8 ob_type] -> [meta+0x3c8 dt_slots] -> +0x118 =
_OBJECT_getitem. The same struct holds setitem at +0x110
(need_confirm/getitem/setitem ordering per dtypemeta.h). CENSUS FIRST
on the oracle: read [ObjectDType meta +0x3c8] -> +0x110/+0x118 words,
verify setitem = base+0xdc24, getitem = base+0x17ea4.

## The mechanism hypothesis (to verify, then wire)
On our image walk_slots (the 0x200 zeroed shell) carries +0x118 wired
(R94) but +0x110 = 0. numpy's any->object cast WRITE loop (the
inner cast fill of the object temp) calls dt_slots+0x110 per element;
a 0 word reads as ... ( census: does the write loop blr NULL too, or
does it take a different route leaving the temp Py_None-filled?).
R95's BINOP-ERR census says the temp's elements ARE Py_None — so the
write path FAILED SILENTLY (a 0-word decline) rather than crashing.
Fix = the exact R94 shape one word down: walk_slots+0x110 :=
base+_OBJECT_setitem (0xdc24), probe-before-STORE, symtab-rederived.
