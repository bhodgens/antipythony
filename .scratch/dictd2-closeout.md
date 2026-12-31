## D2 reader-gate lever: GATE FAILED (honest negative, measured)

Implemented behind APX_CE_D2_READGATE (branch-only, 5f0afc61a; origin/main untouched): a sound reader-gate (WBIT writer-drain + writer-published raw &DictState pointer) with gated read arms (smi/get-i64 terminals), gated iterator pulls (all 5 columns), writer drains + publication in all 5 mutators, RAII release. All correctness gates green both postures (ap-obj 162/162, gh638 14/0, strdtype 11/0, npband 10/0); three real hazards caught and pinned during bring-up (self-recursive fallback, del+reinsert double-yield, leaked-WBIT spin) - fixed and covered by dict_cursor_exact.

## Measured (3 windows, fenced, scrubbed, median-of-5 checksummed)
- geomean: -0.73% / -1.56% / -2.89% (required >=+5%) - FAILED
- insert regressed +3.0-4.0% in two windows (writer-side drain CAS) - FAILED the no->2%-regression leg
- lookup_miss improved consistently (-5.7/-7.1/-5.9%) but lookup_hit is already served by the #358/#359 probe-cache ladder

## Structural conclusion
An uncontended Mutex lock costs about the same as the gate's atomic pair; the lever is capped single-threaded. The dict band's remaining levers are multi-threaded scaling (the t10 lane) or allocation-side - NOT reader-gating. Branch deleted after the report; the implementation is preserved in the git history and the report.

Report: .scratch/dictd2/REPORT.md
