# 03-capi-conversion — leaf (G1, G3, G9, G11)

## DISPATCH INSTRUCTION

Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

BLOCKED until 01-capi-survey.md is complete. Implement in the isolation
worktree `.hermes/worktrees/bughunt-opens`. Coordinate the cargo lane
with 02 (serialize if the survey flags shared files).

Parent: plans/bughunt-opens-20261128/05-c-api/orchestrator.md

## Findings and required fixes

- G1 HIGH: PyObject_VectorcallMethod aborts with a misaligned pointer
  dereference (value_conv.rs:28 in the call path). Fix the conversion so
  a NULL/invalid object cannot reach pointer deref — fail with a proper
  Python exception instead.
- G3 HIGH: converting the same instance twice — the second call raises
  SystemError "PyObject_GetAttr: NULL object", and a call path passes 0
  arguments. Fix the caching/conversion in ce_bridge so repeated
  conversion of the same instance is stable and argument marshalling
  preserves argc.
- G9 MED: apx_PyExc_ValueError() mints a NEW exception object per call
  (Py_None is stable). Cache the exception singletons the way Py_None is
  cached so identity holds across calls.
- G11 LOW: NULL arguments abort with "null pointer dereference"
  (exports.rs:144,:387,:428 pattern; exports_pydantic.rs:499). Replace
  with proper error returns (TypeError/SystemError per CPython
  convention) at the pattern sites.

## Goal

Fix finding see parent orchestrator

## Tasks

1. Per finding: re-anchor file:line from the survey, root-cause, fix,
   compile probe, RED/GREEN.
2. Pins: each probe archived with a runner; G1 needs the pydantic-shaped
   vectorcall probe (survey has it) terminating with a Python exception
   instead of aborting.
3. Gates: ap-ce lib tests, build-ext hello extension, pydantic load probe
   if runnable.
4. G3: include a two-consecutive-conversion probe asserting the second
   call succeeds and arguments arrive intact.

## Self-Verification Checklist

- [ ] G1 vectorcall probe: exception not abort
- [ ] G3 double-conversion probe: stable, argc intact
- [ ] G9 identity probe: two calls return the same object
- [ ] G11 null-arg probes: typed errors not aborts
- [ ] ap-ce lib tests green
- [ ] Report: per-finding file:line, fix, RED/GREEN

## Review checklist (orchestrator)

- [ ] Conversion caching matches the 02.09 Arc-interior pattern
- [ ] No aborts reachable from C-callable surfaces on null input
- [ ] Identity semantics for exception singletons
- [ ] Probes archived
