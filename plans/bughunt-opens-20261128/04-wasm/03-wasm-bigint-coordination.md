# 03-wasm-bigint-coordination — leaf (D10/D2)

## DISPATCH INSTRUCTION

Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

Any agent: COORDINATION leaf — verify and report; write NO code.
Read-only plus a probe battery. Work anywhere (no worktree needed).

Parent: plans/bughunt-opens-20261128/04-wasm/orchestrator.md
Findings: D10 (wasm int precision: 9007199254740993 == 9007199254740992
returned True) and D2 (i64 mul overflow wraps; big literals truncated).
The owning work is branch `fix-wasm-bigint` (issue #31): its leaf landed
the promotion core (commits 2bd5432, 7eec575, db6cdde — the last merged
to main at e57ac69) with honest gaps in NEXT-WASM-BIGINT.md; INT02/05/06
corpus pins were "held back with the 3-limb gap".

## Goal

Fix finding see parent orchestrator

## Tasks

1. Read plans/antipythony/03-wasm-backend/NEXT-WASM-BIGINT.md and
   NEXT-WASM-BIGINT* records on the owning branch.
2. Run the issue-#31 probes on CURRENT main's wasm backend:
   - `print(9007199254740993 == 9007199254740992)` -> False (D10 fixed?)
   - `print(3037000500 * 3037000500)` -> 9223372037000250000 (D2 fixed?)
   - `print(2**64)` -> 18446744073709551616 (literal truncation fixed?)
   - the INT02/05/06 corpus shapes from the held-back list.
   Use `antipythony build --wasm` + `host` from the CWD you build in.
3. Report per probe: current wasm result, CPython 3.14.7 result,
   FIXED or STILL-OPEN. For STILL-OPEN items, cite the exact open gap
   from NEXT-WASM-BIGINT.md.
4. Update this leaf file with the results table. If everything is
   FIXED on main, state: "D10/D2 closable by verification; pins can
   flip from OPEN_CASES to real asserts" — the orchestrator then flips
   bughunt_wasmfix.rs pins (orchestrator does it, not you).

## Self-Verification Checklist

- [ ] All 4+ probes run on current main's wasm
- [ ] Results table in this file
- [ ] Open gaps cited from NEXT-WASM-BIGINT.md
- [ ] No code changes
