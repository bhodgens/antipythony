# Leaf 01 - T3 S2 verify/close (gh #437 correction C1)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#437 (retitle: 'S2 verify - recorded F-STRUCT-1 mechanism did not reproduce as filed')
**Scope**: Measurement-only: score `from pydantic import BaseModel` + instantiate on CURRENT trunk via the t3chat driver, with the pure-py shim path (t3chat/deps_py/ per NEXT-T3-S2.md) AND the probe .so path (t3chat/deps/).
**Dependencies**: wave-0 443-verdict + survey
**Budget:** 20m | 40 | low (wall | tool calls | thinking tier)
**Estimated Context**: 40K (low tier)
**Files to Touch**: none (report: .hermes/audits/2026-12-17-s2-verify.md + close-comment draft .scratch/s2-close-comment.md)

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

Prove S2's live state on trunk (>= 4a270b5 ancestors). NEXT-T3-S25.md recorded DONE through BaseModel + instantiation; the epic body predates it. Verdict: close #437 with evidence (shas 65051a1..4a270b5 + live probe bytes), or record the survivor wall with exact bytes and re-scope the issue.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, T3CHAT DRIVER).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q1-Q3; re-anchor to current main at dispatch.

## Tasks

1. Use the orchestrator-built release binary named in your brief (do not rebuild).
2. Run t3chat S0/S1/S2 both shim paths; capture stdout+stderr+rc, 120s cap per stage.
3. On green: draft the close comment (evidence: shas + probe bytes). On red: minimal-repro the innermost failure (stdlib-only + pydantic-context probes), name file:line of the live blocker, draft the #437 correction comment.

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
- [ ] Contract honored (T3CHAT DRIVER verdict recorded).
- [ ] No vendored_stdlib edits without leaf ownership.
