# THE COMPLETE FALLBACK-BAND DECODE (r97_gptd10 + nm + disasm):
# _discover_dtype_from_pyobject fallback (@0xd4c44):
#   ldr x1, [x20, #0x8]           <- obj->ob_type
#   x8 = base+0x300408 = &_PyArray_Type  (the STATIC's ADDRESS, d = data)
#   cmp x1, x8  ... wait: `cmp x1, x8` compares ob_type to &_PyArray_Type?
#   NO: x8 = adrp+add => the ADDRESS 0x300408 rebased = the address of the
#   _PyArray_Type STATIC (a `d` data symbol holding the type object ptr? or
#   THE type object itself?). nm: `d _PyArray_Type` = a DATA symbol at
#   0x300408. In numpy's headers PyArray_Type is a PyTypeObject GLOBAL —
#   the data symbol IS the type object bytes themselves.
#   So `cmp x1, x8` compares the obj's ob_type POINTER to the address of
#   the PyArray_Type type object = "is this obj an ndarray?" => b.eq 0xd4db0
#   (the ndarray branch).
# NEXT: cmp against [0x2f0108] = _PyFloat_Type word (loaded from the literal
#   pool: `ldr x8, [x8, #0x108]` with x8=0x2f0000 => 0x2f0108 — the address
#   of a STATIC WORD holding &_PyFloat_Type... in the .so's __got or data)
#   => the SCALAR branch: b.eq 0xd4d14 -> x19 = 0x2ff5a8+... (a static descr
#   pointer = the FLOAT descr) => INCREF => return (the scalar-type accept).
# THEN PyLong (0x2f0128 word) => 0xd4d30 => x19 = 0x2ff1c0 (the LONG descr).
# THEN: PyDict_GetItemRef(gptd_dict_cell, x1=ob_type, &out) — the dict maps
#   REGISTERED type objects -> dtype METAS (MapPyTypeToDType rows).
# THEN PyType_IsSubtype(x1, base+0x2f8e80) — a numpy TYPE STATIC (subclasses
#   of np.generic walk to their registered scalar types).
# THEN PyArray_DescrFromScalar(obj).
# 
# OUR WALL-MOMENT LOOKUP: key kw0=base+0xd11d7 (INSIDE the discover fn
# body!), kob=PyArrayDTypeMeta_Type. The KEY IS A HEAP BLOCK: word0 =
# a code-pointer-ish word INSIDE discover, ob_type = the DTypeMeta type.
# This is OUR WALK-SHELL META or a numpy wrap product? The walk-shell meta
# word0 = base+discover (0xd1038), +0x8 = base+dtypemeta_type. The MISS
# key's word0 = 0xd11d7 = discover+0x19f — NOT the shell (which would be
# +0x0). discover+0x19f = INSIDE discover's body — a MISDEREFERENCED code
# pointer (the wrap product's memcpy'd garbage the R80 census named).
# numpy is looking up an obj whose ob_type chain yields a HALF-APPLIED
# WRAP META (garbage word0) — the obj itself being a descr/meta-product
# crossing the scalar-walk band. The gptd dict (our served dict) doesn't
# carry it -> MISS(0) -> IsSubtype vs 0x2f8e80 (likely 0 for this block)
# -> DescrFromScalar -> 0x19/OBJECT.
# THE R98 LEVER (sharpened): the KEY product (word0 = discover+delta heap
# metas) must ANSWER the gptd lookup with its own meta/descr — i.e. the
# SERVED-MISS branch should, for a key whose word0 is
# base+discover..discover+extent (the walk-shell family's code-word band),
# answer rc=1 with the KEY ITSELF as the value (identity accept: on real
# numpy a dtypemeta key looks up to ITSELF? no — maps type->meta)... OR
# register the row at the wrap seam. Census next: WHICH obj carried this
# ob_type (the key) — the obj is the x20 arg; trace the caller's obj word.
print("decode recorded; r97_gptd10 lines 740-742 = the wall-moment MISS rows")
