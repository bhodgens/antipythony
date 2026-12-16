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


## gh #268 wall 4 LANDED (perf/268-rawpull @ 7fbd7e53 base, UNMERGED)

Raw-smi pull extended to the non-dict iterables (2026-12-09 session, this
worktree). The D7 claim scheme (SmiCursorCacheEntry + per-arm hit-path
re-verify) generalized with an arm discriminant (RawArm: DictKeys/
DictValues/List/Tuple/Range/Set); RawSmiStep gains SmiList/SmiTuple/
SmiRange/SmiSet; per-family counters TIER1_RAW_LIST/TUPLE/RANGE/SET_STEPS
(one per claimed family — the RAW vs RAWVAL split convention; nonzero-only
[TIER1-RAW*-STEPS] stats lines). OQ-1 (i64::MIN == GUARD_FAIL_SENTINEL)
RESOLVED option (a-lazy), pinned in the RawSmiStep comment block
(runtime.rs) + tier1_rawpull_nondict.rs pins (e)/(b): an iterator whose
yield domain can contain a non-encodable value never claims raw — range
refuses at capture (window check, i128-exact, subsumes the >=2^60
status-bit collision), list/tuple/set refuse per pull (NonSmiElement;
cursor parked on the element, cache cleared, boxed takes exactly it).
Claims gate on POSITIVE smis (the emitter's sign-bit slow-classification
channel); the dict keys/values claims now share that gate via the same
rule shape. iter.rs gains next_list_raw/next_tuple_raw/next_set_raw (the
next_key_raw protocol minus the Mutated channel — list/tuple/range are
stable views, pinned invariant) + PyIterator::next_range_raw (rides the
T121 lock-free cursor; boxed/raw pulls share one cursor). Set snapshot
rides the SHARED Option<Vec<Value>> slot — raw and boxed take ONE
snapshot (issue #169's lazy window shared by construction).

Evidence (tests/bench/tier1/gh268_rawpull_nondict_bench.json, quiet
window 3.7, load per run recorded):
- list 1.52x / tuple 1.68x / set 1.46x raw-vs-boxed OFF (per-element
  boxed mint killed); counters exactly n per family ON, flat OFF.
- range flat (1.00x): the range workload body never installs a typed
  region — the finder's range-loop admission is a PRE-EXISTING gap
  (disabled=1 on BASE 7fbd7e53 too, first-hand verified). The range
  claim is helper-pinned (tier1_rawpull_nondict.rs) + byte-exact in the
  differential; E2E claim fires only after the finder admits range
  loops. Filed as the follow-up.
- Gates: codegen FULL 175/0 (incl. tier1_rawpull_nondict 7/7,
  tier1_d7_rawcursor 9/9, tier1_iter_i64 5/5); ic_invalidation 17/0;
  tier_seam 12/0; race_stress 10/0; issue172 13/0; issue179 21/0;
  ap-run battery green except the pre-existing i48_str_coercion_paths
  red (verified failing on BASE too); rawpull_nondict_differential
  13 shapes x 3 configs (tree/adaptive/APX_NO_RAW_ITER=1) byte-exact
  vs CPython 3.14.7; rawpull_counter_leg (list+tuple claim E2E, kill
  switch flat, stdout ON==OFF).
