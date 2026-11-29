# 02-capi-mutex-errors — leaf (G2, G5, G7)

## DISPATCH INSTRUCTION

Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

BLOCKED until 01-capi-survey.md is complete and assigns you these findings
without shared-file conflicts. Implement in the isolation worktree
`.hermes/worktrees/bughunt-opens`. You own the cargo lane. Every finding
needs its C probe RED pre-fix / GREEN post-fix.

Parent: plans/bughunt-opens-20261128/05-c-api/orchestrator.md

## Findings and required fixes

- G2 HIGH: PyMutex_Lock contended self-deadlock — the registry mutex is
  held while the wait loop locks it again; after that every PyMutex call
  in the process blocks. Fix: re-entrancy-safe locking (thread-local
  ownership check like the C2 pattern, or split the lock). Probe: the
  survey's contended-lock probe must terminate.
- G5 HIGH: RefCell already borrowed under 4 threads sharing one dict
  handle (exports.rs:387 area). Fix: replace the RefCell guard on shared
  C-API handles with a lock or an atomic try-share discipline matching
  the no-GIL protocol (02.09 flipped to Arc interiors — follow the same
  pattern as PyDict/PyList interiors).
- G7 MED: error-state discipline — a C function that sets an error AND
  returns a value must propagate the error (CPython convention: on error
  the return value is ignored/NULL). Fix ce_bridge.rs to check the error
  state first.

## Goal

Fix finding see parent orchestrator

## Tasks

1. Per finding: root-cause with file:line (re-anchored from the survey),
   fix, compile probe, RED/GREEN.
2. Pins: each probe compiled into the survey's probe directory with a
   runner script; orchestrator keeps them as regression artifacts.
3. Gates: ap-ce lib tests, build-ext of a hello extension, and the
   pydantic load probe if the survey marked it runnable.
4. G2 requires a stress probe: contended lock x 4 threads x N iterations
   must terminate in < 5s post-fix (it hung forever pre-fix).

## Self-Verification Checklist

- [ ] G2 stress probe terminates post-fix (RED: hang)
- [ ] G5 threaded probe passes post-fix (RED: RefCell abort)
- [ ] G7 error-first ordering probe (RED: stale error on later call)
- [ ] ap-ce lib tests green
- [ ] Report: per-finding file:line, fix shape, RED/GREEN

## Review checklist (orchestrator)

- [ ] No new unsafe added without documented invariant
- [ ] Lock discipline matches the no-GIL Arc-interior pattern
- [ ] Error-state ordering matches CPython convention
- [ ] Probes archived as regression artifacts
