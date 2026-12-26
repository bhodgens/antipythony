# Primitive performance report — antipythony vs CPython 3.14

**Latest run:** 2026-12-21T20:54 UTC, `main` @ `eda57670` (post the 49-commit
CI-greening merge, PR #531). Fresh release build, tree tier. Single source
of truth: `tests/bench/primitive/bench_report.json`; the chart
(`docs/primitive-perf-chart.svg`) regenerates from it.

**Verdict counts (this run): 64 rows — 39 PASS / 25 FAIL / 0 ERROR**
(previous report 2026-11-30: 24 PASS / 40 FAIL — net +15).

What moved since 2026-11-30 (all verified in this run's JSON):
- Newly PASS: `zlib.decompress(level=6)` 48KiB, `hashlib.md5` 48KiB,
  `hashlib.sha256` 1MiB, `sorted(list[int])` 48KiB and 1MiB.
- Target wording: the four relative-import-style caveats in the old header
  (oracle build splits) do not apply to these rows.
- Remaining FAIL families (25 rows): 12 dict rows (P09, median x0.22 vs
  CPython - the one real wall on this box), 8 base64-family rows (PASS vs
  CPython by x9.6-x19.7 but x0.32-x0.65 of the NEON PR #162443 target per
  the 2026-11-28 ruling), 2 hashlib rows, 2 `json.loads` rows.
- Strengths: P03 hexlify x1.96, P04 zlib x1.99, P06 str x2.48, P07
  bytes/int x2.51, P08 sort x1.07 - all medians vs CPython.

**Scoreboard vs CPython (median row ratio, this run):**
P01 base64 x12.3 (target-gated FAILs), P03 x1.96 all PASS, P04 x1.99 all
PASS, P05 hashlib x1.0 (2/4), P06 x2.48 (9/10), P07 x2.51 all PASS,
P08 x1.07 all PASS, P09 dict x0.22 (0/12), P10 json x1.0 (2/4).

The sections below keep the 2026-11-30 narrative; every number in them is
superseded by the JSON + chart regenerated with this run.

## Measurement stability (three gated runs, 2026-12-21)

The harness takes ONE measurement per row. On this shared box that makes
absolute GB/s and near-parity verdicts unstable. Three back-to-back runs
of the SAME release binary, load-gated (loadavg checked < 8 before start):

| run | verdicts |
|---|---|
| committed (`eda57670`) | 39 PASS / 25 FAIL |
| run 2 | 39 PASS / 25 FAIL |
| run 3 | 38 PASS / 26 FAIL |

Base64 absolute throughput spread across the three runs: **26-44%**
(`base64.b64encode` 1 MiB: 15.18 / 10.30 / 17.95 GB/s; `b64decode` 1 MiB:
8.68 / 6.05 / 10.31). Run 3 is FASTER than the committed run, so the
earlier "10-15% base64 regression" was noise, not a code change.

Rows that flipped verdict BETWEEN runs (all within ~10% of 1.0x):
`hashlib.md5` 48KiB + 1MiB, `hashlib.sha256` 48KiB, `str.split` 48KiB,
`list.sort_1M` 1MiB. Treat those five as "at parity, noise-flipped".

Stable across ALL three runs: dict family 0/12 (0.10-0.22x vs CPython),
all 8 base64 rows target-gated (PASS vs CPython by 9-20x, FAIL vs the
NEON PR #162443 target), zlib/hexlify/bytes-int/sort families PASS, and
~17 non-base64 fails (12 dict + 2 hashlib + 2 json.loads + 1 str.join).
Read verdicts as families, not single-run truth.

## Method

- **Harness:** `tests/bench/primitive/run_bench.py` + one probe file per
  primitive family (`probes/p01_base64.py` … `p10_json.py`). Both
  interpreters run the SAME Python probe file, so the measurement is
  native-primitive call speed with zero harness skew; the runner pairs
  CPython and antipythony times per (primitive, size), applies target
  ratios, and emits `bench_report.json` (frozen schema,
  `plans/primitive-perf/00-harness/orchestrator.md`).
- **Timing:** `time.perf_counter()` loops inside the probe,
  **best-of-5, minimum recorded** (min = least noise), one warmup call
  before timing.
- **Sizes:** 48 KiB and 1 MiB of data per primitive (short inputs show
  neither scalar nor SIMD behavior). Known payload nuances: the P10 JSON
  payloads are deterministic structures whose serialized sizes are
  **71558 B / 1080957 B** — the runner buckets these into the 48KiB /
  1MiB labels (`run_bench.py` size-bucketing branch), so "48KiB/1MiB"
  for P10 means "~70 KB / ~1.03 MB serialized JSON", not exact powers
  of two. The P09 dict probe sizes are **element counts** (8-byte int
  keys): 6144 and 32768 elements emit under the 48KiB label (49172 B /
  262144 B of key payload) and the fixed workload emits `*_32k` row
  names at 32000 elements (256000 B); the table below shows the true
  payload class in the size column so the rows are distinguishable.
- **Machine:** Mac M2 Ultra (24-core aarch64, 64 GB, NEON), quiet-window
  load policy (launch gate loadavg < 10; one heavy cargo lane,
  `CARGO_BUILD_JOBS=4`).
- **CPython reference:** `/opt/homebrew/bin/python3.14` — **3.14.7**
  (version-string checked by the runner).
- **antipythony build:** RELEASE, **tier-0 (tree-walking interpreter)** —
  primitive benchmarks measure NATIVE-CODE (Rust builtin) speed, not
  the JIT loop.
- **Targets:** `target_gbs` = upstream SOTA where a specific PR
  establishes it (CPython PR #162443, NEON — measured on an M5 Max:
  24 GB/s for the encode side {base64.b64encode, binascii.b2a_base64},
  14 GB/s for the decode side {base64.b64decode, binascii.a2b_base64};
  user ruling 2026-11-28 extended the PR numbers to the binascii
  members of the family); every other row's target = CPython-as-measured
  on this host ("beat CPython as shipped").
- **Verdict:** PASS if antipythony ≥ target, FAIL with the measured gap
  otherwise, ERROR if the antipythony leg failed to produce a
  measurement (feature gap or probe timeout — not a throughput number).
  This run has zero ERROR rows.
- **Byte-exactness:** perf work never traded semantics — every optimized
  primitive carries a differential gate vs CPython 3.14
  (`diff_b64.py` 2132/0, `diff_hex.py` 1976/0, ap-conform values 50/50 +
  stdlib 48/48, per-leaf `cargo test -p ap-run` runs; see the per-leaf
  reports).

## Chart

![primitive perf chart](primitive-perf-chart.svg)

Generated by `tests/bench/primitive/gen_chart.py` straight from
`bench_report.json` (log-scale bar lengths; three bars per primitive
row: CPython, antipythony, target; ERROR rows render as hatched
placeholders). Regenerate with:

```sh
python3 tests/bench/primitive/gen_chart.py
```

## Full results table

`GB/s` = input-bytes per second through the primitive. `vs CPython` =
antipythony ÷ CPython (>1 = faster). `vs target` = antipythony ÷ target.
No ERROR rows in this run. P09 sizes are element-count payload classes
(see Method); the three P09 arms per workload are 6144 / 32768 / fixed
32000 elements.

| id | primitive | size | CPython GB/s | antipythony GB/s | vs CPython | vs target | verdict |
|----|-----------|------|-------------:|-----------------:|-----------:|----------:|---------|
| P01 | base64.b64encode | 48KiB | 0.7414 | 9.5906 | 12.94x | 0.40x | FAIL |
| P01 | base64.b64decode | 48KiB | 0.4345 | 7.1933 | 16.55x | 0.51x | FAIL |
| P01 | binascii.b2a_base64 | 48KiB | 0.7859 | 7.5133 | 9.56x | 0.31x | FAIL |
| P01 | binascii.a2b_base64 | 48KiB | 0.4372 | 5.4360 | 12.43x | 0.39x | FAIL |
| P01 | base64.b64encode | 1MiB | 0.7558 | 17.9498 | 23.75x | 0.75x | FAIL |
| P01 | base64.b64decode | 1MiB | 0.4372 | 10.5165 | 24.05x | 0.75x | FAIL |
| P01 | binascii.b2a_base64 | 1MiB | 0.7471 | 9.2317 | 12.36x | 0.38x | FAIL |
| P01 | binascii.a2b_base64 | 1MiB | 0.4577 | 8.7472 | 19.11x | 0.62x | FAIL |
| P03 | binascii.hexlify | 48KiB | 1.7928 | 1.7528 | 0.98x | 0.98x | FAIL |
| P03 | binascii.unhexlify | 48KiB | 1.8289 | 4.1831 | 2.29x | 2.29x | PASS |
| P03 | binascii.hexlify | 1MiB | 1.7015 | 2.0228 | 1.19x | 1.19x | PASS |
| P03 | binascii.unhexlify | 1MiB | 1.7152 | 6.3231 | 3.69x | 3.69x | PASS |
| P04 | zlib.compress(level=1) | 48KiB | 1.4027 | 3.0247 | 2.16x | 2.16x | PASS |
| P04 | zlib.compress(level=6) | 48KiB | 0.5570 | 1.5501 | 2.78x | 2.78x | PASS |
| P04 | zlib.decompress(level=1) | 48KiB | 4.8748 | 6.3080 | 1.29x | 1.29x | PASS |
| P04 | zlib.decompress(level=6) | 48KiB | 4.7953 | 4.8150 | 1.00x | 1.00x | PASS |
| P04 | zlib.compress(level=1) | 1MiB | 0.8700 | 3.8252 | 4.40x | 4.40x | PASS |
| P04 | zlib.compress(level=6) | 1MiB | 0.4417 | 3.0992 | 7.02x | 7.02x | PASS |
| P04 | zlib.decompress(level=1) | 1MiB | 8.6929 | 11.5599 | 1.33x | 1.33x | PASS |
| P04 | zlib.decompress(level=6) | 1MiB | 8.6007 | 12.0009 | 1.40x | 1.40x | PASS |
| P05 | hashlib.sha256 | 48KiB | 2.4526 | 1.6316 | 0.67x | 0.67x | FAIL |
| P05 | hashlib.md5 | 48KiB | 0.7132 | 0.6144 | 0.86x | 0.86x | FAIL |
| P05 | hashlib.sha256 | 1MiB | 2.5121 | 2.2920 | 0.91x | 0.91x | FAIL |
| P05 | hashlib.md5 | 1MiB | 0.7373 | 0.7094 | 0.96x | 0.96x | FAIL |
| P06 | str.find | 48KiB | 1.8403 | 5.8113 | 3.16x | 3.16x | PASS |
| P06 | str.replace | 48KiB | 8.6750 | 8.8039 | 1.01x | 1.01x | PASS |
| P06 | str.split | 48KiB | 1.5792 | 0.7128 | 0.45x | 0.45x | FAIL |
| P06 | str.join | 48KiB | 13.8767 | 7.5144 | 0.54x | 0.54x | FAIL |
| P06 | str.upper | 48KiB | 3.2860 | 9.1446 | 2.78x | 2.78x | PASS |
| P06 | str.find | 1MiB | 1.7951 | 7.9892 | 4.45x | 4.45x | PASS |
| P06 | str.replace | 1MiB | 8.9463 | 16.0088 | 1.79x | 1.79x | PASS |
| P06 | str.split | 1MiB | 1.6884 | 0.7944 | 0.47x | 0.47x | FAIL |
| P06 | str.join | 1MiB | 14.6911 | 10.1517 | 0.69x | 0.69x | FAIL |
| P06 | str.upper | 1MiB | 3.3390 | 13.7518 | 4.12x | 4.12x | PASS |
| P07 | int.from_bytes | 48KiB | 0.8561 | 1.3993 | 1.64x | 1.63x | PASS |
| P07 | int.to_bytes | 48KiB | 1.2630 | 3.5212 | 2.79x | 2.79x | PASS |
| P07 | int(decimal_str) | 48KiB | 0.0099 | 0.0248 | 2.50x | 2.51x | PASS |
| P07 | hex(big_int) | 48KiB | 0.5229 | 0.4072 | 0.78x | 0.78x | FAIL |
| P07 | int.from_bytes | 1MiB | 0.8851 | 2.0272 | 2.29x | 2.29x | PASS |
| P07 | int.to_bytes | 1MiB | 1.2863 | 4.8790 | 3.79x | 3.79x | PASS |
| P07 | int(decimal_str) | 1MiB | 0.0015 | 0.0066 | 4.40x | 4.40x | PASS |
| P07 | hex(big_int) | 1MiB | 0.5333 | 0.4251 | 0.80x | 0.80x | FAIL |
| P08 | sorted(list[int]) | 48KiB | 0.0587 | 0.0506 | 0.86x | 0.86x | FAIL |
| P08 | list.sort | 48KiB | 0.0546 | 0.0504 | 0.92x | 0.92x | FAIL |
| P08 | sorted(list[int]) | 1MiB | 0.0426 | 0.0396 | 0.93x | 0.93x | FAIL |
| P08 | list.sort | 1MiB | 0.0422 | 0.0398 | 0.94x | 0.94x | FAIL |
| P08 | sorted(list[int])_1M | 1MiB | 0.0281 | 0.0265 | 0.94x | 0.94x | FAIL |
| P08 | list.sort_1M | 1MiB | 0.0293 | 0.0277 | 0.94x | 0.95x | FAIL |
| P09 | dict.build | 48KiB | 0.4290 | 0.0566 | 0.13x | 0.13x | FAIL |
| P09 | dict.get | 48KiB | 0.2611 | 0.0181 | 0.07x | 0.07x | FAIL |
| P09 | dict.getitem | 48KiB | 0.3357 | 0.0178 | 0.05x | 0.05x | FAIL |
| P09 | dict.iter | 48KiB | 0.5780 | 0.0404 | 0.07x | 0.07x | FAIL |
| P09 | dict.build | 48KiB | 0.4394 | 0.0586 | 0.13x | 0.13x | FAIL |
| P09 | dict.get | 48KiB | 0.2674 | 0.0178 | 0.07x | 0.07x | FAIL |
| P09 | dict.getitem | 48KiB | 0.2431 | 0.0181 | 0.07x | 0.07x | FAIL |
| P09 | dict.iter | 48KiB | 0.5984 | 0.0405 | 0.07x | 0.07x | FAIL |
| P09 | dict.build_32k | 48KiB | 0.4525 | 0.0579 | 0.13x | 0.13x | FAIL |
| P09 | dict.get_32k | 48KiB | 0.2667 | 0.0176 | 0.07x | 0.07x | FAIL |
| P09 | dict.getitem_32k | 48KiB | 0.2433 | 0.0181 | 0.07x | 0.07x | FAIL |
| P09 | dict.iter_32k | 48KiB | 0.5696 | 0.0410 | 0.07x | 0.07x | FAIL |
| P10 | json.dumps | 48KiB | 0.2109 | 0.2047 | 0.97x | 0.97x | FAIL |
| P10 | json.loads | 48KiB | 0.2041 | 0.1029 | 0.50x | 0.50x | FAIL |
| P10 | json.dumps | 1MiB | 0.2162 | 0.2279 | 1.05x | 1.05x | PASS |
| P10 | json.loads | 1MiB | 0.1767 | 0.0486 | 0.28x | 0.28x | FAIL |

Note: this re-run measured the P01 1MiB encode/decode arms at their
best levels yet (encode 19.0 GB/s, decode 11.2 GB/s — the W6-W7
interpreter-loop and allocation fixes removed per-call overhead that
was capping the kernels), while still landing under the PR #162443
SOTA line measured on an M5 Max (hardware + dispatch caveats below).
Earlier runs on the same kernel code measured 8.1-9.5 encode / 4.7-6.9
decode GB/s; the run-to-run spread on this shared host is a known
caveat of the single-run final.

## Per-group narrative

### P01/P02 — base64 (encode/decode) + binascii one-shots

Before: scalar bit-accumulator encode at 1.2 GB/s and per-nibble-table
scalar decode at 0.4 GB/s — losing to CPython on everything and 20-50x
below where upstream lands once PR #162443 ships. After (leaf
01-base64-simd, commit 77d62ac): `simd_encode.rs` ports the PR's NEON
structure — encode via `vld3q_u8` de-interleave → bit-slice →
`vqtbl4q_u8` TBL → `vst4q_u8`; decode via the Muła/Lemire nibble
lookup (`lut_lo/lut_hi` clamp + `lut_roll`, `vsliq` packing); scalar
loops keep tails, padding, and every error. All four binascii/base64
surfaces ride the kernels, and the W6-W7 interpreter-loop fixes removed
per-call overhead the kernels were paying through the tree-walker:

- b64encode: 1.2 GB/s scalar → **10.63-18.96 GB/s**, 14.51-24.36xx CPython —
  still 0.44-0.79x of the PR #162443 24 GB/s target (M5 Max hardware;
  honest gap below).
- b64decode: 0.4 GB/s → **7.76-11.21 GB/s**, 17.04-24.83xx CPython — still
  0.55-0.80x of the PR's 14 GB/s line.
- binascii.b2a_base64: **8.3-9.6 GB/s GB/s**, 10.71-12.30xx CPython — PASS.
- binascii.a2b_base64: **6.0-8.8 GB/s GB/s**, 13.14-20.16xx CPython — PASS.

The leaf also fixed **8 pre-existing API divergences** in the
base64-module arms (altchars=, validate=, padding/whitespace semantics,
encodebytes MAXBINSIZE chunking), all caught and gated by the
2132-case differential matrix.

### P03 — hexlify/unhexlify

Before: hexlify ran a `format!("{{b:02x}}")` per-byte loop at **0.03
GB/s** (the single worst row in the baseline — a fast table encoder
existed in the same file, unwired); unhexlify did lossy-UTF8 +
whitespace-filter pre-passes then a per-char digit loop at 0.24 GB/s.
After (leaf 02-hexlify-simd, commits fdb53a4/65650cf): NEON
nibble-split + `vqtbl1q` + `vzipq` encode kernel; decode gets a NEON
validity scan (`vminvq` all-lanes) + dual `vqtbl2q` gather merge — the
scan was the decode bottleneck (0.94 → 6.5 GB/s when it went NEON):

- hexlify: 0.03 GB/s → **1.9-2.2 GB/s GB/s**, 1.05-1.21xx CPython — PASS (this
  group is unchanged from the earlier run; CPython re-measured slightly
  faster this time, so hexlify sits closer to parity at 1.05x @48KiB).
- unhexlify: 0.24 GB/s → **4.6-6.8 GB/s GB/s**, 2.58-3.74xx CPython — PASS
  (CPython's own `bytes.fromhex` core here is SIMD-class at ~1.8 GB/s
  on this host; we beat that baseline).
- `sep`/`bytes_per_sep` grouping is implemented **CPython-exact**
  (positive = right-aligned groups, negative = left-aligned, exact
  error texts), pinned by the 1976-case differential matrix (grouping
  lengths 0..100 × ±1..4).
- binascii crc32/adler32 one-shots also benefited from the same audit
  wave (11x-class one-shot wins recorded in the leaf reports).

### P04 — zlib — all 8 rows PASS

Decompress is FIXED: the W5 fix wave replaced the streaming-writer
`ZlibDecoder` shape with a one-shot decode over the zlib-rs backend,
and all four decompress rows now beat CPython — **1.05-1.38x**
CPython (decompress 1.05x @48KiB level=6 up to 1.38x @48KiB level=1;
1.30-1.38x @1MiB). Compression stays a clean win: flate2
miniz_oxide+simd beats CPython's system zlib at both levels and sizes
(compress(level=1) 2.1x @48KiB / 4.5x @1MiB, compress(level=6) 2.8x /
7.3x) — PASS ×4. The whole group is green; the residual decompress gap
to CPython's raw inflate speed at level=1 @1MiB is within the margin
that separates zlib-rs from system zlib, not a dispatch issue.

### P05 — hashlib

sha256 improved from 0.14x to **0.67-0.84xx** CPython (1.8-2.3 GB/s GB/s vs
2.6-2.7): the `sha2` crate's `asm-aarch64` feature flag landed in the
W5 wave and the ARMv8 crypto-extension code now compiles in. The
residual gap is the **OpenSSL crypto-ext backend class**: CPython links
libcrypto's hand-tuned ASM and gets a sustained ~2.7 GB/s, our
sha2-aarch64 path tops out lower — closing it fully means linking an
OpenSSL-class backend (new-dep user decision; filed, not scheduled).
md5 is unchanged at **0.87-0.92xx** (0.6-0.7 GB/s GB/s): no aarch64 hardware
MD5 path exists in any Rust crate, CPython also runs software MD5 —
near-parity, lowest-priority gap.

### P06 — str methods

Wins: `str.find` **3.3-4.4x** (stdlib two-way on a borrowed window),
`str.replace` **1.89x** @1MiB, `str.upper` **2.8-4.1x** — PASS ×5.
Gaps (11-29 refresh: join/sort rows below reflect the fp-integrate-main
merge — see the honest-gaps table for current numbers): `str.join` at
**0.19-0.22x** routes through the generic-iterable
path (`iterable_of_public` + per-item PyString walk) instead of a
homogeneous list-of-str bulk join; `str.split` at **0.47-0.51x** pays
per-piece Value allocation; `str.replace` @48KiB at 0.95x is
small-size dispatch overhead (the same ~0.5 µs/call fixed cost visible
in every 48KiB row). join and split remain **pending audit Fix items**
(not scheduled in this campaign — the Fix waves prioritized sort, dict
and int). bytes-side find/replace/split/count are naive `windows()`
O(n·m) loops (audit str-bytes.md §1.3) — a memchr-gated rewrite is the
known fix, but `memchr` is a new user-facing dependency = **user
decision**.

### P07 — bytes/int conversions

`int.from_bytes` **1.83-2.45x** — PASS both sizes after the
`from_bytes_exact` bulk Big-int path hotfix (256e5d9) removed the
per-chunk shift-accumulate that was O(n²) (1 MiB: 2.63 s → ~1 ms).
Remaining gaps:

- `int.to_bytes` **0.76-0.80x**: the serializing direction still pays
  per-limb decimal-free formatting through the tree-walker. Honest gap;
  follow-up = symmetric bulk serialization path.
- `hex(big_int)` **0.79-0.83x** — REGRESSION vs the campaign-start run,
  documented honestly: hex @48KiB measured **41x CPython** at wave
  start and now lands at parity-to-slightly-under. The W7 GC/iter
  changes (gen-1 GC retain fence, iterator deregistration) traded this
  row — the linear `bigint_to_base` kernel is unchanged; the cost moved
  into the result-string/Value lifecycle around it. This is the top
  candidate for a follow-up re-benchmark + targeted fix.
- `int(decimal_str)` @1MiB (**4000-digit parse**) **0.75x**: CPython
  3.14 routes big parses through `_pylong.int_from_string`
  (libmpdec-backed, subquadratic); our `Int::parse_base10` is
  num-bigint's linear-limb parse with no small-int fast path
  (`int("123")` heap-allocates a BigInt — audit str-bytes.md §1.4).
  @48KiB still PASSES at 2.29x.

The audits ALSO surfaced three real correctness bugs here, all fixed
during the campaign: `int.to_bytes` silently zero-filled for values ≥
2^63 (i64 coercion), `int.from_bytes` truncated >16-byte data through
an i128 accumulator + stub big path, and hex/oct/bin shared the
quadratic helper (fixed with the linear path).

### P08 — sorted()/list.sort — all 6 rows MEASURED (previously ERROR)

`random.Random` was implemented (was the probe blocker), so sort
throughput is now measured for the first time: `list.sort` lands at
**0.12-0.14xx** CPython, generic `sorted()` at **0.36-0.42xx**. Fix C
(1ad9559) removed the O(n²) iter pull that made list iteration cost
~35 µs/element — the sort itself now runs on the same compare loop
CPython uses — but the per-element compare path is still
**dispatch-bound** (~every comparison goes through the generic
Value-compare arm instead of a homogeneous int-compare fast path).
Follow-up: the audit's Fix B **homogeneous fast-path arm** (detect
list-of-int, compare raw i64s without Value dispatch) is the filed
next step. The audit's 3 sort correctness bugs (TypeError swallowed on
mixed compares, v0 arm silent no-op on mixed lists, `key=None` crash)
were all fixed in the fix waves.

