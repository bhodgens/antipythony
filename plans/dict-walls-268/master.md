# gh #268 four dict walls — Implementation Orchestrator

> **For the executing agent:** You are the orchestrator for this tree node.
> Your job: (1) dispatch implementation agents, (2) review their work,
> (3) re-dispatch if incomplete, (4) track completion, (5) gate and push each
> landing by explicit SHA. Do NOT implement code yourself. All implementation
> happens in leaf agents.

## Meta

- **Role:** Root
- **Parent:** none (root)
- **Children:** 4 leaf documents (flat tree — no branches)
- **Scope:** Close the four priced dict walls of gh #268 (store-seam widening, iter-YIELD i64 classification, prefix Subscript admission, raw-pull to non-dict iterables) as four sequenced landings on `plan/dict-walls-268`.
- **Issue:** gh #268 (revisit conditions all MET by owner directive 2026-12-09 "do this")
- **Base:** origin/main @ `7fc3f5c2` (2026-12-09). Every anchor in the leaf docs was grep-verified against this tip.

## Goal

gh #268 priced four follow-up dict walls when the #196/#193 campaign closed.
All four revisit conditions are now MET by owner directive. This tree turns
them into four sequenced, individually gated landings:

1. **Store-seam widening** — the guarded dict STORE seam
   (`h_set_subscript_dict_t` / `set_host_dict_set_i64`) is still smi-gated
   while the get seam (Stage B', `5d476310`) serves the full i64 domain.
   Widening it unblocks the dict.build row (0.199-0.21x) AND shares the most
   code with the other three walls — it lands FIRST.
2. **Iter YIELD classification widening** — `h_iter_next_t`'s boxed pull arm
   classifies Smi-only; i64-domain loop values sentinel per element and
   thrash to Disabled. Widening the classification to the i64 domain
   unblocks the end-to-end big-key proof for (1) and (3). Lands SECOND.
3. **Prefix Subscript admission** — `d[k]` in a boxed prefix block [0,E)
   stays demoted (`prefix_eligible_inst` has no Subscript arm). The
   dc43693e LoadAttr/view-mint template applies, with a weaker
   miss-idempotence argument that needs its own pin. Lands after (2).
4. **Raw-pull to non-dict iterables** — raw-cursor pull is dict keys/values
   only; list/tuple/set/range still pay the boxed pull. Lands after (2),
   independent of (3).

## Architecture

All four walls live in the established typed-region seam pattern proven by
Stage B' (template: `/private/tmp/a2-stageb-spec/STAGE-B-SUBSCRIPT-SPEC.md`):

- **Admission** (fail-closed, plan time): `region.rs` block/prefix eligibility
  + `mono_dict_int_site` feedback probes; disqualifiers via `first_disqualifier`.
- **Emission**: typed-region emitter arm in `clif.rs` calling a
  `apjit_h_*_dict_*` helper through the helper table; GUARD_FAIL_SENTINEL
  convention; `guard_or_cont` continuation (never the restart form).
- **Deopt**: sentinel → `guard_or_cont` → flush resident slots →
  `h_set_twin_start(failing block)` → shared tail → `h_deopt_note(fn_key)` →
  `deopt::record_side_exit` (reuse the existing site; thrash backoff
  DEOPT_THRASH_THRESHOLD=64 / pin after DEOPT_PIN_EPOCH=8 epochs).
- **Host body**: `ap-run` `jit_hook.rs` closure installed at JIT init
  (`set_host_dict_set_i64` / `set_iter_next_smi_fn`); #172 discipline — the
  seam bodies take NO dict lock across a lockable-eq pair (probe_safe +
  guard-released replay inside `ap-obj/dict.rs` owns the lock story).
- **Attribution**: per-path counter + nonzero-only stats line + env kill
  switch (`APX_NO_*`) giving the A/B path-selection proof
  (NEXT-196-RAWPULL.md:13-14 convention).

Landings are strictly sequenced (see Dispatch Protocol); one leaf in flight
at a time on the seam files. Every landing re-runs the full gate set before
its push.

## Interface Contracts

### C1: Guarded store helper (widened) — owner: 01-store-seam.md

```rust
// runtime.rs — signature UNCHANGED, key domain widened smi→full i64:
#[export_name = "apjit_h_set_subscript_dict_t"]
pub extern "C" fn h_set_subscript_dict_t(ctx: &mut ExecCtx, obj: u32, key: i64, v: u32) -> i64
// GUARD_FAIL_SENTINEL on any guard failure (non-dict / unwired / unhashable /
// host Err). Returns 1 on claim. No smi range gate remains.
```

### C2: Store kill switch + counter — owner: 01-store-seam.md

```rust
// jit_hook.rs install gate:  APX_NO_RAW_SETITEM=1  skips set_host_dict_set_i64
//   (APX_NO_RAW_GETITEM precedent, jit_hook.rs:725).
// runtime.rs:  TIER1_SET_SUBSCRIPT_STEPS: AtomicU64 + pub fn tier1_set_subscript_steps() -> u64
// jit_hook.rs: [TIER1-SET-SUBSCRIPT-STEPS] steps=N  (nonzero-only, after the
//   [TIER1-SUBSCRIPT-STEPS] emit at jit_hook.rs:1528).
```

### C3: Widened iter classification — owner: 02-yield-classification.md

```rust
// runtime.rs h_iter_next_t boxed arm (runtime.rs:2296-2317): the produced
// value classification widens from Smi-only to the i64 domain —
//   Value::Int(Smi(v))            -> raw v          (existing)
//   Value::Int(Big(b)) to_i64()=Some(v) -> raw v     (NEW arm)
//   everything else               -> GUARD_FAIL_SENTINEL (unchanged)
// ctx.slots[dst] write-through of the pulled value is UNCHANGED (already
// happens before classification). No new helper, no signature change.
```

### C4: Prefix Subscript admission — owner: 03-prefix-subscript.md

```rust
// region.rs prefix_eligible_inst (region.rs:83-99): gains a NARROW
// Inst::Subscript arm — admitted ONLY under the plan-time verification
// implemented in block_prefix_eligible (region.rs:106+):
//   * site snapshot Mono(Dict, IntI64) at the subscript_site_index id,
//   * obj temp's slot ∈ dict_guard_slots OR a same/earlier-prefix
//     provably-dict producer (the region.rs:368-372 global lever shape),
//   * fail-closed otherwise (first_disqualifier strings extended).
// NO new helper: prefix blocks run the existing boxed apjit_h_subscript
// baseline arm (clif.rs:1312-1326) — exactness is inherited; only the
// re-run-safety (miss-idempotence) argument is new and pinned.
```

### C5: Non-dict raw pull variants — owner: 04-rawpull-nondict.md

```rust
// runtime.rs RawSmiStep (runtime.rs:1984+): gains variants per claimed
// non-dict shape (exact variant set is the leaf's design decision; the
// consumer encoding must keep Exhausted/Exc/Boxed semantics identical).
// jit_hook.rs iter_next_smi_pull (jit_hook.rs:916+): claims extend over
//   IterState::Range / SharedList / SharedTuple / SetCursor arms
//   (iter.rs:57/45/47/110) under the SMI_CURSOR cache's claim flag scheme
//   (jit_hook.rs:882-903). Mixed-domain iterators invalidate the cache
//   exactly like RawKeyPull::NonSmiKey (jit_hook.rs:1005-1010).
// iter.rs: any new raw pull fns follow next_key_raw's protocol
//   (dict.rs:2354: parked-on-entry, sticky Mutated, disarm at exhaustion).
```

### C6: Landing + gate discipline (all leaves consume)

```
Branch: plan/dict-walls-268 (worktree /private/tmp/plan-268, off 7fc3f5c2)
Per-landing gate set (ALL green before push, orchestrator re-runs the
decisive suites first-hand):
  cargo test -p ap-codegen-native --release        (codegen FULL)
  cargo test -p ap-run --test ic_invalidation      (17/0)
  cargo test -p ap-run --test tier_seam_differential (12/0)
  cargo test -p ap-run --test tierup_race_stress   (serial)
  cargo test -p ap-run --test issue172_dict_reentrancy (13/0, serial)
  cargo test -p ap-run --test issue179_del_routing_and_recursion (21/0, serial)
  cargo test -p ap-run --release                   (ap-run battery, serial;
      issue179's known parallel-mode flake is pre-existing gh #192 — the
      serial leg is the verdict)
  ap-run battery + committed-row bench at load < 4 (uptime/loadavg check
      before the run; the <4 quiet-window bar, NEXT-P09-TIER1B.md:73)
Push by explicit SHA (never --force-without-check, never a range push).
```

## Child Index

| # | Document | Type | Dependencies | Est. Context | Concurrency |
|---|----------|------|-------------|-------------|-------------|
| 01 | 01-store-seam.md | leaf | none (first) | ~85K | A |
| 02 | 02-yield-classification.md | leaf | 01 (bench-proof big-key loop uses the widened store seam; shares runtime.rs region) | ~55K | B |
| 03 | 03-prefix-subscript.md | leaf | 02 (its proof shape iterates big keys end-to-end) | ~75K | C |
| 04 | 04-rawpull-nondict.md | leaf | 02 (consumer encoding shared; jit_hook.rs region) | ~75K | C |

Concurrency letters encode the SEQUENCED dispatch order (A→B→C→C). 03 and 04
are mutually independent in code (03 touches region.rs/clif.rs prefix paths;
04 touches jit_hook.rs raw-pull + runtime.rs RawSmiStep) but BOTH edit
runtime.rs and jit_hook.rs regions 02 touched — the file-serialization rule
below still forbids parallel dispatch; 04 may start once 03's landing is
pushed, or be re-ordered by the owner (both orderings are legal per gh #268;
the default sequence is 03 then 04).

**File-serialization rule (binding):** one leaf in flight at a time on the
seam files (`runtime.rs`, `jit_hook.rs`, `clif.rs`, `region.rs`). Never two
concurrent children. The gate set runs between landings precisely because
each landing changes default-on behavior on shared files.

## Dispatch Protocol

Sequenced landings — no test-gate phase (each leaf carries its own complete
pin + differential + bench plan inline, and the orchestrator re-gates every
landing per C6; the tests-first gate is subsumed by the per-landing gate
because each leaf's probes are structural pins over the exact landed shape,
not spec-replay tests). Full recipe: skill `hierarchical-plan-execution`.

### Phase 1: Dispatch leaf 01 (store seam)

Dispatch via `delegate_task`: goal = "Implement all tasks from
plans/dict-walls-268/01-store-seam.md"; context = full leaf text + C1/C2/C6
+ the Stage B' spec as the design template + no-commit/no-git-add rules +
"Do NOT use read_file on existing source files; explore with grep; write
once and stop." Working directory: /private/tmp/plan-268.

### Phase 2: Review + gate + commit + push leaf 01

Review IN-SESSION (the main model — never a delegated reviewer): leaf spec
conformance, contract C1/C2 exact, review checklist, gate-test diff empty,
no debug artifacts, no line-number corruption. Then run the full C6 gate set
first-hand. Green: `git add` the leaf's exact file list (explicit pathspec,
never `git add -A`), commit
`perf(dict): <wall> — <one-line mechanism> (gh #268 wall N)`, push by
explicit SHA. Record SHA in the Completion Tracking Table.

