# Wall 3: prefix Subscript admission (boxed-prefix d[k]) — Implementation Leaf

> **For the implementing agent:** DISPATCH INSTRUCTION: implement this leaf end-to-end as specified below.
 You are the implementer for this leaf.
> Implement ALL tasks below using TDD (pins first). Do NOT commit — the
> orchestrator handles all git operations after review. Do NOT use read_file
> on existing source files — explore with grep/cat. Write once and stop.
> Work in /private/tmp/plan-268 on branch plan/dict-walls-268. REQUIRES leaf
> 02 landed and pushed.

## Meta

- **Parent:** master.md
- **Scope:** Admit `Inst::Subscript` into the BOXED PREFIX (blocks [0,E))
  under a narrow plan-time verified shape — the dc43693e LoadAttr/view-mint
  template — with the miss-idempotence (re-run-safety) argument stated at
  the prefix level and pinned.
- **Dependencies:** 02-yield-classification.md (landed; the proof shape
  iterates big keys end-to-end through prefix + region).
- **Estimated Context:** ~75K
- **Budget:** wall 30m | tool calls 110 | thinking full
- **Budget exceptions:** C6 gate set (~25m) declared sweep.
- **Concurrency Group:** C (first of two)
- **Issue:** gh #268 wall 2; Stage B' spec §1.4 (explicitly deferred here).

## Goal

`prefix_eligible_inst` (region.rs:83-99) has NO Subscript arm: a `d[k]` in a
prefix block keeps the whole region demoted to the twin. The dc43693e
precedent (prefix admits LoadAttr + zero-arg view-mint Call under plan-time
shape verification + a re-run-safety argument) is the template. The weaker
part vs LoadAttr purity: a Subscript whose guard failed "consumed nothing"
on the fast path is not quite LoadAttr's purity — the prefix runs the BOXED
baseline arm (`apjit_h_subscript`, clif.rs:1312-1326), which CAN raise
(KeyError) and CAN observe/skip on mutation. The prefix-level re-run-safety
argument must be: the twin re-executes the failing block from its own boxed
state; a boxed d[k] that raised in the prefix parks the exception (the twin
raise_target routes there) — re-execution is safe iff the subscript produced
no side effect before failing, which holds for dict reads (probe-only) but
must be pinned, including the raise-in-prefix precedent
(master open question 2).

## Context

