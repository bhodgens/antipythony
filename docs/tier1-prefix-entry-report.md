# Tier-1 boxed-prefix fast-path entry leaf (the perf-t1loop continuation)

## Verdict: LEVER LANDED + EXECUTES byte-exact, all gates green. The P09
bench rows remain honest NO-WIN (the workload's bigint keys defeat a
smi-typed region; the deopt backoff correctly disables). The smi-key
control shape proves execution with a ~2.7x tier-0 win on the iter row;
the residual floor is the per-access seam call cost (the next-tier
lever, already priced).

## What landed (3 commits on plan/t1-loopbody)

- f08d7a92: the prefix lever. plan_function SUPERSEDES the entry==0
  demotion: a region rooted at E > 0 is retained when every block in
  [0, E) is prefix-eligible (pure-or-idempotent insts: Const, LoadLocal,
  StoreLocal, LoadGlobal, IterNew, OsrPoll — re-executable by the twin)
  and the entry's only outside predecessor is block 0. emit_fastpath_body
  gains the prefix emitter: blocks [0, E) run through the EXISTING boxed
  helper arms inside the same fast-path CLIF function, with the twin's
  site ids (SlotPlan replay) and name ids (first-appearance replay).
  Raise/helper-failure edges park twin_start = failing block + status 2
  (CONTINUATION, never restart); the edge into E lands on the guard
  chain. guard_or_cont: EVERY region guard/typed-op failure parks
  twin_start = the failing block (mid-For-loop failures can no longer
  re-iterate a consumed iterator); E==0 entry guards keep twin_start = 0
  (the historical twin-from-top, bit-for-bit). h_iter_next_t: the typed
  IterNext member — same host stepper, boxed dst/st write-through, raw
  smi out + flag bits (exhaustion 1<<62, non-smi sign bit, exception
  1<<61); non-smi yields branch boxed on truthy(st) and continue in the
  twin AT THE BODY BLOCK. Dict-aware entry guards (h_slot_dict_v for
  slots the region reads as Subscript/DictGet obj operands —
  dict_guard_slots; their in-region loads emit no smi guard). Dict-
  valued global receiver admission: LoadGlobal with Mono(Dict,_)
  feedback whose dst feeds only Subscript/DictGet obj operands is
  region-eligible (fresh global load through the real helper; per-access
  seam tag re-checks). TIER1_FAST_EXECS + h_fastpath_exec_note: the
  attribution counter.
- bf77411a: tests/tier1_prefix_exec.rs — 4 EXECUTION pins (exec counter
  advances; exhaustion exact; mid-loop guard failure continues with
  every element yielded exactly once; all-str loops count exactly via
  twin continuation). guarded_slots excludes region-written locals
  (StoreLocal targets are unbound at entry — an entry smi guard on the
  For-target k sentinels instantly).
- e1312758: two runtime-found correctness fixes + the snapshot widening:
  (1) the fused DictGet seam read a STALE key slot (the key temp's
  LoadLocal wrote only SSA) — every probe missed; the arm now refreshes
  the key slot from the guarded register via h_store_smi first.
  (2) the non-fused IsNone fold (`is not None` → `x != 0`) was UNSOUND
  for int 0 (d[0]=0 lost one count: 4095 vs 4096). Exact constant fold:
  region registers provably never hold None (guards sentinel, seams
  deopt, non-smi constants excluded) — `is not None` → 1, `is None` → 0.
  The fused pair's IsNone (the one operand that CAN be None) is consumed
  by the seam and never reaches the arm. (3) FeedbackCell::snapshot
  widens single-tag Mono to Some((a, Other)) — the dict-global admission
  needs the receiver tag; pair-shape consumers never see the synthetic
  Other (those sites always record two tags).

## Byte-exactness

All 7 filed probes (dict_getitem_loop, dict_get_loop, fused_isnot_none,
str_key_sideexit, midloop_guard_fail_iteration, dict_subscript_typeerror,
none_value_exactness) + 2 hot-loop probes (hot_attr, hot_small) run
byte-identical (stdout and rc compared SEPARATELY) across CPython 3.14.7,
APX_TIER=tree, APX_TIER=adaptive — INCLUDING adaptive runs where the
fast path executes thousands of iterations per call.

## Gates (release, CARGO_TARGET_DIR=/private/tmp/t1loopbody-target,
CARGO_INCREMENTAL=0, HEAD e1312758 at start and end of every gate run)

- ic_invalidation 17/0, tier_seam 12/0, tierup_race_stress 10/0 serial,
  risk4_ic_version 11/0, issue172_dict 13/0, issue179 21/0 serial
- ap-codegen-native full: 14 suites, all green (incl. the 4 new exec
  pins + the 4 prior structural pins)
- ap-run full battery serial: 674 passed / 0 failed

## Bench rows (3-run medians, adaptive tier; load 6-10 documented — the
## quiet-window bar was NOT met; external load, not our lanes)

P09 as probed (keys = i*2654435761 % 2^62 — mostly BIGINTS):
- dict.get 0.107x (leaf 0.089x), dict.getitem 0.107x (0.104x),
  dict.iter 0.118x (0.098x) — NO-WIN, unchanged in noise. TIERUP-STATS:
  disabled=3 after the probe — every iteration side-exits on the bigint
  keys (exactness contract working); the backoff correctly disables.
- The 32k variants match within noise.

Attribution control (smi-domain keys, list(range(32768)); tier1=3
installed + retained, TIER1_FAST_EXECS advancing — execution PROVEN):
- dict.get_smi 0.14x, dict.getitem_smi 0.11x — marginal vs the tier-0
  baseline; NO-WIN vs the >=0.5x bar.
- dict.iter_smi 0.30x — ~2.7x over the tier-0 0.107x baseline (the
  typed IterNext removes the per-element boxed dispatch — the clearest
  lever win) but still below the bar.

## Honest gaps

1. P09 rows NO-WIN as filed. The residual floor is the per-access seam
   CALL cost: ~4 helper calls per element (slot guard, dict probe,
   store, iter step) against CPython's inline bytecode. The next-tier
   lever (unboxed slots / inline dict probing — already priced in the
   record) owns it.
2. The bench probe's bigint keys mean tier-1 can never hold that
   workload; a smi-keyed workload variant would need a probe change
   (out of this leaf's scope; the p09_dict.py probe is shared with the
   CPython differential harness).
3. Bench loads 6-10 (quiet-window bar <4 not met; external lanes).
4. The deopt thrash machine interacts with loop-heavy bodies whose
   FIRST call side-exits mid-loop: the fast path runs the prefix +
   one IterNext, hands off, and the epoch counter climbs — correct
   (disables after threshold) but worth revisiting if a future lever
   makes mid-loop side-exits rare.
