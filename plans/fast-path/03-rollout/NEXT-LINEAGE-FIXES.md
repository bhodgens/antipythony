# NEXT — lineage merge-audit: blocking fixes landed

Branch `main-lineage-reconcile` @ `8dc0906c` + this fix commit. Worktree
`/Users/caimlas/.git/worktrees/main-lineage-reconcile`. The independent merge
audit (deleg_3fff6cb3 task 2) returned MERGE-WITH-FIXES with four blocking
items; all four are fixed here. Owned files: `crates/ap-ce/build.rs`,
`crates/ap-gc/src/gcmod.rs`, `docs/unsafe-baseline.txt`, this note. No
methods/builtins/bench/chart/HANDOFF file touched.

## 1. build.rs — `_GNU_SOURCE` for the C shim (Linux CI blocker)

`crates/ap-ce/build.rs` compiles `c/apx_shim.c` with `-std=c11`. The shim's
Linux arm (issue #89 fix) calls `process_vm_readv`, which glibc declares only
under `__USE_GNU`; clang >= 16 hard-errors on the implicit declaration. Added
`.define("_GNU_SOURCE", None)` to the `cc::Build` chain. macOS path is
unaffected (the `#ifdef __APPLE__` arm uses `vm_read_overwrite`; the define is
a no-op under Apple SDK headers). Verified: `cargo build -p ap-ce --release`
green on this macOS host, plus a direct
`cc -std=c11 -D_GNU_SOURCE -fsyntax-only crates/ap-ce/c/apx_shim.c` clean
(only the pre-existing `/*` -within-block-comment warning at apx_shim.c:352).

## 2. gcmod.rs — adaptive ladder doc contradictions + reset hygiene

- Header comment (~:142) said the stretch is "capped at 8x base" and triggered
  at ">=75% of the scanned scope swept". The code caps at
  `ADAPTIVE_T0_CAP_MUL = 4` and stretches on **zero-sweep streaks**
  (`ADAPTIVE_STREAK = 3` consecutive automatic young passes that reclaimed
  nothing, doubling per streaked pass: `min(cur*2, t0*4)`). Comment rewritten
  to describe exactly that.
- ~:643 referenced a nonexistent `ADAPTIVE_MIN_SCOPE` knob; replaced with what
  the code actually does (a sweeping pass resets the target to base; the
  streak not having formed keeps base cadence).
- `set_threshold()` and the `collect_gen(gen>=2)` full-pass reset now clear
  the WHOLE signal — `ADAPTIVE_T0`, `ZERO_SWEEP_STREAK`, `LAST_SWEEP_NONZERO`
  — not just the target. Without the streak/flag clears, a threshold change
  or full pass mid-streak let the very next zero-sweep pass jump straight to
  a stretched cadence (the ladder's growth-major branch resets through
  `collect_gen(2)`, so it inherits the fix).
- The per-pass `APX_GC_DIAG` `var_os` read in `adjust_adaptive_target` is now
  a cached `gc_diag_enabled()` `OnceLock`, mirroring `adaptive_enabled()`.

## 3. Adaptive ladder pin (unit test)

`gcmod::unit_tests::adaptive_ladder_stretches_caps_and_resets`
(`crates/ap-gc/src/gcmod.rs`, in the existing `unit_tests` module — chosen
over a new `tests/` file because the ladder state statics are private).
Shape follows `auto_collect_fires_at_threshold_and_zero_disables`
(held-alive registrations driven through `flush_test()`; only counters
observed, never timing — C-23-safe). Because `APX_GC_ADAPTIVE` is latched in
a process-lifetime `OnceLock`, the two env scenarios run in self-spawned
child processes of the test binary (`APX_LINEAGE_PROBE=stretch|frozen`,
each asserts and prints `PROBE-OK`):
- stretch child: 3 zero-sweep passes at base 100 -> target 200 (2x); the 4th
  pass fires at 200 -> target 400 (4x cap); the 5th fires exactly at 400
  (cap holds); a sweeping pass (dead 2-cycle + filler) snaps target and
  streak back to base, and the next batch fires at base cadence again.
- frozen child (`APX_GC_ADAPTIVE=0`): six zero-sweep batches all fire at
  base, target stays 0.

## 4. docs/unsafe-baseline.txt — re-declare at the fixed tree

`bash scripts/unsafe_report.sh > docs/unsafe-baseline.txt` at this commit.
Drift vs the previous baseline (`441/605/15/36/9/386/306` @ ci89b 76be1096)
is the audit- attributed lineage merge content, not new policy surface:
ap-ce blocks 273->290, fns+externC 510->516, rawptr-casts 222->261,
tests-blocks 261->262 (T5 wrapper-band exports/value_conv files, per the
audit's per-file deltas), ap-run transmute 13->15 (audit item b).
`impl/trait` 15->15 and `static mut` 9->9 are unchanged. Committed with the
`[unsafe-ok: ...]` accountability tag.

## Gate results (this tree)

All runs: `CARGO_TARGET_DIR=$PWD/target-lineage-reconcile`,
`CARGO_BUILD_JOBS=4`, APX_* unset in the parent env.

| gate | result |
|---|---|
| `cargo build -p ap-ce --release` (macOS `__APPLE__` path) | PASS |
| `cargo test -p ap-gc --release` | PASS — 28 lib (incl. the new ladder pin) + 1 + 9 integration, 0 failed |
| `cargo test -p ap-run --release --test gc_differential` | see orchestrator-verified log (background lane; report at commit time) |
| `cargo run -p xtask -- notices --check` | see below |
| `bash scripts/unsafe_report.sh` == `docs/unsafe-baseline.txt` (body, `grep -v '^#'`, CI shape) | EQUAL |

## Follow-ups (non-blocking, filed here)

- CI runs on Linux: the `_GNU_SOURCE` fix's real proof is the next green
  `ap-ce` build there; nothing in this tree can exercise the glibc arm
  locally.
- The `APX_GC_DIAG` latch is process-lifetime by design (diagnostics are a
  boot-time switch); if mid-process toggling is ever wanted, read the env
  un-cached behind a debug flag instead.
