# 05-c-api — orchestrator

Scope: G1-G12 — the C-API (ap-ce) defect family from the 2026-11-26
addendum. All 12 were verified against small compiled C probes; the
pydantic extension itself was never loaded in that wave.

Probe sources: on disk at ~/.git/worktrees/bughunt-verify/ce/ (compiled
2026-11-27). Toolchain: `antipythony build-ext <src.c> -o out.so` works.

## The 12 findings (all verified; severities from the wave report)

| ID | Sev | One-line |
|---|---|---|
| G1 | HIGH | PyObject_VectorcallMethod aborts: misaligned pointer deref (exports_pydantic.rs:1317, value_conv.rs:28) |
| G2 | HIGH | contended PyMutex_Lock self-deadlocks; unlock from another thread hangs the process (exports_method_mem.rs:345) |
| G3 | HIGH | two C calls converting the same instance: 2nd raises SystemError; a call passes 0 args (value_conv.rs:92, ce_bridge.rs) |
| G4 | HIGH | negative/huge length from extension: null-deref abort / capacity overflow / segfault (exports.rs:188,:275,:345; containers:1251; long_gc:668) |
| G5 | HIGH | 4 threads sharing one dict handle: RefCell already borrowed abort (exports.rs:387) |
| G6 | HIGH | PyErr_NewException("othermod.Box") not registered as exception -> except raises TypeError (state.rs:204, slots.rs:297) |
| G7 | MED | C fn sets an error and returns a value: value returned, error surfaces on a later harmless call (ce_bridge.rs:181) |
| G8 | MED | *out.rows.add(i) = r writes over uninitialized memory (ce_bridge.rs:640) — source-only finding |
| G9 | MED | apx_PyExc_ValueError() returns a NEW object per call (Py_None is stable) (exports.rs:538) |
| G10 | MED | tp_new returning Py_None/cached instance: return discarded (ce_bridge.rs:300) — source-only |
| G11 | LOW | null argument -> abort "null pointer dereference" (exports_pydantic.rs:499; exports.rs:144,:387,:428) |
| G12 | LOW | instance payloads never freed on GC (payloads.rs:43) — source-only |

## Leaf index

This family is too big for one leaf. Split by defect cluster AFTER the
survey leaf maps each defect to its owning file and confirms the probes
still reproduce on current main:

| Leaf | Cluster | Findings |
|---|---|---|
| 01-capi-survey.md | survey + probe refresh | none (read-only) |
| 02-capi-mutex-errors.md | threading + error-state | G2, G5, G7 |
| 03-capi-conversion.md | value conversion + vectorcall | G1, G3, G9, G11 |
| 04-capi-lifecycle.md | alloc bounds + tp_new + payloads + exception classes | G4, G8, G10, G12, G6 |

Dependencies: 01 first (survey). 02/03/04 after 01, parallel IF file-disjoint
(survey assigns ownership); if clusters share ce_bridge.rs, serialize.

## Dispatch protocol

Per master.md. Every leaf compiles its probes with build-ext and runs
them in-process. Each finding needs a named pin (probe binary or C test)
that REDs pre-fix. G8/G10/G12 are source-only findings — the survey leaf
must first build deterministic repros for them or record why they cannot
be deterministically reproduced (and how the fix is proven instead).

## Completion Tracking Table

| Leaf | Status |
|---|---|
| 01-capi-survey.md | PENDING |
| 02-capi-mutex-errors.md | PENDING |
| 03-capi-conversion.md | PENDING |
| 04-capi-lifecycle.md | PENDING |

## Integration Test Plan

Per finding: its C probe RED pre-fix, GREEN post-fix. After the branch:
load the pydantic extension (t3chat/deps/pydantic_core.so exists) and run
the pydantic probe t3chat/probe_*.py shapes that previously passed —
the wave that found G1-G12 never loaded pydantic, so pydantic loading is
the integration gate.


## Interface Contracts

- All leaves: differential pins vs CPython 3.14.7 (stdout + rc byte-exact), RED pre-fix / GREEN post-fix proven by revert.
- No leaf adds public APIs beyond those named in its tasks; cross-crate calls only through the functions named in each leaf's Interface contract section.
- Shared files between concurrent leaves are forbidden; the leaf index encodes ownership.


## Child Index

See the leaf index table in this document above — it is the authoritative child list with estimated context and lane assignments.


## Dispatch Protocol

Per master.md: isolation worktree .hermes/worktrees/bughunt-opens, lane table as above, leaves Do-NOT-commit, orchestrator reviews in-session and commits per leaf.


## Review Checklist

Per leaf, in-session (main model):
- [ ] Implementation matches the leaf's tasks and interface contract
- [ ] Differential pins RED/GREEN proven by revert
- [ ] No debug artifacts, TODOs, or placeholder values
- [ ] Batteries run: no NEW DIFF rows beyond the leaf's own finding
- [ ] Tracking table updated


## Coding Conventions

- Rust: match surrounding style; no new unsafe without a documented invariant; clippy-clean on touched files.
- Tests: differential pins in the bughunt_* suite style, byte-exact vs CPython 3.14.7.
- Comments explain WHY; cite finding IDs at fix sites.
- No debug eprintln in landed code.


## Test Gate

| Finding | Unit pin | Differential probe | Status |
|---|---|---|---|
| (bug-fix leaves: each leaf's own pin IS the gate, authored with the fix in one review) | leaf pin | recheck battery row | PENDING |
