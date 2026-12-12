# REMAINING SCOPE — handoff-completion campaign (2026-12-12)

Owner directive: completion of ALL work in HANDOFF-2026-12-12.md. This
register is the source of truth for what remains; updated in the same
commit that merges a wave. Orchestrator session: fix/91-sharedtarget
parent (deleg_9cec48c0 wave 1, deleg_a528f893 wave 2).

## In-flight (7 lanes)

| lane | branch | handoff item | verification path |
|---|---|---|---|
| Linux port (gh #381, filed this session) | fix-381-linux | item 1+2 | parent runs CT 140 build after landing |
| gh #366 residue J1/J2 + emit() lowering coverage | fix-366-j1j2 | item 4 | bench rows + differential A/B |
| gh #368 vendored _py_warnings NameError | fix-368-warnings | stdlib sweep | ast_getattr_leak_fence + A/B |
| fix-stdlib-sweep2 merge ruling (read-only) | audit-stdlib-sweep2-ruling | item 6 | orchestrator merges STILL-NEEDED rows |
| T5 R34 save-slot provenance | fix-t5-r34 | item 7 | R34 doc + honest-negative rules |
| gh #359 comp-anomaly pin+fix (PC Phase 0) | fix-359-comp | item 3 precondition | tier1/t08/race-stress + A/B |
| gh #364 S3 fused single-alloc mint | fix-364-s3 | item 5 | bench + join canary + A/B |

## Queued (dispatch-ready after in-flight lands)

1. Phase 2 PC campaign (14-18 leaves per DISCOUNT-TIER-PLAN.md §3) —
   unblocked when fix-359-comp proves the anomaly pinned. PA-lite and
   J1 already landed on main; PC rides the promoted route.
2. Linux verification build in bastion CT 140 (parent-only, ssh bastion
   sudo pct exec 140) + then CT 140 becomes the second build/gate host
   (handoff item 2, option a).
3. Optional bench regen (item 8) after perf lanes land: gen_report.py +
   commit; README embed follows bench_report.json.

## Blocked-on-user

- None remaining. Owner directive lifted the two gated items:
  Phase 2 PC go/no-go (item 3) = GO; json S3 (item 5) = GO (fused
  single-alloc slice only, unboxed-container table stays sequenced).

## Documented-envelope-limitations

- str.join 48KiB >=1.10x is provably out of reach without wrapper
  tier-1'ing (W4 row_min 1.0-1.05x; PC last rung or PD-lite re-scope
  to >=1.00x per DISCOUNT-TIER-PLAN.md §5 Phase 3).
- dict.build stays FAIL regardless of PC: comp pseudo-frame FB1 lane
  (gh #362 shape), not tier-dispatch.
- R34 repair is conditional: only if provenance names a slot our wire
  owns (R33 gate ruling). Honest NOT-NAMED is an acceptable completion.
- The 4 duplicate bench rows are the P09 bucketing collision — documented,
  not fixable by row deletion.
