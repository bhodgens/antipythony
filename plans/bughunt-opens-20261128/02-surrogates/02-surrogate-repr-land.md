# 02-surrogate-repr-land — leaf (B2 + F1 fix)

## DISPATCH INSTRUCTION

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

BLOCKED until 01-surrogate-repr-spike.md carries an approved
`## Design outcome`. Implement the design exactly as written there. Work
in the isolation worktree `.hermes/worktrees/bughunt-opens`. You own the
cargo lane. Do NOT commit.

Parent: plans/bughunt-opens-20261128/02-surrogates/orchestrator.md

## Goal

Fix finding see parent orchestrator

## Tasks

1. Implement the design's migration order step by step. After EACH step:
   build (CARGO_BUILD_JOBS=4), run the surrogate repro set, run the
   bughunt pin suites. A step that breaks the repro set gets fixed before
   the next step — never stack a broken step.
2. Land all pins from the orchestrator's Integration Test Plan as
   differential tests (RED pre-fix where the current behavior aborts,
   GREEN post-fix).
3. Run the full regression batteries: recheck1.py + recheck2.py
   (no new DIFF rows), bughunt_builtinsfix, bughunt_interpfix,
   bughunt_gcfix_slice, bughunt_gcfix.
4. Report: per-step status, final battery results, any design deltas
   (deltas require orchestrator re-approval before proceeding further).

## Self-Verification Checklist

- [ ] Every design step landed and green in order
- [ ] Repro set: json round-trip, surrogatepass arms, format path — all
      CPython-exact
- [ ] recheck1/recheck2: no new DIFFs
- [ ] bughunt suites green
- [ ] RED/GREEN evidence recorded for each new pin

## Review checklist (orchestrator)

- [ ] Design followed without silent deltas
- [ ] Non-surrogate strings byte-identical (spot-check corpus rows)
- [ ] No from_utf8_unchecked remains on surrogate-carrying paths
- [ ] Release-build risk eliminated (grep from_utf8_unchecked)
