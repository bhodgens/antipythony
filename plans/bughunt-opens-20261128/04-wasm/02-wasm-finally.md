# 02-wasm-finally — leaf (D11)

## DISPATCH INSTRUCTION

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

Any agent: implement in the isolation worktree
`.hermes/worktrees/bughunt-opens`. Do NOT commit. Source-only while
01-wasm-float-repr owns the lane; the orchestrator builds your hunks —
BUT because the prior D11 attempt failed validation unseen, you MUST
include a build+host validation procedure for the orchestrator to run
and the orchestrator runs it BEFORE accepting the leaf.

Parent: plans/bughunt-opens-20261128/04-wasm/orchestrator.md
Finding: D11 — `try: raise ... finally: print('finally')` skips the
finally body on the unhandled-exception path (CPython always runs
finally). Current: main's emit_try_handlers runs finalbody only on the
handled/normal path.

## History (do not repeat)

The parked wip D11 hunk opened a Block(Empty) around finalbody+rethrow
but the handled path's Br-to-$out escaped BOTH blocks: the 03.03b unit
test `try_lowering_landed_03_03b` failed with "values remaining on stack
at end of block". It was reverted at 6008f59. Design against the CURRENT
emit_try_handlers shape (read it fully first, including the `$out` block
and the extra_wrap layer).

## Goal

Fix finding D11 — `try: raise ... finally: print('finally')` skips the

## Tasks

1. Design the exception-path finalbody emission so that:
   - the handled path (Br to $out) does NOT run the exception-path copy;
   - the normal path runs finalbody exactly once (existing behavior);
   - the unhandled path runs finalbody exactly once, then rethrows;
   - all block shapes validate (wasmparser: no unbalanced End, no
     phantom stack values). Prove with the 03.03b unit test AND a
     finally repro module.
2. Implement in emit_try_handlers (crates/ap-codegen-wasm/src/lower.rs).
   Keep `ctx.depth` accounting exact — the 03.03b test is your canary.
3. Provide the orchestrator a validation script: probe .py files +
   build/host commands covering (a) bare try/pass (03.03b shape),
   (b) try/raise/finally unhandled, (c) try/except+finally handled,
   (d) nested try/finally.
4. Pins: finally-after-raise shapes into bughunt_wasmfix.rs (move
   d11 rows out of OPEN_CASES). RED/GREEN by revert.
5. Gates: wasm lib 7/0 (03.03b + controlflow tests are the canaries),
   recheck_wasm.py D11 flips SAME, corpus wasm sweep.

## Self-Verification Checklist

- [ ] Design covers all three paths with exactly-once finalbody
- [ ] 03.03b unit test named as canary and included in validation
- [ ] Validation script provided (probes + commands)
- [ ] Pins RED/GREEN by revert
- [ ] Report: emit-shape diagram (blocks, brs, ends)

## Review checklist (orchestrator)

- [ ] Orchestrator runs validation script before accepting
- [ ] No double-run of finalbody on any path
- [ ] ctx.depth balanced
- [ ] 03.03b + controlflow unit tests green
