# NEXT - merge-wave-20261202 (session record + handoff)

## PERF COMPLETION PHASE - status 2026-12-03 (this file updated on main)

Primitive-perf fleet results (origin/main, all gate-verified):

- P06 str.join LANDED f07ddd3b: fused join dispatch + skip-rescan
  ASCII mint + one-pass writer. join 1MiB 0.757 -> 1.153x (over
  parity); 48KiB 0.596 -> 0.819x (honest residual: ~0.36us fused
  dispatch floor on a ~3.4us row = tier-1 bytecode territory).
- P08 sort LANDED f713f03f (57f98884): clone-free bigint comparator
  (Int::cmp_ref), raw-Smi in-place sort, one-lock rebuild, direct
  sorted() storage arm. ALL SIX rows now >= 1.00x CPython (was
  0.76-0.98 on 48KiB). Gates: fix_sort 42/42, fix_sort2 90/90,
  bughunt_gcfix_slice 13/13 + 4 more suites green.
- Bench hygiene LANDED a65285df: gen_report.py (report.md zones now
  generated from JSON, --check drift mode), fresh quiet-window 64-row
  run (load 1.52 window; cures the 83-row contaminated merge
  artifact), chart+report regenerated, PERF-DISPATCH-QUEUE.md
  corrected per audit verdicts.
- T121 scaling gate PASSED in a genuine quiet window (load 1.52,
  "1 passed in 12.17s") - the >=1.0 gate held across 5 interleaved
  rounds (1.14/1.14/1.13/1.11/1.16x). IMPORTANT NUANCE: the #190
  fence record is RE-CONFIRMED as live - these sit well under the
  1.29-1.39x T121-fix anchor. Not a new regression; nothing tuned;
  the >=1.33x owner-baseline fence (issue #19) remains unmet and is
  tracked on #190.
- Audit-verified closures: P07 int rows ALL PASS (hex a701849e, D&C
  parse 97d2e45e landed earlier; to_bytes BE tail = unmerged
  9955a5d4 on tier1-fp-micro2, hygiene not perf); P08 "tier-1 sort
  routing" queue item MISATTRIBUTED; memchr approved+landed (#67).

## Perf goal remaining after the fleet (see #191 for owner decisions)

- P09 dict x12: fleet leaf COMPLETE with HONEST NO-WIN
  (NEXT-P09-DICT.md, landed 81b89f7f). Sampling + full code-read of the
  getitem chain: per-op cost = 1 uncontended Mutex + guard-safe probe +
  value clone; the epoch-lock-free lever was REJECTED within leaf scope
  (UnsafeCell+seqlock rewrite or RwLock not cheaper; ceiling ~30-60ns
  on a ~320ns row whose bulk is the fenced tier-0 dispatch floor).
  Next mover = tier-1 dispatch (02.05 territory, multi-session).
- P10 json.loads x2 (0.40-0.44x): memchr landed; remaining lever =
  PyDict-shaped nursery (owner decision in #191 item 1 second half).
- P05 sha256 x2: needs #191 item 2 ruling (OpenSSL-class backend,
  option A recommended). md5 = software ceiling (unfixable).
- P01 base64 x8: re-classified PASS per owner ruling 2026-12-04 -
  the pass bar is same-hardware CPython parity; PR #162443 NEON numbers
  (M5-Max) are reference context only (run_bench.py B64_TARGETS emptied).
- FINAL POST-FLEET BENCH (2026-12-03, this file): fresh release build
  of a3c010d8 into a clean CARGO_TARGET_DIR, full run_bench.py under
  CPython 3.14.7 (quiet window, load <= 4.1 throughout), chart + report
  regenerated from the new JSON via gen_chart.py / gen_report.py
  (--check drift gate OK). FINAL COUNTS: 64 rows = 33 PASS / 31 FAIL /
  0 ERROR (was 26 PASS / 38 FAIL pre-fleet). P06 str.join rows: 1MiB
  1.19x PASS (over parity, confirming f07ddd3b's 1.15x), 48KiB 0.83x
  FAIL (residual fused-dispatch floor, unchanged story). P08 sort rows:
  list.sort 48KiB 1.10x, list.sort_1M 1.10x, sorted(list[int]) 1MiB
  1.12x PASS; sorted 48KiB 0.99x and sorted_1M 0.95x FAIL by noise
  margins (<5% under parity). Remaining FAIL families: P09 dict x12
  (documented NO-WIN, #191 item 1), P01 base64 x8 (M5-Max hardware
  bar), P05 sha256/md5 x4 (backend-class ruling #191 item 2), P06
  str.split x2 (0.74x/0.91x), P06 str.join 48KiB (0.83x), P08 sorted
  x2 (0.95-0.99x), P10 json.loads x2 (0.45x/0.51x).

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
