# POST-R2C RE-BENCH PLAN (execution-ready, not yet run)

Lane: PERF-R2C-B (fix/perf-r2c-bench). Written 2027-01-02.
Executor: PERF-R2C on landing, or a follow-up leaf. Budget ~45 min quiet-window + ~20 min attribution.

## Reference numbers this run must beat (per the R2C landing report)

| row | pre-campaign | post-R1 | post-R2C (landing) |
|---|---|---|---|
| dict.getitem_32k AOT | 211.7 ns | 122.5 ns | **95.7 ns** |
| dict.get_32k AOT | — | — | **97.2 ns** |
| dict.iter_32k AOT | — | — | **79.5 ns** |
| seam-family floor (unboxed seam ON, DESC=0) | — | — | 138.3 ns (pre-probe point) |
| tree-lane build (Big keys) | — | — | +13-16% mirror cost (PRICED residual, interleaved ON-vs-DESC=0 +25.9%) |

## 0. Preconditions (all mandatory, in order)

1. `df -h /` — BLOCK if Avail < 10G.
2. Quiet window: `uptime` / `os.getloadavg()` load < 4 for 3 consecutive
   polls 60s apart. If the window never opens, run the INTERLEAVED protocol
   (step 5b) instead and label the run ungated — never fake the gate.
3. Binary: build the landing tree's release binary fresh into the landing
   lane's own target dir; confirm the file exists and is newer than the
   last source commit before trusting any row (a stale-missing binary
   writes 64 ERROR rows, not low scores).
4. Env scrub on EVERY leg: `for v in $(env | grep -o '^APX_CE_[A-Za-z0-9_]*'); do unset $v; done`
   (or run everything through `probes/p09_kit/run_p09_kit.sh`, which does
   it plus the fence).
5. Tier mode is decided by ENV, not the harness: decide UP FRONT whether
   this run measures the default tree tier or `APX_TIER=adaptive`, and do
   not mix tier modes inside one artifact. The AOT rows need the
   `antipythony build` lane separately (build log's `[AOT-BUILD]`
   lines prove which bodies went native).

## 1. Fresh full 64-row run (the artifact)

```bash
cd <landing-worktree-root>          # run from ROOT; relative harness path
for v in $(env | grep -o '^APX_CE_[A-Za-z0-9_]*'); do unset $v; done
python3 tests/bench/primitive/run_bench.py \
  --antipythony <release-bin> --python python3.14 \
  --out .scratch/perfr2c-post-bench.json
python3 tests/bench/primitive/gen_report.py \
  --report .scratch/perfr2c-post-bench.json --doc .scratch/perfr2c-post-report.md
python3 tests/bench/primitive/gen_relative_chart.py \
  --report .scratch/perfr2c-post-bench.json --out .scratch/perfr2c-post-chart.html
```

- 64 raw rows; P09's 4 duplicate keys dedupe by LAST occurrence -> 60
  unique (documented bucketing collision, not a bug).
- ALL generators from this ONE JSON; never hand-transcribe tables.
- Before comparing: read `target_gbs`/`target_source` on BOTH the new JSON
  and `tests/bench/primitive/bench_report.json` — a verdict flip across a
  target-policy change is not a perf movement. Judge by absolute GB/s and
  `ratio_vs_cpython`, never the verdict column.

## 2. Row verdicts vs the R2C reference numbers

For each flagged dict row, compute delta vs the landing-report column
above (not vs the committed JSON, which predates the seam). A row is a
WIN only if it moves beyond the run-to-run spread measured this lane:
3 gated runs of ONE release binary spread 26-44% on near-parity rows.
Practical bar: a delta < 10% is noise unless the interleaved attribution
(step 5) confirms direction twice.

## 3. Interleaved attribution for any >5%-flagged row

```bash
for i in $(seq 1 10); do
  # posture A: seam ON (default)
  env -u APX_DICT_SMI_DESC <release-bin> run tests/bench/primitive/probes/p09_dict.py
  # posture B: kill switch OFF (DESC=0)
  APX_DICT_SMI_DESC=0 <release-bin> run tests/bench/primitive/probes/p09_dict.py
done
```

- Grand-median across round-medians per posture; the ON-vs-DESC=0 delta
  per row is the seam's attributed effect on that row.
- EXPECTED pricing to verify: tree-lane dict.build rows carry the +13-16%
  Big-key mirror cost (interleaved ON-vs-DESC=0 up to +25.9%) — that is a
  PRICED residual of the descriptor, not a regression to fix. Confirm the
  measured delta lands inside the priced band; if it exceeds +30%, STOP
  and file it (the pricing assumption broke).
- APX_DICT_SMI_DESC=0 gates the READ face only; mirrors still populate on
  insert. A true descriptor-free build cost needs APX_DICT_SMI_TERMINAL=0
  as well (insert routing) — set BOTH for the build-row attribution.

## 4. Kill-switch verification (behavior-real proof)

```bash
<release-bin> run probes/p09_kit/probe_p09_shapes.py            # seam ON
APX_DICT_SMI_DESC=0 <release-bin> run probes/p09_kit/probe_p09_shapes.py
```
Outputs must be structurally byte-identical (same 12 rows, same labels);
timings differ by the seam's effect. Any structural diff = the kill
switch contract broke = BLOCK the landing.

## 5. Deliverables of this plan

- `.scratch/perfr2c-post-bench.json` + regenerated report/chart (one run's provenance)
- The per-row delta table format (fill in from the JSON):

```
| row | pre-R2C (landing report) | post-R2C measured | delta | spread class |
|---|---|---|---|---|
| dict.getitem_32k (AOT) | 95.7 ns | <fill> | <fill> | gated/noise |
```

- A one-paragraph verdict naming: which rows beat the 138.3 ns
  seam-family floor, whether the tree-lane build residual stayed inside
  its priced band, and any row whose movement is within noise.
