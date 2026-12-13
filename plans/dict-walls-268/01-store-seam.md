# Wall 1: dict.build store-seam widening — Implementation Leaf

> **For the implementing agent:** DISPATCH INSTRUCTION: implement this leaf end-to-end as specified below.
 You are the implementer for this leaf.
> Implement ALL tasks below using TDD (pins first, RED on the un-widened
> seam). Do NOT commit — the orchestrator handles all git operations after
> review. Do NOT use read_file on existing source files — explore with
> grep/cat. After writing a file, do NOT read it back — write once and stop.
> Work in /private/tmp/plan-268 on branch plan/dict-walls-268.

## Meta

- **Parent:** master.md
- **Scope:** Widen the guarded dict STORE seam (`h_set_subscript_dict_t` /
  `set_host_dict_set_i64`) from the smi range to the full i64 key domain,
  symmetric with Stage B's widened get seam — the dict.build row's blocker.
- **Dependencies:** none (first landing).
- **Estimated Context:** ~85K
- **Budget:** wall 35m | tool calls 120 | thinking full
- **Budget exceptions:** the orchestrator's post-review C6 gate set (~25m)
  is a declared bounded sweep.
- **Concurrency Group:** A (sole leaf in flight)
- **Issue:** gh #268 wall 1

## Goal

Stage B' (5d476310) widened the guarded dict GET to the full i64 domain; the
STORE seam kept its smi range gate, so the committed dict.build row (keys =
`i * 2654435761 % (1 << 62)`, ~7/8 outside the smi domain) still sentinels
per store and thrashes to a Disabled pin — row stuck at 0.199-0.21x vs
CPython (bench_report.json:690-696; docs/primitive-perf-report.md:160,164).
This leaf: remove the range gate, keep every fail-closed boundary, add the
A/B counter + kill switch + pins, and re-measure whether the D4
typed-region decline can now be lifted (measured, not assumed).

## Context

The typed-region store path mirrors the get path exactly:
- Plan-time admission is ALREADY i64-ready: `Inst::StoreSubscript(o, k, _)`
  is region-eligible iff `temp_unboxable(info, *k)` (infer.rs SmiConst |
  SmiLocal | SmiBin all mint i64-width SSA registers) AND
  `mono_dict_int_site` (snapshot `Mono(Dict, IntI64)`) AND
  `store_obj_is_dict_slot` — crates/ap-codegen-native/src/region.rs:489-496
  (D4 admission comment at region.rs:476-488). Nothing to change at
  admission for the region body.
- The emitter arm passes the full i64 register already:
  crates/ap-codegen-native/src/clif.rs:2536-2548 (`Inst::StoreSubscript` →
  `apjit_h_set_subscript_dict_t`, `load_ssa_temp(k.0)`, guard_or_cont).
- The ONLY smi gate left is inside the helper:
  crates/ap-codegen-native/src/runtime.rs:1908-1928 —
  `h_set_subscript_dict_t` returns GUARD_FAIL_SENTINEL when
  `!(SMI_MIN..=SMI_MAX).contains(&key)` (the gate sits at runtime.rs:1913).
- The host body `set_host_dict_set_i64` closure
  (crates/ap-run/src/jit_hook.rs:748-770) already hashes any i64 key exactly
  (identity band |x| < 2^61-1 with −1→−2, ops::hash fallback) and stores
  through `PyDict::set_hashed` (dict.rs:1173) — the #172-respecting path
  (find_or_claim_safe under the state guard, abstain → snapshot replay,
  dict.rs:1195+). No smi assumption there.
- The re-key box: the key value passed to set_hashed is
  `Int::from_i64(key)` (jit_hook.rs:763) — canonicalized, same invariant the
  widened get relies on.
- Stage B' spec (the template): /private/tmp/a2-stageb-spec/STAGE-B-SUBSCRIPT-SPEC.md
  §2.2 (helper body shape), §4 (counters + kill switch + pins),
  §5 (gate-suite risk table). Read it before designing.
- D4 decline rule being re-measured: crates/ap-codegen-native/src/clif.rs:877-895
  (`compile_baseline_with_osr` returns Unsupported for any cfg carrying the
  inline `<dictcomp_acc>` desugar; the 1.54x regression measurement is
  documented in the comment). The dictcomp inline desugar itself:
  crates/ap-codegen-native/src/cfg.rs:1745-1800.

## Verified Anchors

All grep-verified against origin/main @ 7fc3f5c2:

