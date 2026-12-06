# NEXT-ALLOC-FINDINGS — issue #88: allocation/GC collect-ladder measurement + landed levers

Session: 2026-12-01, worktree `/Users/caimlas/git/.wt/perf-88` (branch `perf-88`
@ origin/main `76be1096`). Companion to NEXT-NURSERY-DESIGN.md (#81 round-2
record) — do NOT re-read this as a nursery retry: #81's lesson (registry-push
batching and PyObject proxy mints do NOT move P09/P10 rows) is honored here;
this session measured the COLLECTION LADDER itself and landed two levers that
are neither a nursery nor an arena.

## 1. Measurement (release build @ 76be1096, fresh CARGO_TARGET_DIR, mtime-verified)

Workloads: p10_json 1MiB loads loop (best-of-5 per leg; base
`0.0203–0.0240 s` vs CPython `0.0053–0.0060 s` ≈ x0.25–0.28) and
p09 dict.build_32k loop (`0.0024 s`, flat vs CPython `0.0006` ≈ x0.25).

`sample` on the interpreter thread of the loads loop (7455 samples):

| bucket | share |
|---|---|
| `ap_gc::gcmod` ladder (flush_pending → collect_gen → edges_of/scan_edges/collect_gen_inner + registry inserts/removes) | ~50% |
| json parser kernel proper (parse_value/parse_string/precount) | ~12% |
| malloc/free churn the ladder feeds (_xzm_free/_free/malloc) | ~8% |
| interpreter walk + rest | remainder |

Two components inside the ladder:

1. **SipHash on the collector's address maps.** `DefaultHasher::write` was the
   #1 leaf symbol (673 + 268 + … samples): registry/seq_of/young/mid/counts/
   visited/scope all used `std` `RandomState`. Every gen pass probes each
   young object several times (registry insert ×3 maps, contains, get_mut,
   scope contains) — ~25–35 hash ops × SipHash-1-3 per object per pass.
2. **The young cadence itself.** `APX_GC_THRESHOLD` ablation sweep (Fx
   binary): t0=7000 → 0.0183–0.0230 s; **t0=30000 → 0.0108 s** (−45%);
   t0=2M → 0.0116 s (NO further gain past 30k — the optimum is a finite
   stretch, not "disable"). The `APX_GC_DIAG` counter trace (added, off by
   default) pinned why: at the 7000 cadence the json.loads young passes sweep
   **0 objects** for long streaks (`swept=false streak=4+`) — mid-expression
   everything in scope is externally held, so subtract-refs seeds the whole
   young set reachable and the pass is 100% fixed overhead (COLLECT/REG lock
   round-trips, root-seed replay, young/mid bookkeeping, scratch rehash churn).

P09 dict.build: ablation t0=2M moved build_32k 0.00242→0.00240 (noise). The
dict rows are NOT ladder-bound — consistent with #81's finding (walk floor +
dict-core; owned by 02-dispatch/03-jit plans). Confirmed again: no
allocation/GC lever moves P09 within this scope.

## 2. Landed levers (both default-on, code in crates/ap-gc/src/gcmod.rs)

