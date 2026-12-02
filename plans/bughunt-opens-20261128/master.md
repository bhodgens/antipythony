# bughunt-opens-20261128 — master orchestrator

Fix the 11 findings left open by the 2026-11-27 bughunt fix wave. Each
finding has a verified root cause and a repro script; the source of truth
for every item is `.hermes/audits/2026-11-27-fixwave-incident.md`
(sections "OPEN LEDGER") and the 2026-11-26 wave reports.

Reference binary: build fresh via
`CARGO_BUILD_JOBS=4 cargo build -p ap-cli --bin antipythony`
(target-0304c/debug/antipythony; repo .cargo/config.toml redirects there).
Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7).

## Architecture map (who owns what)

| Finding | Crate / file | Root cause (one line) |
|---|---|---|
| C1 | ap-gc/src/gcmod.rs + ap-run/src/gcsupport.rs | weakref dead-flip only covers sweep-judged garbage; refcount-freed targets keep stale registry entries |
| I5 | ap-run/src/importer.rs | dotted submodule of a native module has no parent-attr fallback |
| A2 | ap-run/src/builtins_modules.rs (ljust/rjust/center) | String::with_capacity takes user width; no MemoryError path |
| A11 | ap-run/src/interp.rs (slice indices) | default-stop arithmetic for negative step treats stop=-1 as negative index |
| B2/F1 | ap-run/src/surrogates.rs + format.rs + mbc entry points | from_utf8_unchecked on lone-surrogate bytes = UB; needs WTF-8-safe repr |
| E1 | ap-codegen-native/src/runtime.rs (match_region) | h_match_exc reads match_region but no code writes it |
| D9 | ap-codegen-wasm/src/prelude.rs (py_str float arm) | float repr truncated to i64; prior helper failed validation |
| D10/D2 | ap-codegen-wasm (compare/binop int paths) | f64-promote rounds >= 2^53; i64 mul wraps (ownership: fix-wasm-bigint branch — coordinate, do not duplicate) |
| Dnew3 | ap-codegen-wasm (py_str function arm) | prints `<function NAME>`; CPython includes address — recorded divergence, needs owner decision |
| D11 | ap-codegen-wasm/src/lower.rs (emit_try_handlers) | finally body never emitted on the unhandled-exception path |
| G1-G12 | ap-ce/src/* | 12 C-API defects; probe sources on disk at ~/.git/worktrees/bughunt-verify/ce/ |

## Interface Contracts

- All leaves: differential pins vs CPython 3.14.7 (stdout + rc byte-exact), RED pre-fix / GREEN post-fix proven by revert.
- No leaf adds public APIs beyond those named in its tasks; cross-crate calls only through the functions named in each leaf's Interface contract section.
- Prelude/FT numbering (wasm) and prelude local grids follow the append-only rules in 04-wasm/orchestrator.md.
- Shared files between concurrent leaves are forbidden; the dispatch tables above encode ownership.

## Child Index

| Branch | Scope | Leaves | Dependencies |
|---|---|---|---|
| 01-interp-core/ | C1, I5, A2, A11 | 4 | none |
| 02-surrogates/ | B2, F1 | 2 | none |
| 03-native-jit/ | E1 | 1 | none |
| 04-wasm/ | D9, D11, D10/D2 coordinate, Dnew3 decision | 3 | none (coordinate with fix-wasm-bigint owner) |
| 05-c-api/ | G1-G12 | 1 (big leaf, may split) | build-ext toolchain works |

## Dispatch Protocol

## Dispatch Protocol

Per master.md: isolation worktree .hermes/worktrees/bughunt-opens, one heavy cargo lane (CARGO_BUILD_JOBS=4) per the lane table, leaves Do-NOT-commit, orchestrator reviews in-session and commits per leaf, never merges per-leaf.


1. Create the isolation worktree before wave 1:
   `git worktree add .hermes/worktrees/bughunt-opens -b plan/bughunt-opens`
2. Dispatch leaves per branch orchestrator docs; context names the worktree
   dir. Leaves: "Do NOT commit. Do NOT run git add. Write code, run tests,
   report results."
3. Orchestrator (main model) reviews in-session after each leaf; commit only
   after review passes; never merge per-leaf.
4. ONE heavy cargo lane on this host (CARGO_BUILD_JOBS=4). Assign the lane to
   at most one concurrent leaf; others are source-only.
5. Merge `plan/bughunt-opens` to main only at top-level completion.

## Completion Tracking Table

| Node | Status |
|---|---|
| 01-interp-core/ | PENDING |
| 02-surrogates/ | PENDING |
| 03-native-jit/ | PENDING |
| 04-wasm/ | PENDING |
| 05-c-api/ | PENDING |

## Integration Test Plan

- Every leaf adds differential pins vs CPython 3.14.7 (stdout + rc
  byte-exact) in the existing bughunt_* suite style; RED pre-fix, GREEN
  post-fix proven by revert.
- Full battery after each branch: recheck1/2/wasm probe scripts at
  ~/.git/worktrees/bughunt-verify/ must show no NEW diffs beyond the leaf's
  own finding.
- Final integration on merged main: ap-run pin suites, wasm lib tests,
  int_wasm_gate, ap-gc suites, gc_differential. tier_seam_differential only
  in a >2GB-free-pages window (preflight refuses otherwise).

## Requirement Traceability

| Req ID | Finding | Leaf |
|---|---|---|
| R-C1 | weakref addr-reuse oracle | 01/01-weakref-liveness.md |
| R-I5 | json.decoder import | 01/02-importer-dotted.md |
| R-A2 | rjust/center alloc abort | 01/03-strpad-memoryerror.md |
| R-A11 | slice.indices negative step | 01/04-slice-indices.md |
| R-B2 | lone-surrogate UB (json/codecs entry points) | 02/01-surrogate-repr.md |
| R-F1 | lone-surrogate UB (f-string format path) | 02/01-surrogate-repr.md |
| R-E1 | JIT bare-except SystemError | 03/01-match-region.md |
| R-D9 | wasm print(1.5) | 04/01-wasm-float-repr.md |
| R-D11 | wasm finally on unhandled exception | 04/02-wasm-finally.md |
| R-D10/D2 | wasm int precision/overflow | 04/03-wasm-bigint-coordination.md |
| R-Dnew3 | wasm function repr | 04/04-wasm-fn-repr-decision.md |
| R-G1..G12 | C-API family | 05/01-c-api-batch.md |

## Dnew3 owner decision (needed before 04/04 dispatch)

CPython prints `<function A.m at 0x1054831c0>`; wasm prints deterministic
`<function A.m>` so corpus pins stay byte-stable. Options:
(a) match CPython with addresses — breaks byte-stable pins, needs pin
    regeneration;
(b) keep deterministic shape — wasm corpus stays stable, divergence recorded;
(c) match CPython shape but strip the address to a fixed placeholder —
    neither byte-exact nor stable.
Recommendation: (a) match CPython and update pins (byte-exactness is the
project's exit gate). Owner decides.


## Review Checklist

Per leaf, in-session (main model):
- [ ] Implementation matches the leaf's tasks and interface contract
- [ ] Differential pins RED/GREEN proven by revert
- [ ] No debug artifacts, TODOs, or placeholder values
- [ ] Batteries run: no NEW DIFF rows beyond the leaf's own finding
- [ ] Tracking table updated (PENDING -> IN_PROGRESS -> IMPLEMENTED -> REVIEWED -> COMPLETE)


## Coding Conventions

- Rust: match surrounding style; no new unsafe without a documented invariant; clippy-clean on touched files.
- Tests: differential pins in the bughunt_* suite style, byte-exact vs CPython 3.14.7 (/opt/homebrew/bin/python3.14).
- Comments explain WHY; cite finding IDs (C1, I5, ...) at fix sites.
- No debug eprintln in landed code.


## Test Gate

| Finding | Unit pin | Differential probe | Status |
|---|---|---|---|
| (per leaf — the leaf's own pin IS the gate; pins are authored with the fix by the same leaf) | leaf pin | recheck battery row | PENDING |

This branch's leaves are bug-fix leaves: each leaf carries its own RED/GREEN pin authored in the same change (the fix and its pin land in one review). Coverage matrix rows are updated by the orchestrator as leaves reach REVIEWED.

## RESOLUTION RECORD 2026-12-02 (merge-wave-20261202)

The fix branches for this campaign's gh issues are now MERGED to main via
the merge-wave-20261202 branch (merge commit lands as main tip):

- #172 fix-172 (e6ffa3f7) - PyDict never holds state guard across blocking
  value-eq; snapshot/replay at set/pop.
- #173 fix-173 (29efc253) - bridge-less collect threads defer finalizer
  rows to the bridge-owner pass. En-route test fix a3cd3949: the fence
  test's addr_of lacked the Value::Dict arm (cls_dict self-registers;
  gc_invariants.rs pattern). Test-side only.
- #174 fix-174 (a8fe5d08) - INTERNED_NAMES interner capped at 65536
  entries/thread.
- #175 fix-175b (fec82fd6) - dict.popitem O(1) stored-hash chain tombstone
  + bounded lock_state_bounded spin (0.5s budget -> blocking fallback).
  Combined with #172 in dict.rs: the popitem chain walk consumes the
  per-entry STORED hash (no under-guard re-hash); set() keeps the
  snapshot/replay body on the bounded lock. acquire_state (unbounded
  spin) deleted.
- #176 fix-176 (471fddde + 9fc4bde9) - range() i64 advance-overflow cursor
  termination + module_get_name_cstr_audit NUL-copy leak. state.rs Type
  mint subsumed by mint_type_token_block (0xc0 window is contained in the
  full PyTypeObject-shaped block that also covers +0x130).
- #177 fix-177 (4337b6a0) - true-division excluded from typed regions.
  CLOSED on gh.
- #178 fix-178 (8394ad3f) - entered-flag re-entry guard for finally inline
  copies. CLOSED on gh.
- #179 fix-179 (1708d63f) - del routes declared-global + free-cell names;
  task path honors lowered recursion limit. CLOSED on gh.
- #181 fix-181 (414b3f10) - unsafe_scan covers all crates + wider SAFETY
  lookback. CLOSED on gh.
- #92 ce-92 (cd8aacfe) - SAFETY docs for all undocumented ap-ce unsafe
  (comment-only). CLOSED on gh.
- CI: ci-98b (853015e1 _GNU_SOURCE ordering) + ci-green (2793d551
  install.sh ships apx_python.h + persists APX_INCLUDE) merged.
- plan/bh-i71 (96e3530c shared helper-binary resolver), plan/bh-i85
  (d47c8e99 jit break/continue unwind), plan/bh-i86b (5c117ad1 + 4761e3f3
  codec errors= kwarg + utf-7/ISO-2022/hz) merged.
- main-lineage-reconcile (ebbbe294 stack: lineage bench + fp-ascii-fast +
  fp-split-ascii #136 fast paths) merged; replace keeps BOTH ascii lanes
  (#136 tight lane, then #98 generalization, then the WTF-8 walk).

Gates: workspace cargo test 1161+ passed / 18 harness-class failed
(missing release binary + the Dict-arm test bug, both fixed/re-verified
green in isolation; final confirmation run in flight).
