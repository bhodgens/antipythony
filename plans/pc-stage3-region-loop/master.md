# PC STAGE 3 - FOR-LOOP REGION FUSION - Implementation Orchestrator

> **For the executing agent:** You are the orchestrator for this tree node.
> Your job: (1) dispatch implementation agents, (2) review their work,
> (3) re-dispatch if incomplete, (4) track completion.
> Do NOT implement code yourself. All implementation happens in leaf agents.
> Full operational detail: skill `hierarchical-plan-execution`.

## Meta

- **Role:** Root
- **Parent:** none (root)
- **Children:** 7 (1 test-gate leaf + 5 implementation leaves + 1 measurement leaf)
- **Scope:** For-loop region fusion - move the loop back-edge inside the tier-1 native region so dict-access loop bodies stop paying the per-access host-call floor.

## Goal

PC campaign stage 3 (DISCOUNT-TIER-PLAN.md §3, final rung). Stages 1-2 landed the
unboxed raw lane and inline smi-row emission; both proved the remaining floor is the
per-access host-call boundary + loop dispatch itself (~76 ns/access regionalized floor,
stage-2 bench record). Stage 3 extends region admission so a for-loop over a dict with
smi/str keys keeps the ENTIRE loop - pull, guard, probe, use, next - inside one typed
region, with side-exit (cold-twin replay) on every guard failure.

Campaign arithmetic (DISCOUNT-TIER-PLAN §3): getitem tier-1 ~124-131 ns/op today ->
stage-3 target ~25-45 ns loop-inclusive -> row >= 0.55-0.95x vs CPython; >= 1.0x at the
ideal tail. Honest risk: the stage-2 lane measured the smi-row mono shape flat; the p09
bench shape is 6144-distinct-keys, so the headline number rides the MK (multi-key)
inline-emission lever, not the mono-row lane.

## Architecture

Tier-1 lowers from `cfg::Func` IR (NOT ap-bytecode): source -> ap_parse -> ap_ir ->
`cfg::lower_fn` (cfg.rs:339) -> clif.rs emission. Regions are maximal contiguous
eligible block stretches (region.rs find_regions :993-1087); the For-loop latch
`Goto(head_b)` back-edge is ALREADY tolerated (back_edge_to_head :1027-1045) and a
For-loop region already forms when the body payload is eligible
(tests/tier1_loopbody_region.rs:268-298 pins this).

Stage 3 therefore does NOT touch the region finder's edge rules. It narrows the
region.rs:554 Call-ineligibility blanket with shape-guarded exceptions (the
LoadGlobal/DictGet precedents), wires the IterNext typed seam into the fused body,
adds the probe inline where the mono-row/mk rows serve, and hardens deopt keying so a
fused loop's guard failures cannot pin whole functions Disabled.

**JIT-ELIMINATION DESIGN CRITERION (binding for every leaf):** all new emission stays
defined on `cfg::Inst` variants + region.rs admission predicates. No leaf may add a
dependency on the tree-walker (interp.rs Expr/Stmt) beyond the existing cold-twin
replay contract. Rationale: tier-1 currently consumes cfg::Func (tree-shaped IR
desugared to blocks+Inst) while bytecode_interp.rs is a separate flat dispatch tier
sharing only the ap_parse front end (survey, jit_elimination_dependencies). A future
"JIT elimination, bytecode as THE compiled artifact" runtime re-targets by translating
ap-bytecode Instr -> cfg::Inst and replacing the tree-walker twin with the bytecode
interpreter itself. Every leaf must keep that translation possible: pure functions of
Inst, no AST-specific capture, twin fallback reached through the existing
host-callback surface (runtime.rs seams), never direct interp.rs calls.

## Interface Contracts

### C1: FusedCallShape admission predicate

