# NEXT — fp-sort-fair leaf (03-rollout, fair P08 list.sort workload)

Branch `fp-sort-fair` @ `1bee323`, worktree
`/Users/caimlas/.git/worktrees/leaf-fp-sort-fair`. Owned files only:
`tests/bench/primitive/probes/p08_sort.py` and this note. No
`bench_report.json`, harness script, Rust source, other probe, or HANDOFF
doc touched. No default tier flipped.

## What changed (exact audit patch)

The fairness audit found the `list.sort` arms (p08_sort.py:44-45, 52-53)
regenerated random data with `make_data()` **inside the timed region**, while
the `sorted()` arms reused the prebuilt `_SORT_DATA`. Both arms now do equal
work: each copies the precomputed `_SORT_DATA` and sorts the copy.

```diff
 def sort_small():
-    return make_data(_SORT_COUNT, _SORT_SEED).sort()
+    c = _SORT_DATA.copy()
+    c.sort()
+    return c
 ...
 def sort_big():
-    return make_data(1_000_000, 0xC0FFEE).sort()
+    c = _SORT_DATA.copy()
+    c.sort()
+    return c
```

Named-module-level-function shape, row labels, byte sizes, `emit()`'s
warmup + best-of-5 protocol, `_SORT_COUNT`/`_SORT_SEED`/`make_data()`, and
both `sorted_*()` arms are untouched. Pyright flags `_SORT_DATA.copy()` as
`Optional` (it initializes to `None`); `main()` sets it before every `emit`,
so this is a static-typing-only warning, not a runtime issue (both CPython
and antipythony runs exit 0 with all six JSON rows).

### Label/size parity (byte-identical, direct CPython 3.14.7 run)

Original vs patched `(probe, size)` tuples, in row order:

```
[('sorted(list[int])', 49152), ('list.sort', 49152),
 ('sorted(list[int])', 1048576), ('list.sort', 1048576),
 ('sorted(list[int])_1M', 8000000), ('list.sort_1M', 8000000)]
```

6/6 labels and nbytes identical (harness maps 49152 -> 48KiB, 1048576 and
8000000 -> 1MiB size bucket). No schema change.

## Fresh binary

`target-fp-sort-fair/release/antipythony` — `CARGO_BUILD_JOBS=4`, absolute
`CARGO_TARGET_DIR=/Users/caimlas/.git/worktrees/leaf-fp-sort-fair/target-fp-sort-fair`,
single heavy cargo lane, clean build from empty target dir, 2m36s. Build
log start/end `2026-11-28T06:44:06Z` / `06:46:42Z`; HEAD `1bee323` at both
ends. Binary mtime `2026-11-27 23:46:42 -0700` = build end; Mach-O arm64,
46,303,008 bytes, `-V` OK.

## Exercise proof (`APX_TIER_STATS=1`, `APX_TIER=bytecode`)

```
[TIER-STATS] compiles=0 fallbacks=0 execs=0
[BC-STATS] compiles=5 fallbacks=2 execs=39 ic: ghit=15 gfill=9 ahit=0 afill=0 chit=0
```

`execs=39 > 0`: the reshaped named-function bodies genuinely enter bytecode
dispatch; tier-1 off, as expected. (Earlier FP-PROBES leaf measured execs=57
on the pre-patch shape; the difference is the removed `make_data()` call
frames inside the timed regions.)

## P08 rebaseline — before vs after (ratio vs CPython 3.14.7)

Bytecode mode: `APX_TIER=bytecode` SET, `env -u APX_TIER_STATS`, reference
`python3.14` = Python 3.14.7. Before = committed `bench_report.json` at HEAD
(same bytecode protocol). After = median `ratio_vs_cpython` of **5 fresh
consecutive harness runs** (`run_bench.py --only P08`, written to an untracked
scratch dir, NOT the tracked report); the orchestrator merges these rows.

| id | primitive | size (nbytes) | before | after (median of 5) | delta |
|---|---|---|---|---|---|
| P08 | sorted(list[int]) | 48KiB (49152) | 0.867x | 0.827x | -0.040 |
| P08 | list.sort | 48KiB (49152) | 0.141x | 0.844x | +0.703 |
| P08 | sorted(list[int]) | 1MiB (1048576) | 0.938x | 0.931x | -0.007 |
| P08 | list.sort | 1MiB (1048576) | 0.102x | 0.946x | +0.844 |
| P08 | sorted(list[int])_1M | 1MiB (8000000) | 0.803x | 0.792x | -0.011 |
| P08 | list.sort_1M | 1MiB (8000000) | 0.126x | 0.919x | +0.793 |

Per-run raw ratios behind the medians (r1..r5):

```
sorted(list[int])      48KiB: 0.807 0.823 0.827 0.843 0.841
list.sort              48KiB: 0.847 0.842 0.845 0.844 0.829
sorted(list[int])      1MiB:  0.969 0.904 0.931 0.871 0.948
list.sort              1MiB:  0.976 0.995 0.923 0.939 0.946
sorted(list[int])_1M   1MiB:  1.008 0.928 0.750 0.737 0.792
list.sort_1M           1MiB:  0.919 1.011 0.772 0.898 0.923
```

The 1M-element rows are noisier (shared host, anchored by the 1M sort at
~0.28s per side); the two highest individual runs reach 1.008x and 1.011x
but medians are below 1.0x. **No parity claim is made.** The three
`list.sort` rows converge toward the `sorted()` ratios (0.84-0.95x vs
0.79-0.93x), confirming the audit's workload-artifact diagnosis; the
residual gap is the known compare-callback floor, not a measurement win.
Even the 1M `sorted()` row moved only 0.803x -> 0.792x median, consistent
with an unchanged workload there.

## Files created/modified

- Modified: `tests/bench/primitive/probes/p08_sort.py` (exact patch above).
- Created: this note.
- Untracked scratch (not committed): `.tmp-p08-fair/p08_fair_run{1..5}.json`
  (harness output for orchestrator merge / audit).

## Next

Orchestrator merges the six after rows into `bench_report.json` and rechecks
the 18-row parity gate; per this leaf's measurements, 0/6 P08 rows are
reliably >= 1.0x, so the parity clause remains RED. Default tier unchanged.
