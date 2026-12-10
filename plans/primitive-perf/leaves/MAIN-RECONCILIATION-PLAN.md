# Reconciliation plan: local main (4888e2af, 36 commits) vs origin/main (94bae9e5, perf wave)

Produced by a read-only reconciliation leaf (2026-12-05). All verdicts proven
via git cherry (patch-id), blob/marker cross-checks, and in-memory
git merge-tree --write-tree. Zero index/worktree touches.

## State

- Merge base: 4c386d57. Sides diverged; patch-id level: all 36 local commits
  unique; content level: origin's merge-wave-20261202 already carries
  equivalent substance for 4-5 of them under different commit identity.
- origin/main carries: perf fleet P05/P06/P08/P09/P10 (sha256/md5 backends,
  fused str.join/split, sorted snapshot, P09 Stages A/B/C, json
  nursery/intern/fastpath), merge-wave-20261202 reconciliation band,
  bench policy + report commits (f8aa1443/678428e1/94bae9e5).

## Classification of local-only commits

Already-content-on-origin (superseded, do NOT re-apply the runtime face):
- 32320ec7 (#137 def-time default eval) - origin's interp.rs carries the
  defer logic; BUT origin lacks tests/t17_closures/test_t17_closures.py
  (231 lines) - re-add that file as a follow-up commit.
- 146105ec (#130 BOM residual) - utf_32_ex_decode handling present on origin.
- ae116910 (#179 del-routing) - origin has both fix and test
  (issue179_del_routing_and_recursion.rs).
- e080a636 / b79510e6 - partial overlap; origin landed DIFFERENT
  implementations of the same issues (#89 shim guard, #90 DEVIATIONS);
  local versions superseded.

Genuinely unique (~29 non-merge) - proven by marker-string ABSENCE on origin:
- bughunt-2026-12-01 wave (60 findings, 14 lanes): 0b342ae6 c87b1a18 851c5c5c
  9c6d2d8b 5ad4c958 d071740b 5efa0cbb 5f6664fb c44419dd 63412ab8 fb4ea2f0
  6c3059e4 2f1345d1 1d26b432 db1ab8ce 4a68c8c9 aad8074b
- Round-2 residual band: f86bc64d (wasm m5/m6/a1), 9f63e2d1 (#141)
- T121/T5/T121-2 audit + gate stack: 4888e2af 0c8b32f2 489ff823 b3622004
  13251e21 28a88126 d2d1d465 8b17580f 82b92d21
- Tests origin lacks: tests/t17_closures/test_t17_closures.py,
  round2_fixwave_repro.rs

## Conflict set

17 textual conflicts (merge-tree): ap-bytecode/src/lower.rs,
ap-ce/c/apx_shim.c, ap-ce/src/exports_pydantic.rs, exports_pyfunc.rs,
exports_typelayout.rs, ap-cli/tests/t5_{descfunc,entries,heaptype}_differential.rs,
t5_release_chain_smoke.rs, ap-gc/src/gcmod.rs, ap-run/src/builtins.rs,
frame.rs, mbc.rs, gh41_errno_subclass_differential.rs,
docs/primitive-relative-chart.html, plans/robustness-ci/04-fuzz/FUZZ_SEEDS.txt,
scripts/install.sh, vendored_stdlib/DEVIATIONS.toml.

~20 more auto-merge files = semantic-conflict risk (both sides touched, no
textual conflict): interp.rs, builtins_modules.rs, classes.rs, int.rs,
methods.rs, iter.rs, ap-codegen-native/{aot,cfg,osr,runtime}.rs, state.rs,
value_conv.rs, exports_dlopen.rs, ap-cli/src/main.rs, common/mod.rs,
bughunt_surrogate_repr.rs, etc.

Nothing is lost by reset-to-origin CONTENT-wise except the ~29 genuinely
unique local commits (recoverable from 4888e2af by reflog) - hard reset alone
is INSUFFICIENT (sheds the bughunt wave) and breaks every sibling worktree
pinned to the 4888e2af lineage.

## Recommended: Option 1 - MERGE origin/main into local main

Single landing; preserves both histories; detached worktree keeps the root
checkout's staged sibling stack untouched.

Commands:
```bash
git -C /Users/caimlas/git/antipythony worktree add --detach /private/tmp/ap-recon 4888e2af
cd /private/tmp/ap-recon && git merge --no-ff origin/main
# resolve the 17 conflicts; convention: origin perf code wins on perf files,
# local fixwave code wins on fix files; both-side-same-issue fixes take
# origin's implementation + LOCAL's test gate (#137/#179 dedupe).
cargo check   # then full gate per machine load policy (ONE lane)
git commit && git push origin HEAD:main
git -C /Users/caimlas/git/antipythony worktree remove /private/tmp/ap-recon
```

Risk: highest merge-precision burden (17 conflicts + ~20 semantic-risk files
needing compile+test), but one landing with full provenance.

## Option 2 - cherry-pick uniques onto origin/main (fallback)

Same 17-conflict set, encountered incrementally across ~8 grouped rounds
(ir/parse -> bytecode -> native -> wasm -> gc/obj -> run -> codec -> ce ->
gates). Cherry-pick list: the unique commits above; SKIP the superseded five;
keep 32320ec7's tests/t17_closures face via a follow-up commit. T121-gate
commits 28a88126 (floor 1.10x) vs 82b92d21 (>=1.33x) conflict with each other
AND origin's T121 line - resolve to the owner's latest ruling (4888e2af
attribution-table exonerations supersede 82b92d21).

## Option 3 - hard reset (NOT sufficient alone)

git update-ref refs/heads/main 94bae9e5 (reflog-safe) + cherry-pick uniques.
History rewrite on the shared branch; breaks sibling worktrees pinned to the
4888e2af lineage; needs fleet-wide coordination. No advantage over 1/2.

## Guardrails (any option)

- Route through a detached worktree (/private/tmp/ap-recon), never the root
  checkout (63-file staged sibling stack must not be disturbed).
- Never git checkout/stash in root.
- Build lane owned by the running implementation leaf - gate runs wait for it.
- After landing, delete the parked local main via git branch -f main
  <landed-sha> only after origin/main fast-forwards.
