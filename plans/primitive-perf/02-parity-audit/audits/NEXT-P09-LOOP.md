# NEXT-P09-LOOP — perf-P09 bytecode-loop dispatch floor: LANDED (smi-compare + identity-is fast paths)

Session: 2026-12-03, worktree `/Users/caimlas/git/.wt/perf-p09-loop`
(branch `perf-p09-loop` @ base `d4db51c7`). One lever scope: the
per-instruction overhead of `bytecode_interp.rs::run_frame` (the tier-0
dispatch floor the P09-DICT no-win record handed off).

## 1. Measured per-instruction breakdown (probe-first discipline)

Probe battery: `/tmp/p09_breakdown.py`, `/tmp/p09_cmp.py` (loop shapes at
N=65536, best-of-5 ns/elem, named module-level functions -> bytecode
dispatch; same emit protocol as tests/bench/primitive/probes/p09_dict.py).
Base = clean tree @ d4db51c7 (fresh `target-p09-base` release build,
binary mtime > all crates/ mtimes).

| probe shape | base ns/elem | instrs/elem | per-instr floor |
|---|---|---|---|
| b1.for_range_pass (`for i in range(N): pass`) | 16.1 | ~2 | ~8 |
| b3.for_range_counter (LoadFast/BinOp/StoreFast) | 24.7 | ~3 | ~8 |
| b5.dict_iter (`for k in d: n=k`) | 28.8 | ~3 | ~10 |
| b6.get_subscr (`x = _L[i]`) | 55.4 | ~6 | ~9 |
| b0.while_counter (`while i<N: i+=1`) | 66.6 | ~9 | ~7.4 |
| c0.for_range_if (Smi `i < K` + JumpIfFalse) | 70.9 | ~4 | ~18 |
| c4.while_lt (`while i < N: s=1; i+=1`) | 76.9 | ~10 | ~7.7 |
| b7.store_subscr (`d[i] = i`) | 77.9 | ~7 | ~11 |
| c1.for_range_isnone (`if _L[i] is not None`) | 75.4 | ~7 | ~11 |

CPython 3.14 same shapes: b0=15.0, c0=13.3, c4=16.2, b5=6.8, b6=26.5,
b7=28.0 ns/elem. Pure dispatch floor is ~7.4-8 ns/instr (CPython ~1.7) —
NOT movable without tier-1 machinery (02.05 territory), consistent with
the inherited record.

The OUTLIER was Compare: a Smi `Compare(Lt)` cost ~44ns/elem on top of
the loop (c0 70.9 vs c2 plain 25.2, ~4 instrs) — ~20+ns per COMPARE
instruction, ~2.5x the per-instruction floor. Root cause read
(interp.rs::compare_values_pub -> eval_compare_body): EVERY Compare —
even (Int::Smi, Int::Smi) — walks the full shared compare chain
(BoundMethod identity block, user_compare -> 4x special_lookup, ordering
int-subclass unpack closures, W113 tuple-derived normalization, s025
pairwise block) before the final match arm answers. BinOp has had a
guarded smi fast path since 01-core/01; Compare never got one.

## 2. Levers tried

### 2a. ForNext gen_id mutex (attempted, kept at modest value)

The ForNext arm locked the handle's `gen_id: Mutex<Option<u64>>` TWICE
per loop step (peek + cached_ok re-read) plus the state mutex. Replaced
with a payload-address identity cache seeded at GetIter (ids are
never reassigned on a live handle; every gen_id write site is a mint
site; the operand stack holds the Gc for the whole loop; cache
invalidated on address miss AND at the exhaustion pop to prevent
recycled-address aliasing). Measured effect: NEUTRAL within noise
(3-leg interleaved medians, geomean after/base 1.004 on the floor
probes) — an uncontended Mutex lock/unlock pair on Apple platforms is
~1ns; the two redundant locks were real but tiny. KEPT (removes 2 of 3
mutex round-trips per loop step; correctness-gated, all suites green).

### 2b. Smi Compare fast path (LANDED — the lever)

`fast_smi_compare` (bytecode_interp.rs): (Int::Smi, Int::Smi) x
{Lt,LtE,Gt,GtE} answers with the machine comparison. The guard IS the
semantics: two raw Smis can never dispatch user slots, int-subclass
payloads, or bound-method identity in the shared walk (those branches
all match Obj/Float/Bool shapes). Eq/NotEq deliberately EXCLUDED (the
`==` rows in P09 shapes ride `is not None`/None-identity, and equality
keeps one canonical route through values_eq). No-clone peek via stack
refs, truncate(n-2) + push — same shape as the BinOp arm.