### L1 — Fx hasher for the collector's process-private address maps
All address-keyed maps/sets (`registry`, `seq_of`, `young`, `mid`, `frozen`,
`finalized_addrs`, `garbage_now`, scratch `counts`/`visited`/`scope`,
`ROOT_SEEDS`, weak-index, `TRANSIENT_CE_PAYLOADS`) → `FxAddrMap`/`FxAddrSet`
(ap_obj::namehash FxHasher, the issue #66 precedent). Soundness: keys are
process-private Arc payload addresses, never observable; iteration order was
already RandomState-random per process; the finalizer-order pin (gc002) sorts
by `seq_of` VALUES explicitly, not by map order. The CPython content hash
(PyDict probe path) is untouched. Effect: loads +13–18%, and removed SipHash
from the top-leaf list (re-sample after: ladder share dropped ~50%→~35%).

### L2 — Workload-adaptive young trigger (zero-sweep streak)
After each automatic young pass the ladder reads whether it swept ANYTHING.
3+ consecutive zero-sweep young passes → stretch the effective trigger ×2
(cap ×4 of base; base stays 7000, so ≤28k). Any sweeping pass, any full pass
(explicit gc.collect() or the growth major), set_threshold, gc.disable-side
paths, or a SCAN_CONTENDED abort resets the streak/target to base.
`t0==0`/gc-disable semantics unchanged (unit gates re-verified:
auto_collect_fires_at_threshold_and_zero_disables passes untouched).
Env escape hatch: `APX_GC_ADAPTIVE=0` freezes the target at base (verified:
loads back to 0.0172 = Fx-only). Diagnostics: `APX_GC_DIAG=1` prints
per-pass `swept/streak/target` (default-off, APX_NURSERY precedent).

Why zero-sweep is the SAFE signal: a heap accumulating real cycle garbage
sweeps >0 at most passes (streak can't sustain); workloads whose young sets
are all externally-held mid-expression (json.loads, big literal builds)
sweep nothing, and their objects' acyclic death rides the Arc cascade the
moment the expression ends — the cadence stretch costs memory bounded by the
gen-1 cascade (every 10 ladder fires regardless of stretch) + growth major
(reg_len >100k && >2× last full), both untouched.

## 3. A/B results (same session, interleaved vs CPython leg, best-of-3)

1MiB json.loads (s): base `0.0203/0.0211/0.0220` → final `0.0111/0.0112/0.0122`;
CPython `0.0058/0.0058/0.0060`. **Ratio x0.27 → x0.52, +88% throughput**
(interim bar was +25%; the static t0=30000 ablation optimum x0.53 is reached
automatically). 48KiB loads x0.45→x0.44 (unchanged within noise; small-doc
rows are parser-kernel-bound, per #81); dumps flat (0.0041, within noise);
dict.build/get/getitem/iter all within noise (not ladder-bound, §1).

Memory (rss_loop 400→1600 iters of 1MiB loads, `/usr/bin/time -l` peak RSS):
base 236→248 MB vs final 280→305 MB — **plateau-forming, bounded** (+45MB ≈
the ≤28k-object in-flight window × ~2KB structures; the major/gen-1 cascade
caps it). NOT a leak: 4× the workload adds only 8%. No scripted RSS fence
under tests/ targets this shape; the ap-gc/ap-run leak fences (gc013–gc020
corpus + gc_differential + ast_getattr_identity_fence) all pass.

## 4. Gates run (all on this tree)

- `cargo test -p ap-gc --release`: 27+1+9 ok, 0 failed (includes the
  threshold-cadence unit gate + gc_invariants suite).
- `cargo test -p ap-run` (debug, proper `debug/ap-run-probe`): 329 passed / 0
  failed across 28 suites — incl. gc_differential, bughunt_gcfix(+slice),
  bughunt_builtinsfix 16/16, tierup_race_stress 2/2, re_fuzz, all
  differential suites. NOTE: a release-profile lane initially "failed"
  bughunt_builtinsfix 16/16 — root cause ENVIRONMENTAL: that suite hardcodes
  `<target>/debug/ap-run-probe` and the debug bin didn't exist yet (and the
  box hit ENOSC mid-build; heavy build caches were relocated to
  /Volumes/LLMs). Identical failure signature, resolved by building debug
  first — pristine would fail the same way; not a code failure.
- run_bench P10/P09 slices: §3.
- fix_json (146/146), fix_int, fix_bytes, diff_hex (1976/1976): byte-identical
  outputs vs the base binary (diff of full logs clean).
- ap-conform values: **53/53**; stdlib: 49/53 with the fail-set
  BYTE-IDENTICAL to the pristine base binary (s016/s031/tb001/tb003
  pre-existing); gc corpus: 19/20 with the same single pre-existing gc018
  fail as pristine.
- clippy: `cargo clippy -p ap-gc` 0 errors (release + debug); the
  undocumented-unsafe errors under `-p ap-run` are ALL pre-existing in
  ap-ce (tree-wide at 76be1096; none in ap-gc/ap-run/ap-obj files this change
  touched — none of my edits add unsafe).
- rustfmt: edited file only (`crates/ap-gc/src/gcmod.rs`), check-clean.
- Scaling sanity: tierup_race_stress 2/2 unchanged.

## 5. Honest residuals / routing

- The loads row still x0.52: remaining = parser kernel (scan/boxed Value
  mint tail) + tree-walk floor (#81 routing unchanged).
- P09 rows (build x0.25, get x0.06): NOT allocation/GC-bound (ablation-proof,
  §1); owned by dict-core + tier-0 dispatch (02-dispatch / 03-jit-for-loops).
- 48KiB loads x0.45: fixed-cost/startup-shaped within the row; the ladder is
  already nearly-free there (2 diag passes over 5 legs).
- Candidate follow-up if deeper parity is wanted: cut the young pass's
  FIXED overhead (skip root-seed replay when YOUNG∩root-children is empty —
  profile shows collect_gen_inner's seed-replay probes are now the biggest
  remaining ladder slice at the stretched cadence).
