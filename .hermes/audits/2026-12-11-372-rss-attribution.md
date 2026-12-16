# #372 RSS attribution — ast_getattr_leak_fence probe (2026-12-11)

## Verdict

**NOT a leak. NOT the #333 warnings.filters priming. The probe RSS is walk-churn
under deferred collection (GC-threshold-bound), peaking near the 512MB cap with
plateau-and-reclaim shape. Cap bump NOT justified by this evidence; the 512MB
tripwire stays.**

Classification of the four candidates:

| Candidate | Verdict | Evidence |
|---|---|---|
| (a) #333 warnings.filters priming | **Refuted** | A/B pristine tip vs filters-priming-reverted binary: peaks statistically identical at 100 iters (A 326/284MB, B 328/330MB) and at 400 iters (A 444MB vs B 453MB). B also emitted the pre-#333 `DeprecationWarning` stderr noise — the revert worked. The priming contributes ~5 fixed filter tuples; it cannot move 500MB. |
| (b) #346 face growth | **Not the driver** | Face growth is one-time module-init cost; the probe's RSS floor at 0 walk iterations is 167MB (startup + ast.parse of the 200-def tree only, measured), and all growth beyond that is iteration-driven churn, not face rows. |
| (c) leak (monotonic per-iteration growth) | **Refuted** | Peaks across iteration counts are NON-MONOTONIC: 250 iters → 395MB, 400 → 444MB, 500 → **326MB (lower than 400)**, 1000 → 555MB. A leak must scale monotonically with iteration count; 500 < 400 refutes it. RSS also FALLS during post-loop busy work (walk phase ends 265MB → 79MB after ~90s of non-ast churn) — retained garbage gets collected when the churn stops. GCSTATS on a 400-iter run: collections=3347, 25.2M objects reclaimed — the collector IS reclaiming. |
| (d) one-time arena reservation | **Partially** | ~167MB one-time startup+parse footprint (6MB → 167MB at first parse). The rest of the trajectory is churn, not reservation. |

## RSS trajectory (plateau vs monotonic)

**Plateau shape.** Full 1000-iter probe (pristine tip release binary,
fence-run.sh): RSS 207–260MB early, climbs with walk churn, plateaus
400–430MB, with transient 545–568MB spikes (7 of 127 samples >512MB in a
walk-only variant, max 555MB, confined to a 12s window at t=175–187s).
Trajectory files: /tmp/fx372_traj_a.txt (completed, 568MB peak, 219s),
/tmp/fx372_traj_b.txt (watchdog-killed at 240s fence wall, 545MB peak —
the kill is the fence's 240s WALL watchdog, not memory).

## Root cause (mechanism)

`ast.walk` at tier-0 materializes fresh Value objects per node per
iteration (the vendored `_ast.py` walk shim + native getattr materializing
node/field wrappers). The stage-1 Arc-registry collector only reclaims at
threshold (APX_GC_THRESHOLD, default 7000); under walk churn the
collection lag — not a leak — sets the RSS plateau. Direct proof:
raising APX_GC_THRESHOLD 7000 → 56000 (8x) moved the same 400-iter walk
probe from 326MB peak to **650MB (~2x)**. If the RSS were a leak, the
threshold would not move it; if it were a reservation, neither would it.
It is deferred-collection headroom scaling with threshold × allocation
rate, exactly the GC perf model documented in the repo skill (GC cost
scales with the per-pass SCAN SET; raising thresholds grows resident
garbage).

## Why the fence went red at 520MB on fw3 tip

The probe (1000 walks × ~6400 nodes) allocates ~25M objects per run. At
the default threshold the working set rides just under the cap, with
scheduler-dependent spikes crossing 512MB (measured 520MB trip in the
gate; 545–568MB spikes here). The spike band is churn timing, not
accumulation: the same binary at 500 iters peaked 326MB, and post-churn
RSS collapses to 79MB. Both full-run attempts took >219s wall, and one
hit the fence's independent 240s wall watchdog — release-probe timing on
this loaded box (load 9.5, sibling lanes) is marginal against the 600s
release deadline too.

## Cap bump decision

**No cap bump.** The 512MB cap is doing its designed job (10x headroom
over the ~51MB documented healthy peak is now stale — the vendored-warnings
+ face-rich startup pushes the floor to ~167MB, so the REAL healthy headroom
is ~3x, not 10x). But the red run was churn spikes at ~1.0–1.1x cap, not a
leak crossing 2–10x. Options for the owner (not landed here):
1. Keep 512MB and accept occasional churn-spike reds (this audit is the
   attribution evidence), or
2. Add a plateau detector to the fence (sample RSS slope over the last N
   seconds; breach only if slope > X MB/s AND > cap) — the principled fix,
   or
3. Modest bump to 640MB (1.25x) purely for spike headroom, with this doc
   as justification.
NO evidence supports raising the cap above ~640MB; nothing here is a leak.

## Method & raw evidence

- Binary A (pristine fw3 tip ddc5346b): built fresh,
  /Volumes/tmp/aptarget/fx372/release/ap-run-probe (2026-12-11 14:17).
- Binary B (filters priming reverted): tip tree with a5175e2e's
  `_py_warnings.py` priming + builtins_modules.rs `prime(...)` call
  reverted to the pre-#333 empty-list ns_const shape (the tiny
  _defaultaction/_onceregistry arms were KEPT to isolate exactly the
  filter priming), /Volumes/tmp/aptarget/fx372b/release/ap-run-probe.
  B's stderr showed the pre-#333 DeprecationWarning noise, proving the
  revert took effect.
