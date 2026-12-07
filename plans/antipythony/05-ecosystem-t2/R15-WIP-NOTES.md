# R15 analysis note (not executed — reasoning captured for the fix)

## The R15-introduced regression face

R14's classified stop was set_typeinfo+7428 — the NULL +0x3c8 walk AFTER all 24
wraps completed. That means under R14 the wrap-loop descr args (the band cells
0x2f5a10..0x2f5ac8) were INTACT through the whole loop.

Under R15 the wrap crashes at call #2 with a garbage HEAP descr arg (x0 =
0x...1fc240, run-varying) loaded from cell [base+0x2f5a18]. So between the
pre-exec wire and wrap call #2, the CELL was overwritten with a heap pointer.

R15's own stores never touch the cells. The R14 bulk pass
(wire_dtypemeta_static_tail over every recorded meta) writes:
  [singleton+0x3a8] = singleton
  [singleton+0x3c8] = dt_slots (or skips)
  [singleton+0x8]   = meta block
If a RECORDED META's +0x3a8 word happens to hold a WALK-BAND CELL address
(base+0x2f5a10..0x2f5ac8) — plausible on our image where recorded metas carry
stale/garbage singleton words — the bulk pass treats the CELL as a descr and
writes [cell+0x8] = meta (a heap block). The wrap loop then reads the descr
arg from that cell = the heap meta -> fault at [meta+0x10] (word0-adjacent
fields are mint-block words, [meta+0x10] = 0 -> ldr w9,[x8] with x8=0, the
observed fault).

Whether R14 hit the same face by luck (no meta recorded a cell-address
singleton in that build) or whether R15's proto+0x1a8 re-zero changed the
order is secondary. The GATE is the same either way:

wire_dtypemeta_static_tail must REJECT singletons that land inside the
walk-band cell table (base+0x2f5a10 .. base+0x2f5ad0) — those are pointer
CELLS, not descrs. Same for the R15 walk-band face itself: it must never
treat a cell as a descr (it doesn't — it reads the cell then gates on the
pointer being image-internal).

Additionally the R15 +0x8 walk-band store must skip a descr whose live +0x8
is neither 0 nor descr_type_full (already implemented — preserves R14's
CFLOAT+0x8 slots value).
