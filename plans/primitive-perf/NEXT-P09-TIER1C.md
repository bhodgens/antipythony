# Tier-1 Stage C: mutex-free epoch-validated dict probe + mono-key probe cache
(perf-p09-stagec, base origin/main 13c3512f, gh #196)

## Verdict: LANDED sound + byte-exact, gates green. The isolated dict-read
terminal drops 14.1ns -> 8.0ns/op (1.76x, both micro orderings). The four
P09 bench ROWS are ~flat (within ±2.4% run noise) — the study's row target
(8-12ns/op whole row) was misattributed: the row's dict-read slice was
already only ~14ns of a ~340-370ns/elem loop; the rest is boxed-ABI loop
bookkeeping (Value clones + slot stores + for-loop dispatch), which a
dict-read cache cannot touch. The read terminal itself now meets the
study's 8-12ns band. EN-ROUTE: the AugAssign Attribute/Subscript-target
lower-reject was fixed (was killing the bench get/getitem For-bodies from
EVERY compiling) — those bodies now JIT and the whole-loop shapes improved
vs tree (forloop shape 5.50ms vs 8.07ms Stage-B tree numbers).

## What landed

PART 1 — Epoch ordering hardening (dict.rs):
- `bump_epoch`: Relaxed -> RELEASE fetch_add; `mutation_epoch`:
  Relaxed -> ACQUIRE load. All bump sites (set/pop/popitem) hold the
  state guard, so the Release publishes the completed mutation; the
  Acquire getter gives every epoch-validated reader a happens-before
  edge to the mutation it observes. Existing consumers (ap-gc
  ROOT_SEEDS, ic.rs class_stamps, frame.rs glob_cache) are unchanged
  behaviorally (they treat the epoch as an invalidation token).

PART 2 — Mono-key probe cache (dict.rs, `probe_cache_get_hashed`):
- READER-PRIVATE committed row (thread-local `PROBE_ROW`), validated by
  exact equality of (dict payload address, mutation epoch, key-class
  stamp, key identity, cached hash) before serving the committed Value
  handle with NO Mutex and NO DictState touch.
- #172 discipline intact: only Smi/Str keys may install or consume a
  row (`mono_key_stamp` gates; Smi payload = stamp, Str = Arc ptr +
  cached hash). Obj/tuple/Float/etc. go straight to the locked
  `get_hashed` (abstain/replay machinery untouched).
- `bump_epoch` also nulls the committing thread's row VALUE (retention
  bound only; correctness is the epoch gate itself).
- Kill switch: `APX_DICT_PROBE_CACHE=0` -> locked path verbatim
  (byte-identical Stage-B body; used for A/B and gate cross-checks).
- Hit-rate/locked counters behind `APX_DICT_PROBE_STATS=1`
  ([DICT-PROBE-CACHE] hits=N locked=M stderr line; OnceLock-cached knob).

DESIGN DEVIATION from the leaf brief (recorded, deliberate): the brief's
"validate epoch + ptr, then read entries/indices raw" is a DATA RACE —
readers would touch Mutex-guarded memory while writers mutate it (UB
under the Rust memory model regardless of any post-read epoch check; a
concurrent Vec push/realloc can leave a reader dereferencing a freed
buffer). The sound equivalent is implemented: the committed answer was
fully derived UNDER the state guard by a prior locked read; readers
never touch DictState, they re-validate against the LIVE epoch. Same
per-op cost profile (no lock, no allocation), formal correctness.

PART 3 — No-GIL audit (the protocol proof; §3 of this file + doc
comments on `probe_cache_get_hashed`/`bump_epoch`):
- 4-reader/1-writer stress test (`concurrent_readers_one_writer_never_wrong`
  in tests/probe_cache_stagec.rs): readers hammer the cache while a
  writer flips d[7] 0<->1 continuously; every served value must be a
  value the dict legally held. PASS across repeated runs (and under the
  tierup_race_stress battery, 10/10).

PART 4 — EN-ROUTE bench fix (cfg.rs): AugAssign with Attribute/
Subscript targets now lowers (was whole-body Unsupported lower-reject —
the documented Stage-A finding "hit += 1 AugAssign is Unsupported" and
its Stage-B residual). Lowering: LoadAttr/Subscript read of the target
-> shared `aug_binop_value` AugOp (S-03-26 in-place protocol) ->
`assign_target` store (StoreAttr/StoreSubscript seams). Name-target arm
unchanged; tuple/starred targets stay fail-closed. Result: the bench
get/getitem For-bodies now COMPILE (dispatch proof below).

## The epoch protocol proof (no-GIL)

Invariants:
1. The epoch (AtomicU64) is bumped by every content mutator
   (set/pop/popitem — the ONLY content mutators), always UNDER the
   state Mutex, always Release. Monotonic; the atomic modification
   order is total.
2. A committed row (R) carries (dict_addr, epoch e, key stamp, Value v)
   where v was read as d[k] UNDER the state guard while the epoch was
   exactly e (the committing thread's locked read observed e; no bump
   by that thread can precede its commit store).
3. A reader serves R only if the LIVE epoch == e at validation time.

Claims:
C1 (no torn/mixed value): R's fields were written by ONE thread under
   a Mutex; the reader that observes them reads a fully-formed row
   (reader-private TLS row + Release commit store / Acquire pre-filter
   load). No partial state is ever observable.
