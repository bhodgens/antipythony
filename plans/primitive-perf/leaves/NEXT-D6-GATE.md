# NEXT-D6-GATE — integration gate + consolidated bench capture (P09 D6)

Session: 2026-12-06, branch `plan/d6-gate` @ 69808051 (D1 dict-cursor +
D2/D3 smi terminal + D4 build-region all landed on origin/main tip).
EXECUTION + DOCS leaf: zero product source edits (verified by commit
contents below). CARGO_TARGET_DIR=/private/tmp/d6-target (FRESH),
CARGO_INCREMENTAL=0.

## Builds (helpers FIRST, per the stale-helper gotcha)

- cargo build --release -p ap-cli --bin antipythony (release antipythony,
  01:55, fresh dir — no stale fingerprints possible)
- cargo build -p ap-cli --bins (DEBUG ap-run-eval + ap-run-probe, 01:57 —
  the fix_pass/io19-style helper some suites need)
- cargo build --release -p ap-run -p ap-cli (release test helpers, 01:57)

## DIFFERENTIAL SWEEP (all release, --test-threads=1, green)

| suite | result |
|---|---|
| issue172_dict_reentrancy | 13 passed / 0 failed |
| issue179_del_routing_and_recursion | 21 passed / 0 failed |
| dict_cursor_differential (D1) | 12 passed / 0 failed |
| dict_smi_terminal_differential (D2) | 11 passed / 0 failed |
| dict_build_region_differential (D4) | 11 passed / 0 failed |
| ic_invalidation | 17 passed / 0 failed |
| tier_seam_differential | 12 passed / 0 failed |
| risk4_ic_version | 11 passed / 0 failed |
| tierup_race_stress (serial) | 10 passed / 0 failed (77.96s) |
| tier1_dict_build_region (ap-codegen-native, D4 structural) | 8 passed / 0 failed |
| bughunt_surrogate_repr | 39 passed / 0 failed |
| ap-obj FULL | 127 passed / 0 failed (14 suites) |
| ap-codegen-native FULL | 134 passed / 0 failed (15 suites) |

Note: `issue172_dict`/`issue179` in the task shorthand resolve to
issue172_dict_reentrancy + issue179_del_routing_and_recursion (there are
no test targets with the bare names; ap-run AND ap-obj both carry the
issue172 suite — the ap-run one is the 13/0 above).

## BYTE-EXACT P09 SEMANTICS PROBE (D6 doc requirement)

Single probe covering: None values, missing keys (get bare + get default),
subscript hit, unhashable key (list subscript), KeyError repr text,
mid-iteration insert/set-new/del/popitem RuntimeError text, sticky
rejection, 100-key build+iterate sum. Run under CPython 3.14.7,
antipythony tree tier, antipythony adaptive tier: ALL THREE outputs
byte-identical (stdout AND rc=1 — the probe intentionally ends on an
uncaught KeyError, identical in all three).

## CONSOLIDATED BENCH (3-run medians per row, p09_dict.py best-of-5)

- Reference interpreter: /opt/homebrew/opt/python@3.14/bin/python3.14
  (Python 3.14.7) — MATCHES the committed baseline's python_ref. GOTCHA
  FOUND AND FIXED: bare `python3` on this host is now 3.15.2; three
  exploratory runs against 3.15 were DISCARDED (ratios vs a different
  CPython are not comparable to the committed series; e.g. hexlify
  measures 1.08x vs 3.14 but 0.11x vs 3.15 — CPython-side speedups
  between versions move these rows without any change on our side).
- Binary: /private/tmp/d6-target/release/antipythony, fresh build of
  69808051.
- Load gate: load < 10 before AND after every run; 1-min averages
  observed 4.10-6.53 across the three runs (never >= 10; no wait loops
  needed). Per-run: run1 6.53->6.14, run2 5.58->5.68, run3 4.98->5.54
  (1-min avg before/after). Atomic lane lock /private/tmp/d6-lane taken
  for the bench window, rmdir'd before the final commit.
- Runs 1-3 written to /private/tmp (NOT committed); medians computed
  programmatically per (id, primitive, size) key, then fed through the
  committed generators. bench_report.json "generated" timestamp =
  2026-12-06T09:07:59+00:00 (run-3 stamp).

### P09 rows: new median-of-3 vs committed baseline (ratio vs CPython 3.14.7)

