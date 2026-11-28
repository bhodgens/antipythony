# Memperf consolidated (2026-11-07) correction verdicts - 2026-11-28
Audited at HEAD 1bee323 by 2 read-only auditors (deleg_4d932272).

## Cluster 1 (task-0, importer/threading/dict-views) — FINAL
- M13: STILL-LIVE — importer.rs:177-190/:467-486/:392-404 — uncached canonicalize on every finder MISS + per-entry stat walk
  reprice: ~20min: OnceLock vendored dir + memoize embedded_store_active
- M14: STILL-LIVE — importer.rs:68 fn s() — fresh GC PyString per dict-key op, ~147 call sites
  reprice: ~30min: adopt existing PyDict::get_str (dict.rs:351, unused by importer)
- M16: STILL-LIVE — importer.rs:835-845 — whole super_stack deep-cloned before sys.modules fast path
  reprice: ~15min: snapshot-length-only + truncate-restore (Drop already length-compares)
- M29: FIXED-ELSEWHERE — f2fef14 — O(1) intrusive LRU list; string-key encoding residual only
  reprice: closed
- M40: STALE-REFACTORED — defect gone (a43d993 scheduler pool); scheduler.rs:468/:771 still reserve uncapped 64MB per pool worker
  reprice: migrate fix: cap 8-16MB + APX_WORKER_STACK_MB in scheduler.rs
- L01: STILL-LIVE — interp.rs:394/:739-744 by_path last-writer-wins orphaning resident FnEntry
  reprice: compaction needs quiescent sweep under no-GIL RwLock — repriced UP from 60min
- L02: STILL-LIVE — importer.rs:39-43 + 8 eager format! sites — message built before env gate
  reprice: ~10min: debug_flag-cached bool + lazy closure
- L03: STALE-REFACTORED — importer.rs:244 sys_modules_value — ZERO callers (dead code)
  reprice: delete; doc concern moot (live path = sys_modules_values_pub)
- L04: FIXED-ELSEWHERE — 0e4d2bb removed dead weakref_prune
  reprice: closed
- L05: STILL-LIVE — methods.rs:2301-2334 dict views snapshot Vec + re-snapshot on iterate; NEW: factory eagerly repr()s every element (:22081+)
  reprice: ~45min live-backref + gate eager repr
- L06: FIXED-ELSEWHERE — 7b40cdb thread_local Cell<u64> TID front-cache
  reprice: closed

## Verbatim auditor summaries

Cluster 1 (task-0): "All 11 rows verified against HEAD 1bee3230. Verdicts:
6 STILL-LIVE (M13 reshaped, M14, M16, L01, L02, L05), 3 FIXED-ELSEWHERE
(M29 by f2fef14 D9 intrusive LRU - string-key encoding is a minor
residual; L04 by 0e4d2bb; L06 by 7b40cdb E7 TLS cache), 2
STALE-REFACTORED (M40: the per-Python-thread 64MB spawn no longer exists
- a43d993 moved threads onto [the scheduler worker pool])."

Cluster 2 (task-1): "All 12 items verified." Key rows: M03
FIXED-ELSEWHERE (be041f0 pull_iter lock drop; table std::Mutex since
1d1c0e2); generators.rs fiber .expect STILL-LIVE at :939/:1050 (fix:
map Err to MemoryError, ~15min, needs unwind-path test); L08 STILL-LIVE
(ap-ir verify.rs fold digit-string round-trip; i128 fast path ~60min).

NOTE: full per-row JSON for cluster 2 arrives with the delegation
delivery; this file records the summary-level verdicts verified from
the live transcripts.

## Wave M dispatch (FINAL — 14 STILL-LIVE items, ease-first order)

Batch M1 (trivial, one leaf, ~1.5h total):
- L02 ap_trace lazy gate (~10min)
- M16 super_stack truncate-restore (~15min)
- RESID-fiber generators MemoryError mapping + unwind test (~15min)
- M13 OnceLock vendored dir + memoize embedded_store_active (~20min)
- M40-migrated scheduler.rs worker stack cap + APX_WORKER_STACK_MB (~20min)
- M07 FILE_SRC Rc<str> + LRU cap (~30min)
- L07 dump_target writer-form residual (~30min)

Batch M2 (one leaf, ~2.5h):
- M05 lazy iter arms str/bytes/set (~40min)
- L09 __anext__ hoist + frame.rs retry cap/backoff (~30min)
- M14 importer get_str adoption (~30min)
- L05 dict-view live backref + eager-repr gate (~45min)

Batch M3 (larger, separate leaves):
- L12 interned lookup handles (~60-90min)
- L08 i128 fold fast path (~60min)
- L01 by_path compaction (repriced up; needs quiescent-sweep design)
- L11 cell arena (design pass first per doc guidance)

Hygiene: L10 remove-on-fiber-retire; L03 delete dead sys_modules_value.

Corrections to the 2026-11-07 doc recorded: L03 dead code (moot), M40 site
gone (concern migrates to scheduler.rs), M03/M12 fixed by no-GIL work,
M05 NOT covered by the 'iter-pull O(n^2) killed' claim (different defect),
L09 worse than documented (unbounded retry), L08 has fold caps the doc
lacked, L05 gains an eager-repr aggravation.


## FINAL WAVE STATUS (2026-11-28 04:30)

All three waves landed on main (f886fdb):
- M1 merged (752a77e): L02, M16, RESID-fiber, M13, M40-migrated, M07.
- M2 merged (8b853a2): M05 (46x iter RSS), L09 (retry cap + __anext__ hoist),
  M14, L05 (+ interp::contains self-deadlock found by probes, fixed).
- M3 merged via cherry-pick (f2dd754..f886fdb): L12 (interned keys, -11%
  globals loop), L08 (IntVal i128 fast path), L11 design doc,
  L10 remove-on-retire (+ gate-found sweep-order bug fixed), L03 dead
  code deleted. Merged WITHOUT the leaf's fixwave cherry-pick pair
  (c2724b4/8b2892f): those carry the sibling fixwave's A9 wiring + pin
  suites that cannot pass on main until the sibling branch merges;
  the inert A9 arm was dropped at cherry-pick conflict resolution.

Remaining OPEN (deliberate, documented):
- L01 by_path compaction (repriced up; quiescent-sweep design needed).
- L11 IMPLEMENTATION (design doc is the deliverable done this wave).
- M29 string-key encoding residual (minor).
- M05 note: iter-pull O(n^2) fix (436a964) and M05 are distinct; both now done.
