# 04-wasm — orchestrator

Scope: wasm backend opens D9 (float print), D11 (finally on unhandled
exception), D10/D2 (int precision/overflow — COORDINATION leaf, the
fix-wasm-bigint branch owns the core), Dnew3 (function repr — owner
decision required).

CRITICAL context from the 2026-11-27 recovery: a prior fixer landed wasm
hunks that failed module validation because it had no build lane. Rules
for this branch (non-negotiable):
1. The D9/D11 fixer OWNS the cargo lane. It builds and validates every
   hunk with `antipythony build --wasm` + `antipythony host` BEFORE
   reporting. No unrunnable code.
2. Prelude function indices are append-only. Any new prelude fn appends
   at the END (after FN_BIG_DECSTR=86, FN_FIRST_USER=87 today) and both
   emitter_state.rs consts and types.rs FTs move in the same change.
3. The wasm module must validate: no If(Result(T)) without an Else that
   produces T; no leftover values on a block's stack; prelude locals
   (compare has 13) must cover every LocalSet index — user-frame spill
   slots (TEMP_LOCAL_*) do not exist in prelude fns.
4. `antipythony build --wasm` writes <stem>.wasm to the CWD, not the
   source dir. Host from the CWD you built in.
5. wasm unit tests (cargo test -p ap-codegen-wasm --lib, 7 tests incl.
   try_lowering_landed_03_03b and controlflow_and_calls_module_validates)
   must stay green after every hunk.

## Leaf index

| Leaf | Finding | Est. context | Lane |
|---|---|---|---|
| 01-wasm-float-repr.md | D9 | ~90K | cargo |
| 02-wasm-finally.md | D11 | ~70K | source-only after 01 lands (shares lower.rs) |
| 03-wasm-bigint-coordination.md | D10/D2 | ~30K | coordination, no code |
| 04-wasm-fn-repr-decision.md | Dnew3 | ~20K | decision doc + small fix |

01 owns lower.rs and prelude.rs emit paths; 02 must wait for 01 (same
functions). 03 and 04 are independent of 01/02.

## Interface contracts

- All four leaves must keep: hello-world module validating, corpus wasm
  sweep green, the 7 lib unit tests green, and the bughunt_wasmfix pins
  green (with their OPEN_CASES list shrinking as D9/D11 land).
- D10/D2: do NOT edit prelude.rs binop/compare int arms — the
  fix-wasm-bigint branch owns them. The coordination leaf verifies its
  state and reports; if the branch is merged to main already, the finding
  may be CLOSED by verification alone.

## Completion Tracking Table

| Leaf | Status |
|---|---|
| 01-wasm-float-repr.md | PENDING |
| 02-wasm-finally.md | PENDING |
| 03-wasm-bigint-coordination.md | PENDING |
| 04-wasm-fn-repr-decision.md | PENDING (blocked on owner decision, see master.md) |

## Integration Test Plan

Per leaf: differential pins vs CPython 3.14.7 via build --wasm + host.
After the branch: full battery (recheck_wasm.py), wasm lib tests,
int_wasm_gate, corpus wasm sweep, classes_exceptions_wasm_gate.
The OPEN_CASES skip list in bughunt_wasmfix.rs must shrink as each finding
lands; entries flip to real pins.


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