- crates/ap-codegen-native/src/runtime.rs:1908-1928 — `h_set_subscript_dict_t` — the smi range gate at :1913 is the sole widening site in the helper.
- crates/ap-codegen-native/src/runtime.rs:1893-1902 — `HostDictSetI64` type + `DICT_SET_I64_FN` + `set_host_dict_set_i64` installer — signature UNCHANGED.
- crates/ap-codegen-native/src/runtime.rs:2210-2216 — `TIER1_SUBSCRIPT_STEPS` static + `tier1_subscript_steps()` reader — the pattern to mirror for the new store counter.
- crates/ap-codegen-native/src/clif.rs:2536-2548 — region-emitter `Inst::StoreSubscript` arm — call shape + guard_or_cont; no structural change needed (comment-only i64 wording).
- crates/ap-codegen-native/src/clif.rs:1327-1346 — baseline twin `StoreSubscript` arm (`apjit_h_set_subscript`) — owns all boxed semantics; the twin continues here; keep byte-identical.
- crates/ap-codegen-native/src/region.rs:476-496 — StoreSubscript region admission (D4) + disqualifier; plan-time admission already admits i64-key sites.
- crates/ap-codegen-native/src/region.rs:987-1000 — `first_disqualifier` — "subscript store (site feedback not Mono(Dict,Int))" string; extend only if a new disqualifier class is added (not expected).
- crates/ap-run/src/jit_hook.rs:748-770 — the `set_host_dict_set_i64` install closure (hash band + `d.set_hashed(kv, v.clone(), h)`); add the APX_NO_RAW_SETITEM gate AROUND this install.
- crates/ap-run/src/jit_hook.rs:725-745 — the `APX_NO_RAW_GETITEM` gate over `set_host_dict_get_i64` — the exact precedent pattern.
- crates/ap-run/src/jit_hook.rs:1519-1528 — the `[TIER1-SUBSCRIPT-STEPS]` nonzero-only emit — add `[TIER1-SET-SUBSCRIPT-STEPS]` after it.
- crates/ap-obj/src/dict.rs:1173-1191 — `set_hashed` (smi terminal + generic body); dict.rs:1195+ `set_hashed_generic` (find_or_claim_safe / abstain-replay loop); dict.rs:875+ `smi_set_arm`; dict.rs:800-810 `APX_DICT_SMI_TERMINAL` kill switch (in-dict layer — do NOT reuse, different layer).
- crates/ap-codegen-native/src/deopt.rs:50-53 — DEOPT_THRASH_THRESHOLD=64 / DEOPT_PIN_EPOCH=8; deopt.rs:211-268 record_side_exit — reused unchanged.
- tests/bench/primitive/probes/p09_dict.py:49,58-60,91-95,117 — make_keys (2^62 domain), workload_build dictcomp, run_size_named emits dict.build_32k.
- crates/ap-codegen-native/tests/tier1_dict_build_region.rs — the D4 structural pin suite to extend.
- crates/ap-codegen-native/tests/tier1_subscript_raw.rs — the Stage B' get-side pin suite; model the store pins on it.

## Interface Contracts (From Parent)

### What This Leaf Exposes

- C1 (widened helper): `h_set_subscript_dict_t(ctx, obj, key: i64, v) -> i64`, no smi gate, GUARD_FAIL_SENTINEL on every failure class, 1 on claim.
- C2 (kill switch + counter + stats):
  - env `APX_NO_RAW_SETITEM=1` gates ONLY the `set_host_dict_set_i64` install (jit_hook.rs:748 block).
  - `pub static TIER1_SET_SUBSCRIPT_STEPS: AtomicU64` + `pub fn tier1_set_subscript_steps() -> u64` (runtime.rs, next to TIER1_SUBSCRIPT_STEPS at :2210).
  - stats line `[TIER1-SET-SUBSCRIPT-STEPS] steps=N`, nonzero-only, after jit_hook.rs:1528.

### What This Leaf Consumes

