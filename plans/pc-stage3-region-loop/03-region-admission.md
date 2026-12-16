# PC STAGE 3 - REGION ADMISSION WIRING + KILL SWITCH (C3/C4) - Implementation Leaf

> **For the implementing agent:** You are the implementer for this leaf. The
> gate tests (tier1_fused_forloop.rs incl. its kill-switch test) ALREADY EXIST
> and are GREEN against leaf-01's predicate only at unit level; your job is to
> make the REGION-FORMATION assertions pass. Do NOT weaken gate tests. Do NOT
> commit. Explore with search_files/terminal cat, never read_file on sources.
> Write once and stop.

## Meta

- **Parent:** ../master.md
- **Scope:** Wire C1 into block_eligible's Call arm under the C4 kill switch;
  fused payload regions form end-to-end.
- **Dependencies:** 01-call-shape.md (predicate, REVIEWED), 02-iternext-seam.md
  (admission extension, REVIEWED) - contracts only, but wiring order matters:
  this leaf edits region.rs after 01/02 landed.
- **Estimated Context:** 50K
- **Budget:** wall 25m | tool calls 90 | thinking full
- **Budget exceptions:** none
- **Concurrency Group:** C (serializes after B - same file as 01)
- **Audit references:** master.md F3

## Goal

Make a for-loop over a mono_dict smi site with a C1-admitted call in its body
form a typed region covering the whole loop - head, body, latch - exactly when
APX_NO_FUSED_FORLOOP is unset, and byte-identical baseline behavior when set.

## Context

block_eligible (region.rs:470-679) consults per-Inst rules; the :554 Call
blanket rejects every call. C1 (call_eligible_in_fused_loop, landed by leaf 01)
is the narrow exception. The wiring must consult it ONLY in fused-loop context
(block_is_for_head or inside a for_head_chain) - everywhere else the blanket
stands. The kill switch (C4) must revert byte-identically, read once at init in
jit_hook.rs and carried via RegionCtx (no std::env in region.rs).

## Verified Anchors

(origin/main @ 501c9bc4)

- crates/ap-codegen-native/src/region.rs:554-576 - the Call blanket
- crates/ap-codegen-native/src/region.rs:1046-1062 - for_head_chain admission
- crates/ap-codegen-native/src/region.rs:819 - block_is_for_head
- crates/ap-codegen-native/src/region.rs:993-1087 - find_regions
- crates/ap-codegen-native/src/region.rs:652-660 - OsrPoll no-op precedent (how
  RegionCtx-gated rules look)
- crates/ap-run/src/jit_hook.rs - APX_ env init surface (APX_NO_RAW_GETITEM
  precedent); RegionCtx construction path
- crates/ap-codegen-native/tests/tier1_fused_forloop.rs - gate tests
- crates/ap-codegen-native/tests/tier1_loopbody_region.rs:268-298 - baseline pin

## Interface Contracts (From Parent)

### What This Leaf Exposes

```
// region.rs block_eligible() Call arm:
//   Inst::Call(..) => {
//     if ctx.fused_forloop_disabled { return false; }        // C4
//     if block_is_for_head(block) || in_for_head_chain {
//         call_eligible_in_fused_loop(inst, ctx)             // C1
//     } else { false }                                        // :554 blanket unchanged
//   }
// RegionCtx gains fused_forloop_disabled: bool (C4), set from jit_hook init.
// JIT-elimination: the wiring is pure Inst/ctx logic - no AST capture.
```

### What This Leaf Consumes

- C1 call_eligible_in_fused_loop (01-call-shape.md, REVIEWED)
- C4 APX_NO_FUSED_FORLOOP (this leaf defines the plumbing)

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | RegionCtx gains fused_forloop_disabled; jit_hook reads APX_NO_FUSED_FORLOOP once | Modify: region.rs (RegionCtx), jit_hook.rs (env init) | `cargo build -p ap-codegen-native && cargo test -p ap-codegen-native --test tier1_fused_forloop` | RegionCtx lacks the field | field present, default from env, threaded through find_regions call sites | Given the env var; When regions are planned; Then ctx carries the flag |
| T2 | Call arm consults C1 in fused-loop context | Modify: region.rs block_eligible :554 arm | `cargo test -p ap-codegen-native --test tier1_fused_forloop` | region-formation assertion RED (blanket still rejects) | fused region forms over head+body+latch for the C1 shape; pp2/loopbody pins stay green | Given the pp2 `D.get(ks[i])` shape in a for-loop; When lowered; Then find_regions yields a region covering the loop; results byte-match tree |
| T3 | Kill-switch byte-identity | Verify: `APX_NO_FUSED_FORLOOP=1 cargo test -p ap-codegen-native --test tier1_fused_forloop` + full suite | kill-switch test absent/RED | with switch set, region still forms (baseline broken) | switch set -> no fused region; results equal pre-stage-3 baseline in every suite | Given APX_NO_FUSED_FORLOOP=1; When the same programs compile+run; Then byte-identical to baseline |
| T4 | Non-loop call sites unchanged | Verify: full `cargo test -p ap-codegen-native` + pp2 pin | blanket regressions | any suite red outside the fused tests | all pre-existing suites green; Call outside for_head_chain still ineligible | Given a call in a non-loop block; When eligible-check runs; Then false (blanket) |

## Self-Verification Checklist

- [ ] Blanket unchanged outside fused-loop context
- [ ] Kill switch reverts byte-identically (full suite both states)
- [ ] pp2 + loopbody pins green
- [ ] No std::env reads in region.rs (flag via RegionCtx)
- [ ] cargo fmt on touched packages

**DO NOT COMMIT.** The orchestrator handles all git operations after review.

## Completion Report Format

1. **Files touched:** [paths]
2. **Verify command + output:** [last 20 lines, both kill-switch states]
3. **Deviations:** [none / list]

## Review Checklist (For Orchestrator)

- [ ] Wiring gated on block_is_for_head / for_head_chain ONLY
- [ ] C4 revert byte-identical (suite runs in both states)
- [ ] JIT-elimination criterion honored
- [ ] No env reads in region.rs

Output: APPROVED or specific gaps.

## Notes

- If region formation for the fused shape exposes a NEW emit-bug class (Cranelift
  verify), STOP and report it with the repro shape - do not fix emission bugs
  inline; that is the pp2 precedent (the bug became its own pinned fix).
- t08 must stay green: 194p/428xf/0f shape (deselect -k 'not speed and not bench').
