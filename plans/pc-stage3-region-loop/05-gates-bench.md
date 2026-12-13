# PC STAGE 3 - INTEGRATION GATES + BENCH - Implementation Leaf

> **For the implementing agent:** You are the implementer for this leaf. All
> implementation leaves (01-04) are REVIEWED and COMMITTED; main contains the
> merged stage-3 work. Your job: run the integration gate set, measure the
> stage-3 delta, and commit the bench record. Do NOT fix implementation bugs
> yourself - a red gate is a REPORT + re-dispatch trigger (orchestrator owns
> fixes). Do NOT commit until your own deliverables (bench JSON + record) are
> green. Explore with search_files/terminal cat.

## Meta

- **Parent:** ../master.md
- **Scope:** Integration verification of the merged stage-3 tip + the measured
  bench record (F5) with disclosed verdict.
- **Dependencies:** leaves 01-04 COMPLETE (merged to main)
- **Estimated Context:** 60K
- **Budget:** wall 30m | tool calls 120 | thinking full
- **Budget exceptions:** bench best-of-5 loops (~10m) - declared bounded sweep
- **Concurrency Group:** D
- **Audit references:** master.md F5

## Goal

Prove stage 3 composes: full gate set green in both kill-switch states, no
regression on the default route, and an honest measured verdict on the fused-loop
shape delta vs the stage-2 floor (~76 ns regionalized / 124-131 ns p09 tier-1).

## Context

Stage-3 target (tier plan §3): loop-inclusive probe ~25-45 ns/op -> getitem
~60-80 ns -> row 0.30-0.40x; ideal >=1.0x at <=25 ns. BOTH prior stages landed
with disclosed band misses; this leaf follows the same discipline: measure,
disclose, record - never massage. The p09 report row (6144-distinct-keys) rides
the MK-multi-key lever which is NOT in stage 3 scope - gate on the fused-loop
shape delta (smi-dict loop the region can own), and report the p09 row separately.

## Verified Anchors

(origin/main @ 501c9bc4 + stage-3 commits)

- tests/bench/tier1/pc_s1_unboxed_getitem_bench.json - stage-1 record format
- tests/bench/tier1/pc_s2_inline_probe_bench.json - stage-2 record format
  (disclosed-miss verdict shape) - COPY this format
- tests/bench/tier1/probes/pc_s2_smirow_probe.py - probe script shape
- tests/bench/primitive/run_bench.py + probes/p09 (dict) - report-row harness
- crates/ap-codegen-native/tests/tier1_loopbody_region.rs + tier1_smirow_probe.rs
  + pp2_osr_verify_regression.rs - pins that must stay green
- CPython 3.14.7 oracle: uv-managed, same-host (repo harness convention)

## Interface Contracts (From Parent)

### What This Leaf Exposes

```
// Committed deliverables:
tests/bench/tier1/pc_s3_region_loop_bench.json   // stage-3 record (stage-2 format)
tests/bench/tier1/probes/pc_s3_fused_loop.py     // the committed probe script
// Verdict fields: measured ns/op (median of 3 interleaved best-of-5 legs),
// claim-count parity (TIER1-SUBSCRIPT-STEPS both legs), DISCLOSED verdict line,
// kill-switch A/B result, route attribution (tier-1 vs Tree/PA-lite).
```

### What This Leaf Consumes

- C1-C4 (landed)
- Stage-2 record format (copy)

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | Integration gate set, both kill-switch states | Run: full `cargo test -p ap-codegen-native`; `APX_NO_FUSED_FORLOOP=1 cargo test -p ap-codegen-native`; `cargo test -p ap-cli --test gh222_importlib_metadata_differential`; `cargo test -p ap-cli --test stdlib_modules_differential` | commands as listed | any suite red on the merged tip | ALL green in both states; gh222 17/17; stdlib 60/60 | Given the merged tip; When all suites run; Then zero reds, byte-identical under the switch |
| T2 | Probe script + bench record | Create: tests/bench/tier1/probes/pc_s3_fused_loop.py, tests/bench/tier1/pc_s3_region_loop_bench.json | run probe + compare vs stage-2 baseline binary | record absent | measured ns/op with claim-count parity; verdict DISCLOSED (hit or miss with root cause) | Given a smi-dict for-loop the region owns; When measured median-of-3 best-of-5; Then record committed with claim parity both legs |
| T3 | Route attribution + no-default-route-regression | Run: `APX_TIER=bytecode APX_NO_FUSED_FORLOOP=1 tests/bench/primitive/run_bench.py --only P09` and without the switch | commands as listed | default-route rows regress | P09 report rows on the default route byte-flat vs stage-2 era; tier-1 route shows the stage-3 delta (or the disclosed miss) | Given both route configs; When P09 runs; Then default route unchanged, tier-1 delta recorded |
| T4 | Kill-switch A/B on the bench probe | Run probe with/without APX_NO_FUSED_FORLOOP | probe runs | switch does not revert | switch-off run matches stage-2 numbers; switch-on shows the fused delta (or disclosed miss) | Given the probe; When A/B; Then the delta is attributable to the fused region only |

## Self-Verification Checklist

- [ ] Every gate suite green in BOTH kill-switch states
- [ ] Bench record follows the stage-2 disclosed-verdict format
- [ ] Claim-count parity proven (steps counters both legs)
- [ ] No PASS row regressed anywhere
- [ ] Route attribution explicit (tier-1 delta vs default-route flat)

**DO NOT COMMIT until T2/T3 deliverables exist** (this leaf DOES commit its own
bench deliverables - it is the measurement leaf; implementation-bug fixes remain
orchestrator-owned).

## Completion Report Format

1. **Files touched:** [probe + JSON paths]
2. **Gate results:** [suite x state table]
3. **Measured verdict:** [ns/op before/after, hit-or-miss + root cause]
4. **Deviations:** [none / list]

## Review Checklist (For Orchestrator)

- [ ] Gate set green both states
- [ ] Bench record format matches stage-2 precedent
- [ ] Verdict honest (hit or disclosed miss with cause)
- [ ] No default-route regression
- [ ] Commit message carries the delta table

Output: APPROVED or specific gaps.

## Notes

- If a gate is red due to an implementation bug: report the exact failing test +
  repro shape back to the orchestrator (re-dispatch trigger), do NOT patch
  implementation files. Your commits are bench/probe files only.
- /Volumes/tmp discipline: use CARGO_TARGET_DIR=/Users/caimlas/tmp-target/pc-s3-gates
  (root disk); df before builds; never let /Volumes/tmp below 5G.
- Load discipline: measure at 1-min load < 6; best-of-5; no load-wait polling loops
  (max one 120s wait between legs).
