# 01-capi-survey — leaf (G1-G12 survey, read-only + probe refresh)

## DISPATCH INSTRUCTION

Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md

Any agent: survey and refresh. No product-code changes. Work in the
isolation worktree `.hermes/worktrees/bughunt-opens` (you own the cargo
lane for build-ext compiles).

Parent: plans/bughunt-opens-20261128/05-c-api/orchestrator.md

## Goal

Fix finding see parent orchestrator

## Tasks

1. Re-run every probe from ~/.git/worktrees/bughunt-verify/ce/ against
   CURRENT main's build-ext output. ap-ce had no commits in the 2026-11-27
   wave window, so all 12 findings should still reproduce — verify each
   and record reproduce/no-longer-reproduces.
2. For G8/G10/G12 (the source-only findings with no deterministic repro):
   attempt to build deterministic repros. If impossible, write for each
   how the fix will be proven instead (e.g. G12 payloads: a probe that
   counts live payload allocations via a debug hook, or a code-audit
   assertion plus valgrind-style run if available on macOS host).
3. Map each of the 12 findings to its owning file(s) at current HEAD
   (line numbers WILL have drifted from the wave report — re-anchor all
   file:line references).
4. Assign each finding to a cluster leaf (02/03/04 per the orchestrator)
   and flag any file shared across clusters (serialization requirement —
   ce_bridge.rs appears in G3/G7/G8/G10: likely serializes 02 with 03/04).
5. Write the full survey into this file: per-finding reproduce status,
   current file:line, cluster assignment, shared-file flags, and the
   deterministic-repro plan for G8/G10/G12.

## Self-Verification Checklist

- [ ] All 12 probes re-run on current main, status recorded
- [ ] G8/G10/G12 deterministic-repro plans written
- [ ] All file:line anchors re-anchored to current HEAD
- [ ] Cluster assignments + shared-file serialization flags
- [ ] No product-code changes
