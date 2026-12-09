# Wall 4: raw-pull to non-dict iterables — Implementation Leaf

> **For the implementing agent:** DISPATCH INSTRUCTION: implement this leaf end-to-end as specified below.
 You are the implementer for this leaf.
> Implement ALL tasks below using TDD (pins first). Do NOT commit — the
> orchestrator handles all git operations after review. Do NOT use read_file
> on existing source files — explore with grep/cat. Write once and stop.
> Work in /private/tmp/plan-268 on branch plan/dict-walls-268. REQUIRES leaf
> 02 landed and pushed (dispatches after leaf 03 by default; independent of
> 03 in code).

## Meta

- **Parent:** master.md
- **Scope:** Extend the D7 raw-cursor pull (currently dict keys/values only)
  to list/tuple/set/range iteration — killing the per-element boxed Value
  mint on the claimed shapes — per NEXT-196-RAWPULL.md's unpriced follow-up
  ledger, now priced by gh #268.
- **Dependencies:** 02-yield-classification.md (landed; shares the
  RawSmiStep consumer encoding and the jit_hook.rs raw-pull region).
- **Estimated Context:** ~75K
- **Budget:** wall 35m | tool calls 130 | thinking full
- **Budget exceptions:** C6 gate set (~25m) + bench best-of-5 probes (~10m)
  declared sweeps.
- **Concurrency Group:** C (second)
- **Issue:** gh #268 wall 3.

## Goal

`iter_next_smi_pull` (jit_hook.rs:916+) claims only DictCursor /
DictValuesCursor arms of the shared iterator state and answers
`RawSmiStep::Smi/SmiVal`; every other iterable pays the boxed stepper's
per-element Gc allocation (the cost D7 killed for dicts). This leaf extends
the claim to `IterState::Range` (iter.rs:57-62), `SharedList` (iter.rs:45),
`SharedTuple` (iter.rs:47), and `SetCursor` (iter.rs:110) — pulling raw i64
values where the element domain is int and staying
`RawSmiStep::Boxed` the moment an element is not (fail-closed per-pull, no
plan-time admission needed: the claim is a runtime shape check exactly like
the dict one).

## Context

- Consumer encoding (C5/master): `h_iter_next_t`'s raw first-try match
  (runtime.rs:2245-2267) — Smi/SmiVal advance ELEM_STEPS + path counters;
  Exhausted writes st + ITER_EXH_BIT; Exc parks; Boxed falls through to the
  boxed stepper (which owns all bookkeeping). New variants MUST keep those
  four semantics byte-identical.
- **The i64::MIN encoding collision (master open question 1 — RESOLVE HERE):**
  the raw encoding returns the value in the i64 return register with
  GUARD_FAIL_SENTINEL (= i64::MIN, runtime.rs:803) meaning failure, and
  ITER_EXH_BIT / ITER_EXC_BIT as out-of-band statuses. Range can legally
  yield i64::MIN. Design options (pick one, pin it):
  (a) new `RawSmiStep` variants that carry the value as `Option<i64>` in the
      enum payload (Smi already does: `Smi(i64)` — but the CONSUMER's
      `return k` conflicts: the sentinel value would collide with the
      failure channel at the return-register level). So the actual fix is in
      the CONSUMER contract: an iterator that can yield GUARD_FAIL_SENTINEL
      must never claim raw — pre-classify at claim/capture time (jit_hook's
      miss path inspects the range bounds / container and refuses the claim
      if GUARD_FAIL_SENTINEL is in the yield domain: range start..stop
      window; list/tuple/set: refuse if any element's i64 == i64::MIN —
      lazy check per pull: element == i64::MIN → invalidate cache + Boxed,
      the NonSmiKey precedent). Option (a-lazy) is the recommended shape —
      no encoding change, per-pull refusal mirrors NonSmiKey.
  (b) widen the return protocol to (value, status) pairs — a signature
      change to h_iter_next_t; PRICED OUT unless (a) proves impossible.
- The dict raw pull machinery to mirror: next_key_raw (dict.rs:2354+) —
  parked-on-entry, sticky Mutated, disarm-at-exhaustion, per-pull
  refusal. The SMI_CURSOR cache (jit_hook.rs:882-903) already carries a
  `values` flag distinguishing keys/values claims — extend with an arm
  discriminant the same way.
