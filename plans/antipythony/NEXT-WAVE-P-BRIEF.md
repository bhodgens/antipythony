# NEXT — Wave P: the 18-row fast-path exit-gate measurement campaign

**Tracking issue:** gh #33 ("Defer bytecode default flip until the 18 walk-bound
bench rows reach parity"). **Status at brief time:** last full measurement
0/18 rows >= 1.0x (fast-path report, docs/fast-path-report.md, post-shaping
@7de8665). Several landed/unmerged fixes have moved rows since — Wave P
re-measures, then routes remaining rows to lever work.

## 1. The exact 18 rows (issue #33, corrected 2026-11-28)

Gate: EVERY row >= 1.0x CPython 3.14 (`ratio_vs_cpython` in
`tests/bench/primitive/bench_report.json`), simple mean >= 1.5x, all
byte-exactness gates green. Row identities are EXACT — not size labels (all
12 P09 rows bucket to '48KiB' via run_bench.py:131-132; there is no 1MiB
dict row).

| # | row identity | harness | probe fn | pass criterion |
|---|---|---|---|---|
| 1 | `dict.getitem` @6144 elem (49152B) | run_bench.py --only P09 | p09_dict.py `workload_getitem` | ratio_vs_cpython >= 1.0 |
| 2 | `dict.getitem` @32768 elem (262144B) | same | same | same |
| 3 | `dict.getitem_32k` (32000 elem) | same | same | same |
| 4 | `dict.build` @6144 | same | p09 `workload_build` | same |
| 5 | `dict.build` @32768 | same | same | same |
| 6 | `dict.build_32k` | same | same | same |
| 7 | `list.sort` 48KiB (49152B = 6144 int) | --only P08 | p08_sort.py `sort_small` | same |
| 8 | `list.sort` 1MiB (1048576B) | same | p08 `sort_big` | same |
| 9 | `list.sort_1M` (8000000B = 1M int) | same | p08 `sort_big` | same |
| 10 | `sorted(list[int])` 48KiB | same | p08 `sorted_small` | same |
| 11 | `sorted(list[int])` 1MiB | same | p08 `sorted_big` | same |
| 12 | `sorted(list[int])_1M` | same | same | same |
| 13 | `str.join` 48KiB | --only P06 | p06_str.py `str_join` | same |
| 14 | `str.join` 1MiB | same | same | same |
| 15 | `str.split` 48KiB | same | p06 `str_split` | same |
| 16 | `str.split` 1MiB | same | same | same |
| 17 | `json.loads` 48KiB (~71558B bucketed) | --only P10 | p10_json.py loads arm | same |
| 18 | `json.loads` 1MiB (~1.03MB bucketed) | same | same | same |

Note rows 7-9 and 10-12 come from the SAME workload fns at different sizes;
rows 1-3 and 4-6 likewise. P08 probes are now FAIR (NEXT-FP-SORT-FAIR: both
arms copy prebuilt `_SORT_DATA`; the timed random-regen is gone).

## 2. Current state per row (latest committed JSON 2026-11-29T05:05Z,
tree0 lineage on origin/main; fast-path bytecode numbers where measured)

