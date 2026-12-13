# PC STAGE 3 - ITERNEXT TYPED SEAM IN FUSED BODY - Implementation Leaf

> **For the implementing agent:** You are the implementer for this leaf. The
> gate tests in crates/ap-codegen-native/tests/tier1_iternext_fused.rs ALREADY
> EXIST (committed after RED validation) - make them pass. Do NOT weaken gate
> tests. Do NOT commit. Do NOT use read_file on existing source files - explore
> with search_files or terminal cat. Write once and stop.

## Meta

- **Parent:** ../master.md
- **Scope:** Extend the IterNext typed seam so a fused for-loop body's
  iteration stays in-region for the smi-only-iterator shape, with clean
  abstention to the cold twin for every other iterable.
- **Dependencies:** none (contract-level: consumes C1's existence for
  region composition, but wires only the IterNext seam)
- **Estimated Context:** 55K
- **Budget:** wall 25m | tool calls 90 | thinking full
- **Budget exceptions:** none
- **Concurrency Group:** B
- **Audit references:** master.md F2

## Goal

Today IterNext is admitted only when block_is_for_head (region.rs:565-581,
:577-581) - the head block keeps its IterNext but a fused BODY that also needs
iteration (nested loop, or pull-next split across blocks) falls out of the region.
This leaf makes IterNext eligible inside a for_head_chain region for the
smi-only-iterator shape, via the existing h_iter_next_t typed seam (clif.rs:738),
abstaining to the twin for foreign iterators.

## Context

The survey: `h_iter_next_t` typed seam exists (clif.rs:738) but only admits the
fixed For-head desugar shape (region.rs:565-581). Arbitrary iterables stay
dispatch-bound - that is fine and stays. The fusion target is the smi-only
dict-keys/values iteration (the p09 shape pulls dict keys then subscripts).

## Verified Anchors

(origin/main @ 501c9bc4)

- crates/ap-codegen-native/src/region.rs:565-581 - IterNext admission (the rule
  this leaf extends)
- crates/ap-codegen-native/src/region.rs:577-581, :819 - block_is_for_head +
  for_head_chain context
- crates/ap-codegen-native/src/clif.rs:735-738 - h_iter_new/h_iter_next
  signatures; h_iter_next_t typed seam
- crates/ap-codegen-native/src/cfg.rs:185 - Inst::IterNext
- crates/ap-codegen-native/src/cfg.rs:884/:1821 - poll sites on For heads
- crates/ap-codegen-native/tests/tier1_loopbody_region.rs:268-298 - region
  harness shape
- crates/ap-run/src/runtime.rs - host seam install surface (seams must route via
  runtime.rs, never direct interp.rs calls - JIT-elimination criterion)

## Interface Contracts (From Parent)

### What This Leaf Exposes

```
// region.rs IterNext admission arm extended:
// block_eligible(): Inst::IterNext eligible when (existing head rule) OR
//   (in a for_head_chain region AND the iterator slot is the smi-only shape
//    tracked by the existing For-head analysis).
// No new host fn signatures: reuse h_iter_next_t.
// Abstain contract: any non-matching iterator -> side-exit to cold twin,
// byte-identical results (twin = tree-walker; keep via runtime.rs seams).
```

### What This Leaf Consumes

- C3 fused-payload region context (03-region-admission.md) - composition only;
  this leaf's eligibility rule must not depend on C1 landing first

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | Extend IterNext admission for smi-iterator shape in for_head_chain bodies | Modify: region.rs (:565-581 arm) | `cargo test -p ap-codegen-native --test tier1_iternext_fused` | gate test RED: fused body with IterNext falls out of region | body-with-IterNext stays in region when iterator is the smi-only shape; foreign iterator abstains | Given a for-loop whose body block contains IterNext over a smi-keys iterator; When lowered; Then region covers the body; Then a list-iterator shape side-exits byte-exactly |
| T2 | Emitter: route the in-body IterNext through h_iter_next_t | Modify: clif.rs (emission arm for the new admission) | `cargo test -p ap-codegen-native --test tier1_iternext_fused` | emitter falls back to boxed h_iter_next per-iter | typed seam serves the smi shape; results byte-identical to tree | Given the fused region compiled; When the loop runs; Then per-iter host calls eliminated for the smi shape (verify via TIER1-SUBSCRIPT-STEPS parity + no regression in t08) |
| T3 | Twin-fallback exactness pin | Test: extend tier1_iternext_fused.rs | same command | missing fallback pin | mixed-shape program (smi loop + foreign-iter loop in one fn) runs byte-exact vs tree | Given both shapes in one fn; When compiled+run; Then outputs byte-identical to the tree-walker run |

## Self-Verification Checklist

- [ ] No direct interp.rs calls; seams via runtime.rs
- [ ] Foreign-iterator abstain is fail-closed
- [ ] pp2 regression pin still green
- [ ] t08 byte-identity baseline held (194p/428xf/0f shape)
- [ ] cargo fmt on touched packages

**DO NOT COMMIT.**

## Completion Report Format

1. **Files touched:** [paths]
2. **Verify command + output:** [last 20 lines]
3. **Deviations:** [none / list]

## Review Checklist (For Orchestrator)

- [ ] Admission extends, does not replace, the head rule
- [ ] Abstain path byte-exact (t08)
- [ ] JIT-elimination criterion honored (no AST capture)
- [ ] pp2 pin green

Output: APPROVED or specific gaps.

## Notes

- If the smi-iterator shape analysis needs feedback data (CellSnapshots), source
  it through the existing feedback surface (infer.rs:92) - not from interp.rs.
- Keep the seam resolution through runtime.rs so a future bytecode-artifact
  runtime can rebind the same seam to the bytecode interpreter.
