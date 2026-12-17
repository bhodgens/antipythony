# Leaf 06 - traceback library-frame attribution (gh #441)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#441
**Scope**: Fix frame attribution so library frames report their own filename/lineno in tracebacks (F-INTERP-2; PROGRESS.md names the interp.rs frame sites: driver-line frames shown for every library frame). No tier-0 semantic changes; pin with nested-import-chain repros.
**Dependencies**: survey
**Budget:** 50m | 150 | full (wall | tool calls | thinking tier)
**Estimated Context**: 90K
**Files to Touch**: crates/ap-run/src/interp.rs (attribution arm), crates/ap-run/tests/ new traceback differential

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

A raise through a 3-deep library chain prints true file:line per frame, byte-exact vs oracle for the pinned repros.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, none new).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q6; re-anchor to current main at dispatch.

## Tasks

1. Reproduce minimal (import-time raise inside a library module body).
2. RED differential first (frame list + formatted output vs oracle).
3. Fix the attribution source per survey Q6 anchors.
4. Battery: re_differential, classes_differential, method_surface, traceback suites + corpus.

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
- [ ] Contract honored (oracle byte-exact traceback shape).
- [ ] No vendored_stdlib edits without leaf ownership.
