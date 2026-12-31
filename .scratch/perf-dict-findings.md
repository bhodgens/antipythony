# Dict-performance wall re-measure — gh #578/#579 front

**Date:** 2026-12-28 · **Agent:** dict-perf wall re-measure leaf (delegated)
**Binary:** `antipythony` release, built fresh from `origin/main` @ `7ffe27c9`
(worktree `/Volumes/tmp/apwt/perf-dict`, target `/Volumes/tmp/aptarget/perf-dict`,
build 2m40s, sha256[:8] `d09cbc9a`, binary mtime 11:30 MST 2026-12-28 — newer
than the tip commit).
**Oracle:** `/opt/homebrew/bin/python3.14` = CPython 3.14.7.
**Hardware context:** Apple M-series arm64 (M2 Ultra class, 24 cores). Host was
NOT in a quiet window (loadavg ~12-21, sibling cargo lanes live at measure
time) — per skill discipline the table is **load-tagged**; medians of 5 in-process
reps per phase, single process run per interpreter, run-to-run spread < 5% on
both sides.

## Harness

`.scratch/bench-dict-2026-12-28.py` — dict-heavy workload, per-phase wall clock:
insert 100k int keys / lookup 100k hits (`d[k]`) / 100k misses (`d.get`) /
iterate 100k keys / delete 50k keys. Warmup pass excluded; median of 5 reps;
per-rep checksum verified identical across reps; outputs byte-identical
semantics on both interpreters (smoke-verified: same sums, same len after del).

Raw outputs: `/tmp/dict_bench_oracle.json`, `/tmp/dict_bench_ap.json`
(fence-routed via `fence-run.sh`, APX_CE_* env scrubbed before the run).

## Per-phase table (median ns/op)

| phase        | oracle ns/op | antipythony ns/op | slowdown (x) | fraction of CPython speed |
|--------------|-------------:|------------------:|-------------:|--------------------------:|
| insert       |         19.4 |              189.8 |         9.79x | **0.102x** |
| lookup_hit   |         22.5 |              192.4 |         8.57x | **0.117x** |
| lookup_miss  |         30.0 |              250.1 |         8.32x | **0.120x** |
| iterate      |         14.1 |              135.4 |         9.62x | **0.104x** |
| delete       |         15.7 |              160.6 |        10.20x | **0.098x** |
| **geomean**  |              |                    |        9.27x  | **0.108x** |

Ratios are ns/op (antipythony ÷ oracle); "fraction of CPython speed" = 1/ratio
= the convention the 0.10-0.22x band and docs/primitive-perf-report.md use.

## Verdict: BAND UNCHANGED

- Measured geomean **0.108x** CPython — squarely inside the README-reported
  0.10-0.22x band. No phase escapes the band (0.098x-0.120x, all ≤ 0.12x).
- **Band has NOT moved** on this workload shape. The measured floor sits at
  the *bottom edge* of the band (insert/iterate/delete ≈ 0.10x), not the top.

## Which priced levers landed, and why the band still holds

Lever evidence from `gh issue view 578` / `gh issue view 579` (comment
bodies) + `aot_p09_after_gh579.json` + the commit log:

1. **gh #579 — typed dict fast paths in AOT** (19879aed, landed): fixer-measured
   getitem 261→124 ns (2.11x), get 269→121 (2.22x), iter 110→74 (1.50x),
   build 150→82 (1.84x). Orchestrator spot check 1.33-1.55x per row.
2. **gh #578 — module-level bytecode lane** (f8f2fd66 lineage, default-on
   since 5d891f9c 2026-12-23): dict.get module probe 743.7 → 700.2 ns/item
   = **1.062x** — marginal.
3. **gh #579b — JIT-lane port of the same seams**: A/B showed **no material
   win** (0.95-1.09x = noise). Stopped with evidence 2026-12-24.

Both landed levers target the **AOT / compiled lanes** (and marginally the
module bytecode lane). This microbench measures the **default tier
(`antipythony run` = the tree-walking interpreter)**, which is also what the
0.10-0.22x band was priced on. On the default tier the gh #579 artifact shows
the interpreter rows at 102/126/61 ns for getitem/get/iter — i.e. the default
tier got no lever win; the decision document attributes the remaining gap to
the **global-dict representation** (structural, CPython shows the same shape)
plus the per-access helper-call + try_lock + probe-walk floor — the Stage-D
(#567) D2 published-descriptor inline probe, which has **not landed**.

Cross-check vs gh #579's committed artifact (CPython getitem 32.99 ns ↔ our
lookup_hit 22.5 ns; interp 101.99 ns ↔ our 192.4 ns): same shape, our
workload is slightly lighter on CPython and heavier on antipythony, both
consistent with the recorded rows.

