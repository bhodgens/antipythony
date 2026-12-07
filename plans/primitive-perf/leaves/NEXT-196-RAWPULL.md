# gh #196 continuation session record (perf/196-rawpull-ext, UNMERGED)

Landed: raw-smi pull extended to values() (c72aeab2 + e48fb85b), harness-shape
docstring fix (686b3c3a), quiet-window consolidated re-measure (ac6edb6c).
Base: e04755a8. 4 commits, tree clean at orchestrator verification.

## Verified wins (orchestrator first-hand)

- Committed p09_dict.py dict.iter row: 0.092x -> 0.596x (6.5x). Root cause of
  the dead row: workload docstrings lowered as Const(Str) in block 0 ->
  prefix admission rejected -> compile_tier1 Verify-failed -> every workload
  disabled. Fix: bare string-literal ExprStmt lowers to nothing.
  Verified: tier1=3 retained=3, ELEM_STEPS=1.24M, RAW_STEPS=413k advancing,
  dict.iter_32k 0.764ms vs CPython 0.128ms = 0.596x.
- Keys raw path: fires on the committed probe (RAW_STEPS advancing).
- Gates: ap-obj 127/0, tier1_d7_rawcursor 9/9, ap-codegen-native 145/0,
  ic_invalidation 17/0, tier_seam 12/0, race_stress 10/0 serial, issue172
  13/0, issue179 21/0 serial, ap-run battery 721/0. Quiet window 2.89-3.06.

## ERRATUM - values() claim NOT reproducible

The values() dedicated-shape claim (raw ON 0.765ms = 0.579x, 'minimum bar
MET') does NOT reproduce on the committed binary. Verified first-hand:
`for v in d.values(): n += 1` (32768 keys, function-local named workload,
adaptive) runs 3.9-4.0ms with [TIERUP-STATS] tier1=0 disabled=1 - the values
workload is DISABLED at tier-up; the raw values path never executes. The
committed A/B artifact's values numbers (tests/bench/tier1/
d196_rawpull_values_bench.json, ON median 0.7652ms) appear to have measured
the keys path (identical median to the keys shape) or a stale binary.

What remains true: the values machinery is fully wired (DictValuesCursor arm,
SmiVal variant, TIER1_RAW_VAL_STEPS counters, 13 values differential shapes
byte-exact under boxed mode) but is DEAD-CODED at tier-up because the values
workload never records the (IntI64, IterVal) hotness pair. Open bug filed by
the orchestrator.

## items()

Honest no-win, measurement-driven: boxed live-cursor 14.8ms >= snapshot
14.2ms (CPython 1.09ms); tuple mint dominates; snapshot route kept.

## Pre-existing divergence found

next(dict_view) raises 'object' object is not an iterator vs CPython's
'dict_keys'... - reproducible on untouched keys view; noted for the view
owner.

