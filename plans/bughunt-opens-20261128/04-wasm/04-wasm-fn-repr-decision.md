# 04-wasm-fn-repr-decision — leaf (Dnew3)

## DISPATCH INSTRUCTION

Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

Any agent: prepare the owner decision + implement the chosen option.
Work in the isolation worktree `.hermes/worktrees/bughunt-opens`.
SOURCE-ONLY unless the owner picks (a); coordinate with the orchestrator
for the cargo lane if (a) wins.

Parent: plans/bughunt-opens-20261128/04-wasm/orchestrator.md and
master.md section "Dnew3 owner decision".

## Context

`print(A.m)` on wasm prints `<function m>` (deterministic, no address).
CPython prints `<function A.m at 0x1054831c0>`. main's wasm-strplus leaf
recorded the deterministic shape BY DESIGN (byte-stable corpus pins; the
wasm slice lacks string slicing so addresses cannot be stripped at pin
time). The 2026-11-27 bughunt wave flagged this as Dnew3 needing an owner
decision.

## Goal

Fix finding see parent orchestrator

## Tasks

1. Probe CPython 3.14.7 exact outputs for: print(A.m) (plain function),
   bound method print, lambda, builtin function. Record all four.
2. Read NEXT-WASM-STRPLUS.md's divergence record and the current py_str
   function arm (prelude.rs) to confirm the current shapes.
3. Write the decision brief into this file: the three options from
   master.md with concrete consequences (pin regeneration scope, corpus
   stability, byte-exactness gate impact) and your recommendation.
4. Present the brief to the orchestrator for the owner decision.
   STOP and wait for the ruling.
5. After the ruling lands in this file: if (a) match-CPython — implement
   the repr change + regenerate affected wasm corpus pins + flip
   new_print_method out of OPEN_CASES; if (b) keep — move the pin to a
   real assert of the deterministic shape and mark Dnew3 CLOSED-as-designed;
   if (c) — implement the placeholder shape + pins.

## Self-Verification Checklist

- [ ] All 4 CPython repr probes recorded
- [ ] Decision brief with consequences written
- [ ] Ruling recorded in this file before implementation
- [ ] Implementation + pin changes per ruling (if (a)/(c))
- [ ] Report: ruling, implementation, battery results

## Review checklist (orchestrator)

- [ ] Owner ruling recorded verbatim
- [ ] Corpus pins consistent with the ruling (no mixed shapes)
- [ ] bughunt_wasmfix OPEN_CASES updated
