# Leaf 03 - pydantic_core real shim band 1 - import face (gh #438)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#438
**Scope**: Real extension shim band-1 surface: __version__ matching pydantic's pin, REAL TYPES for SchemaValidator/SchemaSerializer/ValidationError (not str markers - NEXT-T3-S2 blocker (a)), core_schema dict, the measured getattr-loop surface, PydanticUndefined(Type), MISSING, Some, to_jsonable_python, Url/MultiHostUrl, build_profile. Import-time correctness; unimplemented validator calls raise CPython-exact TypeErrors band 2 owns.
**Dependencies**: 01 + wave-0 438-enum artifact
**Budget:** 45m | 150 | full (wall | tool calls | thinking tier)
**Estimated Context**: 90K
**Files to Touch**: tests/ce-s1/pydantic_core.c (or the enum report's recommended module), t3chat/deps/.so rebuild commands, include/apx_python.h append section, new pins under tests/ce-s1/

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

`import pydantic.version` + pydantic's lazy __getattr__ loop complete with real types; _mock_val_ser.py:17 `SchemaValidator | ...` TypeVar bound evaluates.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, PYDANTIC_CORE SURFACE).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q4 + .scratch/gh438-enumeration.md; re-anchor to current main at dispatch.

## Tasks

1. Study the enum report (import-face subset + dlopen seam anchors).
2. RED pin: driver asserting type(pc.SchemaValidator).__name__ == 'type', pydantic.version import, version-pin SystemError check - vs CPython arm.
3. Implement band 1 in the shim C source (real heap types via the ce type face, docs/build-ext.md seam).
4. Rebuild the .so with the committed build-ext commands; run t3chat S0/S1/S2; gates + battery.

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
- [ ] Contract honored (PYDANTIC_CORE SURFACE band 1).
- [ ] No vendored_stdlib edits without leaf ownership.
