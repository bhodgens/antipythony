# Primitive perf profiling waterfall — 2026-12-10

Source data: /Volumes/tmp/bench-now/bench_report.json (2026-12-10T19:05 UTC
run, origin/main @ 8a7ba4d1 lineage, Mac M2 Ultra, CPython 3.14.7 same host).
Scope: every unique row with ratio_vs_cpython < 1.10, worst first.
Goal per row: >= 1.10x, or a priced, issue-tracked wall where a hardware/
contract limit applies (gh #197 precedent: write the NEON kernel, don't
accept the pure-Rust ceiling — owner ruling stands).

## Rules of the waterfall

- Profile leaves are READ-ONLY analysis: no source commits, no pushes.
  They use the existing release binary (/Volumes/tmp/wt-mainland/target-
  main/release/antipythony, sha-verified) and env-gated instruments.
  Instrumented builds go to the leaf's own target dir, jobs=4.
- Fixers only launch from a profile that NAMED the wall + priced the fix.
- Fixer waves are cargo-heavy: max 1 heavy cargo build lane per host at a
  time (this is the throughput constraint; second host = second lane).
- Perf claims re-measured on THIS host only (same-hardware parity policy;
  cross-hardware rows are reference context, never gates).
- Bench discipline (skill): probe-shape route proof APX_TIER_STATS=1
  execs>0; one-writer bench_report.json; charts via committed generators;
  no fabricated cells; disclose campaign+build+fail-set.
- File-disjoint fixer scoping against the sibling fleet lanes (interp.rs,
  builtins_modules.rs are hot shared files — fixers touching them rebase
  onto fresh main first).

## Wave order (worst first)

W1  P09 dict.getitem (0.082x = 12.2x slower) + dict.get (0.098x)
    - shared machinery (hash+probe); one profile leaf.
    - Attribution checklist: key->hash cost (int vs str keys separately),
      probe-loop count + table layout, Value->C conv per access, GC/barrier
      cost, tier-route proof (does getitem even enter the raw-pull seams
      from walls 1/3/4?), dict build-row store path vs CPython's.
W2  P09 dict.build (0.216x) + dict.iter (0.129x)
    - dispatch WITH W1's fixer once W1 completes (waterfall rule).
W3  P10 json.loads (0.635x/0.807x)
    - scanner vs number-lane split (P06's SWAR scanner precedent suggests
      the number lane; gh #67 left it as a named lever).
W4  P06 str.join (0.720x) then str.replace/split 48KiB (1.076/1.079)
    - join is the gap; replace/split are marginal-parity tune rows.
W5  P05 hashlib sha256 (0.839/0.916) + md5 (0.890/0.931)
    - hypothesis: CPython uses OpenSSL's CPU-sha-extension accel on
      arm64; ours is software round-function. Profile CONFIRMS/REFUTES,
      then the fix is a hardware-instruction kernel (gh #197 pattern —
      owner ruled: write it).
W6  P08 sort: _1M buckets (0.834/0.935) then 48KiB parity rows (1.041/1.052)
    - likely allocation/compare-path; sort is CPython timsort in C.
W7  P03 binascii.hexlify 48KiB (1.089) + P04 zlib.decompress(level=6)
    48KiB (0.992) — last, cheap marginal rows; batch one profile.

## Per-wave protocol

1. PROFILE leaf (~30-60 min): route proof, component attribution,
   CPython side-by-side component timing (perf where available), named
   wall, priced fix (file:line + mechanism + expected row gain).
   Output schema enforced. Files a gh issue with the evidence (owner rule:
   every finding gets an issue).
2. On profile N completion (this parent turn): dispatch BOTH
   - FIXER N (own worktree in /Volumes/tmp, fresh origin/main base,
     env-gated face if needed; gates = row >= target OR honest negative
     + wall issue; full suite battery stdlib_modules 60/60 + values
     53/53 + family differential; bench row re-measured same-host,
     best-of-3 median with all-pass), and
   - PROFILE N+1.
3. Fixer N result -> parent verifies live -> lands per merge discipline
   (or files the honest NOT-NOW). Fixer N+1 may not start until the
   fixer cargo lane frees (single-host) — the PROFILE lane never blocks.

## Throughput math (why a second host helps)

- Profiles: ~7 waves x ~45 min = ~5-6h pipeline (never blocked).
- Fixers: build+test cycle dominates; ~2-4h each on this host, and two
  fixers can't safely run cargo concurrently (jobs=4, load>8 pollutes
  bench timing AND the earlier SIGKILL-under-load hazard).
- Single host: fixer lane serializes behind itself -> total ~2.5-3 days.
- Second host (any recent machine; ideally arm64 macOS so gate builds run
  identically; Linux arm64 acceptable for correctness gates only —
  bench re-measures stay here): fixer waves parallelize W1+W2, W3+W4...
  -> total ~1.5 days. RECOMMEND: make one available.

## Issue tracking

Tracking issue #TBD filed at kickoff (this doc committed alongside).
Each wave's profile adds its own finding/fix issue. All closed only on
re-measured rows or honest wall records.
