# 04-capi-lifecycle — leaf (G4, G6, G8, G10, G12)

## DISPATCH INSTRUCTION

Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

BLOCKED until 01-capi-survey.md is complete. Implement in the isolation
worktree `.hermes/worktrees/bughunt-opens`. Coordinate the cargo lane.

Parent: plans/bughunt-opens-20261128/05-c-api/orchestrator.md

## Findings and required fixes

- G4 HIGH: negative/huge length from an extension aborts (null-deref,
  capacity overflow, segfault) at exports.rs:188,:275,:345,
  exports_containers.rs:1251, exports_long_gc.rs:668. Fix: validate
  lengths at every pattern site; on invalid, return NULL with
  MemoryError/SystemError like CPython (catch_unwind cannot catch aborts
  — so the aborts must be prevented, not caught).
- G6 HIGH: PyErr_NewException("othermod.Box") creates a class that is not
  registered in the exception hierarchy — `except` on it raises TypeError
  (state.rs:204, slots.rs:297). Fix: route dynamically-created exception
  classes through the same registration as static ones (exc_hier).
- G8 MED: `*out.rows.add(i) = r` writes over uninitialized memory
  (ce_bridge.rs:640). Fix: initialize the buffer or use add
  correctly (allocate then write, never overwrite uninitialized).
- G10 MED: tp_new returning Py_None or a cached instance — the return is
  discarded (ce_bridge.rs:300). Fix: honor the tp_new return value.
- G12 LOW: instance payloads never freed on GC (payloads.rs:43). Fix: tie
  payload blocks to the GC lifecycle (drop on collect or on instance
  free), proven via the survey's repro plan.

## Goal

Fix finding see parent orchestrator

## Tasks

1. Per finding: re-anchor, fix, probe, RED/GREEN. G4: one probe per
   pattern site (negative len, huge len) — each must return a Python
   error, not abort.
2. G6 probe: PyErr_NewException + `except` in Python code catching it —
   must work like a ValueError subclass per the registration.
3. G8/G10: implement per the survey's deterministic-repro plan; if no
   deterministic repro exists, prove via the code-audit assertion the
   survey defined, and say so in the report.
4. Gates: ap-ce lib tests, build-ext hello, pydantic load probe if
   runnable, cargo test -p ap-run (payload lifecycle touches GC paths).

## Self-Verification Checklist

- [ ] G4: both invalid-length probes return Python errors
- [ ] G6: dynamic exception class is catchable
- [ ] G8/G10/G12: proven per survey plan (repro or audit assertion)
- [ ] ap-ce + ap-run gates green
- [ ] Report: per-finding file:line, fix, proof

## Review checklist (orchestrator)

- [ ] All abort paths on extension-controlled lengths eliminated
- [ ] Exception registration path identical for dynamic + static
- [ ] Payload lifecycle tied to GC (no leak, no double-free)
- [ ] pydantic load probe still passes
