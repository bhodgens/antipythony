# Dict-perf campaign close-out (t1loop + D1-D7, 2026-12-06)

Origin/main tip at close: bd13b4e8. All leaves landed via linear pushes,
each verified first-hand by the orchestrator (gates re-run or pins re-run
on the leaf tree before every push). Worktrees + target dirs reclaimed.

## The ladder (dict.iter dedicated shape vs CPython 3.14.7, 3-run medians)

| Stage | Mechanism | Ratio | Counter proof |
|---|---|---|---|
| Start | tree-walk, full-Vec snapshot | 0.088x | - |
| D1 | epoch-validated live cursor | 0.267x | pulls == len |
| D5 | unboxed-slot body (4 -> 1 calls/elem) | 0.376x | TIER1_ELEM_STEPS |
| D7 | raw-smi cursor pull (boxing killed) | 0.568x | TIER1_RAW_STEPS == ELEM_STEPS; boxed-alloc counter pinned at 0 |

Total: 6.5x over the campaign-start floor. The >=0.5x bar is MET.
Per-element cost: exactly ONE host call (the cursor pull) - CPython-parity
shape; CPython also makes one C call per element.

## What landed (all on origin/main)

1. t1loop (cf6ccef6 + follow-ups): region admission (Const(None) poison x3
   fixed, IsNone, Option-default DictGet, fused d.get-is-not-None seam,
   For-head head-chain), boxed-prefix fast-path entry (E>0 regions execute),
   continuation-tail deopt (never re-iterates), dict-aware entry guard
   h_slot_dict_v, TIER1_FAST_EXECS.
2. D1 (abba4646): epoch-validated DictCursor replacing the full-Vec snapshot;
   14-mode mutation battery x3 tiers byte-exact; 13 boundary pins.
3. Reconciliation (fdeeee63..7152727b): the 36-commit divergence healed; four
   semantic conflicts repaired (frame.rs #179+stdout_unbuffered union,
   gcmod.rs FlushingGuard union, mbc.rs, lower.rs #178+aug-subscript union);
   every repaired surface re-gated first-hand.
4. D2+D3 (8bde32e3): smi-key read/insert terminal (kill-switch APX_DICT_SMI_TERMINAL,
   non-Smi-entry abort = collapse-safe); 12-mode x 48-run differential byte-exact;
   D3 nursery audit closed the growth-realloc premise (reserve already runs).
   Honest NO-WIN on rows - structural prep for D5, as priced.
5. D4 (69808051): dict.build typed region admission through the prefix emitter
   (fail-closed, provably-dict-slot rule); baseline-decline rule (tree route
   measured 1.54x faster for this shape - the region is exercised via compile_tier1);
   24/24 byte-exact pairs. Honest NO-WIN - as priced.
6. D5 (a164d5ca): unboxed-slot region body - resident smi locals via stack homes,
   flush-on-every-side-exit (FlushCtx), IterNext hotness site (IntI64, IterVal),
   TIER1_ELEM_STEPS. Helper calls per element 4 -> 1. Dedicated shape 3.06x-4.0x.
7. D6 gate (e03102a6): full differential sweep green + consolidated bench
   (41 PASS / 19 FAIL / 0 ERROR, CPython 3.14.7 ref pinned, load-gated).
8. D7 (bd13b4e8): raw-smi cursor pull - next_key_raw (boxed-free, byte-identical
   epoch protocol), ITER_NEXT_SMI_FN seam, shared-cursor thread-local cache,
   boxed fallback allocates nothing. APX_NO_RAW_ITER=1 A/B lever.

## Honest gaps / follow-up ledger

- gh #198: hex(big_int) 1.80x -> 0.75x regression in the landing window
  (int.rs owner; from/bytes/to_bytes/decimal_str unaffected).
- gh #200: tree-tier next() on mutated dict-cursor raises StopIteration
  instead of sticky RuntimeError (adaptive exact; pre-existing, probed on
  base build).
- Raw-cursor pull is dict-key-only today; extending to values/items and
  non-dict iterables is unpriced future work.
- Committed p09_dict.py harness rows stay in baseline bands: the dispatched
  workload is boxed-floor-bound by construction (documented in NEXT-D6-GATE.md
  and NEXT-TIER1-LOOPBODY.md); row-level PASSes require the harness-shape
  work below.
- Harness-shape work (if row PASSes are wanted): make the dispatched iter row
  JIT-reachable end-to-end the way the dedicated shape is (run_size_named
  route) - unpriced.
- Bench loads 4-11 documented per run; the <4 quiet-window bar was met only
  once (D6 used 4.10-6.53). Quiet-window re-measure would tighten the medians,
  not change verdicts.

## Verification discipline

Every leaf: pins + differential battery byte-exact vs live CPython 3.14.7
(stdout/rc separate, env-var config), full ap-run battery serial green on the
leaf tree, orchestrator re-ran the decisive suites first-hand before push.
Counter-proven path attribution on every claimed gain (TIER1_ELEM_STEPS,
TIER1_RAW_STEPS, TIER1_FAST_EXECS, boxed-alloc-at-zero pin).


## Build-data convention (added at close, 2026-12-06)

Measured: per-worktree target dirs had grown to ~123G (85G debug + 38G release),
of which 67G was duplicated dependency artifacts and 20G incremental caches.
Reclaimed 60G+ at close. Standing rules:
1. The repo default target dir is the SHARED cache
   (.cargo/config.toml -> /Volumes/tmp/target-0304c). Use it (no
   CARGO_TARGET_DIR override) for any leaf whose risk profile allows shared
   state; per-leaf overrides are the EXCEPTION (fence/wasm/bench-capture
   probes needing isolation).
2. Prune debug/incremental + debug/build of stale worktrees before starting
   new waves; keep the thin profile binaries. `cargo clean --target-dir
   <dir>` or rm -rf of just those two subdirs.
3. Never delete a sibling session's target dir while its lane is live
   (check `ps` for cargo + target-dir mtime first).
