# Wave P — gh #33 gate table, measured 2026-11-30 (companion to NEXT-WAVE-P-BRIEF.md)

Tree: `main` @ `b1abbb72`. Binary: fresh `CARGO_TARGET_DIR=target-wave-p` release build
(sha256 `7d7453346126a8a0e02957348db32b3710b479afc35741f6a33aed2782d723c7`, mtime
2026-11-30 13:02 MST, no `crates/` source newer, `-V` smoke OK, sha re-verified before
every gate leg). Reference: `/opt/homebrew/bin/python3.14` (CPython 3.14.7), same host,
interleaved legs. Gate leg `APX_TIER=bytecode` with the brief's env sanitation; a tree0
leg recorded for P08 lineage honesty. Raw runs: `tests/bench/primitive/wave-p-capture-20261130.json`.

Quiet window: exploratory leg at load 5.17 (< 10 OK); all gate legs at load 2.07–3.69
(< 4); no wait budget consumed — load dropped below 4 within ~2 min of first poll.

## The 18-row verdict (0 / 18 rows >= 1.0x)

| # | row identity | tier | ratio | verdict | note |
|---|---|---|---|---|---|
| 1 | dict.getitem @6144 elem | bytecode | 0.222 | FAIL | registry-insert/mint levers unmerged |
| 2 | dict.getitem @32768 elem | bytecode | 0.327 | FAIL | " |
| 3 | dict.getitem_32k | bytecode | 0.326 | FAIL | " |
| 4 | dict.build @6144 | bytecode | 0.184 | FAIL | " |
| 5 | dict.build @32768 | bytecode | 0.188 | FAIL | " |
| 6 | dict.build_32k | bytecode | 0.187 | FAIL | " |
| 7 | list.sort 48KiB | bytecode | 0.849 | FAIL | median of 3 gate legs (0.849/0.871/0.827) |
| 8 | list.sort 1MiB | bytecode | 0.933 | FAIL | median of 3 (0.905/0.937/0.933) — prior committed 1.008x did NOT reproduce on b1abbb72 |
| 9 | list.sort_1M | bytecode | 0.900 | FAIL | median of 3 (0.897/0.903/0.900) |
| 10 | sorted(list[int]) 48KiB | bytecode | 0.852 | FAIL | median of 3 (0.832/0.862/0.852) |
| 11 | sorted(list[int]) 1MiB | bytecode | 0.921 | FAIL | median of 3 (0.901/0.952/0.921) |
| 12 | sorted(list[int])_1M | bytecode | 0.887 | FAIL | median of 3 (0.856/0.888/0.887) |
| 13 | str.join 48KiB | bytecode | 0.552 | FAIL | post-merge re-measure 2026-11-30, median of 3 gate legs (0.552/0.563/0.551); main capture 0.535 — fp-join-fast was already on main (9ae6029b), delta is noise-band |
| 14 | str.join 1MiB | bytecode | 0.686 | FAIL | post-merge re-measure (0.686/0.727/0.621); main capture 0.722 — within run-to-run noise, no lever delta |
| 15 | str.split 48KiB | bytecode | 0.474 | FAIL | post-merge re-measure (0.451/0.474/0.482); main capture 0.446 — fp-split-fuse +0.028, still alloc/mint-floor bound |
| 16 | str.split 1MiB | bytecode | 0.476 | FAIL | post-merge re-measure (0.473/0.532/0.476); main capture 0.532 — within noise band (5-leg spread 0.473–0.532), no lever delta |
| 17 | json.loads 48KiB | bytecode | 0.487 | FAIL | registry-insert nursery PENDING |
| 18 | json.loads 1MiB | bytecode | 0.294 | FAIL | " |

Row pass rule: a row flips green only if ALL THREE gate runs are >= 1.0x. P08 rows show
the rule applied; P06/P09/P10 measured once for the record per brief §3.2 (expected FAIL,
honest-stop under 0.95x median).

## Honest gaps (rows -> which lever)

- Rows 7–12 (sort family, 0.849–0.933x): closest to parity of any family. The
  2026-11-29 committed 1.008x on list.sort 1MiB did not reproduce on b1abbb72 — treat
  that row as borderline, not green. Residual = dispatch floor (tier-0 walk); route to
  the tier-seam extension lever. No probe/harness edits made (p08 probes stayed FAIR).
- Rows 13–16 (join/split): wait for the fp-integrate-main merge (measured 2.7–3.4x there),
  then re-measure. Do not lever on main.
- Rows 17–18 (json.loads): hot-path-parity/01-nursery (memchr spans + registry batching).
- Rows 1–6 (dict): 01-nursery + lazy BoundMethod mint.

Revisit condition: gate flip to bytecode default stays BLOCKED — 0/18 rows green,
nowhere near the "EVERY row >= 1.0x" gate. This leaf measured and recorded only; all
levers are separate dispatches.