- Template commit: dc43693e ("fix(gh #259): values() iteration tiers up —
  prefix admits the dict-view mint"). Its shape: plan-time verification in
  block_prefix_eligible + a narrow prefix_eligible_inst arm + emitter arm in
  emit_prefix_block + structural pin.
- Prefix machinery: crates/ap-codegen-native/src/region.rs:83-99
  (prefix_eligible_inst allowlist), region.rs:106-160
  (block_prefix_eligible — the D4 dict-init + gh #259 view-mint Call
  admissions live HERE, positional pairing), optimizing.rs:204-257
  (region_prefix_admissible — the demotion gate), clif.rs:3000+
  (emit_prefix_block — runs the EXISTING boxed helper arms; site_cursor
  replays site ids in block order).
- A prefix Subscript needs NO new helper and NO new emitter inst arm IF the
  baseline boxed arm already handles Inst::Subscript in emit_prefix_block's
  walk — VERIFY this first (the prefix walk dispatches insts through the
  same match as the baseline; if Subscript falls into a `_ =>` bail there,
  an arm must be added mirroring clif.rs:1312-1326).
- Feedback plumbing: subscript_site_index (region.rs:224-238) gives the
  deterministic site id; the prefix's site_cursor (clif.rs:3016-3025) walks
  the same order — the Mono(Dict, IntI64) snapshot for a prefix-carried
  subscript is already recorded by the baseline arm.
- Re-run-safety subtleties to pin:
  (a) failed guard/miss → boxed arm raises KeyError in the prefix → parked
      via check_status's raise_target → twin continues at the raise;
      re-executing the block must be idempotent (dict read = pure probe).
  (b) global receiver rebound to non-dict between prefix runs → the boxed
      arm's subscript_dispatch re-checks (exact, no new guard state).
  (c) a d[k] whose LATER same-block inst fails → twin re-runs the whole
      block; the earlier d[k] result is dropped (slot overwritten — the
      IterNew/D4 precedent), and a KEYERROR from the re-run must produce
      identical bytes (the read is side-effect-free).
  (d) dict mutated between prefix run and twin re-run → the re-run's read
      answers from the CURRENT dict (same as any boxed re-execution —
      CPython-visible semantics identical because the region never
      committed a value the twin didn't recompute).

## Verified Anchors

All grep-verified against origin/main @ 7fc3f5c2:

- crates/ap-codegen-native/src/region.rs:60-99 — the re-run-safety comment block + `prefix_eligible_inst` allowlist (no Subscript arm today).
- crates/ap-codegen-native/src/region.rs:106-160 — `block_prefix_eligible` (D4 dict-init + gh #259 view-mint Call admissions; terminator allowlist at :144-160).
- crates/ap-codegen-native/src/region.rs:164+ — `boxed_prefix` (the [0,E) block walk).
- crates/ap-codegen-native/src/optimizing.rs:204-257 — `region_prefix_admissible` (demotes regions whose prefix carries ineligible insts).
- crates/ap-codegen-native/src/clif.rs:3000-3025 — `emit_prefix_block` head (site_cursor replay walk).
- crates/ap-codegen-native/src/clif.rs:1312-1326 — baseline twin `Inst::Subscript` arm (apjit_h_subscript + check_status raise route) — the arm a prefix d[k] runs.
- crates/ap-codegen-native/src/region.rs:218-238 — StoreSubscript/Subscript site-id walk (`subscript_site_index`).
- crates/ap-codegen-native/src/region.rs:246-257 — `mono_dict_int_site` (the Mono(Dict, IntI64) probe reused for prefix verification).
- crates/ap-codegen-native/src/region.rs:987-1000 — `first_disqualifier` — "subscript (site feedback not Mono(Dict,Int))"; extend for prefix-specific disqualifier strings if the new verification needs its own reports.
- crates/ap-codegen-native/tests/tier1_values_tierup.rs — the gh #259 precedent pin suite; model the new pins on it.
- crates/ap-codegen-native/tests/tier1_prefix_exec.rs — the prefix-exec pin suite; extend.
- dc43693e — the template commit (`git show dc43693e` to read its diff shape).

## Interface Contracts (From Parent)

### What This Leaf Exposes

- C4: `prefix_eligible_inst` gains a NARROW `Inst::Subscript` arm admitted
  ONLY under block_prefix_eligible-level verification:
  site snapshot Mono(Dict, IntI64) at subscript_site_index, obj temp ∈
  dict_guard_slots-class (or the region.rs:368-372 global-lever shape —
  verify the prefix-side equivalent exists; if a prefix-level global
  dict-receiver check does NOT exist, admit only local-slot receivers this
  leaf and note the gap). Fail-closed otherwise, first_disqualifier strings
  extended. No new helper; prefix runs apjit_h_subscript (boxed, exact).

### What This Leaf Consumes

- C6 (landing + gate discipline) — master.md.

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | Structural pins (tests only) | Create: crates/ap-codegen-native/tests/tier1_prefix_subscript.rs | `cargo test -p ap-codegen-native --release --test tier1_prefix_subscript` | a body whose prefix carries d[k] currently demotes (region_prefix_admissible false) — pins assert the ADMITTED behavior | pins: (a) prefix d[k] (local dict slot, Mono(Dict,IntI64)) admits → region forms with E>0 + FAST_EXECS advance (the [TIER1-STATS] fast-exec attribution), (b) fail-closed: non-Mono site / cross-block callee-shape / Obj-key temp keeps demotion with the extended first_disqualifier string, (c) miss-idempotence: prefix d[k] that misses → KeyError bytes identical between tree and adaptive, re-run-safe (block re-executed, no double effect), (d) raise-in-prefix: the KeyError raise route from emit_prefix_block's check_status parks + twin continues byte-exact | Given a prefix-eligible d[k]; When the region tiers up; Then the prefix executes the boxed subscript and FAST_EXECS advance; Given any non-conforming shape; Then demotion + disqualifier string |
| T2 | Plan-time verification + arm | Modify: crates/ap-codegen-native/src/region.rs (prefix_eligible_inst + block_prefix_eligible + first_disqualifier; update the region.rs:60-61 comment block), crates/ap-codegen-native/src/clif.rs (ONLY if emit_prefix_block needs an explicit Subscript arm mirroring the baseline; comment updates) | same as T1 | — | the narrow arm + verification live where dc43693e put its equivalents; the re-run-safety argument (a)-(d) written into the comment above the arm | Given T1 pins; When the arm lands; Then GREEN; demotion cases keep the exact old strings where shared |
| T3 | Differential battery | Create: crates/ap-run/tests/probes/prefix_subscript.py + driver | `cargo test -p ap-run --release --test prefix_subscript_differential` | — | shapes: prefix d[k] then region loop (E>0), d[k] miss in prefix (KeyError), d[k] after del (mutation), global-receiver d[k] (expect demotion if not admitted — assert the DEMOTION is byte-exact too), prefix d[k] + region StoreSubscript composed (uses leaf-01 seam) — byte-exact vs /opt/homebrew/bin/python3.14 under tree / adaptive / APX_NO_RAW_GETITEM=1 | Given any config; When the battery runs; Then byte-exact vs CPython 3.14.7 |
| T4 | Bench artifact | Create: tests/bench/tier1/gh268_prefix_subscript_bench.json | quiet-window, load < 4, 3× medians | — | a shape whose d[k] sits in the prefix block and thrashes today (gh #268's revisit-condition row) now executes the prefix fast-path (FAST_EXECS advancing) and lifts off the boxed floor; record honestly — if no committed row matches this shape, the NEW probe file documents the win and no committed row claim is made | Given load < 4; When the shape runs; Then FAST_EXECS>0 + medians recorded with the A/B evidence |

## Self-Verification Checklist

- [ ] T1-T4 implemented; pins GREEN; differential byte-exact in all 3 configs
- [ ] Contract C4 exact: narrow arm, verification at block level, fail-closed
- [ ] LoadAttr/view-mint admissions (gh #259) untouched — diff proves
- [ ] No new helper; baseline apjit_h_subscript semantics untouched
- [ ] Non-admitted shapes (global receiver, if excluded) still demote byte-exact
- [ ] No debug artifacts; no line-number corruption

**DO NOT COMMIT.** Orchestrator pathspec: region.rs, clif.rs (if touched),
the new test file, probe, bench artifact.

## Completion Report Format

1. **Files touched:** [paths]
2. **Verify command + output:** [last 20 lines]
3. **Global-receiver decision:** [admitted with prefix-level check / deferred — rationale]
4. **Deviations:** [none / list]

## Review Checklist (For Review Agent)

- [ ] Every task row implemented; pins + differential green
- [ ] The re-run-safety argument is WRITTEN (comment) and PINNED (T1 pin (c)/(d)), not asserted
- [ ] dc43693e shape followed (verification at block level, not scattered)
- [ ] Fail-closed boundaries intact; gh #259 admissions untouched
- [ ] No scope creep; no debug artifacts

Output: APPROVED or specific gaps.

## Notes

- The staged-b' spec's §1.4 warning is the design constraint: "the
  miss-idempotence argument is weaker than LoadAttr's purity and needs its
  own pin" — T1 (c)/(d) ARE that pin; do not ship without them.
- If emit_prefix_block's inst walk routes Subscript into a catch-all bail,
  add the arm mirroring clif.rs:1312-1326 EXACTLY (same helper, same
  site_cursor.next() id, same check_status route) — no new machinery.
- StoreSubscript stays OUT of the prefix (store is not idempotent on
  re-run) — do not admit it; if a probe shape seems to want it, stop and
  report.
