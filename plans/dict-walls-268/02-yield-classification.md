# Wall 2: iter YIELD i64-domain classification — Implementation Leaf

> **For the implementing agent:** DISPATCH INSTRUCTION: implement this leaf end-to-end as specified below.
 You are the implementer for this leaf.
> Implement ALL tasks below using TDD (pins first, RED on the un-widened
> classification). Do NOT commit — the orchestrator handles all git
> operations after review. Do NOT use read_file on existing source files —
> explore with grep/cat. Write once and stop. Work in /private/tmp/plan-268
> on branch plan/dict-walls-268. REQUIRES leaf 01 landed and pushed.

## Meta

- **Parent:** master.md
- **Scope:** Widen `h_iter_next_t`'s boxed-pull yield classification from
  Smi-only to the i64 domain, so loops over iterators producing
  i64-magnitude values (e.g. the widened store/get seams' big-key shapes)
  stop sentineling per element.
- **Dependencies:** 01-store-seam.md (landed; shares the runtime.rs
  counter/emit regions and provides the big-key proof shape).
- **Estimated Context:** ~55K
- **Budget:** wall 20m | tool calls 70 | thinking full
- **Budget exceptions:** the orchestrator's post-review C6 gate set (~25m)
  is a declared bounded sweep.
- **Concurrency Group:** B
- **Issue:** gh #268 wall (Stage B' discovery: the i64-domain loop-value
  sentinel); NEXT-196-RAWPULL ledger adjacency.

## Goal

`h_iter_next_t`'s boxed arm classifies the produced value Smi-only
(`is_smi = matches!(v, Value::Int(Smi(_)))` — runtime.rs:2298): a loop
variable receiving an i64-magnitude value takes GUARD_FAIL_SENTINEL per
element ("boxed value; branch on truthy(st)" — runtime.rs:2316), paying the
boxed floor on every step and, in a big-key end-to-end proof shape, feeding
the deopt backoff. The raw seam (dict keys/values) is smi-parked by design
(RawKeyPull::NonSmiKey invalidates) — that stays. This leaf widens ONLY the
boxed arm's classification: `Value::Int(Big(b))` with i64 magnitude yields
the raw i64 exactly like a Smi. Everything else (Str/Float/Obj/
Big-beyond-i64/None) keeps the sentinel. Emitter untouched; the st-slot
contract is untouched.

## Context

