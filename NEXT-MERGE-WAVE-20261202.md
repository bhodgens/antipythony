# NEXT - merge-wave-20261202 (session record + handoff)

## What landed (origin/main b5e6e167, pushed 2026-12-02)

All bughunt-20261128 campaign fix branches merged to main:
fix-172, fix-173, fix-174, fix-175b, fix-176, fix-177, fix-178,
fix-179, fix-181, ci-98b, ci-green, ce-92, plan/bh-i71, plan/bh-i85,
plan/bh-i86b, main-lineage-reconcile stack (lineage-audit,
fp-ascii-fast, fp-split-ascii), merge-fpint.

En-route fixes on the wave (all gate-verified solo):

- a3cd3949 issue173 fence addr_of Value::Dict arm (superseded by
  sibling 66382d20 total-over-arms - theirs won the conflict).
- 97cb7ea4 tierup_race_stress missing `mod common;`.
- d4e950c0 lxml_differential PathBuf .display().
- 14b88a6d cmd_run accepts --tier/--tier-seam AFTER the verb (t08
  harness shape; pre-existing main gap).
- 4963f7a3 T-08 probe-table rows for t1_018/t1_019.
- 416a9212 s050 corpus header cites S-05-4 (corpus cites rule).
- 1b84cd4d plans/bughunt-opens-20261128/master.md resolution record.

gh issues CLOSED: #92 #177 #178 #181 (earlier: #71 #85 #86 #113 #116).

Branches DELETED (0 unmerged patches verified by git cherry against
origin/main): fix-172..181, ci-98b, ci-green, ce-92,
plan/bh-i71/85/86/86b, fp-ascii-fast, fp-split-ascii, lineage-audit,
main-lineage-reconcile, merge-fpint, merge-wave-20261202.

Worktrees DELETED: .wt/fix-172..181, .wt/ci-98b, .wt/ci-green,
.wt/ce-92, worktrees/bh-i71/85/86/86b, leaf-fp-ascii-fast,
leaf-fp-split-ascii, lineage-audit, main-lineage-reconcile, bh-land2,
merge-fpint, .wt/merge-wave. (baseline-9e87, leaf-t5-lru, .wt/verify,
.wt/audit-codegen, .wt/audit-runtime were pruned earlier same day.)

## Gates on the landed tree

- Workspace cargo test: 1550 passed / 5 failed (stale-debug-probe
  artifacts; all 5 suites green solo after `cargo build -p ap-run
  --bin ap-run-probe --bin ap-run-eval`). Before merging sibling
  content, rebuild BOTH debug helpers + release antipythony.
- pytest tests/: 2487 passed / 1 failed
  (test_scaling_gate_3x - the KNOWN noise-sensitive T121 gate;
  measured 0.97x under sibling cargo-lane load; re-verify in a quiet
  window <4 load). t08_tier1: 226 passed / 0 failed with APX_IMPL set.

## Regeneration gotchas hit

mbc_tables.rs, mbc_gb18030_4.rs, FUZZ_SEEDS.txt,
tests/t08_tier1/bench_report.json get REWRITTEN by test runs (regen
side effects). `git checkout HEAD -- <files>` before committing;
precedent 4d63fc39.

## Still open (sibling-owned, DO NOT prune)

- bughunt-20261201-fixwaves w1-w3 trees + bughunt-20261201-integ +
  bughunt-land (fixwave-20261202 branch, 10 commits NOT yet on main) -
  sibling session actively integrating.
- leaf-t5-detach + fix-t5-detach branch - sibling torch-chain work
  (gh #185 stage-2); the main checkout holds their staged WIP.
- T121 3x quiet-window re-verify. The local main checkout still sits
  on the pre-merge commit 4c386d57 with sibling staged WIP - reconcile
  with a `git status` review before pulling b5e6e167.