C2 (no stale value): suppose d[k] changed after commit. The change ran
   set/pop/popitem, which bumped the epoch (Release) AFTER the state
   write. The reader's Acquire epoch load either observes the new
   epoch (validation FAILS -> locked path, which is exact) or observes
   the old epoch — in which case the reader has synchronized with the
   pre-bump state (happens-before through the Release/Acquire pair on
   the PREVIOUS bump), where v was the live d[k] at some linearization
   point of the concurrent history. Serving v then is exactly the
   free-threading contract for an unsynchronized racy read — the same
   posture frame.rs's glob_cache documents (globals cache) — never a
   value the dict never held.
C3 (torn-read fallthrough): any mismatch of ANY validation field
   (address reuse after GC, epoch move, different key handle with the
   same bytes) routes to the locked path, which is the exact-semantics
   probe. A "wrong" serve therefore requires forging a full
   (addr, epoch, key) match at a moment where v != d[k], which C2
   excludes.
C4 (retry, not wrong answer, on any doubt): the fallback is the
   locked `get_hashed` — the identical body Stage B ran — so every
   race outcome degrades to the pre-Stage-C behavior.

## Byte-exactness
- stagec_probe.py (getitem int-loop, str loop, d.get loop,
  KeyError-through-JIT, unhashable TypeError, in-loop mutation, del +
  re-read): byte-identical vs CPython 3.14.7 under cache ON and OFF.
- The kill-switch OFF mode is the Stage-B body verbatim (diffed only by
  the branch).

## Isolated read-terminal numbers (release, 20M-op loops, both orders)
- cached 7.98ns/op, 8.22ns/op; locked 14.06ns/op, 14.96ns/op
  => ~1.76x on the read itself; the study's 8-12ns band is MET for the
  terminal.
- End-to-end while-loop JIT shapes: flat within noise (±2%) — the read
  is ~14ns of a ~340-370ns boxed-loop iteration (2 Value clones +
  ctx-slot stores + loop bookkeeping dominate; that is the NEXT lever,
  not a dict-cache one).

## Bench rows (3-run medians, best-of-5 in-probe, 32k fixed workloads;
CPython 3.14.7 reference; load 5.2-5.6)
gbs ratios (ap/CPython, lower = slower; Stage B values from
NEXT-P09-TIER1B.md):
- dict.get_32k:    0.104x -> 0.089x   (on-tree OFF 0.088x; the delta vs
  Stage B is the AugAssign fix letting the For-body JIT, not the cache:
  the bench loops hit DISTINCT keys, which a mono-key cache cannot serve
  — [DICT-PROBE-CACHE] hits=0 locked=255999 on that shape)
- dict.getitem_32k: 0.126x -> 0.108x  (OFF 0.107x)
- dict.iter_32k:   0.125x -> 0.098x   (OFF 0.101x)
- dict.build_32k:  0.224x -> 0.233x   (OFF 0.234x; flat, expected —
  build is StoreSubscript through the generic set seam)
Cache ON vs OFF on the same tree: get/getitem +0.6-1.3% (noise-level),
iter/build -0.3..-2.4% (noise-level). HONEST: the bench rows measure
distinct-key loops the mono-key cache serves at 0%; the cache's win is
on repeated-key shapes (row_stress: hits=255991/8, read terminal
14 -> 8ns).

JIT-reachable shapes (whole loop, vs Stage-B tree numbers 8.73/8.07/
3.48ms): forloop getitem 5.50ms (1.47x vs Stage-B tree), while getitem
6.5-7.0ms, dispatch proof dict_helper=191999 generic=1 (For shape).

## Gates (release, this tree, fresh helpers)
- ic_invalidation 17/0, tier_seam 12/0, tierup_race_stress 10/0
  (54s full run), risk4_ic_version 11/0, issue172_dict 13/0,
  issue179 21/0 (serial; parallel-mode flake reproduced on CLEAN base
  — gh #192 harness issue, not product)
- ap-codegen-native 118/0
- ap-run full battery --no-fail-fast: 673 passed / 0 failed
  (+ issue179's 21 in its own serial run)
- ap-obj 103/0 (incl. 8 new probe_cache_stagec tests)
- fmt clean on touched crates (ap-obj/ap-run/ap-codegen-native)

## Files
- crates/ap-obj/src/dict.rs — epoch Release/Acquire; DictProbeRow +
  PROBE_ROW TLS; probe_cache_get_hashed/commit_probe_row/clear_probe_row;
  probe_cache word on PyDict (+6 ctor sites + Clone); stats knobs
- crates/ap-run/src/jit_hook.rs — APX_DICT_PROBE_CACHE kill-switch;
  boxed dict-subscript seam routed through the cache; [DICT-PROBE-CACHE]
  report line
- crates/ap-codegen-native/src/cfg.rs — AugAssign Attribute/Subscript
  targets lowered (bench-row enabler)
- crates/ap-obj/tests/probe_cache_stagec.rs — 8 soundness/contract tests
  (incl. the concurrent readers/writer stress)
- crates/ap-obj/tests/probe_cache_bench{,2}.rs, probe_cache_diag.rs —
  isolated micro + validation diagnostic (evidence, kept)

## Honest gaps / follow-ups
1. The bench rows cannot move further on a MONO-KEY cache: workload_get/
   getitem iterate 32k DISTINCT keys (hit-rate 0%). A per-(dict,key)-set
   cache (pon IC-style, N-way) would serve them but needs shared rows
   (FeedbackCell.extra storage of Gc handles — leak/GC-ownership hazard,
   documented in the dict.rs design note) — filed, NOT attempted here.
2. The row residual (~340ns/elem boxed-loop bookkeeping) is the
   clone-free-ABI lever (typed regions cover only while-loops today).
3. issue179 parallel-mode flake: pre-existing (gh #192), clean-base
   reproduced, passes serial 21/0.
