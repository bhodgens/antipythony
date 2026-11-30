# 01-surrogate-repr-spike — leaf (design spike, B2/F1)

## DISPATCH INSTRUCTION

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

Any agent: produce a DESIGN document, not a fix. Work in the isolation
worktree `.hermes/worktrees/bughunt-opens`. You own the cargo lane for
exploration builds. Do NOT commit. Deliverable: a design note written to
this leaf file under `## Design outcome`.

Parent: plans/bughunt-opens-20261128/02-surrogates/orchestrator.md

## Goal

Fix finding see parent orchestrator

## Tasks

1. Read crates/ap-run/src/surrogates.rs fully. Map every
   from_utf8_unchecked / from_utf8 lossy call site that can carry lone
   surrogates, with file:line.
2. Read the consumers: json.dumps arm (builtins_modules.rs), encode paths
   (mbc.rs, surr_codec.rs), format (ap-run format.rs:85), len/str paths
   (interp.rs str builtins). For each: does it assume valid UTF-8?
3. Evaluate the three representation options in the orchestrator doc.
   For each: touch-point count, corpus risk (byte-exactness of NON-
   surrogate strings must not change), migration order, per-leaf split.
4. Pick one. Write the design note: chosen repr, invariant ("surrogate
   payloads only ever enter via X"), every file:line to change, migration
   order (which call sites first), pin list (the Integration Test Plan
   repro set from the orchestrator), and estimated leaf split.
5. Write the note into this file under `## Design outcome` and report.

## Constraints the design must satisfy

- Non-surrogate strings: byte-exact, zero behavior change (the whole
  corpus depends on it).
- json.dumps/loads round-trip of lone surrogates matches CPython
  (ensure_ascii=True produces "\ud800" escapes).
- surrogatepass/surrogateescape encode/decode arms work.
- format paths do not abort (may raise like CPython).
- Migration must be splittable into <= 2 land leaves.

## Self-Verification Checklist

- [ ] Every from_utf8_unchecked site mapped with file:line
- [ ] Three options evaluated with touch-point counts
- [ ] Chosen repr + invariant + migration order written
- [ ] Pin list from the orchestrator's Integration Test Plan
- [ ] No behavior changes landed (spike only)
