# Leaf 07 - T5 pure-Python pre-walls verify+fix (gh #442)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#442
**Scope**: NEXT-T5.md walls 1-2 (typing-surface hang + importlib machinery degradation). VERIFY FIRST - numpy rounds R30-R52 likely absorbed them. Survivors get fixes with pins; absorbed walls get close evidence.
**Dependencies**: survey
**Budget:** 40m | 120 | full (wall | tool calls | thinking tier)
**Estimated Context**: 80K
**Files to Touch**: survivor-dependent: crates/ap-run or vendored typing face per finding; pins under crates/ap-cli/tests/

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

The torch import chain reaches its recorded next wall (the numpy R-band) with zero hang/degradation residue from walls 1-2.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, none new).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q7; re-anchor to current main at dispatch.

## Tasks

1. Run the NEXT-T5.md repro probes (tests/t5-probe/ + Q7 anchors) on a current binary, 120s hang cap each.
2. Classify each wall GONE / LIVE with bytes. LIVE: minimal-repro, fix, pin.
3. Gates + report; draft the #442 status comment either way.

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
- [ ] Contract honored (NEXT-T5 walls 1-2 disposition).
- [ ] No vendored_stdlib edits without leaf ownership.