- Set iteration snapshot semantics: SetCursor snapshots the element Vec at
  FIRST PULL (iter.rs:104-110 comment) — a raw claim must either snapshot
  the i64 column the same way at first pull or Boxed per-pull; snapshot
  order/content must stay identical to the boxed arm's (pin it).
- List/tuple: SharedList/SharedTuple borrow the shared container (G1) —
  the raw pull reads element i64 payloads in place; a non-int element (or
  i64::MIN, per the encoding rule) → invalidate + Boxed.
- items(): gh #268 records items() as honest-no-win (tuple mint dominates)
  — do NOT add an items() claim; out of scope.

## Verified Anchors

All grep-verified against origin/main @ 7fc3f5c2:

- crates/ap-run/src/jit_hook.rs:860-874 — the raw-seam install gate (APX_NO_RAW_ITER).
- crates/ap-run/src/jit_hook.rs:882-903 — SmiCursorCacheEntry (id, it, values flag) + SMI_CURSOR thread-local.
- crates/ap-run/src/jit_hook.rs:916-1050 — `iter_next_smi_pull` (hit path arm matching at :942-1000; keys arm :1001-1030; values arm :1031-1050; NonSmiKey invalidation :1005-1010 pattern).
- crates/ap-run/src/iter.rs:45-47,57-62,101-110 — IterState::SharedList / SharedTuple / Range / StrChars / BytesCursor / SetCursor definitions.
- crates/ap-run/src/iter.rs:255-296 — `iterable_of` (the arms that mint each state — where a raw claim's capture probe reads the container handle).
- crates/ap-run/src/iter.rs:400-470 — next_slow's SharedList/SharedTuple/Range arms (the boxed semantics the raw pull must byte-match, incl. #176's overflow-terminate Range contract at :420-460).
- crates/ap-codegen-native/src/runtime.rs:1979-2030 — the raw seam encoding comment + RawSmiStep enum + ITER_NEXT_SMI_FN + iter_next_smi_fast cache.
- crates/ap-codegen-native/src/runtime.rs:2231-2267 — the consumer's raw first-try match (the four semantics kept identical).
- crates/ap-obj/src/dict.rs:2354-2420 — next_key_raw (protocol template: parked cursor, sticky Mutated, disarm, per-pull refusal).
- crates/ap-codegen-native/tests/tier1_d7_rawcursor.rs — the D7 pin suite; model new pins on it.
- crates/ap-run/src/iter.rs:169 — the DictCursor parked-rejection comment (the sticky-error channel; range/list/tuple have NO mutation channel — they are stable views; set snapshot is stable post-first-pull; pin the "no Mutated path for these arms" invariant).

## Interface Contracts (From Parent)

### What This Leaf Exposes

- C5: RawSmiStep variant extensions (exact set per the leaf's design —
  minimum: keep Smi/SmiVal for dicts; add e.g. SmiRange/SmiList/... or reuse
  Smi with a per-arm counter split — the counter design mirrors
  keys/values's RAW vs RAWVAL split: one new counter per claimed family,
  e.g. TIER1_RAW_LIST_STEPS/... OR one combined TIER1_RAW_NONDICT_STEPS;
  pick, pin, document). jit_hook.rs claim extensions over
  Range/SharedList/SharedTuple/SetCursor with per-pull refusal (element not
  int, or element == i64::MIN per the encoding rule) → invalidate + Boxed.
- The i64::MIN encoding resolution: documented in the RawSmiStep comment
  block + pinned (master open question 1 closes here).

### What This Leaf Consumes

