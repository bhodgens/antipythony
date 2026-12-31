# R97 landed - the is_known_scalar_type census; the fallback-band decode;
the wall-moment lookup MISS named (2026-12-28, main @ dd471ab5e)

Landed dd471ab5e (cherry-picked f18790c51, rebased over 4faa90a21,
fmt-clean, push verified). Verified: default posture rc=0 named-wall
(unchanged).

## The round's headline: the census + the fallback-band decode
THE CENSUS (oracle ctypes + dladdr + otool first-hand): numpy 2.4.3's
legacy dt_slots+0x8 carry TWO shared fns -
python_builtins_are_known_scalar_types (float32/float64/uint8/bool/
object, rel 0x1084c0) and signed_integers_is_known_scalar_types
(int8/int64, rel 0x108df0, the PyType_IsSubtype walker); str carries
string_known_scalar_types (0x10976c). Signature int fn(meta, obj):
bodies NEVER read x0; every probe is cmp x1,<type word>; x1 = [pyobj+8]
the ob_type TYPE word. The probe site CALLS the word (blr x8, cbnz w0
accept) - presence alone is NOT sufficient.

THE FALLBACK BAND DECODED end-to-end: with no explicit dtype the
probe's meta arg is the OBJ (not a scalar); the accept for the dot band
lives in the fallback band (PyArray_Type identity / FLOAT descr / LONG
descr / the __global_pytype_to_type_dict lookup / subtype walk), with
the wall-moment lookup NAMED TO ONE MISS: key = a half-applied
wrap-product dtypemeta (word0 = base+discover+0x19f, ob_type =
PyArrayDTypeMeta_Type, +0x3c8 heap, +0x3b8 base+0x2f91a8).

## Landed (env-gated default-OFF)
Two census-exact wires (APX_CE_R97_IKST, APX_CE_R97_SCALARTYPE):
walk_slots+0x08 := base+python_builtins_are_known_scalar_type;
[walk_meta+0x3b8] := base+pylong_arrtype. Live-verified firing every ON
run; A/B byte-identical wall - inert at the dot band (kept for the
scalar bands). Two answer levers (identity, +0x3b8 static) were A/B'd
live: both fired then SEGV'd at PyArray_CheckCastSafety+0x100 - named
DNR-21, kept default-OFF.

## Named stop + R98 priced
Wall UNCHANGED (NoneType*NoneType at __init__.py:822, deterministic
rc=1). With the answer levers the wall moment ADVANCES (MISS becomes an
answer) but faults one band later (CheckCastSafety pc=0) - named, not
clean. R98 priced: registration-MIRROR of the MapPyTypeToDType row at
the wrap seam (the R92 rule shape); NEVER an unwired answer.

Battery 108/0 serialized; dtypes band oracle 17==17; stock .so
700142ac; fmt-clean. Cleanup done.