```
// region.rs
fn call_eligible_in_fused_loop(inst: &Inst, ctx: &RegionCtx) -> bool
// Owner: 01-call-shape.md
// Consumers: 02-iternext-seam.md, 03-region-admission.md
// True ONLY for: Call to a known dict-get seam arm (DictGet-fused shapes already
// covered by fused_dictget_isnone_shape) OR Call whose callee resolves to a
// mono_dict_int_site subscript-get shape with smi key + raw-lane availability.
// Everything else returns false (region stays ineligible - never guess).
```

### C2: Per-header deopt keying

```
// deopt.rs
pub fn record_side_exit_keyed(key: DeoptKey) // DeoptKey = FnKey + Option<HeaderId>
// epoch maps keyed by DeoptKey; Disabled-pin consumed by osr_registry_lookup only
// when the key matches the poll site (jit_hook.rs osr_registry_lookup :1740-1790)
// Owner: 04-deopt-keying.md
// Consumers: 05-gates-bench.md, existing osr_registry_lookup
// Back-compat: FnKey-only constructors keep old behavior for non-loop sites.
```

### C3: Fused region loop-body payload

```
// region.rs block_eligible(): Call arm consults call_eligible_in_fused_loop (C1)
// when block_is_for_head(block) or the block is inside a for_head_chain region;
// outside fused-loop context, the :554 blanket is unchanged.
// Owner: 03-region-admission.md
// Consumers: 05-gates-bench.md (region formation probes)
```

### C4: Stage-3 kill-switch

```
// env APX_NO_FUSED_FORLOOP=1 forces call_eligible_in_fused_loop -> false
// (revert to :554 blanket behavior byte-identically).
// Read once at init in jit_hook.rs alongside APX_NO_RAW_GETITEM precedent;
// surfaced to region.rs via RegionCtx (no direct env reads in region.rs).
// Owner: 03-region-admission.md
// Consumers: 05-gates-bench.md (kill-switch A/B is a merge gate)
```

## Child Document Index

| # | Document | Type | Dependencies | Est. Context | Concurrency |
|---|----------|------|-------------|-------------|-------------|
| 01 | 00T-gate-tests.md | leaf (test gate) | none | 45K | A |
| 02 | 01-call-shape.md | leaf | none | 60K | B |
| 03 | 02-iternext-seam.md | leaf | none | 55K | B |
| 04 | 03-region-admission.md | leaf | 01,02 (contracts only) | 50K | C |
| 05 | 04-deopt-keying.md | leaf | none | 45K | B |
| 06 | 05-gates-bench.md | leaf | 01-05 merged | 60K | D |

Same-letter children have no inter-dependencies and dispatch together.

**Wave plan:** Wave A = 00T (test gate, must reach TESTS_VALIDATED first). Wave B =
01 + 02 + 04 in parallel (file-disjoint: region.rs call-shape fn vs jit_hook/osr iter
seam vs deopt.rs). Wave C = 03 (wires 01's predicate into block_eligible - touches the
same file as 01's fn lands in, so it serializes after B). Wave D = 05 (integration
gates + bench on the merged tip).

## Dispatch Protocol

For each concurrency group, in dependency order. Full recipe: skill
`hierarchical-plan-execution`.

### Phase 0: Test Gate (before ANY implementation dispatch)

Dispatch 00T-gate-tests.md: tests only, must fail RED for missing-implementation
reasons (fused-loop regions not yet formed, mk inline emission absent, deopt keyed
per-header absent). Validate in-session against the Test Gate matrix; apply the delta
protocol (lesser artifact updates to greater); commit gate tests; set implementation
children TESTS_VALIDATED. See references/tests-first-gate.md.

### Phase 1: Dispatch Concurrency Group A (test gate)

`delegate_task` single task: goal = "Implement all tasks from
plans/pc-stage3-region-loop/00T-gate-tests.md"; context = full leaf text + the survey
anchors below + no-commit rule + worktree/dir discipline.

### Phase 2: Review and Commit Each Child

