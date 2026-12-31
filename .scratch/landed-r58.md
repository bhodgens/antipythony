# R58 landed - the dtype-resolution wall ROOT-CAUSED (2026-12-24, main @ 804d6c81)

R58 was a root-cause round by design: the `Cannot interpret '<class
'numpy.float32'>' as a data type` wall STANDS (posture verified unchanged
on the landed tip, no SEGV), but the seam is now fully understood with
first-hand bytes, the correct-but-hazardous approaches are A/B-proven and
fenced, and the safe registry face is landed.

## Ground truth delivered
- The seam disassembled: `_convert_from_any` @0x101654 - static GOT
  compare, descr-instance compare, then `PyType_IsSubtype(ob_type,
  &PyArrayDescr_TypeFull)` via a lazy-bind stub.
- LAZY-BIND PROOF: `DYLD_PRINT_BINDINGS` shows bind#372 landing numpy's
  IsSubtype call on OUR `_PyType_IsSubtype` export - numpy calls US.
- LIVE TRACE: at the failing seam numpy queries IsSubtype(our-metaclass
  face, &PyArrayDescr_TypeFull) - the dtype ARG is a minted TYPE TOKEN,
  not a descr.
- ROOT CAUSE: `from_value`'s singleton face misses for numpy.float32 -
  the registry's Float32 dtypemeta block carries **+0x3A8 = 0** (the
  legacy wrap-copy landed UNWIRED; only Int64DType's tail is wired - 30
  singleton HITs, all Int64DType).

## Landed (804d6c81)
- PyType_IsSubtype scalar-class registry face (probe-before-deref,
  APX_CE_R58_ISUBTYPE_OFF kill-switch).
- Static-descr fallback GATED DEFAULT-OFF (APX_CE_R58_STATICFB) - it
  still SEGVs PyArray_Empty (A/B 3/3): numpy's own wrap rewrote the
  statics' ob_type to heap words.
- The NO-CRASH pin + dtypes-band guard (t5_r58_issubtype_differential
  11/11).
- All 9 T5 band suites green (97 passed total), dtypes 17==17 intact,
  zero signal exits in the default posture, fmt-clean, .so stock
  700142ac.

## A/B hazards PROVEN (do-not-reland list in REPORT.md)
1. Metaclass-face TRUE answer -> PyArray_Empty SEGV 3/3 (token-as-descr).
2. Static-descr answer -> SEGV downstream (half-applied wrap).
3. Wiring the whole static band's tails -> SIGBUS (R14 LONG-only lesson).
4. value_of without the minted-handle probe -> startup SEGV 1/1.

## R59 priced (bytes in hand, REPORT.md NEXT ROUND section)
Repair the wrap-copy SOURCE (proto word0 + proto+0x80) for the full
band - extending the existing R21/R22 repair faces from LONG to all
families - then re-wire [static+0x3A8] per family from the wrap copies,
then re-try the gated static fallback. This is the dtypemeta wrap-copy
repair R21/R22 pioneered, generalized.
