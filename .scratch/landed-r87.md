# R87 landed - the census + disproof round; the @0xe9914 table walk is the re-priced lever (2026-12-28, main @ 2a0966fd)

Landed 2a0966fd (cherry-picked 79324637, linear, fmt-clean, push
verified). Verified: default posture clean named-wall TypeError
(unchanged).

## The round's headline: a DISPROOF with bytes
The R86 "garbage f-table words" premise is DISPROVED with live census
+ oracle cross-check:
- The live f-table census (APX_CE_R87_CENSUS at the
  wire_numpy_static_descr_tails seam) dumped 21 static-band metas: every
  one carries [meta+0x3a8] = the descr static ITSELF (the R69
  self-singleton wire), so InitializeCasts' `ldr [meta+0x3a8]; ldr
  [x8,#0x28]` reads DESCR+0x28 = the elsize/alignment word (f32=0x2
  packed 4/4, i16/u8=0x2, i64=0x8, complex=0x10) - NOT garbage.
- Oracle cross-check (live ctypes): the real float32 singleton's +0x28 is
  ALSO the elsize word (0x4). The @0xe985c pair-compare inequality is
  numpy's NORMAL route for cross-elsize pairs.
- The built dt_slots-shaped singleton (r87_ftable.rs, gated
  APX_CE_R87_FTABLE) was proven BOTH inert (live wire count 0 - every
  meta's chain reads a plausible self-singleton, the never-clobber gate
  skipped all) AND wrong-shaped (a fn pointer at +0x28 would present a
  shape the oracle never shows).

## Do-not-reland (cumulative)
type_num levers (R86), [meta+0x3a8] := fn-pair-carrying singleton (this
round), walk_slots+0x68 minted-dict (R83 v8).

## R88 re-priced (the @0xe9914 table walk)
The NULL must arise from the @0xe9914 per-pair casting-impl table walk's
other inputs: the 0x28b1f0 family-table walk keyed by the pair legs'
[descr+0x3b0] type_nums + the casting-impl dict state at
[descr->ob_type+0x3c8]->+0x68. The R84 CASTDICT face already serves the
dict - the remaining input is the family-table walk keyed by type_nums
on numpy's own static descrs' metas. The chain's next probe: census the
@0xe9914 walk's type_num keys + dict state live (the same
APX_CE_R87_CENSUS pattern at the @0xe9914 seam).
