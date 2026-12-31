# THE MISS KEY DECODED (final):
# key = 0x94bd86c00 (OUR HEAP BAND), kw0 = base+0xd11d7,
# kob = base+PyArrayDTypeMeta_Type(0x302468),
# kc8 = 0x94a247600 (HEAP — and compare: the scalar_type wire row shows
#   walk_meta = 0x94a275000 — kc8=0x94a247600 is NEAR it but not equal),
# kb8 = base+0x2f91a8 — a numpy DATA-static word.
# nm lookup for 0x2f91a8: awk range query above printed nothing (silent band)
# → a data-region word (band statics region 0x2f4ec8..0x2f5920? no —
# 0x2f91a8 is past that; it's in the scalartype statics region near
# 0x2f8e80 (the IsSubtype static) and 0x2f9828 (PyLongArrType_Type ptr
# word). kb8 = base+0x2f91a8 = another static word (a descr pointer band).
# CONCLUSION: the key IS A NUMPY WRAP-PRODUCT META (heap block,
# ob_type=DTypeMeta, word0 = discover+0x19f garbage code word, +0x3c8 =
# a heap dt_slots, +0x3b8 = a numpy static descr word) — the half-applied
# wrap product class, NOT our walk-shell (our walk_meta word0 = base+discover
# exactly, and the scalar_type wire armed walk_meta=0x94a275000 != key).
# numpy asks the gptd dict to resolve THIS META (the obj's ob_type at the
# wall moment is this wrap meta) -> our dict has no row -> MISS -> OBJECT.
# ON REAL NUMPY: this same lookup maps [obj's type] -> its registered meta;
# the meta at the wall IS the registered value's owner — the row exists
# because MapPyTypeToDType registered it (via the scalar-type binding).
# OUR IMAGE: the registration for THIS family (the float32 scalar binding)
# never crossed our SetItem seam OR landed in a different dict instance
# (the si rows land on served dicts but only 40 traced — the wall-moment
# dict IS served: gir recv=0x9b516ccc0=gptdword, gptd=true rows HIT for
# kw0=0x...828 (the PyLong Type word region) — those are the scalar-type
# rows from MapPyTypeToDType (LONG/FLOAT/COMPLEX...).
# The 0x...1d7 family (float32's scalar type) never registered.
print("R98 lever FINAL: register/serve the float32-scalar-type row in the gptd dict")
print("(registration-mirror at the wrap seam, or a served-MISS identity answer for")
print(" keys whose kc8 chain lands on a wired walk_slots).")
