# R90 landed - the WSR pricing disproved; GSCF decoded; three fix shapes A/B'd insufficient (2026-12-28, main @ 7ffe27c9)

Landed 7ffe27c9 (cherry-picked 908b01f3, linear, fmt-clean, push
verified). Verified: default posture clean named-wall TypeError
(unchanged).

## The round's headline: another disproof + the raise decoded end-to-end
R89's "trace which WSR row feeds [method+0x60]" pricing is **disproved by
disasm**: @0xe9034 is `_simple_cast_resolve_descriptors` (nm), the
numeric_cast method's RESOLVE_DESCRIPTORS callback - it has NO slot-id
dispatch and NEVER runs during registration (cast-time hook only).

FromSpec_int @0xd7338's slot jump table DECODED (file bytes 0x28ac2c,
case bodies 0xd75e8..0xd763c): [method+0x60] IS SLOT ID 6, and
InitializeCasts' numeric_cast spec fills it as
PyArray_GetStridedNumericCastFn's DIRECT return (@0xe9978). The raise
@0xd7908 = GSCF#1 returned NULL because the failing pair's leg tnum
reads 0x15 (in the 0x11..0x16 NULL-dispatch band) off a shared broken
block (static k=15 cfloat == cell w=14 longdouble, zeroed tail) that
numpy's own registration band re-asserts.

## Three fix shapes A/B'd live - all INSUFFICIENT
1. Pre-exec mint+pointer-replace: HARMFUL (replaced numpy's PRE-WRAP
   word, failure moved earlier - DO-NOT-RELAND).
2. Mid-exec (PyType_IsSubtype seam) pointer-replace: INSUFFICIENT.
3. Tail-seed of the broken block (+0x3b0 0x15->0xe from descr+0x1c,
   +0x3c0->9): INSUFFICIENT (read-back verified, but the census at the
   FAIL still reads 0x15 - numpy re-writes the word in the wrap→GSCF gap
   where no our-export crosses).

The raise-moment census (new PyErr_Format-seam hook, live): the
DescrFromType CELL w=14 (longdouble) resolves to the SAME broken block
as the STATIC k=15 (cfloat) - tnum=0x15, scalar_type=0x0 (zeroed tail)
- while every other cell/static pair carries a real wrapped meta: the
cfloat family's wrap is half-applied and numpy's own registration band
re-asserts tnum 0x15 on the shared block.

Battery 108/0 effective (r55 batch cross-flake passed isolated 10/0);
default posture byte-identical; .so stock; fmt-clean. Commit 908b01f3
on fix/t5-r90 (nothing to main - orchestrator lands).

## R91 priced
lldb watchpoint on [broken_block+0x3b0] (/tmp-disk binary) to name the
writer of the re-write, then fix the writer not the word.