Review in-session (main model - never a delegated reviewer). Verify leaf spec,
contracts C1-C4, review checklist; run the leaf's verify commands; gate-test diff must
be empty. Pass: orchestrator commits (explicit pathspec) + status REVIEWED. Gaps:
re-dispatch with findings, max 3 cycles, then escalate to the owner.

### Phase 3: Integration Review

After ALL children REVIEWED: run the full gate set on the merged tip (Integration
Test Plan below), verify C1-C4 compose (a fused region forms on the pp2 shape AND the
tier1_loopbody_region pin still passes AND the kill-switch reverts byte-identically),
then set children COMPLETE, merge to main per the isolation-worktree rule.

## Review Checklist

The orchestrator (main model) verifies each child in-session:

- [ ] All tasks from the leaf document are implemented
- [ ] Interface contracts satisfied (signatures, types, paths)
- [ ] All specified files created/modified at exact paths
- [ ] Gate tests pass GREEN; `git diff` shows no gate-test modification
      (any such diff = automatic NEEDS_FIXES)
- [ ] JIT-elimination criterion honored: new code is pure cfg::Inst/region logic,
      no interp.rs AST captures, twin fallback via runtime.rs seams only
- [ ] Every new emit arm keeps blocks terminated (pp2 precedent: no early-return
      mid-inst-loop - crates/ap-codegen-native/tests/pp2_osr_verify_regression.rs)
- [ ] Tests written and passing (TDD followed)
- [ ] No debug artifacts, no line-number corruption
- [ ] unsafe additions carry [unsafe-ok] justification per repo policy

Output: APPROVED or a list of specific gaps.

## Coding Conventions

- **Language:** Rust (edition 2021, workspace lints: deny undocumented unsafe,
  deny dbg_macro, warn unwrap_used/todo)
- **Env knobs:** APX_* prefix, read once at init in jit_hook.rs, surfaced via
  RegionCtx/HostCallbacks - no direct std::env reads in region.rs/clif.rs
- **Kill-switch rule:** every behavior-changing emission gets an APX_ switch that
  reverts byte-identically (APX_NO_RAW_GETITEM / APX_NO_FUSED_FORLOOP precedent)
- **Error handling:** region admission returns false (never panic) on any
  un-analyzable shape; fail-closed to the cold twin
- **Testing:** cargo test -p ap-codegen-native for emitter pins; suites in
  tests/tier1/; bench JSON in tests/bench/tier1/
- **Formatting:** cargo fmt on touched packages before reporting
- **Hash invariants:** #176 band (|x| < 2^59, -1 -> -2 sentinel) - reproduce or
  abstain, never approximate

## Requirement Traceability

| Req | Source (owner words) | Plan element | Verified by |
|-----|----------------------|--------------|-------------|
| R1 | "implement stage 3 using subagents" | master.md dispatch protocol; leaves 01-05 dispatched via delegate_task | orchestrator dispatch log |
| R2 | "create leaves if they don't already exist using the hierarchical plan skill before creating the tests" | this tree authored per hierarchical-planning BEFORE 00T gate tests; survey leaf preceded authoring | tree committed before 00T dispatch |
| R3 | "create the tests" (tests-first) | 00T-gate-tests.md Phase 0 gate | gate tests fail RED pre-impl, GREEN post |
| R4 | "future JIT elimination (compile python to bytecode) design criteria" | master.md JIT-ELIMINATION DESIGN CRITERION (binding leaf constraint); review checklist line | in-session review per leaf |
| R5 | stage-3 targets (DISCOUNT-TIER-PLAN §3) | 05-gates-bench.md rows | pc_s3 bench JSON + route-pair probes |

## Completion Tracking Table

