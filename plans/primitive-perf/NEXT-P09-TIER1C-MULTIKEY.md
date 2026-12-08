# Tier-1 Stage C2: multi-key probe cache — the sound committed-row protocol
# extended to a bounded reader-private TABLE (gh #196, leaf
# plans/primitive-perf/leaves/TIER1-STAGEC-MULTIKEY.md, base 0924b938)

## Verdict: LANDED sound + byte-exact, gates green. The committed work is
## the SOUND cache machinery + its evidence; the bench rows stay ~flat
## because the leaf's premise (a dict-read cache moving the 32k-distinct
## getitem ROW) was already misattributed in the Stage C close-out — the
## row's dict-read slice is tiny relative to the boxed-loop bookkeeping,
## and a per-op cache cannot beat an in-arm probe chain on this shape.

## What landed (commit f404d740, branch perf-p09-stagec-mk)

PART 1 — The multi-key row table (dict.rs, `mk_probe_get_hashed` +
`mk_commit`):
- READER-PRIVATE TLS TABLE (PROBE_ROWS): 64 sets x 2 ways of
  Option<MkRow>, lazily allocated on first commit, die-with-thread.
  Same committed-row protocol as the mono cache: rows are written ONLY
  from a prior LOCKED read's answer, and every reader validates exact
  equality of (dict payload address, LIVE Acquire epoch, smi key
  payload) before serving. NOT a raw unlocked read of Mutex-guarded
  memory (the Stage C DATA-RACE rejection stands).
