# R80 landed - the cell-clobber guard + the caller named + the new deterministic stop (2026-12-27, main @ ea3cae4d)

Landed ea3cae4d (cherry-picked eadeb42f, linear, fmt-clean, push
verified). Verified first-hand on the landed tip with the FULL posture:
the wrap+0x15c crash is GONE (0/3) and the new deterministic stop
(to_value_impl+0x134c, the FPCHAIN trace) reproduces 3/3.

## The round's three deliverables
1. **The caller named** (fp-chain walk in the FAULTPC handler, bounded
   8-frame, dladdr-symbolized): numpy's own `_set_typeinfo` wrap #2
   (so+0x930c, the Int8 family cbz site), reached exactly ONCE through
   the normal import cycle. Re-exec disproved by a new exec-slot census.
2. **numpy is innocent** (disasm, first-hand): _set_typeinfo has exactly
   24 wrap bl sites, the descr arg is LOADED from its cell each time,
   NOTHING is stored back into any cell.
3. **THE WRITER CAUGHT RED-HANDED - OUR OWN FACE**: the R76 seventh-face
   static-band tag mirror ([stat+0x3c8]=walk_slots reseed) treated a
   CELL POINTER as an unplausible dt_slots and stored into the cells -
   the 0x78-stride overlap one level up (CDOUBLE_Descr band k=16 @0x2f5650
   +0x3c8 == cell k=1 0x2f5a18; CLONGDOUBLE+0x3c8 == cell k=16). FIX: the
   cell-clobber guard in that arm (skip any store whose tail lands inside
   cell_lo..band_hi). Live A/B: wrap+0x15c 3/3 pre-guard -> 0/3
   post-guard; cell census 2 suspect -> 0.

## New deterministic stop (priced R81)
`pc=to_value_impl+0x134c far=0x4 x21=0x4` under get_attr_impl ->
PyObject_GetOptionalAttr <- _try_convert_from_dtype_attr+0x24 <-
_convert_from_any+0x3ec <- PyArray_DTypeOrDescrConverterRequired+0xac <-
array_empty+0xd8: a descr token round-tripped through to_value whose
handle word reads 0x4 - priced in the R80 report §5.

Also: the R79 "A-alone RC=139" NOT CONFIRMED on the R80 tip (A alone =
the clean dot wall 3/3) - ledger in the report.

Battery 108/0 serialized; default posture byte-identical; fmt-clean.
Cleanup: branch/worktree/target reclaimed.

## R81 priced
The to_value handle-word 0x4 face at the converter crossing - a descr
token round-tripping through to_value whose handle word reads 0x4. After
it: the chain advances into the converter crossing body - iterate toward
NUMPY-OK.
