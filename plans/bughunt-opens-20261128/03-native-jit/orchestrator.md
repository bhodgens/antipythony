# 03-native-jit — orchestrator

Scope: E1 — bare `except` in JIT-routed code raises SystemError:
"MatchExc region mismatch: 0". Root cause verified: the field
`match_region` has exactly three references in the workspace — declaration
(ap-codegen-native/src/runtime.rs:75), init to u32::MAX (runtime.rs:106),
and the comparison (runtime.rs:582). NO code writes it. A bare except in a
JIT-routed function always fires the mismatch branch.

Bytecode mode is correct; only the JIT path diverges. Repro:
```
APX_TIER=jit APX_SYNC_TIERUP=1 antipythony run probe.py
# def f(x): try: raise ValueError('x')
#          except: return 'caught'
# for i in range(500): r = f(i)
# print(r)   -> SystemError (CPython: caught)
```

## Leaf index

| Leaf | Finding | Est. context | Lane |
|---|---|---|---|
| 01-match-region.md | E1 | ~80K | cargo |

## Interface contract

The fix stays inside ap-codegen-native (emit + runtime). The bytecode
interpreter's exception-matching semantics are the spec: a bare except
matches any exception. The JIT region must communicate "which region
raised" the same way the bytecode exctable does — read
crates/ap-run/src/bytecode_interp.rs's exception matching for the
reference semantics before designing.

## Completion Tracking Table

| Leaf | Status |
|---|---|
| 01-match-region.md | PENDING |

## Integration Test Plan

- Pin: the JIT repro above under APX_TIER=jit + APX_SYNC_TIERUP=1 must
  return 'caught' byte-exact vs CPython (currently SystemError rc 1).
  Put the pin in a new tests file bughunt_jitfix.rs or extend an existing
  JIT differential suite — orchestrator decides at review.
- Also pin: typed except still works in JIT mode, and exception
  propagation out of a JIT function still carries the right type.
- tierup_race_stress and tier_mode_differential must stay green.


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
