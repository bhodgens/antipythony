# 04-slice-indices — leaf (A11)

## DISPATCH INSTRUCTION

Any agent: implement in the isolation worktree
`.hermes/worktrees/bughunt-opens`. Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md
Write code, run tests, report results. SOURCE-ONLY: no cargo commands.

Parent: plans/bughunt-opens-20261128/01-interp-core/orchestrator.md
Finding: A11 — `slice(None, None, -1).indices(3)` returns (2, 2, -1);
CPython returns (2, -1, -1). Site: crates/ap-run/src/interp.rs
(~:7936-7964). Root cause: the default stop for negative step is -1, but
lines 7956-7961 then treat -1 as a negative index and add the length,
producing an empty range.

## Goal

Fix finding A11 — `slice(None, None, -1).indices(3)` returns (2, 2, -1);

## Tasks

1. Fix the PySlice_AdjustIndices translation so that when step < 0 the
   default stop is handled BEFORE negative-index reinterpretation
   (CPython: slice.indices semantics from PySlice_Unpack/AdjustIndices —
   for step < 0: stop < 0 -> max(stop + len, -1); stop >= len -> len - 1;
   start < 0 -> max(start + len, -1)).
2. Probe CPython 3.14.7 for a full truth table and pin it:
   slice(None,None,-1).indices(3) -> (2,-1,-1);
   slice(None,None,-1).indices(5) -> (4,-1,-1);
   slice(1,None,-1).indices(5); slice(-1,None,-1).indices(5);
   slice(None,1,-1).indices(5); slice(None,5,-1).indices(5);
   slice(2,10,1).indices(5) -> (2,5,1); slice(10,-10,1).indices(5) etc.
   Cover at least 10 rows incl. empty-range results.
3. Add the pin to bughunt_interpfix.rs (or a new bughunt_slice.rs if the
   file fits better — orchestrator decides at review).
4. RED/GREEN: revert -> pin fails; restore -> passes.
5. Verify downstream users of .indices() (str/list/tuple extended-slice
   assignment and retrieval) still match CPython: run at least
   `l[::-1]`, `l[::2]`, `l[5:1:-2]` differential probes and report.

## Self-Verification Checklist

- [ ] >= 10-row indices pin table added
- [ ] RED/GREEN recorded
- [ ] Extended-slice retrieval probes reported
- [ ] Report: change site, pin name

## Review checklist (orchestrator)

- [ ] Matches PySlice_AdjustIndices semantics exactly
- [ ] No regression in extended-slice assignment (A4's fixed code path)
- [ ] Pin table covers empty-range and out-of-bounds rows
