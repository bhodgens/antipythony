# Leaf 02 - ap-cli add --pure staging seam (gh #440)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#440
**Scope**: Add `--pure` to `antipythony add`: on APX-CEXT total-refusal, stage the pure-python members of the resolved set, report refused native dists by name; the native part stays refused (C-07 intact).
**Dependencies**: survey
**Budget:** 35m | 120 | full (wall | tool calls | thinking tier)
**Estimated Context**: 70K
**Files to Touch**: crates/ap-cli/src/ (add command + purity resolver), crates/ap-cli/tests/ pins, docs usage text

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

`antipythony add pydantic --pure` stages pydantic + pure siblings into cache site-packages and names pydantic-core as deferred-to-ce, instead of refusing the whole resolve.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, none new).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q5; re-anchor to current main at dispatch.

## Tasks

1. Read the refusal site + resolve flow (survey Q5 anchors).
2. RED pin first: with --pure pure members stage + native dist listed + exit 0; without --pure unchanged total refusal; existing pins stay green.
3. Implement the flag + per-dist purity partition (reuse the wheel-tag check).
4. Gates: ap-cli suite + stdlib differential + a manual run against a staged pydantic resolve.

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
- [ ] Contract honored (C-07 refusal intact).
- [ ] No vendored_stdlib edits without leaf ownership.
