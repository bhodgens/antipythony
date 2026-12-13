# PC STAGE 3 GATE TESTS - Test-Gate Leaf (tests only)

> **For the implementing agent:** You are the test-gate implementer for this leaf.
> Write tests ONLY. No implementation. Tests must fail RED for
> missing-implementation reasons (fused-loop regions not yet formed, C1 predicate
> absent, per-header deopt keying absent). Do NOT delete/skip/weaken any existing
> test. Do NOT commit. Do NOT use read_file on existing source files - explore with
> search_files or terminal cat. Write once and stop. Report files touched + RED
> evidence for every test.

## Meta

- **Parent:** ../master.md
- **Scope:** The full stage-3 gate suite: failing-first tests pinning C1-C4
  contracts (fused call shape, IterNext-in-body seam, region admission + kill
  switch, per-header deopt keying) before any implementation dispatch.
- **Dependencies:** none
- **Estimated Context:** 45K
- **Budget:** wall 25m | tool calls 80 | thinking full
- **Budget exceptions:** cargo test -p ap-codegen-native compile cycle (~8m
  uncontended) - declared bounded sweep
- **Concurrency Group:** A
- **Audit references:** master.md Test Gate matrix F1-F4

## Goal

Every stage-3 feature gets a committed, RED-first test that turns GREEN only when
the corresponding implementation leaf lands. The orchestrator validates these
against the Test Gate matrix (master.md), commits them, and only then dispatches
implementation leaves.

## Context

Tier-1 pipeline: ap_ir -> `cfg::lower_fn` (cfg.rs:339) -> clif.rs emission. Regions
are contiguous eligible block stretches (region.rs find_regions :993-1087); a
for-loop region already forms when the body is fully eligible
(tests/tier1_loopbody_region.rs:268-298 pins that). Stage 3 adds: a call-shape
admission predicate (C1), IterNext typed seam inside the fused body (C1 consumer),
the block_eligible Call-arm exception under a kill switch (C3/C4), and per-header
deopt keying (C2).

## Verified Anchors

(anchors on origin/main @ 501c9bc4, survey-confirmed)

- crates/ap-codegen-native/src/region.rs:470-679 - block_eligible(); :554-576 Call
  blanket; :1046-1062 for_head_chain admission; :819 block_is_for_head
- crates/ap-codegen-native/src/cfg.rs:855-910 - Stmt::For desugar (head_b OsrPoll +
  IterNext; latch Goto(head_b) ~:900)
- crates/ap-codegen-native/src/deopt.rs:211-240 - record_side_exit (per-FUNCTION;
  stage-3 adds per-header)
- crates/ap-codegen-native/tests/tier1_loopbody_region.rs:268-298 - for-loop region
  formation pin (copy its harness shape)
- crates/ap-codegen-native/tests/pp2_osr_verify_regression.rs:25-84 - emit
  discipline precedent (blocks always terminated)
- crates/ap-codegen-native/tests/tier1_smirow_probe.rs - stage-2 pin shape to imitate
- crates/ap-run/src/jit_hook.rs:1740-1790 - osr_registry_lookup (APX_OSR_OFF,
  Disabled-pin gates) - C2 consumer

## Interface Contracts (From Parent)

### What This Leaf Exposes

```
// Committed test files (RED until implementation lands):
crates/ap-codegen-native/tests/tier1_fused_forloop.rs      // F1: C1 predicate + region formation
crates/ap-codegen-native/tests/tier1_iternext_fused.rs     // F2: IterNext seam in fused body
crates/ap-codegen-native/tests/deopt_header_keying.rs      // F4: C2 per-header keying
// (kill-switch revert lives inside tier1_fused_forloop.rs as a #[test]; F3 covered
//  by tier1_loopbody_region.rs extension test in the same new file)
```

### What This Leaf Consumes

- C1 FusedCallShape - `call_eligible_in_fused_loop(inst, ctx) -> bool` - owning
  leaf 01-call-shape.md
