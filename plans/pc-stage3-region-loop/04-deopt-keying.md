# PC STAGE 3 - PER-HEADER DEOPT KEYING (C2) - Implementation Leaf

> **For the implementing agent:** You are the implementer for this leaf. The
> gate tests in crates/ap-codegen-native/tests/deopt_header_keying.rs ALREADY
> EXIST (committed after RED validation) - make them pass. Do NOT weaken gate
> tests. Do NOT commit. Explore with search_files/terminal cat, never read_file
> on sources. Write once and stop.

## Meta

- **Parent:** ../master.md
- **Scope:** Deopt thrash accounting keyed per (fn, header) so a guard-failing
  fused loop pins only its own header Disabled, not the whole function.
- **Dependencies:** none
- **Estimated Context:** 45K
- **Budget:** wall 20m | tool calls 70 | thinking full
- **Budget exceptions:** none
- **Concurrency Group:** B
- **Audit references:** master.md F4

## Goal

deopt.rs record_side_exit (:211-240) counts side-exits per FUNCTION (word_cell
keyed by fn_key); after DEOPT_PIN_EPOCH=8 epochs a guard-failing loop disables
tier-1 for the entire function - a fused loop would trip this constantly. Add
DeoptKey = (fn_key, Option<header_id>): loops key per-header; non-loop sites keep
the old FnKey-only behavior (back-compat constructors). The Disabled-pin consumed
by osr_registry_lookup (jit_hook.rs:1740-1790, :1758-1766) must match the poll
site's key.

## Context

Tier-1 deopt protocol: guard failure -> side-exit -> cold twin replay ->
record_side_exit -> epoch counter -> after DEOPT_PIN_EPOCH epochs the site is
pinned Disabled and osr_registry_lookup stops installing. The per-function key
made sense when regions were function-granular; fused loops make header-granular
keying the difference between one slow loop deoptimizing and taking the whole
function's tier-1 down with it.

## Verified Anchors

(origin/main @ 501c9bc4)

- crates/ap-codegen-native/src/deopt.rs:211-240 - record_side_exit (per-fn)
- crates/ap-codegen-native/src/deopt.rs:50,192-195 - DEOPT_THRASH_THRESHOLD=64,
  epoch-shifted backoff
- crates/ap-codegen-native/src/deopt.rs - DEOPT_PIN_EPOCH=8 (Disabled-pin)
- crates/ap-run/src/jit_hook.rs:1740-1790 - osr_registry_lookup (Disabled-pin
  consumer; :1758-1766 the pin gate)
- crates/ap-codegen-native/src/tierup.rs:354-367 - OsrCompletions keyed
  (fn_key, header) - the header-id precedent for key shape

## Interface Contracts (From Parent)

### What This Leaf Exposes

```
// deopt.rs
pub enum DeoptKey { Fn(FnKey), Header(FnKey, u32 /*header block id*/) }
pub fn record_side_exit_keyed(key: DeoptKey)   // epoch maps keyed by DeoptKey
// Back-compat: existing record_side_exit(fn_key) delegates to DeoptKey::Fn.
// Disabled-pin queries take DeoptKey; osr_registry_lookup passes the poll
// site's header id when it has one (For-head polls do), else Fn.
// JIT-elimination: pure bookkeeping over existing cfg/OSR ids - no AST capture.
```

### What This Leaf Consumes

- Existing epoch/backoff machinery (deopt.rs:50,192-195)
- osr_registry_lookup (jit_hook.rs) - the consumer that must pass header keys

## Tasks

| Task ID | Objective | Files | Verify command | RED reason | PASS state | Given/When/Then |
|---------|-----------|-------|----------------|------------|------------|-----------------|
| T1 | DeoptKey type + keyed epoch maps | Modify: deopt.rs | `cargo test -p ap-codegen-native --test deopt_header_keying` | DeoptKey/record_side_exit_keyed not found | two loops in one fn: loop A exhausts epochs -> A Disabled, B untouched; fn-level API still compiles | Given A guard-failing 8+ epochs and B healthy; When pins consumed; Then only A pinned |
| T2 | osr_registry_lookup passes header keys | Modify: jit_hook.rs (:1740-1790) | same command | lookup still queries Fn-key only | For-head poll sites query (fn,header); non-loop sites unchanged | Given a For-head with an installed entry; When header-pinned Disabled; Then lookup reports disabled for that header only |
| T3 | Back-compat + thrash backoff unchanged | Verify: `cargo test -p ap-codegen-native` full + tierup_race_stress | pre-existing deopt suite reds | keying migration broke existing pins | all pre-existing deopt/OSR suites green; race-stress 10/10 | Given the existing suite corpus; When run; Then identical pass set as baseline |

## Self-Verification Checklist

- [ ] Back-compat: record_side_exit(fn_key) still works everywhere it is called
- [ ] Disabled-pin consumption matches the key the poll site passes
- [ ] No std::env reads; no AST capture (JIT-elimination criterion)
- [ ] race-stress + pre-existing deopt suites green
- [ ] cargo fmt on touched packages

**DO NOT COMMIT.**

## Completion Report Format

1. **Files touched:** [paths]
2. **Verify command + output:** [last 20 lines]
3. **Deviations:** [none / list]

## Review Checklist (For Orchestrator)

- [ ] DeoptKey shape matches the (fn_key, header) precedent (tierup.rs:354-367)
- [ ] Back-compat verified (no call site left broken)
- [ ] Pin-consumption symmetry (who pins, who queries, same key)
- [ ] race-stress green

Output: APPROVED or specific gaps.

## Notes

- Keep DeoptKey construction total: a poll site without a known header id falls
  back to Fn keying (fail-open to the old coarser behavior, never panic).
- The 02.05d epoch-shifted backoff (deopt.rs:192-195) logic is unchanged - only
  the key granularity moves.