- GC-OWNERSHIP BY CONSTRUCTION (the leaf's design gate): MkRow holds
  NO Gc handle — dict_stamp is a raw `&PyDict` address, ka is the smi
  payload, value_raw is the cached smi RESULT as a raw i64. The dict's
  own storage owns the real value.
- #172 discipline: Smi keys only; Obj/tuple/Float/etc. answer None and
  ride the locked abstain/replay path verbatim. Str keys also not
  admitted (the leaf's "smaller win" scope note; mono cache owns
  repeated-str shapes).
- Address-reuse fence (#172 posture): a NEW PyDict payload starts with
  committed == 0, so a stale table row is UNREACHABLE through a new
  dict until that dict's own locked read re-commits over the slot —
  the cross-dict same-key serve is impossible by construction (tested:
  mk_two_dicts_same_keys_never_cross_serve,
  mk_drop_dict_new_dict_same_epoch_fenced).
- bump_epoch also clears the mk table (retention bound only;
  correctness is the epoch gate). Kill switch APX_DICT_PROBE_CACHE=0
  covers the whole ladder (mk runs first, then mono, then locked).
- Stats line: [DICT-PROBE-CACHE] hits/locked (mono) + mk_hits/mk_locked
  (table) under APX_DICT_PROBE_STATS=1.

PART 2 — Seam wiring (jit_hook.rs): the JIT's h_subscript_dict closure
tries the mk terminal FIRST (Smi keys, rebox smi->Value on serve), then
the Stage C mono cache, then the locked get_hashed — every miss/
KeyError/TypeError path byte-identical with Stage C.

## Hit-rate + delta evidence (release, 3-run medians, load 6.4-7.3)

- 32k-distinct-key shape through the JIT seam (APX_DICT_PROBE_STATS):
  mk_locked=191999 mk_hits=0 — the loop shape thrashes the 128-row
  table (32k distinct keys >> capacity) exactly as predicted. HONEST
  verdict: the bench rows cannot move on ANY bounded committed-row
  cache; the first pass is locked, and a same-epoch re-visit would hit
  only if the key set fits the table.
- 64-key working set (fits the table, steady-state): mk ~6.2ns/op vs
  locked ~8.7ns/op (isolated terminal, ~1.4x).
- 32k-distinct isolated leg: mk 16.5-18ns/op vs locked 8.9-9.8ns —
  the mk terminal on a THRASHING shape pays TLS + index + table walk
  before falling to the locked probe, so it is ~1.8x SLOWER per op
  there; guarded by the committed-word pre-filter it stays exact, but
  it is NOT a win on this shape. The mono cache on the same shape
  measures ~33ns/op (its own TLS + commit churn), so mk-first actually
  HALVES the mono cache's tax on thrash shapes.
- Mono-key shape (must not regress): 7.70-8.41ns/op across legs
  (Stage C ref 8.0-8.2; within run noise, no regression). The mk-first
  ordering costs the mono shape one cheap Smi-discriminant match per
  op (falls through instantly).
- End-to-end JIT'd dict-subscript loop (--tier adaptive, 32k distinct
  keys, best-of-5 x 3 runs): ON 8.45-8.95ms vs OFF 8.12-8.51ms — the
  dict-read slice is ~66-73ns of a ~260ns/elem boxed loop; the
  locked in-arm probe is already sub-10ns, so the cache cannot move
  the row (same misattribution the Stage C close-out recorded). The
  winning lever for the ROWS remains the clone-free loop ABI, not a
  dict-read cache.

## Byte-exactness

10-shape probe (smi loop incl. negative/-1-remap keys, KeyError text,
in-loop mutation, del + re-read, str keys, unhashable TypeError,
5000-distinct-key big loop, non-smi value aliasing, float-collapse
key): byte-identical vs CPython 3.14.7 with the cache ON and OFF
under --tier adaptive. Bench shape output identical ON vs OFF.

## Gates (this tree, f404d740, fresh helpers built)

- ic_invalidation 17/0, tier_seam 12/0, tierup_race_stress 10/0
  (61s full run), risk4_ic_version 11/0, issue172_dict 13/0,
  issue179 21/0 (serial; parallel flake pre-existing gh #192)
- ap-codegen-native 147/0
- ap-run full battery --release --test-threads=1: 732 passed / 0 failed
- ap-obj --release: 139/0 (probe_cache_stagec 8/0 unchanged + new
  probe_cache_stagec_mk 10/0: warm/hit exactness, epoch gate, thrash
  exactness, cross-dict fence, address-reuse fence, non-smi not
  admitted, negative keys, in-loop mutation, churn cross-check vs
  get_hashed, concurrent multi-key readers/one-writer stress)
- fmt clean on touched files (ap-obj lib pre-existing ap-run fmt drift
  in OTHER files is not from this branch — verified: rustfmt --check
  on jit_hook.rs and ap-obj lib are clean)

## Files

- crates/ap-obj/src/dict.rs — MkRow + PROBE_ROWS TLS table +
  mk_probe_get_hashed/mk_commit/clear_mk_rows + mk_probe_stats;
  bump_epoch clears the table
- crates/ap-run/src/jit_hook.rs — mk-first ordering in the
  dict-subscript seam; mk counters on the stats line
- crates/ap-obj/tests/probe_cache_stagec_mk.rs — 10 soundness tests
- crates/ap-obj/tests/probe_cache_mk_bench.rs — isolated micro
  (evidence, kept)

## Honest gaps / follow-ups

1. The 32k-distinct bench rows CANNOT move on any bounded committed-
   row cache — proven twice now (Stage C mono 0%, Stage C2 table
   thrash). If a row win is ever required, the lever is a
   dict-storage-side read path (the smi_get_arm terminal is already
   sub-10ns; the residual is the boxed loop ABI), not more cache.
2. The mk terminal is ~1.8x slower than the locked path on thrash
   shapes (16.5 vs 9ns isolated). A cheap improvement if anyone cares:
   record per-site miss counts in the cell's `extra` word and stop
   attempting mk after N consecutive table misses (pon disable
   posture). Not done here — the numbers above include the overhead
   and it is bounded (~7ns/op on a shape that is itself a small slice
   of the row).
3. Str-key admission to the table would need a liveness-proofed
   stamp (Arc ptr reuse hazard); left out deliberately (leaf scope
   note), the mono cache covers repeated-str.