- C6 (landing + gate discipline) — master.md.

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | Resolve the i64::MIN encoding (design note + pins) | Create: crates/ap-codegen-native/tests/tier1_rawpull_nondict.rs | `cargo test -p ap-codegen-native --release --test tier1_rawpull_nondict` | no raw claim exists for non-dict arms (raw counters flat on list/range loops) | pins: (a) range claim serves a smi-range loop raw (new counter == n, ELEM_STEPS == n, zero boxed mints via the boxed-alloc-at-zero pin convention of D7), (b) range whose window contains i64::MIN → claim REFUSED (Boxed) — byte-exact, (c) list/tuple of ints claim raw; mixed list (one Str element) → invalidate mid-loop + Boxed for the remainder (NonSmiKey precedent), (d) set claim snapshots the int column at first pull, order identical to boxed, (e) list element == i64::MIN → refusal + byte-exact, (f) mutation-during-list-iter (append) → raw pull sees current contents EXACTLY like the boxed SharedList arm (Fix-C semantics) | Given the extended claim; When a list/range/set loop runs; Then the raw counter advances and output is byte-identical; Given a refusal domain; Then Boxed + exact |
| T2 | Extend the claim + variants + counters | Modify: crates/ap-run/src/jit_hook.rs (iter_next_smi_pull arms + cache entry arm field), crates/ap-codegen-native/src/runtime.rs (RawSmiStep variants if needed + new counters + readers), crates/ap-run/src/jit_hook.rs stats block (new nonzero-only lines after :1528) | same as T1 | — | per-family counters (design per C5) + the cache entry's arm discriminant; APX_NO_RAW_ITER still gates the whole install (no new switch priced — one lever isolates all raw claims) | Given T1 pins; When the arms land; Then GREEN |
| T3 | Differential battery | Create: crates/ap-run/tests/probes/rawpull_nondict.py + driver | `cargo test -p ap-run --release --test rawpull_nondict_differential` | — | list/tuple/range/set loops: smi-only, i64-mixed, i64::MIN-window range, mixed-type list, list mutated mid-loop (append/shrink), set mutated mid-loop (snapshot semantics), nested loops (two claims interleaved — the SMI_CURSOR single-slot cache is the hazard; second loop must Boxed correctly while the first stays raw or both fall back byte-exact), break mid-loop + re-pull — byte-exact vs /opt/homebrew/bin/python3.14 under tree / adaptive / APX_NO_RAW_ITER=1 | Given any config; When the battery runs; Then byte-exact vs CPython 3.14.7 |
| T4 | Bench artifact + ledger close | Create: tests/bench/tier1/gh268_rawpull_nondict_bench.json; Modify: plans/primitive-perf/leaves/NEXT-196-RAWPULL.md (append the landed note per its record convention) | quiet-window, load < 4, 3× medians | — | dedicated shapes for list/range/tuple loops: 0.x → 0.5x+ where the boxed floor was the binding cost (record honestly per shape — set may land lower if snapshot cost dominates; state the number); ledger note appended with SHAs + counter evidence | Given load < 4; When the shapes run; Then medians + A/B counter evidence recorded |

## Self-Verification Checklist

- [ ] T1-T4 implemented; pins GREEN; differential byte-exact in all 3 configs
- [ ] Consumer's four raw semantics (Smi/Exhausted/Exc/Boxed) byte-identical
- [ ] i64::MIN encoding resolution pinned (T1 (b)/(e)) and documented
- [ ] SMI_CURSOR interleaved-loop hazard covered (T3 nested shape)
- [ ] No new kill switch (APX_NO_RAW_ITER covers); counters nonzero-only
- [ ] No debug artifacts; no line-number corruption

**DO NOT COMMIT.** Orchestrator pathspec: jit_hook.rs, runtime.rs, the new
test file, probe, bench artifact, NEXT-196-RAWPULL.md append.

## Completion Report Format

1. **Files touched:** [paths]
2. **Verify command + output:** [last 20 lines]
3. **Encoding resolution:** [the chosen i64::MIN answer, one line]
4. **Per-shape verdicts:** [list/tuple/range/set — honest numbers]
5. **Deviations:** [none / list]

## Review Checklist (For Review Agent)

- [ ] Every task row implemented; pins + differential green
- [ ] Byte-exactness vs boxed semantics per arm inspected (mutation, snapshot, interleaved-cache shapes)
- [ ] Encoding resolution is pinned, not asserted
- [ ] items() NOT claimed (out of scope per gh #268)
- [ ] No scope creep; no debug artifacts

Output: APPROVED or specific gaps.

## Notes

- The single-slot SMI_CURSOR cache means TWO interleaved raw claims (nested
  loops over a list and a range) thrash the cache — each miss path re-captures.
  Byte-exactness is the bar (T3 nested shape), not cache efficiency; do not
  widen the cache to a table in this leaf (note as follow-up if the bench
  shows thrash).
- Str iteration (StrChars) yields single-char strings — never a raw-int
  claim; out of scope. bytes (BytesCursor) yields Smi per byte — a
  legitimate future claim, NOT priced here; leave Boxed.
- The boxed arm's widened classification (leaf 02) composes: after a
  mid-loop refusal the remainder runs boxed BUT stays fast-edge for
  i64-magnitude elements — the composed pins (T1 (c)) must assert
  ELEM_STEPS advances across the refusal boundary.
