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
- json.loads + dict rows -> hot-path-parity/01-nursery + lazy BoundMethod mint.