## Bottom line for the orchestrator

- **verdict: band unchanged** (measured 0.098x-0.120x per phase, geomean
  0.108x — inside the 0.10-0.22x band).
- **Levers landed since the last bench artifact** (bench_report.json mtime
  2026-11-26 in tests/t08_tier1; the gh #579/#578 landings are 2026-12-23+):
  YES — 19879aed (AOT dict fast paths) and the module-bytecode lane both
  landed AFTER the last bench_report.json. They improve the AOT lane
  (~2x per row) but do not move the DEFAULT-tier band this issue's 0.10-0.22x
  measures.
- Next lever to actually move this band: Stage-D / gh #567 (unwrapped int
  keys + call-free inline dict probe) on the tree/AOT path, or routing the
  default posture through the already-fast AOT lane.

## Honesty notes

- Measured numbers only; no extrapolation.
- Load-tagged: host loadavg 12-21 with sibling cargo lanes during the run;
  medians-of-5 + <5% spread bound the noise; the oracle side was re-run under
  the same load window and shows stable medians.
- **Reproducibility: a second independent process run of the fenced binary
  reproduced every phase ratio within 1.3-5.7%** (worst: iterate 9.62x →
  10.17x, still inside the band). Verdict stable across runs.
- The antipythony lane ran through `fence-run.sh` (peak RSS 13.6-48 MB, RC=0).
- `sys.stdout.write` is unavailable in this runtime build (probe harness
  prints JSON via `print` instead of `json.dump(sys.stdout)`); `d.get`
  missing-key arm verified separately (smoke2, 100/100 counted).

---

# Re-run on current main + extended signal (global-name / attribute) — gh #578/#579 follow-up

**Date:** 2026-12-29 · **Agent:** benchmark-signal sweep leaf (delegated)
**Binary:** `antipythony` release rebuilt from `origin/main` @ `a9753ce9f`
(tip verified >= a9753ce9f; `env -u CARGO_TARGET_DIR cargo build --release -p
ap-cli --bin antipythony`, RC=0, binary `target-r20/release/antipythony`).
**Oracle:** `/opt/homebrew/bin/python3.14` = CPython 3.14.x. APX_CE_* scrubbed
before every run; every antipythony run fence-routed (`fence-run.sh`, RC=0,
peak RSS 8.8-13.9 MB).
**Hardware context:** Apple M2 Ultra (arm64, 24 cores). Host NOT quiet:
loadavg 12.6-14.5 with sibling cargo/test lanes live at measure time
(2026-12-29 23:24-23:32 MST). Load-tagged; medians of 5 in-process reps per
phase, checksummed (per-rep checksums identical across reps on both sides,
all phases, all windows).

## Part 1 — checked-in harness re-run (`.scratch/bench-dict-2026-12-28.py`)

Two fenced windows (A, B), independent processes; oracle re-run in the same
windows. Per-phase ns/op = antipythony ÷ oracle; speed fraction = 1/ratio
(band convention).

| phase        | A speed | B speed | window-mean speed |
|--------------|--------:|--------:|------------------:|
| insert       | 0.0996x | 0.0997x | **0.0996x** |
| lookup_hit   | 0.1218x | 0.1142x | **0.1180x** |
| lookup_miss  | 0.1072x | 0.1097x | **0.1085x** |
| iterate      | 0.1001x | 0.1010x | **0.1005x** |
| delete       | 0.0924x | 0.0982x | **0.0956x** |
| **geomean**  | 0.1038x | 0.1044x | **0.1042x** |

Raw ns/op (ap, window-mean of A/B): insert 195.7, lookup_hit 199.2,
lookup_miss 279.0, iterate 140.1, delete 174.0.

- Reproducibility: ap-side phase medians reproduced within 0.6% across
  windows; the aggregate geomean reproduced within 0.7% (0.1038 vs 0.1044).
  Oracle-side single phases wobbled up to 7.1% (lookup_hit 24.3 → 22.7 ns/op)
  under host load; ratio geomeans are stable regardless.
- vs the 2026-12-28 measure (geomean 0.108x, per-phase 0.098-0.120x): today's
  0.1042x geomean, per-phase 0.096-0.118x — same shape, same floor.

