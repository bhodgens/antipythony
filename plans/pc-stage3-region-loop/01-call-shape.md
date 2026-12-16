# PC STAGE 3 - FUSED CALL-SHAPE ADMISSION (C1) - Implementation Leaf

> **For the implementing agent:** You are the implementer for this leaf. The
> gate tests in crates/ap-codegen-native/tests/tier1_fused_forloop.rs ALREADY
> EXIST (committed by the orchestrator after RED validation) - your job is to
> make them pass. Do NOT delete/skip/weaken gate tests. Do NOT commit. Do NOT
> use read_file on existing source files - explore with search_files or
> terminal cat. Write once and stop. Report files touched + verify output.

## Meta

- **Parent:** ../master.md
- **Scope:** The C1 admission predicate: which Call shapes may ride inside a
  fused for-loop region (dict-get-family only, everything else false).
- **Dependencies:** none (contracts only; wiring into block_eligible is leaf 03)
- **Estimated Context:** 60K
- **Budget:** wall 25m | tool calls 90 | thinking full
- **Budget exceptions:** none
- **Concurrency Group:** B
- **Audit references:** master.md F1

## Goal

Implement `call_eligible_in_fused_loop(inst, ctx) -> bool` (contract C1) as a
pure function of `cfg::Inst` + RegionCtx - the narrow-the-blanket precedent of
LoadGlobal (region.rs:493-497) and DictGet (:641-650). This leaf does NOT wire it
into block_eligible (leaf 03 owns that); it defines the predicate + its unit pins
so leaf 03 consumes a tested building block.

## Context

The stage-3 blocker is region.rs:554-576: ANY Call in a for-loop body kills the
whole region. The fused-loop shape we admit: a Call whose callee is the dict-get
seam family over a mono_dict_int_site with smi key (the p09 shape) or a
DictGet-fused shape already covered by fused_dictget_isnone_shape (:693). The
predicate must be conservative: any shape it cannot fully analyze returns false
(fail-closed to the :554 blanket).

## Verified Anchors

(origin/main @ 501c9bc4)

- crates/ap-codegen-native/src/region.rs:470-679 - block_eligible (the :554
  blanket this predicate will eventually relax; RegionCtx fields available here)
- crates/ap-codegen-native/src/region.rs:693 - fused_dictget_isnone_shape (the
  existing dict-get admission precedent to imitate)
- crates/ap-codegen-native/src/region.rs:611-615 - mono_dict_int_site Subscript
  admission (the key-site analysis to reuse)
- crates/ap-codegen-native/src/region.rs:333 - typed_binop (style reference for
  shape analysis fns)
- crates/ap-codegen-native/src/cfg.rs:66-190 - Inst enum (Call/DictGet variants)
- crates/ap-codegen-native/src/cfg.rs:339 - lower_fn (IR source)
- crates/ap-codegen-native/tests/pp2_osr_verify_regression.rs:25-84 - the pinned
  pp2 shape (your predicate must admit the D.get(ks[i]) shape's call)
- crates/ap-codegen-native/tests/tier1_fused_forloop.rs - the gate tests (RED
  now; make them pass - but only your predicate's portion; region wiring is leaf 03)

## Interface Contracts (From Parent)

### What This Leaf Exposes

```
// region.rs (or a new region_callshape.rs module if cleaner - state the choice)
pub(crate) fn call_eligible_in_fused_loop(inst: &Inst, ctx: &RegionCtx) -> bool
// Pure: no env reads, no interp.rs imports, no mutation.
// Admits ONLY: (a) DictGet-family shapes already passing fused_dictget_isnone_shape,
// (b) Call shapes resolving to a mono_dict_int_site subscript-get with smi key
//     (the h_subscript_dict_t / smirow seam family),
// and returns false for everything else, incl. all kwargs-carrying calls,
// unknown callees, and any shape touching a StoreGlobal.
```

### What This Leaf Consumes

- RegionCtx (existing) - site analysis fields
- cfg::Inst (existing)

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | Predicate fn + dict-get-family admission | Modify: region.rs (new fn near fused_dictget_isnone_shape) | `cargo test -p ap-codegen-native --lib region` (or package unit tests per repo layout) | fn not found | predicate admits the fused dictget shape + mono-site smi-key call; rejects kwargs calls, unknown callees, StoreGlobal-touching shapes | Given the pp2 `D.get(ks[i])` call Inst; When analyzed with a mono_dict_int_site ctx; Then true. Given a call with kwargs; Then false. |
| T2 | Unit pins (table of shapes) | Test: new #[cfg(test)] mod in region.rs (im crate layout) | `cargo test -p ap-codegen-native --lib` | tests absent | >= 8 shape pins: admit x2, reject x6 (kwargs, str-callee, attr-call, print, StoreGlobal-adjacent, unknown-local) | Given each pinned Inst shape; When predicate runs; Then expected bool, exact |
| T3 | Gate-test support: tier1_fused_forloop compiles past the predicate | Verify: `cargo test -p ap-codegen-native --test tier1_fused_forloop 2>&1 | tail -20` | still RED but past symbol-resolution (fails at region-formation assertion, leaf 03's job) | symbol resolution failure | test binary builds; remaining RED is the region-formation assertion only | Given the predicate exists; When gate test compiles; Then the only failure is the not-yet-wired admission |

## Self-Verification Checklist

- [ ] Predicate is total (no panic paths), pure, cfg::Inst-only
- [ ] No interp.rs imports (JIT-elimination criterion)
- [ ] Fail-closed: unknown -> false
- [ ] Gate test T3 shows RED-at-region-formation (not symbol failure)
- [ ] cargo fmt on touched package

**DO NOT COMMIT.**

## Completion Report Format

1. **Files touched:** [paths]
2. **Verify command + output:** [last 20 lines]
3. **Deviations:** [none / list]

## Review Checklist (For Orchestrator)

- [ ] C1 signature exact; pure fn; no env reads
- [ ] Rejects are fail-closed (unknown -> false)
- [ ] >= 8 unit pins, both admits and rejects
- [ ] tier1_fused_forloop now compiles (region-formation RED remains for leaf 03)
- [ ] No interp.rs imports

Output: APPROVED or specific gaps.

## Notes

- The pp2 regression pin (pp2_osr_verify_regression.rs) must stay green throughout:
  run it after every change to region.rs.
- Do NOT relax the :554 blanket in this leaf - block_eligible wiring is leaf 03.
  Keep the predicate dead-code-clean (repo lints warn on unused fns; add
  #[allow(dead_code)] with a `leaf-03 wires this` comment if needed).
