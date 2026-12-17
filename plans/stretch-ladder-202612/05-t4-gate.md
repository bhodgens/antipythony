# Leaf 05 - T4 fastapi gate: import + GET route (gh #20 T4)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#20 (T4 section)
**Scope**: Run the NEXT-T4.md stage map to completion: import fastapi, define one GET route, drive it (testclient per NEXT-T4 driver), byte-compare vs CPython arm output.
**Dependencies**: 03+04
**Budget:** 40m | 120 | low (wall | tool calls | thinking tier)
**Estimated Context**: 80K (low tier)
**Files to Touch**: gate driver under tests/probes/ per repo convention; report .hermes/audits/2026-12-17-t4-gate.md

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

T4 flips walls-mapped -> GREEN, or produces the exact next-wall record that becomes a new issue.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, none new).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q4 + NEXT-T4.md stage table; re-anchor to current main at dispatch.

## Tasks

1. Stage chain per NEXT-T4.md env (ANTIPTYHONY_PATH, APX_EXT_DIR, APX_GC_THRESHOLD).
2. On any wall: minimal-repro, exact bytes, draft issue body under .scratch/.
3. On green: capture both arms' driver outputs; draft the T4 close evidence comment.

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
- [ ] Contract honored (NEXT-T4 stage map).
- [ ] No vendored_stdlib edits without leaf ownership.