- C6 (landing + gate discipline) — master.md; the orchestrator runs it.

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | Write structural pins (tests only) | Create: crates/ap-codegen-native/tests/tier1_store_seam_raw.rs | `cargo test -p ap-codegen-native --release --test tier1_store_seam_raw` | big-key (2^62) store shape sentinels per store under the current smi gate (counter never advances / twin serves) | pins define the widened behavior: (a) big-key region store compiles + seam serves a 2^62 store (counter == n), (b) fail-closed: non-int-key site keeps the block boxed via first_disqualifier, (c) unhashable KEY via a boxed-value producer deopts (never reaches the probe), (d) del-mid-loop shape (mutation epoch) exact | Given the widened seam; When a region store with keys ~2^62 runs; Then [TIER1-SET-SUBSCRIPT-STEPS] == n and byte-exact output vs the tree tier |
| T2 | Widen the helper | Modify: crates/ap-codegen-native/src/runtime.rs:1908-1928 | same as T1 | — | smi range gate removed; doc comment updated (mirror the widened get's comment at runtime.rs:1519-1544 incl. the variant-match/magnitude note for VALUES — but note: the VALUE here is stored VERBATIM from its ctx slot, no classification, no re-box: the store writes `ctx.slots[v]`'s boxed value through set_hashed unchanged) | Given T1 pins; When the gate is removed; Then all T1 pins GREEN |
| T3 | Add C2 counter + kill switch + stats line | Modify: crates/ap-codegen-native/src/runtime.rs (next to :2210), crates/ap-run/src/jit_hook.rs (:748 gate, after :1528 line) | `APX_NO_RAW_SETITEM=1 cargo run ... ` A/B probe: counter flat under the switch, advancing without; `[TIER1-SET-SUBSCRIPT-STEPS]` absent when zero | — | A/B proof shape of NEXT-196-RAWPULL.md:13-14 | Given the seam wired; When APX_NO_RAW_SETITEM=1; Then SET-SUBSCRIPT-STEPS flat while the twin serves (SUBSCRIPT-DISPATCH / [TIER1-STATS] prove it), output byte-identical |
| T4 | Differential battery | Create: crates/ap-run/tests/probes/dict_store_raw.py + a differential driver (model get_seam_differential.rs) | `cargo test -p ap-run --release --test dict_store_raw_differential` | — | smi + i64-domain key loops, overwrite-in-loop, KeyError-free but unhashable-key mid-loop (TypeError exact), del-mid-loop, non-dict receiver flip, re-loop-after-side-exit — byte-exact stdout/rc vs /opt/homebrew/bin/python3.14 under tree / adaptive / APX_NO_RAW_SETITEM=1 | Given any config; When the battery runs; Then byte-exact vs CPython 3.14.7 |
| T5 | D4 decline re-measure (MEASURED verdict, not structural) | Modify: crates/ap-codegen-native/src/clif.rs:877-895 ONLY IF measured faster | `cargo run --release -p ap-cli -- bench-prim probes/p09_dict.py` style harness runs at load < 4, 3 runs, best-of-5 | — | On the widened tree, compare JIT-baseline For+store route vs tuned tree route on the bench build shape (6144 keys first, then 32k). Faster ⇒ remove/lift the decline (keep a comment with the new numbers). Slower or parity ⇒ KEEP the decline verbatim + update its comment with the re-measured date/numbers; the row target then stays pinned to what the tree route achieves — document honestly in the report | Given the widened store seam; When the build row runs adaptive; Then [TIER1-STATS] tier1≥1 retained=1 (no Disabled pin), SET-SUBSCRIPT-STEPS == nkeys on the JIT route IF the decline was lifted; IF kept, the tree route runs and the counter pin is N/A (say so explicitly) |
| T6 | Committed-row bench target | Modify: tests/bench/tier1/ (add gh268_storeseam_bench.json artifact) | bench run at load < 4, quiet window; medians over 3 runs | — | dict.build/dict.build_32k: 0.21x → **0.5x+ on the JIT-routed shape** (if T5 lifted the decline) or the honest tree-route number otherwise; artifact JSON follows the gh196_getseam_bench.json schema (tests/bench/tier1/gh196_getseam_bench.json) | Given load < 4; When 3× best-of-5; Then median recorded with the A/B lever evidence (SETP steps or disabled=0 [TIER1-STATS]) |

Order: T1 (RED) → T2+T3 (GREEN) → T4 → T5 → T6. T5's verdict gates T6's
target wording.

## Self-Verification Checklist

- [ ] T1-T6 all implemented; pins GREEN; differential byte-exact in all 3 configs
- [ ] Contract C1 exact: signature unchanged, no smi gate, sentinel classes unchanged
- [ ] Contract C2 exact: env name, counter name, stats-line spelling
- [ ] `APX_DICT_SMI_TERMINAL` untouched (different layer)
- [ ] Baseline twin arm (clif.rs:1327-1346) byte-identical — diff proves it
- [ ] No new lock held across a lockable-eq pair (#172)
- [ ] Existing suites untouched (no edits to existing tests)
- [ ] No debug artifacts; no line-number corruption

**DO NOT COMMIT.** The orchestrator handles all git operations after review
(explicit pathspec: runtime.rs, jit_hook.rs, clif.rs IF T5 lifted, the two
new test files, the probe file, the bench artifact).

## Completion Report Format

1. **Files touched:** [every created/modified path]
2. **Verify command + output:** [pin/diff/bench commands; last 20 lines]
3. **T5 verdict:** [decline lifted / kept — with the measured numbers]
4. **Deviations:** [none / list with rationale]

## Review Checklist (For Review Agent)

- [ ] Every task row implemented; pins + differential green in all configs
- [ ] Contract C1/C2 match exactly (names, spellings, gate scope)
- [ ] #172 discipline intact; twin arm untouched; fail-closed boundaries kept
- [ ] T5 verdict is measurement-backed (numbers in the report), not assumed
- [ ] No scope creep; no debug artifacts or line-number corruption

Output: APPROVED or specific gaps with file + line references.

## Notes

- The store has NO probe-cache read path — do NOT route stores through
  mk_probe_get_hashed (that is a get-side cache; open question 4 in master).
- set_hashed's smi terminal (dict.rs:1183-1189) fires BEFORE the generic
  body for smi keys — it stays; the widened seam's set_hashed call benefits
  from it for smi keys and falls to the generic #172 loop for Big keys.
  Do not touch dict.rs in this leaf unless a measured wall demands it
  (then stop and report — out of scope).
- The value operand stays fully boxed end-to-end (`ctx.slots[v]` verbatim
  into set_hashed) — unboxing values is NOT priced; do not widen scope.
- Growth/rehash during a seam store is handled inside set_hashed
  (growth check first, reserve/no double-resize, dict.rs:462,546,881) —
  the seam adds nothing; the differential battery's 32k build covers it.