### 2c. Identity Is/IsNot fast path (LANDED)

`fast_identity_compare`: Is/IsNot on immediate-operand shapes where
value_is's answer is total — (None,None), (Bool,Bool), (Int,Int) with
the -256..=256 small-int identity rule mirrored verbatim, and
mixed-immediate pairs (Int/Bool/None/Float cross) = false per value_is's
fall-through. Str/Obj/container ptr-eq shapes (incl. the NotImplemented
singleton rule) stay on the shared walk.

## 3. Before/after (3-run interleaved medians, same window, base vs after)

Floor battery (delta vs base, median of 3 legs):

| probe | base | after | delta |
|---|---|---|---|
| b0.while_counter | 66.58 | 39.19 | **-41.1%** |
| c0.for_range_if_lt | 70.82 | 43.35 | **-38.8%** (3-leg) |
| c4.while_lt | 76.86 | 49.10 | **-36.1%** (3-leg) |
| c1.for_range_isnone | 75.38 | 72.47 | -3.9% |
| b1.for_range_pass | 16.11 | 16.22 | +0.7% (noise) |
| b3.for_range_counter | 24.70 | 24.97 | +1.1% (noise) |
| b5.dict_iter | 28.75 | 28.77 | +0.1% |
| b6.get_subscr | 55.36 | 55.43 | +0.1% |
| b7.store_subscr | 77.87 | 77.81 | -0.1% |
| c2.for_range_plain (ctrl) | 25.30 | 25.45 | +0.6% (noise) |

Geomean over the 15-row battery: 0.969. The compare-heavy shapes move
36-41%; the non-compare loop shapes are unchanged within the +/-2%
leg swing (the control row confirms no dispatch regression).

P09 dict probe (3-leg medians, ns/elem at 32k): build 102.4->102.0
(-0.3%), get 118.4->115.1 (-2.8%), getitem 96.0->93.9 (-2.2%),
iter 44.6->44.5 (-0.3%) — the dict rows are dict-core+loop bound, not
compare-bound; small consistent wins, geomean 0.986.

Honest note: the earlier single-window run showed a "-37% for_range_pass"
that the interleaved re-measure exposed as machine-load drift (the BASE
binary re-measured faster in the shared window). All numbers above are
from the interleaved protocol only. The pre-existing ic_invalidation /
fix_pass failures on both binaries were the gh #71 helper-binary SETUP
class (missing `crates/ap-run/target-p09/{debug,release}` helpers) —
built the helpers and both gates went green on the final tree.

## 4. Byte-exactness verification

- `/tmp/p09_exact3.py` + `/tmp/p09_cmpsem2.py` (boundary smis incl.
  i64 min/max, -256/-255/255/256 identity, bool/int/float/bigint/str
  ordering, eq/is on all mixed immediates, chained compares, user-class
  identity + ordering TypeError text, traceback line attribution through
  compare-heavy code): AFTER stdout byte-identical to BASE, and to
  CPython 3.14 except TWO PRE-EXISTING rows (`257 is 257` / `1.0 is
  1.0`: CPython const-folds literal `is` at compile time, we evaluate
  runtime) — identical on BASE, not introduced here.
- Gates (final tree, target-p09): ic_invalidation 17/0, tier_seam 12/0,
  issue179 serial 21/0, ap-run lib 28/0, risk4_ic_version 11/0,
  bughunt_interpfix 18/0, fix_pass 20/0/1ign, issue176_range 13/0,
  issue172_dict 13/0, issue178_finally 16/0 — all green.
- p09_dict probe: row structure identical under both engines.

## 5. Verdict

LANDED. The dispatch floor itself (~7.4-8ns/instr vs CPython ~1.7) is
NOT movable at tier-0 — that part of the inherited handoff stands and
justifies the tier-1 campaign for the pure-floor rows. But the COMPARE
instruction was 2.5x the floor (a 44ns/elem outlier on the hotest loop
shapes) and that WAS a tier-0 bug-scale cost: guarded fast paths
recover it to ~1.3x floor. Compare-heavy loops (the common `if i < n`
shape) drop 36-41%; dict P09 rows improve 0.3-2.8%.

## 6. Files

- Modified: crates/ap-run/src/bytecode_interp.rs (fast_smi_compare +
  fast_identity_compare helpers; Compare arm fast paths; ForNext
  gen_id-mutex-free handle cache seeded at GetIter + invalidation at
  miss/exhaustion).
- Probes: /tmp/p09_floor.py, /tmp/p09_breakdown.py, /tmp/p09_cmp.py,
  /tmp/p09_exact.py, /tmp/p09_cmpsem.py (session-local, not committed).
