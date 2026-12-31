# R98 landed - the gptd registration-mirror face; the MISS->HIT flip
proven live; the new stop named to the cast-safety answer shape
(2026-12-28, main @ 9c3df4424)

Landed 9c3df4424 (cherry-picked f02ed753a, rebased over 0c7b8654c,
fmt-clean, push verified). Verified: default posture rc=0 named-wall
(unchanged).

## The round's headline: THE MISS IS A HIT
THE CENSUS (stock 700142ac disasm + oracle ctypes first-hand):
MapPyTypeToDType @0xd44e0 is the ONLY gptd writer (PyDict_SetItem tail
@0xd45e0 serves through our export); the COMPLETE direct-call map =
_initialize_and_map_pytypes_to_dtypes (6 scalar rows),
_dtypemeta_initialize_struct_from_spec (heap-type row),
_dtypemeta_wrap_legacy_descriptor @0x1088c4 (THE mirror seam;
RegisterDataType flows through it). R97's 24-caller figure corrected:
_set_typeinfo carries NO MapPyType call. Oracle row map (33 rows): key
= the scalar TYPE, value = the family _DTypeMeta; NO meta-keyed rows
exist on the oracle either. The row the MISS needs:
<numpy.object_> -> ObjectDType meta.

THE FIX (APX_CE_R98_GPTDMIRROR, default-OFF): (a) registration mirror
at the PyDict_SetItem seam - numpy's own (scalar-type static ->
registered meta) rows parked in a never-clobber registry (30 rows
parked live); (b) mirror-shape lookup at the PyDict_GetItemRef MISS arm
- census-exact wrap-product gate serves the mirrored row for the static
the product wraps - the answer is numpy's own REGISTERED meta, never an
unwired product (DNR-21 not re-landed).

A/B LIVE (fenced, scrubbed): OFF = standing wall with 2 gptd MISS rows;
ON = [r98] gptd gir MIRROR-HIT at the wall moment - numpy's own
PyArray_CanCastArrayTo consumes the answered meta as a dtype.

## NEW named stop (byte-exact)
Deterministic SIGSEGV: pc=0x0 lr=base+0xe6704 =
__get_cast_safety_from_castingimpl+0x43 - GetCastingImpl's same-meta
shortcut @0xe5f64 answered [[meta+0x3c8]+0x60] = THE META ITSELF
(oracle dt_slots+0x60 holds a cast ArrayMethod) and GCSFC blr'd
[meta+0x38] = 0. Live ctypes proof: the ORACLE's own ObjectDType meta
also carries +0x38=0 - the defect is the shortcut's ANSWER SHAPE, not
the mirrored row's identity. FACE BISECT: R92_IMPLLOOP OFF -> fault
byte-identical (the R92 mirror innocent).

## R99 priced
Mirror the oracle's [dt_slots+0x60] VALUE SHAPE for the OBJECT family
(a FromSpec-built cast ArrayMethod from numpy's own registration band).

Battery: 108/0 serialized, zero signal exits; stock .so 700142ac;
default posture unchanged. Cleanup done (40G free). Gates stay OFF (0
clean all-faces-ON probes - honesty rule).
