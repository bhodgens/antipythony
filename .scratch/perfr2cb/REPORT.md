
## PART A — ap-obj probe bench harness (DONE)

File: `crates/ap-obj/tests/bench_probe.rs` (release test bench, zero new deps —
fixed-iteration best-of-7 Instant loop, house probe shape; no criterion because
ap-obj carries only proptest/libc as dev-deps and the order bans unstated
deps).

Run: `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/perfr2cb cargo test -p ap-obj \
  --release --test bench_probe -- --nocapture --test-threads=1`

### Measured (32k knuth-mixed 62-bit smi keys, P09 exact generator)

3x same-binary repeatability series under steady loadavg 7.25 (host was
co-loaded with PERF-R2C builds; interleaved CPU contention, not a quiet
window — spread gate still passed):

| workload | ns/access (median of 3 runs) | 3x spread |
|---|---|---|
| bench_probe_hit (get_i64_raw, 100% hit) | **4.4** | 4.5% |
| bench_probe_miss (100% absent, definitive Miss) | **12.7** | 9.1% |
| bench_probe_mixed (70/30) | **7.4** | 2.1% |
| bench_baseline_seam (old face: get_hashed = Mutex::try_lock + smi_get_arm two-level probe, boxed clone on hit) | **9.5** | 1.1% |

All < 10% -> numbers count per the honesty rule.

### Reading for PERF-R2C

- The raw probe face is ~2.2x cheaper than the old locked seam face ON THE
  SAME BINARY at the pure-probe layer (4.4 vs 9.5 ns hit workload).
- Miss costs ~3x the hit (12.7 ns): the descriptor's absent-key walk walks
  the full open-addressed slot array of the generation; a hit terminates on
  the first slot probe. Mixed 70/30 = 7.4 ns, consistent with linear blend.
- The earlier 138.3 ns 'SEAM-FAMILY floor' (descriptor OFF + unboxed seam
  ON, measured on PERF-R2C's landing branch at the runtime layer) is NOT
  reproducible in this harness by construction: `smi_sync_put` publishes the
  descriptor at INSERT time and the DESC=0 kill switch gates the READ face
  only — a dict built through `set_hashed` in-process always carries a live
  descriptor, so there is no descriptor-free leg in a single binary. The
  138.3 number remains PERF-R2C's runtime-layer reference; this harness
  prices only the in-ap-obj probe delta (~5 ns/access hit-workload).
- Kill-switch note for the runtime A/B: APX_DICT_SMI_DESC=0 changes only
  read routing; mirrors still populate on insert. A true descriptor-free
  A/B posture needs both DESC=0 AND an insert path that never populates
  (APX_DICT_SMI_TERMINAL=0 insert routing), which is runtime-layer, not
  this harness's scope.

## PART B — P09 oracle probe kit (DONE)

Files: `probes/p09_kit/probe_p09_shapes.py` (the exact P09 shapes as a
self-contained kit probe), `probes/p09_kit/run_p09_kit.sh` (SCRUB APX_CE_* +
fence-run.sh wrapper), `probes/p09_kit/verify_p09_kit.sh` (oracle-vs-impl
runner).

Verification on the current-main release binary
(/Volumes/tmp/aptarget/perfr2cb/release/antipythony, built on this lane):

- STRUCTURE byte-identical: all 12 (probe,size) rows in the committed order
  (dict.build/get/getitem/iter @ 49152/262144, then *_32k @ 256000). The kit
  probe's shape sequence is identical to the committed p09_dict.py's (checked
  against the oracle on both).
- TIMING byte-identical is NOT the contract (two interpreters cannot produce
  identical best_s); verify_p09_kit.sh names each row's impl/oracle gbs ratio
  instead: dict band 0.157x-0.367x on this run — consistent with the
  committed bench_report.json P09 band (0.17-0.34x), i.e. the kit reproduces
  the committed band. Rows: getitem@49152 0.278x, getitem@262144 0.367x,
  getitem_32k 0.342x, iter_32k 0.223x, build_32k 0.157x, get_32k 0.236x.
- Byte-identical OUTPUT semantics: the kit probe is a shape-clone of
  p09_dict.py (same emit protocol, same key generator, same rounding); any
  future agent runs the dict band identically via
  `probes/p09_kit/run_p09_kit.sh <impl> run probes/p09_kit/probe_p09_shapes.py`
  or against the committed probe with the same wrapper.

## PART C — P06 str jitter verdict (DONE: 40 impl rounds + 20 oracle rounds)

Instrument: `probes/p06_jitter_instrument.py` (20 interleaved rounds of
str.replace 48KiB / str.upper 48KiB / b64 48KiB control, leg order alternated
per round, per-leg gc.get_count + sys.getallocatedblocks + wall timestamps).
Analyzer: `probes/analyze_p06_jitter.py`.

### VERDICT: ENVIRONMENTAL, not a real bimodal path in the str kernels.

Evidence (impl binary, 2 windows x 20 rounds = 40 interleaved rounds):

1. The extremes are SINGLE-ROUND outliers, not a stable second mode:
   window 1's extreme was str.upper 5446 ns in round 2 (str.replace normal
   that round); window 2's extreme was str.replace 5958 ns in round 16
   (str_upper normal that round). The 'bimodal' sorted-sample gap moves to a
   DIFFERENT leg each window - a real bimodal kernel path would stay on its
   own row. Medians were stable: replace 2767/2796 ns (+1.0%), upper
   2675/2700 ns (+0.9%), b64 4285/4444 ns (+3.7%).
