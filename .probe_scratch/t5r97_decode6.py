# Decode the DTYPE-ANSWER candidate: base = 0x10c1bc000 (r97_ident2)
# cand = 0x10c4b51a8 -> rel 0x2f91a8 (same as kb8).
base = 0x10c1bc000
cand = 0x10c4b51a8
x21 = 0x10c4b1740
print("cand rel:", hex(cand - base))       # 0x2f91a8
print("x21  rel:", hex(x21 - base))        # fault-site impl block rel
# 0x2f91a8 is inside the descr band? V243_BAND_LO = 0x2f4ec8, band_hi = cell_lo+0xc0 = 0x2f5ad0.
# 0x2f91a8 is PAST band_hi — it's in the NEXT data region (0x2f8e80 = the
# IsSubtype static; 0x2f91a8 = 0x2f8e80 + 0x328 — a different static).
# The X21 dump: fault reads [x21+8]=732233c00 (the KEY), [x21+0x10]=cand...
# x21 = cand - 0x3a68? cand-0x3a68 = 0x10c4b1740. hmm x21 = 0x10c4b1740, cand = x21+0x3a68.
# FAULT: pc=0, x8=0 — CheckCastSafety blr'd a NULL fn from the candidate's
# slot band: the candidate IS the descr static? 0x2f91a8 — nm scan shows no
# symbol between 2f5ad0 and 2f9100 printed because my awk ranges were wrong.
# Decode conclusion: the candidate static is NOT a live descr object —
# CheckCastSafety treats the gptd VALUE as a PyArray_DescrObject* and reads
# its ->f/casting slots; a static WORD region answer faults the same way the
# meta did. The value numpy needs is a REAL descr: on real numpy this lookup
# returns the REGISTERED dtype META (a live PyArrayDTypeMetaObject with
# wired +0x3c8 etc). The wrap product's +0x3b8 static word is a POINTER TO
# POINTER? No: kb8 was read from [key+0x3b8] = base+0x2f91a8 — that's the
# WORD VALUE (an address in the numpy data band), but the descr objects
# live at 0x2f4ed0+ (FLOAT_Descr = base+0x2f4ed0+0x5a0 = 0x2f5470).
# 0x2f91a8 is NOT a descr band address => the +0x3b8 word on this product
# is NOT a descr pointer. LEVER-1 REFUTED: the wrap product's +0x3b8 does
# not carry a descr; there is no cheap "answer the dtype" — the product
# itself is unwired (its own +0x3c8 = heap dt_slots was wired? kc8 was a
# HEAP word — maybe that IS the answer: [key+0x3c8] dt_slots? no, numpy
# wants a descr/meta OBJECT not a slots block).
# R98 FINAL PRICING: register the row at the WRAP SEAM — when numpy mints
# the wrap-product meta (the mint census R79 named: 25 callers, 24 in
# _set_typeinfo + 1 in _PyArray_RegisterDataType), mirror-register
# [key -> its own meta] into the gptd dict (the MapPyTypeToDType product
# numpy never completed on our image because the scalar-type binding
# round-trips through OUR type machinery). Registration-mirror = the R92
# rule shape; seeding nothing before exec.
print("LEVER-1 REFUTED (candidate not descr-shaped; same fault). R98 = registration-mirror at the wrap seam.")