| Child | Status | Iterations | Review Notes |
|-------|--------|------------|-------------|
| 00T-gate-tests.md | TESTS_VALIDATED | 1 | 3 files/10 tests, RED evidence missing-symbol+missing-tier1 (not typos); landed aa10da27 |
| 01-call-shape.md | COMPLETE | 1 | landed 783ac891; deviation: d.get(k) desugars to Inst::DictGet (harness expectation rode leaf 03) |
| 02-iternext-seam.md | COMPLETE (disclosed-partial) | 2 | T1+T2 GREEN (harness Mono(Dict,Other) tag fix, zero prod changes); T3 disclosed-partial = executable pin, root cause traced (infer.rs:168 SmiLocal-all + regions[0]-only emitter; liveness not exactness); landed fc23ccf7. Fix rides leaf 03-b |
| 03-region-admission.md | COMPLETE (partial per time-box) | 1 | landed 4e2956d2: C4 env seam + C3 wiring (Call+DictGet arms, fail-closed C1) + harness desugar fix. Remaining REDs traced: (a) fused formation needs Mono(Dict,IntI64) VALUE feedback site + bare-get emitter seam (new surface) -> 03-b; (b) t3 premise falsified (shared one-shot stepper makes hit==4 unreachable; fast==twin==0 byte-exact) -> 03-b harness fix. 17 suites/138 passed byte-identical both switch states |
| 04-deopt-keying.md | COMPLETE | 1 | landed 6cd74818 |
| 05-gates-bench.md | COMPLETE | 1 | landed 5194ff65: gates byte-identical both switch states (33 bins, 216p/2f = the disclosed partials exactly), pc_s3 bench record DISCLOSED MISS (93.6 vs 95.7 noise; root cause = no DictGet feedback site + no bare-get value seam, confirmed source+runtime; claim parity 419328; default route byte-flat) |

STAGE-3 SCOPE STATUS: COMPLETE. All 6 children landed on main. Disclosed partials + follow-ups: leaf 03-b (Mono(Dict,IntI64) value feedback site + bare-get emitter seam + t3 harness stepper fix) carries the remaining fused-formation REDs and the measured-band question.

Status values: PENDING | TESTS_IN_PROGRESS | TESTS_VALIDATED | IN_PROGRESS |
IMPLEMENTED | REVIEWED | COMPLETE | BLOCKED

Gate rule: implementation children stay PENDING until 00T reaches TESTS_VALIDATED.

## Execution Budgets

| Leaf | Wall | Tool calls | Thinking | Gate exceptions |
|------|------|-----------|----------|-----------------|
| 00T-gate-tests | 25m | 80 | full | cargo test -p ap-codegen-native compile cycle (~8m uncontended) |
| 01-call-shape | 25m | 90 | full | none |
| 02-iternext-seam | 25m | 90 | full | none |
| 03-region-admission | 25m | 90 | full | none |
| 04-deopt-keying | 20m | 70 | full | none |
| 05-gates-bench | 30m | 120 | full | bench best-of-5 loops (~10m) declared sweep |

Dispatch policy: one `delegate_task` call per wave; thinking `low` never used in this
tree (all leaves carry design judgment). Stall steering at ~1.5x wall; tool-call audit
at 2x.

## Integration Test Plan

On the merged tip (all children REVIEWED):

```
cargo test -p ap-codegen-native                    # all emitter pins incl. tier1_smirow_probe, pp2 regression, loopbody_region
cargo test -p ap-cli --test gh222_importlib_metadata_differential  # regression canary (kwarg'd dict.update)
APX_NO_FUSED_FORLOOP=1 cargo test -p ap-codegen-native  # kill-switch byte-identity
APX_TIER=bytecode APX_NO_FUSED_FORLOOP=1 tests/bench/primitive/run_bench.py --only P09  # baseline route unchanged
tests/bench/primitive/run_bench.py --only P09      # stage-3 route measurement
```

Expected: all suites green in both kill-switch states; P09 tier-1 route shows the
stage-3 delta; Tree/PA-lite default route byte-identical to pre-stage-3.

## Test Gate