- C2 DeoptKey - `record_side_exit_keyed(DeoptKey)` - owning leaf 04-deopt-keying.md
- C3 fused payload admission - block_eligible Call arm exception - owning leaf
  03-region-admission.md
- C4 APX_NO_FUSED_FORLOOP kill switch - owning leaf 03-region-admission.md

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | F1: fused-call shape region-formation tests | Create: crates/ap-codegen-native/tests/tier1_fused_forloop.rs | `cargo test -p ap-codegen-native --test tier1_fused_forloop` | compile error: call_eligible_in_fused_loop not found / test asserts region forms but blanket keeps it ineligible | region forms over for-loop body containing the C1 call shape; kill-switch test asserts identical baseline under APX_NO_FUSED_FORLOOP=1 | Given a for-loop over a mono_dict smi site with a dict-get call in the body; When lowered+compiled; Then the typed region forms (tier-1 covers the whole loop) and results byte-match the tree |
| T2 | F2: IterNext typed seam in fused body tests | Create: crates/ap-codegen-native/tests/tier1_iternext_fused.rs | `cargo test -p ap-codegen-native --test tier1_iternext_fused` | h_iter_next_t not admitted in fused body / no seam present | fused body serves iteration via the typed seam; non-smi iterator abstains to twin byte-exactly | Given a for-loop whose iterator is the smi-only dict-keys shape; When compiled; Then IterNext stays in-region (no per-iter host call) and a foreign iterator shape side-exits cleanly |
| T3 | F4: per-header deopt keying tests | Create: crates/ap-codegen-native/tests/deopt_header_keying.rs | `cargo test -p ap-codegen-native --test deopt_header_keying` | record_side_exit_keyed/DeoptKey not found | a guard-failing loop pins ONLY its header (other loops in the same fn stay enabled); old FnKey-only API still compiles | Given two loops in one fn where loop A guard-fails repeatedly; When epochs exhaust; Then only A's header is Disabled, B keeps tier-1 |
| T4 | F3: kill-switch byte-identity test | Append to tier1_fused_forloop.rs (T1 file) | `APX_NO_FUSED_FORLOOP=1 cargo test -p ap-codegen-native --test tier1_fused_forloop` | env knob not read anywhere (behavior identical either way is the PASS state only post-impl; pre-impl the test compiles but asserts the switch exists in RegionCtx) | with the switch set, compiled output matches pre-stage-3 baseline (region does not form over the call body) | Given APX_NO_FUSED_FORLOOP=1; When the same program compiles; Then no fused region forms and results equal the tree baseline |

## Self-Verification Checklist

- [ ] All 4 task files created; each test RED for missing-implementation reasons
- [ ] No existing test modified or deleted
- [ ] Harness shapes copied from tier1_loopbody_region.rs / tier1_smirow_probe.rs
- [ ] No interp.rs (tree-walker) dependencies introduced in test programs
- [ ] RED evidence captured for the completion report

**DO NOT COMMIT.** The orchestrator handles all git operations after validation.

## Completion Report Format

1. **Files touched:** [paths]
2. **RED evidence:** [per test: the exact failure output proving missing-implementation RED, not compile-crash-from-typo RED]
3. **Deviations:** [none / list]

## Review Checklist (For Orchestrator)

- [ ] Every F1-F4 matrix row has a RED test
- [ ] RED reasons are missing-implementation, not test bugs
- [ ] Harness discipline follows pp2/loopbody precedents
- [ ] No gate-test overlap with existing suites

Output: VALIDATED (commit) or specific gaps.

## Notes

- Compile-crash RED is a test bug: fix the test until it compiles and fails on the
  assertion/missing-symbol that the implementation will satisfy.
- The kill-switch test may show IDENTICAL behavior pre- and post-impl if the region
  never formed anyway - in that case assert on the RegionCtx flag presence + the
  compiled-region count via the existing tier-1 stats surface, mirroring how
  tier1_loopbody_region asserts region formation.