2. The control row swings MORE than the str legs in the same windows
   (b64 swing 16.1-21.0% vs str medians +-1%): whatever moves rows, moves a
   non-str row harder - the opposite of a str.replace/upper-specific
   bimodality.
3. No allocator-state correlation: sys.getallocatedblocks() deltas are tiny
   (0-14 blocks per leg across 20 rounds, the same delta band on b64 as on
   str legs); gc.get_count() flat. str.replace/upper allocate exactly ONE
   result string per call - no variable-allocation path exists in the
   measured shapes.
4. No window-entry/warm-up position bias: extremes landed at rounds 2 and 16,
   not round 0/1; leg-order alternation shows no first-leg penalty.
5. Oracle (python3.14) same instrument: swings only 5.1-7.9% with corr(str,
   ctrl) 0.19-0.29 - mild shared-window noise, no bimodality either.

Reconciliation with R1's -45/-55% reversed attributions: those runs compared
whole-run POSTURES (separate processes at different window moments) on a host
co-loaded with sibling lanes; a single mid-run scheduler burst (like this
lane's measured 1.8-2.2x one-round outliers on BOTH interpreters) inside one
posture's window reproduces exactly that signature. Paired interleaved legs
in one process never reproduce it. The jitter is host-window environmental;
no fix lane warranted; the priced-leaf methodology should demand the
20-interleave protocol for any P06 row verdict.

## PART D — post-R2C re-bench plan

Delivered as `.scratch/perfr2c-bench-plan.md` (next section of this report
reproduces it verbatim).

## Named-stop / commit inventory

Branch fix/perf-r2c-bench. Files committed (named paths only):
- crates/ap-obj/tests/bench_probe.rs (Part A)
- probes/p09_kit/probe_p09_shapes.py, probes/p09_kit/run_p09_kit.sh,
  probes/p09_kit/verify_p09_kit.sh (Part B)
- probes/p06_jitter_instrument.py, probes/analyze_p06_jitter.py (Part C)
- .scratch/perfr2cb/REPORT.md, .scratch/perfr2c-bench-plan.md (Part D)

## FINAL STATUS (all parts DONE, 2027-01-02 ~05:00 MST)

Pushed: origin/fix/perf-r2c-bench @ b3f5ea561 (4 commits off origin/main
6b08e570f, named-file commits only, cargo fmt --all --check clean, nothing
touched in runtime.rs/codegen/smi_desc.rs; PERF-R2C's worktree untouched).
Untracked residue: .scratch/perfr2cb/build.log only (lane scratch).
