# 01-interp-core — orchestrator

Scope: C1 (weakref addr-reuse), I5 (dotted native submodule import),
A2 (str-pad alloc abort), A11 (slice.indices negative step).
All four live in ap-run. One heavy cargo lane total; assign it to whichever
leaf is in build phase, others go source-only.

## Interface contracts

- C1 lands its liveness rule in ap-gc::gcmod (new pub fn
  `weakref_target_live(target_addr: usize, nth: usize) -> bool` or an
  equivalent signed API); ap-run::gcsupport `weakref_call` / `token_alive` /
  `weakmethod_call` consume it. ap-run must not reach into ap-gc internals
  beyond the published function.
- I5 changes only importer.rs; no new public API. `import json.decoder`
  must insert `sys.modules['json.decoder']` AND set the `decoder` attribute
  on the json module object, returning the top package from `__import__`.
- A2/A11 are internal to builtins_modules.rs / interp.rs; no contract
  changes.

## Leaf index

| Leaf | Finding | Est. context | Lane |
|---|---|---|---|
| 01-weakref-liveness.md | C1 | ~90K | cargo |
| 02-importer-dotted.md | I5 | ~60K | source-only |
| 03-strpad-memoryerror.md | A2 | ~40K | source-only |
| 04-slice-indices.md | A11 | ~40K | source-only |

01-weakref-liveness owns the cargo lane; dispatch 02-04 in parallel as
source-only (they are file-disjoint from each other and from gcmod.rs).

## Dispatch protocol

Per master.md. Leaves may run concurrently except: 01 is cargo-exclusive.
Review each leaf in-session before committing; differential pins vs
CPython 3.14.7 required, RED pre-fix / GREEN post-fix proven by revert.

## Completion Tracking Table

| Leaf | Status |
|---|---|
| 01-weakref-liveness.md | PENDING |
| 02-importer-dotted.md | PENDING |
| 03-strpad-memoryerror.md | PENDING |
| 04-slice-indices.md | PENDING |

## Integration Test Plan

After all four: rebuild binary, re-run the recheck1 probe battery
(~/.git/worktrees/bughunt-verify/recheck1.py) — A2, A11, C1, I5 must flip
SAME; all other rows must stay unchanged. Run bughunt_gcfix +
bughunt_gcfix_slice + bughunt_interpfix + bughunt_builtinsfix suites.

## Known design notes for leaves

- C1 (from the incident report): the registry holds Value clones; a
  refcount-freed target never flips dead. Two prior attempts (gating
  weakref_alive on the per-entry dead flag) did NOT move the probe because
  the sweep never marks refcount-freed targets. The design must handle:
  entry.dead OR registry-entry-count-vs-external-strong-count liveness.
  Probe script and prior attempt details: incident report section C1.
- I5: `import json.decoder` currently raises ModuleNotFoundError. Needed:
  after importing the top package natively, resolve remaining dotted
  segments as attributes on the parent module object; insert each level
  into sys.modules. `__import__('json.decoder')` returns the top package
  (json), and `json.decoder` attribute access works.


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
