# Leaf 08 - Plan 10 S2 slice A - Py_buffer + getbuffer/releasebuffer (gh #439)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#439
**Scope**: Per the S2 survey slice order: Py_buffer struct face in the shim, tp_as_buffer slot plumbing from ap-ce types, PyObject_GetBuffer/ReleaseBuffer exports wired to the ap-obj bytes/bytearray/memoryview value model, CPython refcount contracts.
**Dependencies**: survey + wave-0 439-survey
**Budget:** 60m | 180 | full (wall | tool calls | thinking tier)
**Estimated Context**: 100K
**Files to Touch**: crates/ap-ce/src/exports_buffer.rs (NEW), lib.rs one mod line, include/apx_python.h append, tests/ce-s1/buffer.c + buffer_driver.py

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

A C extension gets buffers from bytes/bytearray/memoryview and reads len/ndim/shape/itemsize byte-exactly vs the CPython differential driver.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, none new).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q8 + .scratch/gh439-s2-survey.md; re-anchor to current main at dispatch.

## Tasks

1. Study the survey existing-vs-missing table; re-anchor to current main.
2. RED differential driver first (struct offsets + release semantics vs CPython probe).
3. Implement slice A only; honest-stop per member after 2 focused attempts, record findings.
4. Gates: ap-ce, byte-exact driver diff, ap-cli stdlib.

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
- [ ] Contract honored (Py_buffer contracts).
- [ ] No vendored_stdlib edits without leaf ownership.
