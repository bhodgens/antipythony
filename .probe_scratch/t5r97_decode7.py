# Decode fix: x21 rel is 0x2f5740 — INSIDE the descr band (band 0x2f4ec8..0x2f5ad0)!
# x21 = 0x10c4b1740 = base + 0x2f5740. FLOAT_Descr = base+0x2f4ed0+0x5a0 = base+0x2f5470.
# 0x2f5740 is a NEIGHBORING band descr static (0x2f5740 - 0x2f5470 = 0x2d0 —
# one of the 0x78-stride-adjacent descr statics or a cell word).
# CheckCastSafety's fault: x21 = a band descr STATIC (immortal-tag word0
# 0x50000c0000000 per the X21 dump — the classic half-applied band static),
# and it blr'd [x21 + offset] = 0 → pc=0. The x0 register = CAND
# (base+0x2f91a8) — so CheckCastSafety received cand as the DESCRI argument
# and internally derived x21 = ... wait: X0 impl words show x0's words: w0
# = 0x50000c0000000 — the immortal tag. So X0 (the candidate) IS the
# descr-band region pointer? cand = 0x10c4b51a8 vs x0 in the dump = same.
# The X0 words dump: [0]=0x50000c0000000 immortal tag, [1]=0x0, [2]=0x0...
# So cand points at a STATIC whose word0 is the immortal tag — i.e.
# base+0x2f91a8 IS a band/cell REGION pointer (a static object with the
# immortal word0) — it IS descr-SHAPED at word0 but its casting-slot band
# ([+0x38]+..) reads 0 → the pc=0 blr.
# CONCLUSION (corrected): the candidate IS a numpy static object (immortal
# tag) whose CAST-SLOT words are unwired on our half-applied image — the
# same class as the R92 impl-slot sentinel. An answer of this static hands
# numpy a descr whose slots were never populated (the wrap never ran to
# wire them). The durable fix remains: REGISTER the row so numpy takes its
# own already-wired product path instead of our answered static.
print("corrected: candidate = immortal-tag static with unwired cast slots")
print("=> R98 stays: registration-mirror at the wrap seam (or wire the static's")
print("   cast-slot band — the R92 mirror shape at the CheckCastSafety seam).")
