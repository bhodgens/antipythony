# 01-wasm-float-repr — leaf (D9)

## DISPATCH INSTRUCTION

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

Any agent: implement in the isolation worktree
`.hermes/worktrees/bughunt-opens`. Do NOT commit. You OWN the cargo lane.
Every hunk must be built and validated (build --wasm + host) BEFORE you
report. No unrunnable code — this is the exact failure mode of the prior
attempt.

Parent: plans/bughunt-opens-20261128/04-wasm/orchestrator.md
Finding: D9 — `print(1.5)` on wasm prints `1` (float truncated to i64);
CPython prints `1.5`.

## History you must learn from (do not repeat)

The parked wip branch landed append_f64/float_to_str/widen_128 helpers
that failed runtime validation: "expected i32, found i64". The constants
claimed FN_APPEND_F64=76/77 while emit() runs FIRST (emit order IS index
assignment), so the helpers actually landed at indices ~35-37 — phantom
constants, unknown-function traps. Read the PHANTOM note history in
emitter_state.rs and the incident report before designing.

## Goal

Fix finding D9 — `print(1.5)` on wasm prints `1` (float truncated to i64);

## Tasks

1. Design: floats need a driver fn appended at the TRUE tail of the
   prelude chain (after emit_big_drivers, indices >= 87 today;
   FN_FIRST_USER moves accordingly in the same change). New FT ids append
   in types.rs at the true tail (>= 116). emitter_state + types + prelude
   + lower.rs emit call must all agree in ONE commit-shaped change.
2. Implement float->decimal-digits for the corpus slice: integer part +
   fixed fraction with trailing-zero trim is acceptable IF it prints
   1.5 -> "1.5" and 2.0 -> "2.0" byte-exact (check CPython's repr rules:
   shortest round-trip — for the corpus slice, document any divergence
   and pin only CPython-exact values).
3. Wire the py_str float arm (selector 1) to the new driver. Restore the
   arm that main still has (truncation) as the fallback shape ONLY if the
   new arm is behind an exactness guard — prefer replacing truncation
   outright.
4. Validate EVERY hunk: build --wasm a probe printing 1.5, 2.0, 0.5,
   -3.25; host it; byte-compare vs CPython 3.14.7.
5. Pins: add to bughunt_wasmfix.rs (move d9_print_float out of
   OPEN_CASES). RED/GREEN by revert.
6. Gates: wasm lib 7/0, int_wasm_gate 1/0, corpus wasm sweep,
   recheck_wasm.py — D9 flips SAME, no other row changes.

## Self-Verification Checklist

- [ ] Every hunk built + hosted + byte-compared before reporting
- [ ] FN/FT numbering consistent across all 4 files in the same change
- [ ] d9 pin flipped out of OPEN_CASES, RED/GREEN proven
- [ ] wasm lib 7/0, int_wasm_gate green
- [ ] Report: new fn indices, FT ids, probe outputs

## Review checklist (orchestrator)

- [ ] emit order = index assignment respected (helpers at true tail)
- [ ] Module validates on hello-world AND float probes
- [ ] No phantom constants
- [ ] Corpus wasm sweep unregressed
