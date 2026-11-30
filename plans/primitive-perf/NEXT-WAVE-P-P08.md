# NEXT — Wave P / P08 measurement leaf (session record, 2026-11-30)

Scope: measurement leaf per NEXT-WAVE-P-BRIEF.md — P08 sort family first, then P06/P10/P09
record-only. NO code, probe, or harness changes (brief §3.3 forbids them here).

## What was run

- Fresh build: `CARGO_TARGET_DIR=$PWD/target-wave-p` release `ap-cli`+`ap-run`,
  3m36s, finished 13:02 MST. Binary sha256
  `7d7453346126a8a0e02957348db32b3710b479afc35741f6a33aed2782d723c7`; mtime newer than
  every `crates/**/*.rs`; `-V` smoke OK; sha re-verified before each gate leg
  (freshness gate per brief §3.0.1 — no stale-binary trap).
- P08: 1 exploratory bytecode leg (load 5.17), 3 gate bytecode legs (load 2.07–3.69,
  all < 4 — quiet window hit ~2 min after first poll; 30-min wait budget unused),
  1 tree0 lineage leg (quiet window). Row rule: pass only if all 3 gate ratios >= 1.0x.
- P06 / P10 / P09: single bytecode gate leg each, record-only (expected FAIL per brief;
  honest-stop rule; fp-integrate-main and nursery levers NOT merged).

## Headline results (bytecode gate legs)

- P08: 0/6 PASS. Medians — sort 48KiB 0.849, sort 1MiB 0.933, sort_1M 0.900,
  sorted 48KiB 0.852, sorted 1MiB 0.921, sorted_1M 0.887.
  **The 2026-11-29 committed 1.008x on list.sort 1MiB did NOT reproduce on b1abbb72**
  (0.905–0.937 across all legs incl. tree0 0.933). Sort family is the closest family
  (0.85–0.93x) but not green; residual is the dispatch floor.
- P06: join 0.535/0.722, split 0.446/0.532 — red as expected pre-merge.
- P10: json.loads 0.487/0.294 — red as expected (registry-insert floor).
- P09: getitem 0.222/0.327/0.326, build 0.184/0.188/0.187 — red as expected.

18-row gate: 0/18 >= 1.0x. Bytecode default flip stays BLOCKED.

## Deliverables

- `tests/bench/primitive/wave-p-capture-20261130.json` (committed capture: all legs,
  binary sha, tier labels, quiet-window loads, 18-row table)
- `plans/antipythony/NEXT-WAVE-P-GATE-TABLE.md` (gh #33 companion gate table + honest gaps)
- Committed as `510f2823` on main.

## Routing (for the orchestrator)

- Sort rows -> tier-seam / dispatch-floor lever (closest to parity).
- join/split -> merge fp-integrate-main first, then re-measure P06.

## POST-MERGE P06 RE-MEASURE (2026-11-30, fp-integrate-main merged)

fp-integrate-main (b977f066: fp-sort-fair c3deeb30 + fp-split-fuse b977f066) is IN main:
landed via a4034109 (merge origin/main lineage) during the bughunt-opens wave; the leaf's
own verification merge (80801b34 on merge-fpint, off the pre-wave base 28f511f6) validated
conflict resolution and byte-exact gates independently. IMPORTANT lineage correction:
**fp-join-fast was ALREADY on main** (merged 9ae6029b on 2026-11-28 from fp-join-fast
0046cada, which is the merge base of the integration branch) — main's committed capture
rows for join already carried the join lever. The branch's only new perf content vs
pre-wave main = fp-sort-fair
(probe fairness only, no runtime change) + fp-split-fuse (split materialization).

Re-measure (fresh release binary sha 69063abc..., APX_TIER=bytecode gate legs, quiet
window load 2.5-3.6, 3-run median + 2 stability legs + tree0 lineage leg; capture:
tests/bench/primitive/wave-p-p06-postmerge-20261130.json):

- str.join 48KiB: 0.552 median (0.552/0.563/0.551) vs main capture 0.535 — noise-band,
  no delta (join lever already on main).
- str.join 1MiB: 0.686 (0.686/0.727/0.621) vs 0.722 — within run-to-run noise.
- str.split 48KiB: 0.474 (0.451/0.474/0.482) vs 0.446 — +0.028 from fp-split-fuse.
- str.split 1MiB: 0.476 (0.473/0.532/0.476) vs 0.532 — 5-leg spread 0.473-0.532 spans
  main's number; no resolvable delta.

Verdict: 0/4 P06 rows flip; all stay under the 0.95 honest-stop line. P06 remains
routed to hot-path-parity (alloc/mint floor, not the dispatch floor). The gh #33
18-row gate stays 0/18. Bytecode default flip stays BLOCKED.

Routing continues:
- json.loads + dict rows -> hot-path-parity/01-nursery + lazy BoundMethod mint.
