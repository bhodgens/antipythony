# 03-strpad-memoryerror — leaf (A2)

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
Finding: A2 — `len('a'.rjust(2**62))` aborts the process (memory allocation
of ~4.6 EB fails, rc -6). CPython raises MemoryError. Same shape for ljust
and center. Sites: crates/ap-run/src/builtins_modules.rs (~:20039 center,
~:20108-20121 ljust/rjust).

## Goal

Fix finding A2 — `len('a'.rjust(2**62))` aborts the process (memory allocation

## Tasks

1. In the ljust/rjust/center arms, guard the requested width: if width
   exceeds a sane bound (CPython uses Py_ssize_t max; mirror that —
   reject width > i64::MAX or where width + len(data) would overflow),
   raise MemoryError. Probe CPython 3.14.7 for the exact behavior:
   `'a'.rjust(2**62)` -> MemoryError; `'a'.rjust(2**40)` -> attempts the
   allocation (slow on both interpreters — do not pin that case).
2. Add the pin to bughunt_builtinsfix.rs: MemoryError expected for
   2**62 width, rc/exit-code exact. Skip probes in the 2**40 range
   (timing-dependent).
3. Also check `str.zfill` and format-spec width paths for the same
   unguarded with_capacity pattern; fix if present (report if the
   pattern appears elsewhere — do not fix files outside
   builtins_modules.rs).
4. RED/GREEN: revert -> pin fails with abort; restore -> MemoryError.

## Self-Verification Checklist

- [ ] Pin added with exact CPython behavior
- [ ] RED/GREEN recorded
- [ ] zfill/format-spec checked
- [ ] Report: sites changed, any discovered same-pattern sites

## Review checklist (orchestrator)

- [ ] MemoryError (not ValueError/OSError) matches CPython
- [ ] Normal-width paths byte-identical
- [ ] No unguarded with_capacity remains in str-pad paths