- The typed loop's fast edge consumes a RAW i64 (bits 0..60+ contract is
  actually the full SSA i64 register — the raw iter path returns plain i64).
  The D5 hot path returns the Smi payload; a Big-with-i64-magnitude can ride
  the identical register width. The invariant to update in comments: "every
  value a region register can hold is a real smi" → "real i64 int" — check
  the IsNone-fold interaction: None still sentinels, so the fold's soundness
  carries unchanged (Stage B' §2.2 precedent note).
- The value slot write-through already happens BEFORE classification
  (runtime.rs:2299-2300: `ctx.slots[dst] = v;`), so widening the classifier
  changes only the RETURN — no slot semantics.
- The raw seam's NonSmiKey invalidation (jit_hook.rs:1005-1010) is a
  DIFFERENT layer: a mixed dict's keys cursor goes boxed; with this leaf the
  boxed arm then serves i64-magnitude keys on the fast edge instead of
  sentineling them. That is the composed win: raw claims the smi run, the
  widened boxed arm serves the rest without leaving the typed path.
- Feedback/probe layer already i64-clean: infer.rs (IntI64, IterVal) Mono
  hotness arm — crates/ap-codegen-native/src/infer.rs:265-270; no probe
  change.

## Verified Anchors

All grep-verified against origin/main @ 7fc3f5c2:

- crates/ap-codegen-native/src/runtime.rs:2231-2320 — `h_iter_next_t` full body; :2252-2267 the raw first-try arms (Smi/SmiVal — UNTOUCHED); :2281-2318 the boxed arm; :2298 the `is_smi` Smi-only classifier; :2316 the GUARD_FAIL_SENTINEL return.
- crates/ap-codegen-native/src/runtime.rs:2173-2203 — TIER1_ELEM_STEPS / TIER1_RAW_STEPS / TIER1_RAW_VAL_STEPS + readers — patterns reused; ELEM_STEPS advances in both classification arms already.
- crates/ap-codegen-native/src/runtime.rs:1979-1990 — the raw-seam encoding comment ("raw smi in bits 0..60, ITER_EXH on exhaustion") — extend the comment to note the boxed arm now serves the i64 remainder; do NOT change the encoding.
- crates/ap-codegen-native/src/infer.rs:265-270 — the (IntI64, IterVal) Mono hotness arm — already i64-domain; comment-only if touched.
- crates/ap-obj/src/int.rs — `Int::to_i64()` (the Big→i64 classification primitive the widened arm uses; same call the widened get seam makes at runtime.rs:1602-1605).
- crates/ap-run/src/jit_hook.rs:1005-1010 — RawKeyPull::NonSmiKey cache invalidation — the mixed-dict story this leaf completes; UNTOUCHED.
- crates/ap-codegen-native/src/clif.rs:2426-2450 — the fused DictGet arm's raw-key register use — the downstream consumer proving i64 registers are already the region norm.

## Interface Contracts (From Parent)

### What This Leaf Exposes

- C3: `h_iter_next_t` boxed-arm classification = {Smi(v) → v, Big(b) with
  `to_i64()`=Some(v) → v, everything else → GUARD_FAIL_SENTINEL}. No
  signature/helper/counter change; no new stats line (ELEM_STEPS already
  advances; the A/B lever for this leaf is the raw seam's
  APX_NO_RAW_ITER, which must not change either arm).

### What This Leaf Consumes

- C6 (landing + gate discipline) — master.md.
- Leaf 01's widened store seam for the end-to-end big-key proof shape.

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | Structural pins (tests only) | Create: crates/ap-codegen-native/tests/tier1_iter_i64.rs | `cargo test -p ap-codegen-native --release --test tier1_iter_i64` | an iterator yielding i64-magnitude values in a typed loop currently sentinels per element (no fast-edge classification arm exists to observe) | pins: (a) typed loop over i64-magnitude values compiles + classifies fast-edge (ELEM_STEPS==n, zero per-element sentinels via a sentinel-counter probe or SEAMDBG absence), (b) Big-beyond-i64 value → sentinel → twin exactly, (c) Str/None values → sentinel exactly, (d) raw seam still claims smi runs and the widened boxed arm serves the non-claimed remainder (composed shape) | Given the widened classification; When a loop yields i64-magnitude values; Then every step rides the fast edge; Given a Big-beyond-i64 yield; Then exact twin continuation |
| T2 | Widen the classifier | Modify: crates/ap-codegen-native/src/runtime.rs:2281-2318 (+ comments at :1975-1990, infer.rs:265-270) | same as T1 | — | `let raw = match &v { Value::Int(Smi(s)) => Some(*s), Value::Int(Big(b)) => b.to_i64(), _ => None }`; Some ⇒ fast-edge return with ELEM_STEPS advancing (the slot already holds v); None ⇒ the exact existing sentinel arm | Given T1 pins; When the classifier widens; Then all GREEN and the raw arms byte-identical |
| T3 | Differential battery | Create: crates/ap-run/tests/probes/iter_i64_loop.py + differential driver | `cargo test -p ap-run --release --test iter_i64_differential` | — | loops over: dict big-keys post-build (2^62, the leaf-01 shape), list of i64 ints, range with big bounds, mixed smi/i64 dict, Big-beyond-i64 element mid-loop (exact twin), mutation mid-loop on dict — byte-exact vs /opt/homebrew/bin/python3.14 under tree / adaptive / APX_NO_RAW_ITER=1 / APX_NO_RAW_ITER=1+APX_NO_RAW_GETITEM=1 | Given any config; When the battery runs; Then byte-exact stdout/rc vs CPython 3.14.7 |
| T4 | Bench artifact | Create: tests/bench/tier1/gh268_iteri64_bench.json | quiet-window runs, load < 4, 3× medians | — | the composed big-key shape (build with leaf-01 seam → iterate → subscript-read loop) shows ELEM_STEPS==n across BOTH loops and step-time at the D7 one-call-per-element floor for the raw-served run; artifact schema follows gh196_getseam_bench.json | Given load < 4; When the composed shape runs; Then counters prove the no-sentinel path; medians recorded |

## Self-Verification Checklist

- [ ] T1-T4 implemented; pins GREEN; differential byte-exact in all 4 configs
- [ ] Contract C3 exact; raw arms (runtime.rs:2245-2267) byte-identical (diff proves)
- [ ] NonSmiKey invalidation (jit_hook.rs:1005-1010) untouched
- [ ] st-slot writes on exhaustion/exception arms unchanged
- [ ] No new kill switch needed (none priced) — APX_NO_RAW_ITER still isolates
- [ ] No debug artifacts; no line-number corruption

**DO NOT COMMIT.** Orchestrator pathspec: runtime.rs, infer.rs (comment-only),
the two new test files, the probe, the bench artifact.

## Completion Report Format

1. **Files touched:** [paths]
2. **Verify command + output:** [last 20 lines]
3. **Deviations:** [none / list]

## Review Checklist (For Review Agent)

- [ ] Every task row implemented; pins + differential green in all configs
- [ ] Raw arms byte-identical; boxed-arm change is classifier-only
- [ ] Big-beyond-i64/Str/None still sentinel exactly (pin (b)/(c) inspected)
- [ ] No scope creep; no debug artifacts

Output: APPROVED or specific gaps.

## Notes

- Do NOT touch the raw seam's smi claim (RawSmiStep::Smi/SmiVal) — extending
  raw to i64/big is wall 4-adjacent but NOT priced here; a dict whose keys
  are i64-Big goes boxed and now stays fast-edge via this leaf.
- The `(IntI64, IterVal)` feedback arm means a loop that yields i64 values
  ALREADY records the right hotness (infer.rs:265-270) — if a pin shows the
  region never forming for a big-value loop, look at `has_int_hotness`
  callers, not this arm (stop and report if so).