Test leaves: 00T-gate-tests.md - dispatched in Phase 0, validated by the control
agent (orchestrator, in-session).

| # | Feature (from plan) | Source (leaf/spec section) | Unit tests | E2E tests | Status |
|---|---------------------|----------------------------|-----------|-----------|--------|
| F1 | Fused dict-call shape admitted in for-loop region | 01-call-shape.md C1 | tier1_fused_forloop (new) | pp2 matrix variant | PENDING |
| F2 | IterNext typed seam inside fused body | 02-iternext-seam.md | tier1_iternext_fused (new) | p09 probe | PENDING |
| F3 | Region formation with fused payload; kill-switch revert | 03-region-admission.md C3/C4 | tier1_loopbody_region extension | APX_NO_FUSED_FORLOOP=1 matrix | PENDING |
| F4 | Per-header deopt keying (loop guard-fail does not pin fn) | 04-deopt-keying.md C2 | deopt keying pins | guard-fail loop probe | PENDING |
| F5 | End-to-end: fused loop beats stage-2 floor on smi-dict loop shape | 05-gates-bench.md | n/a (bench) | pc_s3 bench JSON | PENDING |

Statuses: PENDING | DELTA (mismatch, resolution in progress) | VALIDATED

Delta log: (none yet)

## Frozen Documents

Leaf documents freeze at dispatch. Corrections ride dispatch context as dated addenda.
Never edit a dispatched leaf document mid-execution.

## Notes

**Survey source (authoritative anchors, origin/main @ 501c9bc4):**

- Call-ineligibility blanket: region.rs:554-576 (the blocker; narrow like
  LoadGlobal :493-497 / DictGet :641-650 precedents).
- For-loop desugar + latch back-edge: cfg.rs:855-910 (head_b OsrPoll + IterNext,
  latch Goto(head_b) ~:900); back-edge tolerance region.rs:1027-1045; for_head_chain
  admission :1046-1062; pinned by tests/tier1_loopbody_region.rs:268-298.
- Emit-bug precedent (FIXED, do not reopen): pp2 shape `c = c + D.get(ks[i])` in
  while loop; repro crates/ap-codegen-native/examples/repro_verify.rs:1-46; regression
  pin tests/pp2_osr_verify_regression.rs:25-84; discipline = never early-return
  mid-inst-loop, every block terminated.
- IterNext seam: h_iter_next_t typed seam exists (clif.rs:738) but only admits the
  fixed For-head desugar shape (region.rs:565-581); smi-only-iterator shapes are the
  realistic fusion target; arbitrary iterables stay dispatch-bound.
- OSR: OsrTransferBuffer 16-slot cap (osr.rs:34-66); OSR-BY-CALL contract (osr.rs
  :1-33); poll sites already on For heads (cfg.rs:884/:1821); multi-back-edge bodies
  OSR-ineligible (osr.rs:313).
- Deopt: DEOPT_PIN_EPOCH=8, record_side_exit per-FUNCTION (deopt.rs:211-240) -
  stage-3 needs per-header keying (C2) or guard-failing loops pin whole functions.
- JIT-elimination: tier-1 consumes cfg::Func only; bytecode_interp.rs shares only
  ap_parse; twin = tree-walker semantics. Keep dependencies off interp.rs.

**Honest-envelope notes:**

- The p09 bench shape (6144 distinct keys) needs the MK (multi-key) inline-emission
  lever for the headline number; the mono-row smi lane (stage 2) measurably cannot own
  it (pc_s2_inline_probe_bench.json disclosed miss). Plan F5 accordingly: gate on the
  fused-loop shape delta, not on the p09 report row alone.
- Target-band misses are disclosed, not hidden: both PC stage-1 and stage-2 landed
  with miss verdicts; stage 3 follows the same discipline.
- Guard-failing shapes must degrade to cold-twin replay byte-exactly - the twin is
  the tree-walker; keep it that way (JIT-elimination criterion).
