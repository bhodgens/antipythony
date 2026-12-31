# R63 landed - the converter-decline author fixed; v2 writable-descr staged (2026-12-25, main @ 89d05f2d)

**The R62-named converter-decline author is fixed.** Landed 89d05f2d
(cherry-picked f591655d, linear, fmt-clean). Verified first-hand on the
pushed tip: with REWIRE=1 + METACLASS=1 on the current venv image, the
NULL+0x50 converter face is GONE and the run reaches the InitOperators
band.

Root cause (R63's find): the R62 A5 metaclass-identity face rejected
every live heap meta because `apx_foreign_cpython_type` misclassified
our-heap-resident wrapped metas as our own minted handles. v1 fix: the
face reads [a+0x8] fault-free (apx_read_words) and answers on
`==&PyArrayDTypeMeta_Type` alone.

**The writer of the R62 corrupted word is also named**: numpy's own
`dtypemeta_wrap_legacy_descriptor` (.so 0x108608, `str x20,[x21,#0x8]`
@0x1088cc with x21 = the answered static descr) - a write into the
read-only static descr band, which lands in adjacent mapped pages under
our loader. This produces the R62 `0xffffffffb0000000` word and the R61
RwLock victim (whose payload word carries image+0x2f5470).

**v2 staged env-gated OFF** (APX_CE_R63_WRITABLE_DESCR): per-family
writable 0x4d8-byte descr copies so the wrap's stores land in our block.
Copy fires live; the wall moved to a dyld-fixup memcpy fault - the
head-only copy is the priced next probe (the wrap writes beyond the
descr head).

Gates: battery 108/0 in isolation, default posture unchanged (clean
named wall RC=1, no signal), .so stock, fmt-clean.

## R64 priced
Head-full writable descr copy (0x4d8 head + the fixup tail extent
numpy's wrap actually writes) -> re-run REWIRE+METACLASS+WRITABLE ->
the wrap lands in our block -> numpy proceeds past InitOperators ->
iterate toward NUMPY-OK. On NUMPY-OK: full #600 chain + >=10-clean gate
flip proof.
