# gh #658 it22 residual FIXED - module-bc traceback line attribution;
itertools 24/24 (2026-12-29, main @ a29d62a9a)

Landed a29d62a9a (cherry-picked 53ead064a from fix/it22-traceback-line,
linear, fmt-clean, gh650 15/0 + gh655 20/20 re-verified on merged main,
push verified).

## The fix (three stacked sites, all census-found)
1. lower_module_body's per-statement rollback truncated the SPARSE line
   table with the ENTRY COUNT as an instr index - any fallback statement
   (try with except-as bind at module level) deleted PRIOR statements'
   line anchors, so the raising print's (8,3) anchor died and its instrs
   resolved to line 2. Rollback now retain_before(start).
2. linetable from_remapped two-pass change-anchor rebuild.
3. ExecTree marker-line cell sync (the bc lane ran touch_line once at
   frame entry, leaving the tree-walker attribution cells stale) + the
   drain-raise caret band family in tb_caret.rs.

## Verification
it22 standalone case on the branch binary: line 3 + caret span,
BYTE-IDENTICAL to oracle 3.14.7 (orchestrator-verified first-hand).
Probe table: itertools 24/24, functools 24/24, enum 28/28,
dataclasses 27/28 (c23 address-only residual, unchanged); gh650 15/0;
gh655 20/20; npband 10/0; strdtype 11/0 (serialized); ap-bytecode/
ap-run units 66+46 green; fmt clean; stdlib-provenance OK.

NOTE: the probe's hard-coded APX=target-r20 path made probe-runner
results lag landings - the standalone case run is the authoritative
verification. (Probe retarget note for future rounds: run probes
against the branch's own built binary, or rebuild target-r20 first.)

gh #658: 6 of 7 REDs fixed + it22 residual fixed = itertools 24/24.
Issue can close once the probe harness runs against the landed binary.
