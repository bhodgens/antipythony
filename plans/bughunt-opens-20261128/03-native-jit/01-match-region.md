# 01-match-region — leaf (E1)

## DISPATCH INSTRUCTION

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

Any agent: implement in the isolation worktree
`.hermes/worktrees/bughunt-opens`. Do NOT commit. You own the cargo lane
(CARGO_BUILD_JOBS=4).

Parent: plans/bughunt-opens-20261128/03-native-jit/orchestrator.md
Finding: E1 — bare except in JIT-routed code always raises
SystemError: MatchExc region mismatch: 0.

## Root cause

runtime.rs:582 (`h_match_exc`): `if ctx.match_region != region` fires
SystemError when the region doesn't match. `match_region` is initialized
to u32::MAX (runtime.rs:106) and NEVER written. Either:
(a) the JIT emitter never records which region an exception was raised
    in (missing write), or
(b) the comparison is vestigial from an abandoned design.
Determine which by reading: runtime.rs:582 context (what region is
compared), ap-codegen-native's exception emission path (where exceptions
are raised inside a region — the same place h_call bodies emit raise
edges), and the bytecode_interp exception matching for reference
semantics. If the write is missing, add it at the raise/entry point with
the current region id. If vestigial, remove the check and match
unconditionally (bare except = match anything) — but PROVE vestigial
from the exctable design (docs/spec) before removing; cite the spec.

## Goal

Fix finding E1 — bare except in JIT-routed code always raises

## Tasks

1. Trace: how does an exception raised inside a typed region reach
   h_match_exc? Identify the exact point where the raising region id is
   (or should be) recorded.
2. Implement per your trace (write the field, or remove a proven-vestigial
   check). Cite spec/docs for the decision in your report.
3. Pin: JIT bare-except repro (orchestrator doc) — RED pre-fix, GREEN
   post-fix. Add typed-except and propagation pins.
4. Gates: tierup_race_stress 2/0, tier_mode_differential (if it runs —
   it has a memory preflight), bytecode differential suites untouched,
   cargo test -p ap-codegen-native --lib.
5. RED/GREEN proven by revert.

## Self-Verification Checklist

- [ ] Trace documented: where the region id should originate
- [ ] Spec citation for write-vs-remove decision
- [ ] 3 pins (bare except, typed except, propagation) RED/GREEN
- [ ] tierup_race_stress green
- [ ] Report: file:line changes, decision rationale

## Review checklist (orchestrator)

- [ ] Bytecode-mode semantics unchanged
- [ ] No new unsafe
- [ ] JIT pins byte-exact vs CPython 3.14.7
- [ ] tierup_race_stress + native lib tests green