### Phase 3: Leaves 02, 03, 04 in order

Same dispatch/review/gate/commit/push loop per leaf. A leaf dispatches only
after the previous landing is pushed. If a gate goes red, the landing is
fixed or reverted on the branch — never pushed red, never force-pushed.

### Phase 4: Integration close

After leaf 04 lands: run the full C6 gate set once more on the accumulated
branch tip, verify the four SHAs are linear on the branch, update the
tracking table to COMPLETE. Merge to main is the OWNER's call (leave
unmerged). Do NOT fold a bench_report.json refresh into this tree — that is
gh #267's tracked task and runs LAST on the tree containing every landing
(gh #268 wall-4 note); if the owner asks, it is a separate fifth landing
with its own gate, not part of these leaves.

## Review Checklist

The orchestrator (main model) verifies each child in-session:

- [ ] All tasks from the leaf document are implemented
- [ ] Interface contracts satisfied exactly (signatures, kill-switch names, counter names, stats-line spellings)
- [ ] All specified files created/modified at exact paths
- [ ] Existing pins/suites pass; no existing test modified (any diff to an existing test = automatic NEEDS_FIXES unless the leaf explicitly says otherwise)
- [ ] #172 discipline intact: no new inline values_eq, no lock held across a lockable-eq pair in any seam body
- [ ] Fail-closed boundaries untouched: str-key sites stay plan-time ineligible; prefix stays re-run-safe; boxed twins byte-identical
- [ ] No debug artifacts (leftover eprintln outside the SEAMDBG/stats conventions, TODOs, placeholders)
- [ ] No line-number corruption (`     N|` prefixes) in source files

Output: APPROVED or a list of specific gaps.

## Coding Conventions

- **Language:** Rust (stable 1.94 via Homebrew; no rustup). Crates: ap-obj (dict/int), ap-codegen-native (region/clif/runtime/infer/deopt), ap-run (jit_hook/iter/interp).
- **Comments:** every widened gate/arm carries the WHY (precedent commit, spec section, A/B lever name) in the established comment style — these files are anchor-dense; keep the comment above the code it describes.
- **Kill switches:** every new default-on behavior gets an `APX_NO_*` env gate following the APX_NO_RAW_ITER precedent (jit_hook.rs:872-874); never reuse another layer's switch (APX_DICT_SMI_TERMINAL is in-dict, do not reuse).
- **Counters/stats:** AtomicU64 + reader fn + nonzero-only eprintln stats line (line-set stability for existing parsers, jit_hook.rs:1512 convention).
- **Error channel:** the fast path NEVER raises — every miss/unhashable/tag-flip is a GUARD_FAIL_SENTINEL → twin; exception text comes from the twin's boxed arm (methods.rs KeyError render + jit_hook flow_flat).
- **Build data:** use the shared target cache (repo default, DICT-PERF-CLOSEOUT.md:79-93); no CARGO_TARGET_DIR override unless the leaf declares an isolation exception.
- **Differential reference:** /opt/homebrew/bin/python3.14 (CPython 3.14.7), stdout/rc compared separately, byte-exact.
- **No read_file on existing sources in leaf agents** (line-number corruption, Pitfall 12): grep + cat, write once, never read back.

## Requirement Traceability

| Req | Source (gh #268 words) | Plan element | Verified by |
|-----|------------------------|--------------|-------------|
| R1 | "store-seam widening … symmetric widening of h_set_subscript_dict_t / set_host_dict_set_i64 … D4 typed-region decline lifted when this exists" | 01-store-seam.md (C1/C2; D4 re-measure task T5) | dict.build_32k row + TIER1-SET-SUBSCRIPT-STEPS pin |
| R2 | "iter YIELD classification widening (h_iter_next_t smi-only — i64-domain loop vars sentinel per element)" | 02-yield-classification.md (C3) | big-key loop differential + ELEM_STEPS==n pin |
| R3 | "prefix Subscript admission (boxed-prefix d[k]; dc43693e LoadAttr template; miss-idempotence pin needed)" | 03-prefix-subscript.md (C4) | structural pins + re-run-safety differential |
| R4 | "raw-pull to non-dict iterables (list/tuple/set/range — NEXT-196-RAWPULL ledger)" | 04-rawpull-nondict.md (C5) | per-shape A/B counter pins + differential |
| R5 | "sequenced landings … one leaf in flight at a time … every landing re-gated … pushed by explicit SHA" | Dispatch Protocol + C6 | tracking table SHA column |
| R6 | gh #268 wall-4 bench_report refresh tracked as gh #267, executed LAST | Phase 4 note (out of tree scope) | gh #267 |

## Completion Tracking Table

| Child | Status | Iterations | Landing SHA | Review Notes |
|-------|--------|------------|-------------|--------------|
| 01-store-seam | PENDING | 0 | — | |
| 02-yield-classification | PENDING | 0 | — | |
| 03-prefix-subscript | PENDING | 0 | — | |
| 04-rawpull-nondict | PENDING | 0 | — | |

Status values: PENDING | IN_PROGRESS | IMPLEMENTED | REVIEWED | COMPLETE | BLOCKED

## Execution Budgets

| Leaf | Wall | Tool calls | Thinking | Gate exceptions |
|------|------|-----------|----------|-----------------|
| 01-store-seam | 35m | 120 | full | full C6 gate set ~25m is a declared bounded sweep |
| 02-yield-classification | 20m | 70 | full | gate set ~25m declared sweep |
| 03-prefix-subscript | 30m | 110 | full | gate set ~25m declared sweep |
| 04-rawpull-nondict | 35m | 130 | full | gate set ~25m declared sweep; bench best-of-5 probes ~10m |

Dispatch policy: strictly one child in flight (file-serialization rule above);
children run under the no-progress stall watchdog, not a wall-clock cap —
the declared gate sweeps are progress, a silent hang is not. Orchestrator
steers at ~1.5x wall, audits tool calls at 2x declared.

## Integration Test Plan

Per-landing (C6): the full gate set on the leaf tree. Cross-leaf integration
proofs, run after leaf 02 and again at Phase 4:

1. **Big-key end-to-end shape** (`for k in ks: d[k] = k` with keys ~2^62,
   then `d[k]` reads in a later loop): [TIER1-SET-SUBSCRIPT-STEPS] and
   [TIER1-SUBSCRIPT-STEPS] both == nkeys, [TIER1-ELEM-STEPS] == n — proves
   walls 1+2 compose with no cross-seam thrash.
2. **Prefix + widened seams**: a body whose prefix carries `d[k]` and whose
   region body stores `d[k2] = v` — byte-exact under
   tree / adaptive / both kill switches set / neither.
3. **Raw-pull over a dict built by the widened store seam**: list/tuple/range
   loops byte-exact while APX_NO_RAW_ITER=1 vs unset (A/B).
4. Serial suites (race_stress, issue172, issue179) after EVERY landing —
   they are the tripwire for seam-interaction regressions.

## Test Gate

No separate 00T leaves: each implementation leaf carries its COMPLETE pin +
differential + bench plan inline (tasks T-pins/T-diff/T-bench), authored
tests-first within the leaf (RED on the un-widened seam, GREEN after). The
orchestrator validates the leaf's returned pins against this matrix
in-session before any landing; delta protocol: the LESSER artifact updates
to the GREATER.

| # | Feature | Source | Pins (leaf file) | Differential | Status |
|---|---------|--------|------------------|--------------|--------|
| F1 | i64-domain guarded store | 01-store-seam.md | tier1_store_seam_raw.rs ×4 | dict_store_raw.py battery ×3 configs | PENDING |
| F2 | dict.build row lift + D4 re-measure | 01-store-seam.md | A/B flat-counter pin | committed row re-measure | PENDING |
| F3 | i64-domain iter classification | 02-yield-classification.md | tier1_iter_i64.rs ×3 | big-key loop battery ×3 configs | PENDING |
| F4 | prefix Subscript admission | 03-prefix-subscript.md | tier1_prefix_subscript.rs ×4 | prefix-shape battery incl. miss/mutation ×3 configs | PENDING |
| F5 | non-dict raw pull | 04-rawpull-nondict.md | tier1_rawpull_nondict.rs ×4 | list/tuple/range/set batteries ×3 configs | PENDING |

Delta log: (empty)

## Open Questions

1. **Raw-pull i64 encoding collision (04):** range (and Big-valued lists) can
   legally produce i64::MIN == GUARD_FAIL_SENTINEL — the current raw encoding
   ("raw smi in bits 0..60, sentinel on fail") cannot carry it. The leaf must
   pick an encoding (new RawSmiStep variant carrying the value out-of-band, or
   a separate return register) and pin it; unresolved at authoring time.
2. **Prefix raise precedent (03):** prefix Call view-mints can raise (existing
   precedent), but Subscript's KeyError/TypeError paths through
   emit_prefix_block's check_status route have never been exercised in a
   prefix; the byte-exactness pin must cover raise-in-prefix explicitly.
3. **D4 decline lift is MEASURED, not structural (01):** the store widening
   makes the region admission *possible*, but the JIT-baseline-vs-tree
   verdict (1.54x decline, clif.rs:877-885) must be re-measured on the
   widened tree before the decline rule is touched. If the re-measure still
   favors the tree route, the decline stays and the row target may be
   unreachable on the committed probe (document honestly; do not force it).
4. **Big-varying dict.build keys:** the committed probe's keys are ~2^62
   distinct (mk/multi-key probe-cache commits smi-valued rows only). If the
   widened store path routes through mk_probe (it must not — set has no
   probe-cache read), thrash returns. The leaf pins the set path as
   set_hashed-only.
5. **New committed bench rows (04):** adding list.iter/tuple.iter rows to
   p09_dict.py changes the committed bench_report row set (gh #267's 64-row
   schema). Default: new shapes live in a NEW probe file, not the committed
   report, until the gh #267 refresh convention absorbs them.

## Frozen Documents

Leaf documents freeze at dispatch. Corrections ride dispatch context as
dated addenda. Never edit a dispatched leaf document mid-execution.

## Notes

- Base tip `7fc3f5c2` already contains: Stage B' get widening (5d476310),
  the getseam fused d.get seam + [TIER1-GET-STEPS], the gh #266 unhashable
  fix (3a209877), and gh #259 prefix LoadAttr/view-mint admissions.
- The Stage B' spec's file:line anchors are STALE in places (its base was
  47cd2b78); the leaf docs carry re-verified anchors against 7fc3f5c2.
  Where the two disagree, the leaf doc wins.
- Known parallel-mode flake: issue179 in the ap-run battery fails in
  parallel mode on CLEAN base (gh #192) — the serial leg is the verdict
  (PERF-P10-NURSERY-REPORT.md:94 precedent).
- Leave the branch UNMERGED at close; merge is the owner's call.
