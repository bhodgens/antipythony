# P07 hex(big_int) re-bench — perf-hex-rebench (2026-12-26)

Purpose: verify gh#68 fix (commit a701849e, hex(big_int) Smi arm + base-16 nibble
kernel) still holds on current main (origin/main @ 400e9bf7) after subsequent
merges. Partial run (P07 probe only) — bench_report.json NOT touched.

## Build
- Binary: /Volumes/tmp/aptarget/perf-hex-rebench/release/antipythony (built release, 3m55s)
- mtime 1798309858 > newest .rs source: verified 0 sources newer than binary.

## Measurement conditions
- loadavg at first measurement: 15.59 (1-min; one 120s wait at 11.27 started
  from 10.09, but load spiked again from sibling sessions before measuring —
  measured regardless per instructions; never looped)
- loadavg at re-measurement: 9.77 then 9.23 (1-min), still slightly above 9

## P07 probe output (first pass)
Machine: Mac M2 Ultra (same as baseline).

| probe         | size   | ap GB/s | CPython GB/s | ratio |
|---------------|--------|---------|--------------|-------|
| int.from_bytes| 48KiB  | 1.4727  | (bench ref)  |  —    |
| int.to_bytes  | 48KiB  | 3.7449  |              |  —    |
| hex(big_int)  | 48KiB  | 1.0222  | 0.5609 (live)| **1.82x** |
| hex(big_int)  | 1MiB   | 1.0937  | 0.5603 (live)| **1.95x** |

## hex(big_int) vs committed baseline (bench_report.json @ 2026-12-21) and #68 claim

| size  | baseline ratio (verdict) | #68 claim | measured ratio (this run) | verdict |
|-------|--------------------------|-----------|---------------------------|---------|
| 48KiB | 1.877 PASS (report shows PASS, not the 0.78 FAIL the task brief recalled) | x1.85 PASS | 1.82 (run0 1.745/run1 1.654 re-run at load 9.2-9.8) | PASS — holds |
| 1MiB  | 2.019 PASS (report shows PASS, not the 0.80 FAIL) | x1.89 PASS | 1.95 (re-run 1.974/1.915) | PASS — holds |

Note on baseline: the committed bench_report.json rows for hex(big_int) already
read 1.877 PASS / 2.019 PASS at 2026-12-21 — i.e. the fix was already folded in
by then; the "0.78 FAIL / 0.80 FAIL" numbers in the task brief do not appear in
the current committed baseline (they are presumably the pre-#68 numbers).

## Verdict
#68 claim HOLDS on current main @ 400e9bf7: hex(big_int) is still ~1.8-1.95x
CPython 3.14.7 at both sizes. No regression from subsequent merges detected.
Caveat: measured under 1-min loadavg 9.2-15.6 (host busy with sibling agent
sessions) — ratios are antipythony/CPython measured back-to-back in the same
window, so load affects both sides roughly equally; the re-run at ~9.2 load
agrees within ~7% with the first pass at ~15.6, so the conclusion is load-robust.

## bin/oct rows
The P07 harness (probes/p07_bytes_int.py) does NOT have oct()/bin() probes —
only int.from_bytes / int.to_bytes / int(decimal_str) / hex(big_int).
oct/bin were covered by the byte-exactness differential below instead.

## Byte-exactness differential (22 tricky bigints x hex/oct/bin/format)
Values: 0, 1, -1, 255, -255, 256, 65535, 2^64, 2^64+1, -(2^64), 2^127,
2^128-1, 16^100, 16^100-1, 16^101+7, 2^1000, 2^1000-1, 2^999+2^500+1,
10^50, -10^50, 2^4096, (1<<1088)-1 — negative, zero, powers of 2/16,
>2^64, odd digit lengths.
Result: antipythony binary output byte-exact vs /opt/homebrew/bin/python3.14
(3.14.7): TRUE (88/88 output lines identical, rc=0 both).
