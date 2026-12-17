# Leaf 04 - pydantic_core shim band 2 - validator hot path (gh #438)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#438
**Scope**: SchemaValidator.__new__ accepting core-schema dicts, validate_python returning validated values, ValidationError with .errors() list-of-dicts shape + .title/.line/.col/.json(), from_attributes plumbing - matching real pydantic_core for the fastapi-touching subset (enum report hot-path section).
**Dependencies**: 03
**Budget:** 60m | 180 | full (wall | tool calls | thinking tier)
**Estimated Context**: 100K
**Files to Touch**: same shim module files as 03 + crates/ap-ce type/method surfaces, new pins

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

ChatMessage(role=..., content=..., turn=...) validates + round-trips through the shim; bad input raises ValidationError with errors() byte-comparable to CPython+real-core for the pinned shapes.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, PYDANTIC_CORE SURFACE).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q4 + gh438-enumeration.md build order; re-anchor to current main at dispatch.

## Tasks

1. Pin-first: 5 model shapes (str/int/optional/list/default) x valid+invalid; expected bytes from the CPython arm with the real wheel.
2. Implement the validate path over ap-obj value checks; errors() dict faces exact (loc tuple, msg strings probed from the real wheel).
3. Schema keywords beyond the pinned subset: CPython-exact TypeError naming the keyword - never silent accept.
4. Full battery + t3chat S2-instantiate green.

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
- [ ] Contract honored (PYDANTIC_CORE SURFACE bands 1+2).
- [ ] No vendored_stdlib edits without leaf ownership.
