# Front C findings — do-not-reland ledger consolidation (2026-12-28)

**Deliverable**: `.scratch/do-not-reland-LEDGER.md` (23.3 KB, 43 entries).

## What was done

Swept all 38 `.scratch/t5r*/REPORT.md` files (R50–R91; r51/r52/r61 have no
REPORT.md — r61's findings are an appended section inside t5r60/REPORT.md)
plus `.scratch/landed-r72-revert.md`, and extracted every do-not-reland
entry, A/B hazard, insufficient fix shape, disproved hypothesis, and
reverted/dead code shape into one consolidated, deduplicated ledger.

Every entry was verified first-hand during this audit: the cited report
sections were read line-by-line before entry. 53 file:line citations were
machine-checked in-range and 8 spot-verified against the actual report
bytes. No live probes were run (read-only consolidation; no code changes,
no worktree, nothing committed).

## Ledger contents

- **Section 1 — DNR-01..20**: proven harmful live (A/B crash evidence).
  Newest additions vs the r91 brief's carried list: DNR-01..04 (the R58
  A/B list), DNR-06..12 (the R82-R84 wire family), DNR-18 (the original
  R72 %s render face — reverted from main 6bfd315c, redesign is landed),
  DNR-19/20 (the R72 reverted to_value face and the error-band
  walker-gate rule).
- **Section 2 — INS-01..07**: insufficient/inert shapes (safe but never
  re-price as the lever): the three R90 fix shapes, type_num levers,
  CASTDICT-alone, dt_slots pre-exec seed, shell +0x3b0 consumer-unknown.
- **Section 3 — HYP-01..11**: disproved hypotheses/attributions (do not
  build on this reasoning): R60 descr=Py_None, R64 mint-leak, R71
  result-mint, R72 clamp, R76 converter pricing, R85 WSR pricing, R86
  f-table premise, R88 census-index bug (quote r89, never r88's census),
  R52 registration half, R84-mint-consumer.
- **Section 4 — DEAD-01..05**: dead/retracted code shapes (note_junk_tp_dict_block
  zero callers; R82 WIP levers; R81 METAWIRE; R90 transient census arms;
  R83/R84 retracted twin/shell byte shapes).
- A dedupe record maps every cross-report duplicate to its consolidated
  entry; r91:15-17's carried list fully decomposes into DNR-13/14/15/16/17
  + DNR-05 with no orphans.

## Audit findings about the ledger sources themselves

1. The DNR knowledge was spread across 17 reports with repeated
   re-statements (the walk_slots+0x68 hazard appears 3x, the r91 carried
   list is the 5th restatement) — consolidation removes the drift risk
   that a future leaf cites a partial copy.
2. One latent trap found and documented: DNR-10 (bare minted-dict at
   walk_slots+0x68) is easily confused with the LANDED APX_CE_R84_CASTDICT
   face — the ledger states the distinction explicitly.
3. Coverage gaps in the sources themselves: r51/r52 lack reports entirely
   (their landed faces are covered by later rounds' batteries; no DNR
   content was recoverable). No other orphan DNR references exist in the
   swept corpus.
4. Null-result note: rounds r50/r53/r55-r57 landed clean faces with no
   unlanded-hazard content — verified, not assumed.

## Not done (out of scope)

- No cross-check against gh #600 comment ledgers (transcript-level
  duplicates of the same rounds; the reports are the byte-level source).
- No verification of the claimed crash evidence itself (re-running A/B
  probes) — the honesty rule for this front is citation accuracy, which
  is machine-verified above.
