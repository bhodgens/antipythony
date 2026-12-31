# R86 landed - the type_num lever disproved; the numeric_cast wall re-attributed to the f-table words (2026-12-28, main @ dd0de12c)

Landed dd0de12c (cherry-picked 22d35fba, linear, fmt-clean, push
verified). Verified: default posture clean named-wall TypeError
(unchanged).

## The round's finding (disproof with a full census)
The type_num lever DISPROVED by 3-arm live A/B: twin=0x21/shell=0x21,
twin=0x21/shell=0x15, twin=0x15/shell=0x15 all produce a byte-identical
numeric_cast TypeError - InitializeCasts reads its legs from numpy's OWN
static descrs' metas ([descr->ob_type+0x3b0], all in-range 0x00..0x17 on
the live census), never our walk-shell/twin words.

## The wall re-named to instruction level
With all legs in-range, the [method+0x60] NULL comes from the fallback
arm (csel @0x428a0 / @0x3e400 mov x8,#0x0), reached when the from-leg
class-cmp cascade fails on GARBAGE f-table words (x26/x27 =
[[meta+0x3a8]+0x28], the censured {word0,0,0,0,0} dt_slots of the
half-applied image).

## R87 priced
The f-table repair: wire [meta+0x3a8] to a dt_slots-shaped singleton with
a real +0x28 fn-pair - the WSR-8 NULL comes from the csel fallback arm on
garbage f-table words, not type_num. Committed: walk-shell +0x3b0 := 0x15
experiment + re-attribution comments + the transient APX_CE_R86_CENSUS
face kept for R87.