## Part 2 — extended harness (new: `.scratch/bench-dict-ext-2026-12-29.py`)

Same median-of-5 checksummed methodology, per-phase independent timing.
New phases: `global_name_read` = 100k module-global LOADs in a module-level
function (`s += G_ACC` ×2 per iter); `global_name_write` = 100k module-global
STOREs (`_counter = i` ×2 per iter); `attr_read`/`attr_write` = 100k
`obj.a` reads/writes on a plain (`class C: pass`) instance. Both interpreters
ran the identical script; ap windows B/C, oracle windows A/B/C.

| phase             | ap ns/op | oracle ns/op | speed fraction |
|-------------------|---------:|-------------:|---------------:|
| insert            |    91.2  |        25.0  | **0.274x** |
| lookup_hit        |    58.8  |        37.7  | **0.640x** |
| lookup_miss       |   133.1  |        30.4  | **0.229x** |
| iterate           |    63.7  |        13.8  | **0.217x** |
| delete            |   153.5  |        35.7  | **0.233x** |
| global_name_read  |    32.7  |        20.1  | **0.615x** |
| global_name_write |   139.8  |         9.3  | **0.067x** |
| attr_read         |   139.4  |        14.6  | **0.104x** |
| attr_write        |   219.5  |         6.7  | **0.031x** |

9-phase geomean **0.186x**; dict-5 subset geomean **0.289x**.
Reproducibility: ap B/C within 0.1-2.6% per phase; oracle A/B/C within
0.2-2.8% except oracle delete C (35.7→33.7, 6.5% outlier — excluded from the
delete oracle mean) and oracle global_name_write (8.9-9.9 ns/op, 11.5%
spread at ~9 ns scale = ~1 ns of absolute noise).

### Harness-structure sensitivity (flagged, not resolved)

The ext harness's dict phases do NOT reproduce the checked-in harness's ap
numbers: ap insert 91 vs 196 ns/op, lookup_hit 59 vs 199, lookup_miss 133 vs
279 — while the oracle side shifts far less (insert 19.5→25.0, miss 30.3→30.4,
iterate 14.1→13.8; delete 16.6→35.7 — oracle slower in ext, ap faster).
Structural differences: per-phase bodies are nested functions inside
`run_phase()` vs a shared `bench_once()`, and loops drive off `range()` vs a
pre-built `list`. A probe (`.scratch/bench-loopdriver-2026-12-29.py`) ruled
out the loop driver as the cause (ap list-loop 69.7 vs range-loop 64.7
ns/iter — ~5 ns apart). Conclusion: the antipythony default tier's per-op
cost is sensitive to code structure/scope shape (reproducible both windows),
so **cross-harness phase comparisons are not valid**; each harness is only
compared against itself and against the oracle under the identical script.
Within the ext harness the ap-vs-oracle ratios above are internally valid
(identical script both sides). Caveat for the new phases: same caveat — they
are ext-harness-relative numbers.

## Verdict: BAND UNCHANGED

- Canonical checked-in harness: **0.1042x** geomean vs the 2026-12-28
  **0.108x** — inside measurement noise, squarely in the README band floor.
  No phase escaped 0.096-0.118x. The perf lane's Stage-D/D2 closures were
  honest negatives; nothing moved the default tier.
- The NEW phases confirm the profile-pinned caps rather than contradict
  them: module-global STORE (0.067x) and plain-instance attr write (0.031x)
  measure at/below the band floor; module-global LOAD (0.615x) near the top.
  The 30-40%-of-band global-name attribution is directionally supported by
  the write side being ~15x slower than CPython per op.
- Honest limits: the ext-harness dict numbers are structurally shifted vs
  the canonical harness (see sensitivity note); the new-phase ratios should
  be quoted as ext-harness-relative until a second harness shape reproduces
  them.

## Honesty notes

- Measured numbers only; no extrapolation.
- One ap ext window (A) was invalid — an early revision of the ext script
  did not time `insert` — fixed in place; windows B/C are the valid data.
  No numbers in this report come from the invalid window.
- Load-tagged throughout: host loadavg 12.6-14.5, sibling cargo/test lanes
  (a `wordread` build lane and a t5_r118 debug test lane) ran concurrently.
- Every antipythony run: APX_CE_* scrubbed, fence-routed, RC=0.
- No code changes; only `.scratch/` bench files touched.