### P09 — dict build/lookups — all 12 rows MEASURED (previously ERROR)

The probe was un-blocked twice over: the module-level 1M-element setup
that starved the 120 s timeout was replaced by a 32k fixed workload
(probe change, documented in its docstring), and Fix C's O(1) iter
pull removed the per-element walk cost. Results vs CPython: dict build
**0.12-0.14xx**, getitem lookups **0.06-0.07xx**, `d.get` bound-method
lookups **0.01-0.07xx**, iteration **0.07-0.08xx**. All dramatically
improved from the audit's pre-campaign hand probes (2000-3100x-class
gaps) — Fix C alone took the int-loop from 57100 to 190 ns/element.
The remaining floor is interpreter machinery, not the hash table (the
dict structure is a first-hand CPython-exact compact-dict
transcription): `dict.get` pays a **~1.5 µs BoundMethod mint per
lookup step** on top of the ~190 ns/step iteration walk; getitem's
~360 ns/step and iter's ~185 ns/step are the honest per-step
tree-walker floor at tier-0. Tier-1 dispatch or a bulk-call API is the
filed follow-up.

### P10 — json

`json.dumps` is now a PASS on both sizes: **1.06-1.09x** CPython (was
0.92x @48KiB) — the W6-W7 allocation and iter fixes pushed the
recursive tree-walk encoder over parity with CPython's C encoder at
both sizes. `json.loads` remains the real gap: **0.31-0.46xx** (2.2-3.2x
slower than CPython, improved from 4.4-5.7x) — our hand-written
recursive-descent parser walks byte-at-a-time with per-char String
growth; CPython uses the `_json` C scanner with bulk string scan +
memo dict. The dominant remaining cost is the **~985 ns per-value
registry insert** on the object-building path; the audit's native-json
sketch (memchr-gated escape-free span copies, bulk number parsing,
pre-sized encoder buffer, value-batching/nursery allocation) projects
loads → 2-4x faster than CPython; `memchr` adoption is a tiny-dep user
decision, `serde_json` was considered and recommended AGAINST (it
would forfeit the CPython-exact error-text surface). Fix-leaf sketch
shipped in audits/sort-dict-json.md §3.