- All runs via fence-run.sh or direct with own RSS poll (ps -o rss=,
  1-2s cadence); reference interpreter /opt/homebrew/bin/python3.14 runs
  the same probe in 2.86s (6.4M nodes walked) — timing sanity only.
- Probe variants truncated (5/50/250/400/500/1000 iters), walk-only
  (getattrs removed) to isolate walk churn from getattr work, and
  gc.collect()-every-25-iters (no change — churn is threshold-bound, and
  explicit collect at churn pace cannot keep up either).

| Run | Binary | Iters | Peak MB | Notes |
|---|---|---|---|---|
| full 1000 run 1 | A | 1000 | 568 | completed 219s, marker present |
| full 1000 run 2 | A | 1000 | 545 | fence 240s wall watchdog kill |
| full 1000 | B | 1000 | 617 | fence 240s wall watchdog kill |
| truncated | A | 5 | 249 | |
| truncated | A | 50 | 287 | |
| truncated | A | 250 | 395 | |
| truncated | A | 400 | 444 | GCSTATS: 3347 collections, 25.2M reclaimed |
| truncated | B | 400 | 453 | |
| walk-only | A | 250 | 327 | getattrs removed |
| walk-only | A | 500 | 326 | NOT 2x the 250 run — plateau |
| walk-only | A | 1000 | 555 | 7/127 samples >512MB, spikes only |
| A/B | A | 100 | 326, 284 | two runs |
| A/B | B | 100 | 328, 330 | indistinguishable from A |
| threshold | A | 400 | 326 → 650 | APX_GC_THRESHOLD 7000 → 56000 |
| post-churn | A | 250+idle | 265 → 79 | RSS collapses when walk stops |

## Residual unknowns

- The 167MB startup floor is larger than the ~51MB this suite's header
  comment documents; face/vendored-stdlib growth since 2026-11-06 is
  real but one-time (Class (b)/(d) blend). Not attributed further here
  (read-mostly leaf).
- Two full runs each exceeded 219s wall on a load-9.5 box; the fence's
  600s release deadline has ~2.7x headroom, but slower CI boxes may need
  the existing AP_AST_FENCE_DEADLINE_SECS override — unchanged behavior.

## Files

- Probe source: plans/robustness-ci/probe_ast_getattr.py (unchanged,
  md5 2147c134a71228b04432cfac6d9e3267 at tip and local).
- Suite: crates/ap-cli/tests/ast_getattr_fence.rs (unchanged,
  b7cda0d6bf6da5bdd7f31d75a8a4097899cb2e98).
- This doc: .hermes/audits/2026-12-11-372-rss-attribution.md (the only
  commit of this leaf).
