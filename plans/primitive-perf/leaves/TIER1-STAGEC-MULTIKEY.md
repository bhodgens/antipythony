# Leaf spec: tier-1 Stage C-for-regions — mutex-free epoch-validated dict reads inside JIT'd loop bodies (P09 dict ×12, parity-grade)

Owner-approved (gh #191 comment 7431821394, item 1). Prerequisite: Stage B
landed (189f48ca — region-eligible guarded Subscript + AugOp). This leaf
extends the mono-key probe cache (Stage C, 6f2907f7) to the JIT'd
loop-body shapes the bench rows actually run.

## Problem

Stage C landed the mono-key probe cache (probe_cache_get_hashed —
14.1ns → 8.0ns/op on the isolated read terminal), but the P09 bench
rows iterate 32k DISTINCT keys, so the mono-key cache's hit rate is 0%
and the rows stayed flat. The bench For-loop bodies are now
JIT-reachable (Stage B's region admission + AugOp lowering), but their
Subscript lowering still calls the locked generic helper.

## Scope

1. **Multi-key probe cache via shared FeedbackCell rows**: extend the
   Stage C cache design so each Subscript site's cell stores a
   reader-private committed row per (dict-addr, epoch) instead of
   mono-key — the cell's `extra` word points at a small reader-private
   row table (bounded, thread-local, die-with-region), validated by
   (dict-addr, epoch, key-stamp) per lookup.
2. **GC-ownership hazard (the design gate)**: FeedbackCell rows must
   NOT own Gc handles — store the dict's ADDRESS + epoch + a copy of
   the probe RESULT (smi view only; non-Smi → fallback), never a Gc
   pointer. The hazard the Stage C leaf documented (Gc ownership in
   feedback cells under no-GIL) is avoided by construction: the cache
   holds raw smis, and the dict's own storage owns the real value.
3. **Epoch validation**: reader reads the epoch (Acquire), matches
   against the cached epoch, serves the cached smi on match; on any
   mismatch, falls back to the locked generic helper (retry, never
   wrong answer). Writer side unchanged (Release bump under the state
   guard — Stage C already hardened this).
4. **Multi-key admission**: only Mono(Dict, IntI64) sites (the bench
   shape); Mono(Dict, Str) sites serve from the locked helper (Str
   keys hash via str_key_hash which is memoized, so the win is
   smaller).
5. **The pre-existing row shapes stay locked**: distinct-key loops
   with cold dicts get no benefit from any cache — the win is
   specifically the hit-rate on repeated-key dict-read loops (the
   mono-key leaf measured 8ns/op on exactly that shape).

## Gates

- ic_invalidation 17/0, tier_seam 12/0, tierup_race_stress 10/0
  (the no-GIL stress gate), risk4_ic_version 11/0, issue172_dict 13/0,
  issue179 21/0 serial, ap-codegen-native 118/0, ap-run full battery
  serial, probe_cache_stagec.rs 8/0 soundness tests extended to
  multi-key (concurrent multi-key stress).
- #172 discipline: Obj/tuple keys deopt rather than probe.
- KeyError text byte-exact (cold twin owns all error paths).
- P09 probe shapes: mono-key shape stays ≥8ns/op (must not regress);
  multi-key loop shape gets a new probe with a measured per-op delta.
- 3-run medians, load <10.

## Honest-risk register

- The epoch protocol under concurrent writers is the correctness
  hazard; the no-GIL audit (the 02.09 model) is the reference.
- Probe cache thrash (epoch bump on every insert into a build-loop
  dict) must degrade to the locked path, not to a perf cliff — the
  kill switch (APX_DICT_PROBE_CACHE=0) covers it.