| row | new | committed baseline | in-band? |
|---|---|---|---|
| dict.get (48KiB set) | 0.081x | 0.078 / 0.085 | YES |
| dict.getitem | 0.073x | 0.066 / 0.103 | YES |
| dict.build | 0.220x | 0.193 / 0.199 | YES (top of band) |
| dict.iter | 0.094x | 0.089 / 0.110 | YES |
| dict.get_32k | 0.088x | 0.084 | YES |
| dict.getitem_32k | 0.106x | 0.104 | YES |
| dict.build_32k | 0.212x | 0.220 | YES |
| dict.iter_32k | 0.092x | 0.107 | YES (within noise band; t1loop-era rows measured 0.098-0.127x across sessions) |

### HONEST PER-ROW VERDICT (no invented wins)

- ALL eight P09 rows stay inside the committed baseline bands. The
  consolidated bench rows DO NOT show the D1 cursor as a win on this
  harness, and this record will not pretend otherwise. WHY, consistent
  with the landed leaf records: the p09_dict.py iter workload is a
  MODULE-LEVEL function dispatched through call_function; on the bench
  shape the loop body is the boxed-ABI floor (~250-340 ns/elem per the
  pricing doc's attribution chain), and the cursor removes the O(n)
  pre-clone but the row is floor-dominated (53-56 GB/s *scaled* GB/s
  ~ 0.09-0.11x — the same value the pre-D1 sessions recorded).
  NEXT-P09-TIER1B measured dict.iter_32k 0.269x in ITS harness shape
  (function-local JIT-reachable loop, compiles=1, dispatch proof
  dict_helper=1055999) — the dedicated-path measurement stands in THAT
  record; the consolidated harness row measures the tree-walked
  dispatched shape and legitimately stays in-band. Both facts are
  recorded; neither is papered over.
- D2/D3 smi terminal: NO-WIN on rows, as NEXT-D23-SMIKEYS already
  ruled. D4 build region: rows tree-routed by design (plan_function
  entry==0 rule) — build_32k 0.212x vs 0.220x baseline is noise, not a
  region win.
- Full-table verdict counts this run: 41 PASS / 19 FAIL / 0 ERROR (64
  rows, 60 unique keys — the 4 P09 48KiB dupes are the standing
  dual-label shape, last-occurrence-wins, identical to baseline).

### Verdict flips vs committed baseline (4) — each explained

| row | committed | this run | cause |
|---|---|---|---|
| P07 hex(big_int) 48KiB | 1.80x PASS | 0.75x FAIL | OUR SIDE REGRESSED: apy_gbs 0.97->0.41 (cpython side flat). In-range commits include ap-obj/src/int.rs OBJ-L4 pow fix (2**2**32 truncation) — plausibly the Big path changed; the 10k commits 94bae9e5..HEAD touch int.rs + interp.rs. NOT a bench artifact: reproducible 0.41 GB/s across all 3 runs. FILED as a follow-up for the int owner; P07 is out of D6 scope (no product edits allowed on this leaf). |
| P07 hex(big_int) 1MiB | 2.12x PASS | 0.78x FAIL | same regression, same evidence |
| P04 zlib.decompress(level=6) 48KiB | 0.95x FAIL | 1.02x PASS | known noise-band row (sha/zlib class, baseline commit message itself calls these conservative at load 15.4); both sides measured flat |
| P08 sorted(list[int])_1M | 0.97x FAIL | 1.07x PASS | known noise-band sort row; both sides measured flat |

No other verdict changed. P03/P10 measured IDENTICAL gbs to baseline on
both sides (exploratory 3.15-referenced runs only — the committed JSON
is the 3.14 series).

## ARTIFACTS COMMITTED (this leaf's file ownership)

- tests/bench/primitive/bench_report.json (fresh 3-run median, 3.14.7 ref)
- docs/primitive-perf-report.md (regenerated via gen_report.py —
  --check green: all generated zones match the JSON)
- docs/primitive-perf-chart.svg (regenerated via gen_chart.py from the
  same JSON)
- plans/primitive-perf/leaves/NEXT-D6-GATE.md (this record)

NO product source edits; no FUZZ_SEEDS.txt writeback present in the
tree (checked post-suite; re_fuzz reverts verified clean).

## Commit discipline

- Pathspec-explicit git add of exactly the four files above.
- Branch plan/d6-gate left UNMERGED for the orchestrator.