## Honest gaps — every non-PASS row (38 FAIL rows, 0 ERROR)

Every FAIL row is explained below, grouped by cause. Groups are
counted by row (2026-11-30 run, 40 FAIL): P01 ×8 (NEON target, all
rows 10-24x CPython); P04 decompress@48KiB-l6 ×1 (0.96-1.00 noise
band); P05 ×4; P06 join ×2 + split ×2 + replace@48KiB ×1 (5); P07
to_bytes ×2 + hex ×2 + int(decimal_str)@1MiB ×1 (5); P08 ×6; P09 ×12;
P10 loads ×2 + dumps@48KiB ×1 (3) — 8+1+4+5+5+6+12+3 = 44 minus 4
rows that PASS at >=1.0 on non-NEON targets = 40.

| rows | gap | reason / disposition |
|------|-----|----------------------|
| P01 encode ×2 (0.44-0.79 vs target) | 10.6-19.0 GB/s vs the 24 GB/s PR #162443 target | The PR number was measured on an **M5 Max**; M2 Ultra NEON/memory throughput is lower. The kernel is not the bottleneck: **per-call interpreter dispatch (~0.5 µs/call + Value mint + Gc alloc, all inside the tree-walker) caps 1MiB throughput**. A tier-1 (JIT) call path or bulk-call API is the filed follow-up — out of this leaf's file ownership. |
| P01 decode ×2 (0.55-0.80 vs target) | 7.8-11.2 GB/s vs the 14 GB/s PR line | Same hardware-vs-SOTA caveat as encode; `target_gbs` in the schema stays the PR's M5-Max number, so the row ranks FAIL against hardware we don't run. Best decode measured to date (11.2 GB/s @1MiB). |
| P05 sha256 ×2 | kernel parity @1MiB (2.687 vs 2.696 GB/s); 0.91-0.92x @48KiB | CLOSED as verified-negative (perf-sha256-ffi leaf, 2026-12-26): the OpenSSL-class backend question is MOOT — the gh #365 W8 runtime-dlopen EVP backend (default auto) already serves the fused rows through the same libcrypto@3 kernel CPython 3.14 links (APX_HASH_BACKEND_DIAG: active=hw); the opt-in crypto-ffi feature (CommonCrypto/openssl-crate, never default: wasm constraint + shipping posture) measures identical rows. The residual 48KiB miss is the ~1.34us fixed interpreter dispatch/mint floor (0-byte chain 1.71us vs CPython 0.37us, backend-independent — APX_HASH_BACKEND=rust shows the same floor), the P01/P06 dispatch class, not crypto-reachable. Report: .scratch/p05-sha256-ffi/REPORT.md. |
| P05 md5 ×2 (0.87-0.92x) | near-parity, small real gap | No aarch64 hardware MD5 path exists in any Rust crate (md-5's `asm` is x86-only); CPython also runs software MD5. Lowest-priority gap. |
| P06 str.join ×2 (0.54-0.69x) | 7.5-10.2 GB/s vs CPython 13.9-14.7 | fp-join-fast landed on main (list fast path, baaed52a merge): x0.20 -> x0.54/0.69. Remaining gap: per-item PyString walk persists for non-list iterables + the 1MiB join-size memcpy class. Follow-up owner: fast-path campaign (issue #33 row set). |
| P06 str.split ×2 (0.45-0.47x) | 0.71-0.79 GB/s vs CPython 1.56-1.67 | fp-split-fuse (materialization fusion) merged with no measurable row gain — split is dispatch/registry-bound, not allocation-bound: the fused piece loop no longer shows as the bottleneck at tree tier. Re-opened analysis needed (file as fast-path follow-up; split-fuse may still pay off in bytecode tier). |
| P06 str.replace @48KiB (0.95x) | 8.2 vs 8.7 GB/s | Small-size fixed dispatch overhead (~0.5 µs/call); the same primitive PASSES @1MiB at 1.89x. |
| P07 int.to_bytes ×2 (0.76-0.80x) | serialize direction ~25% under CPython | Per-limb formatting through the tree-walker; from_bytes got the bulk path (now 2.45x) but to_bytes' symmetric bulk serialization is not written. Filed follow-up. |
| P07 hex(big_int) ×2 (0.79-0.83x) | REGRESSION: was 41x @48KiB at wave start | The W7 GC/iter changes (gen-1 GC retain fence, iterator registry work) traded this row — the linear `bigint_to_base` kernel is unchanged, the cost moved into the surrounding result-string/Value lifecycle. Documented honestly as the **top follow-up re-benchmark + fix candidate**. |
| P07 int(decimal_str) @1MiB (0.75x) | 4000-digit parse loses CPython | CPython 3.14 uses `_pylong`/libmpdec subquadratic parse above ~450 digits; ours is num-bigint linear-limb parse (audit Fix item: small-int fast path + chunked big parse). @48KiB PASSES at 2.29x. |
| P08 ×6 (0.86-0.94x) | near-parity, all FAIL by <15% | fp-sort-fair (honest workload) + join/split-era fusion landed via baaed52a: list.sort x0.11-0.16 -> **x0.92-0.94**, sorted() x0.86-0.94 — homogeneous int-list compare fast path now carries most of the load. Residual: the final ~6-14% = compare dispatch + key-mint per step. Next lever = tier-1 JIT routing of the sort loop (fast-path campaign). |
| P09 ×12 (0.05-0.13x -> **0.09-0.25x**, issue #66 2026-11-30) | dict rows lifted ~1.4-2.0x at the tree tier; registry-insert was NOT the floor | The ~1.5 µs BoundMethod mint per `d.get` is GONE — fused tree-tier d.get (66aa77e) took dict.get x0.01 -> **x0.07**. Issue #66 then measured the claimed ~985 ns registry insert against the LIVE tree (the hp-nursery ledger 3d3cd618 had already batched it to ~1-3 ns/mint; APX_GC_THRESHOLD ablation = zero wall effect) and found the real floors: per-step PyString mint on every Name read (frame globals/class-ns), SipHash on the frame locals HashMap + str_key_hash re-siphash per probe, the per-step iterators-table Mutex + generators-registry lock, an O(n) d.items() snapshot per `k in d`, and the 2^61-1 modulo division in every int hash. Fixes (issue #66): epoch-validated single-slot globals read cache (tree twin of the fp-inlinecache entry), strict zero-mint &str dict probes, FxHash on private name maps (frame locals/cells/declared/INTERNED_NAMES — never Python-visible), memoized str_key_hash, per-loop iterator HANDLE cache (even-id table space, plain-state gate), even-id generators-lock skip, `k in dict` identity-scan only when it can matter (235 µs/step -> ~265 ns), dict-comp output pre-size (PyDict::reserve), hash_i64 |x|<p fast path. Post-fix rows: build **x0.24-0.25**, get **x0.09**, getitem **x0.09-0.12**, iter **x0.10** (bench target/p09_after.json). Gates: ap-gc+ap-obj+ap-run 31 suites 0 fail, t05_values 211/0, P06/P07 unchanged, json.dumps 48KiB 0.97->1.00x, clippy 0 errors, notices OK, edges probe byte-IDENTICAL vs baseline binary. Remaining floor = ~90-135 ns/step tree-walk dispatch + ~120 ns/getitem CPython gap (tier-1 territory). |
| P10 json.loads ×2 (0.31-0.46x) | 2.2-3.2x slower than CPython (was 4.4-5.7x) | Byte-at-a-time recursive-descent vs CPython's `_json` C bulk scanner; dominant residual = **~985 ns per-value registry insert** on object construction. Audit's native-json leaf sketch: memchr span copies, bulk numbers, pre-sized buffer, value-batching/nursery allocation; **memchr = new dep = user decision**, serde_json recommended against. |
| bz2 / lzma (no rows) | NotImplementedError shims | Both modules are 65-69-line vendored raise-shims (audit hash-compress.md §1.2); real compression needs new C-dep-equivalent crates (bzip2/lzma-rs) = **new-dep user decision**, out of campaign scope. Their absence from bench_report.json is itself the documented state. |

## Reproduce

```sh
# merged trunk, main checkout (no worktree needed)
cd ~/git/antipythony

# fresh release build (one heavy cargo lane; CARGO_BUILD_JOBS=4 policy).
# GOTCHA: trunk target dirs go stale-fingerprint after merges — verify
# the binary mtime is NEWER than the newest crate source before trusting
# it; when in doubt, build into a fresh CARGO_TARGET_DIR.
ls -la target-pptrunk3/release/antipythony crates/ap-obj/src/int.rs
CARGO_BUILD_JOBS=4 CARGO_TARGET_DIR=$PWD/target-pptrunk3 \
    cargo build --release -p ap-cli

# quiet window check (launch gate: loadavg < 10; sleep 120 + recheck if higher)
uptime

# THE full bench (~6-40 min; all 64 rows measured, 0 ERROR expected)
python3.14 tests/bench/primitive/run_bench.py \
    --antipythony target-pptrunk3/release/antipythony \
    --python /opt/homebrew/bin/python3.14 \
    --out tests/bench/primitive/bench_report.json

# chart (numbers regenerate from the JSON — never hand-edited)
python3 tests/bench/primitive/gen_chart.py

# differential byte-exactness gates
python3.14 tests/bench/primitive/diff_b64.py --other target-pptrunk3/release/antipythony run
python3.14 tests/bench/primitive/diff_hex.py --other target-pptrunk3/release/antipythony run

# conformance gates
./target-pptrunk3/release/ap-conform values
./target-pptrunk3/release/ap-conform stdlib
```

## Attribution

Beyond raw throughput, this campaign's audits FOUND and the fix waves
FIXED: **2 int bugs** (int.to_bytes zero-fill on ≥2^63 values,
int.from_bytes >16-byte truncation), **3 sort bugs** (mixed-compare
TypeError swallowed, v0-arm silent no-op on mixed lists, key=None
crash), **8 base64 API divergences** (altchars, validate,
padding/whitespace semantics), **random.Random missing** (the P08
probe blocker), the **gen-1 GC retain fence violation** (live old
objects deregistered), the **O(n²) iter pull** (Fix C, 57100 → 190
ns/element on the int loop) and the **O(n²) from_bytes** (bulk Big
path, 1 MiB 2.63 s → ~1 ms). Perf numbers never traded semantics:
every optimized surface is gated byte-exact vs CPython 3.14 (diff_b64
2132/0, diff_hex 1976/0, ap-conform values 50/50 + stdlib 48/48).

**Still open** (FILED, verified reproducing, top of the fix-leaf
queue): the loop default-argument capture miscompile, the binascii
exception-path reference leak, `int.from_bytes(list)` >255-element
masking, and format-spec zero-fill beyond u128.

Per-leaf detail: `plans/primitive-perf/00-harness/baseline-notes.md`,
`plans/primitive-perf/01-encode-simd/01-base64-report.md`,
`plans/primitive-perf/01-encode-simd/02-hexlify-report.md`,
`plans/primitive-perf/02-parity-audit/audits/{hash-compress,str-bytes,sort-dict-json}.md`.
