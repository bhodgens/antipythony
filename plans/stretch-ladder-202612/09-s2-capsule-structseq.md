# Leaf 09 - Plan 10 S2 slice B - capsule + structseq faces (gh #439)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#439
**Scope**: PyCapsule_New/Get/Set/Check + destructor contract; PyStructSequence faces per the survey's torch-ordered subset.
**Dependencies**: 08 (same ap-ce surface - serialized)
**Budget:** 45m | 150 | full (wall | tool calls | thinking tier)
**Estimated Context**: 90K
**Files to Touch**: crates/ap-ce/src/exports_capsule.rs (NEW), exports_structseq.rs (NEW), lib.rs lines, header append, tests/ce-s1/ capsule+structseq pins

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

Differential drivers: capsule round-trip incl. destructor-at-module-clear; structseq build/index/repr vs oracle.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, none new).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q8 + survey slices; re-anchor to current main at dispatch.

## Tasks

1. Take the survey torch-first subset; pin RED drivers.
2. Implement; probe refcount/destructor contracts against CPython (module-teardown timing!).
3. Full battery.

## Self-Verification Checklist

- [ ] All GATE-SUITES re-run with exact counts in the report; zero new failures.
- [ ] Byte-exact oracle diff present for every behavior claim.
- [ ] No edits outside Files to Touch (report deviations).
- [ ] New pins land RED-first or GREEN-with-repro; no test weakened.
- [ ] `scripts/unsafe_report.sh --diff` zero delta (or listed in report).
- [ ] Discovered issues section present.

## Review Checklist (for orchestrator)

- [ ] Diff-purity vs base: only declared files.
- [ ] Gate counts verified first-hand on the leaf's tree.
- [ ] Contract honored (capsule/structseq contracts).
- [ ] No vendored_stdlib edits without leaf ownership.