| row group | latest tree0 ratio | moved by (landed) | still-open levers |
|---|---|---|---|
| list.sort x3 | 1.008 (1MiB) / 0.909 / 0.909 | sortcmp homogeneous raw-int/str/float compare arm (methods.rs `sort` + `crate::sortcmp`, LANDED on main); fair probe p08 (LANDED); W7 iter-pull fix | 48KiB + _1M arms at 0.909 — within run noise of parity; residual = dispatch floor |
| sorted() x3 | 0.982 / 0.814 / 0.915 | same compare arm + fair probe | same; 1MiB row is one good run from green |
| str.join x2 | 0.548 / 0.733 (fp-join-fast lineage) — lineage-honest main figure ~0.20x (issue #39 closing comment) | fp-join-fast bulk `Vec<&str>` writer (methods.rs `str_join_writer`) — LANDED but lives on `fp-integrate-main` branch, NOT yet origin/main | merge fp-integrate-main; generic-iterable path unchanged |
| str.split x2 | 0.455 / 0.48 | fp-split-fuse (bulk piece materialization) on `fp-integrate-main`, NOT merged | merge; per-piece Value/Gc alloc floor otherwise |
| json.loads x2 | 0.504 / 0.286 | nothing row-specific since 0/18 | memchr-based span copies + registry nursery/batching (hot-path-parity/01-nursery, PENDING); ~985ns registry insert dominates |
| dict.getitem x3 | 0.061-0.088 | W7 dict work (3106x -> 11-125x), interned name keys (f2dd754), dict view back-pointers (33ed874) | registry-insert nursery/batching (~985ns -> ~50ns), lazy BoundMethod mint (~1.5us), fused d.get arm (66aa77e, on fp-integrate-main only), module-level bytecode dispatch (tier-seam extension, not started) |
| dict.build x3 | 0.124-0.141 | same W7/interning work | same nursery/mint levers |

`dict.get` is NOT a gate row but shares the hot path; its fused tree-tier arm
66aa77e (x0.01 -> x0.06-0.08, issue #39 CLOSED) rides the same merge.

**Likely already green (or one re-run from green):** `list.sort` 1MiB
(1.008 PASS in the committed JSON), `sorted 1MiB` (0.982, borderline),
`list.sort` 48KiB + `sort_1M` (0.909, borderline) — say 1-2 confirmed green,
2-3 borderline. **Need lever work:** all 6 dict rows and both json.loads rows
(8 rows, structurally far from parity: 0.06-0.50x); join/split (4 rows) green
only if fp-integrate-main merges first and delivers its measured 2.7-3.4x.

## 3. Measurement procedure (per row; dispatch-ready)

### 3.0 Preconditions (hard gates before any timing)

1. **Fresh binary, lineage-honest.** Build from a SINGLE commit of
   origin/main PLUS any explicitly named merged branches (record the exact
   SHAs in the report). Fresh `CARGO_TARGET_DIR` (the stale-fingerprint
   gotcha has bitten twice — trunk target dirs go stale after merges):
   ```
   env -u APX_TIER -u APX_TIER_STATS -u APX_TIER_SEAM_OVERRIDE \
     CARGO_BUILD_JOBS=4 CARGO_TARGET_DIR=$PWD/target-wave-p \
     cargo build --release -p ap-cli -p ap-run --bins
   ```
   Verify: binary mtime > every source mtime (`find crates -newer <bin>`),
   record `shasum -a 256`. `-V` smoke test. NO cargo runs while the heavy
   lane sibling holds the lock — schedule the build, then bench.
2. **Quiet-window policy** (docs/test-interpreter-lock-policy.md + T121
   precedent): gate-credibility runs require load < 4; exploratory slices
   tolerate < 10. At brief time the host sat at load 9.5 — wait or schedule.
   ONE heavy lane; bench runs themselves are python subprocesses, cheap.
3. **Env sanitation:** `env -u APX_TIER_STATS -u APX_TIER_SEAM_OVERRIDE -u
   APX_BP_STATS -u APX_OSR_STATS -u APX_CALLDBG` for every leg. Record
   APX_TIER per leg (issue #39 follow-up (a)): the gate is about the
   bytecode default flip, so the **gate leg is `APX_TIER=bytecode`**; a
   tree0 leg is recorded alongside for lineage honesty. Never compare rows
   across tiers or lineages.
4. **Reference:** `/opt/homebrew/bin/python3.14` (3.14.7), same machine,
   interleaved legs (harness already runs both legs per probe).

### 3.1 Per-row command

Full 64-row run (one JSON, all 18 gate rows inside):
```
env -u APX_TIER_STATS -u APX_TIER_SEAM_OVERRIDE -u APX_BP_STATS \
  -u APX_OSR_STATS -u APX_CALLDBG APX_TIER=bytecode \
  python3.14 tests/bench/primitive/run_bench.py \
    --antipythony $PWD/target-wave-p/release/antipythony \
    --python /opt/homebrew/bin/python3.14 \
    --out /tmp/wave-p-bench-bytecode.json
# repeat without APX_TIER for the tree0 leg -> /tmp/wave-p-bench-tree0.json
```
Cheap per-probe slices during lever work: `--only P08` (fastest, ~1 min),
then `--only P06`, `--only P10`, `--only P09` (slowest; 120s/probe timeout).
Three full runs for the closing gate; report median ratio per row; a row
flips green only if ALL THREE runs are >= 1.0x (guards the run-to-run noise
the fast-path report flagged: <10% single-run deltas are not wins).

### 3.2 Ordering — cheapest signal first

1. **Slice A (P08, 6 rows):** cheapest, likely 2-4 immediate flips.
2. **Slice B (P06, 4 rows):** only meaningful if fp-integrate-main merged;
   otherwise record and skip to C.
3. **Slice C (P10, 2 rows):** cheap to measure, but expected FAIL —
   establishes the honest baseline before nursery work.
4. **Slice D (P09, 6 rows):** expected FAIL; measure once for the record,
   then route to hot-path-parity/01-nursery + lazy-mint leaves. Do NOT
   iterate bench-per-fix here; lever leaves carry their own micro-A/B.

### 3.3 Gates + honest-stop rules for the measurement leaf

- Byte-exactness gate set (must stay green for the flip decision):
  `fix_bytecode.py`, `diff_b64.py`, `diff_hex.py`, `fix_int.py`,
  `fix_json.py`, `fix_sort.py`, `fix_random.py`, `fix_sha_zlib.py`,
  `ap-conform values` + `stdlib` in both tiers (see fast-path report §Gates
  for expected counts).
- Simple mean >= 1.5x evaluated on the same closing JSON.
- HONEST STOP: if after Slice A+B a row group is still below 0.95x median,
  stop measuring it — file the row into hot-path-parity with the measured
  number and move on. No probe edits, no run_bench.py edits, no
  bench_report.json doctoring, no target redefinitions inside this leaf.
  Any change to probes/harness is a SEPARATE fairness leaf with its own
  CPython-parity proof (precedent: NEXT-FP-SORT-FAIR).
- The default-tier flip itself is the USER GATE (03-rollout/01) — this leaf
  only produces the measurement record and the row status table.

## 4. Dispatch summary

- **Scope:** measurement + verdict table only. NO perf fixes inside this
  leaf; lever work dispatches separately (01-nursery, lazy BoundMethod
  mint, memchr json spans, fp-integrate-main merge lands BEFORE the closing
  run so join/split/sort rows measure the real trunk).
- **Deliverable:** refreshed bench_report.json (lineage + tier labelled),
  row status table appended to docs/fast-path-report.md, issue #33 comment
  with the 18-row verdict, and either (a) both revisit conditions met ->
  request the flip, or (b) honest gap table naming which rows wait on which
  hot-path-parity leaves.
- **Size:** 1 session if fp-integrate-main is already merged; otherwise
  merge first (separate leaf) and measure after.
