# NEXT-403 — session record (leaf: gh #403 lock-free per-frame line-tracking lever, 2026-12-15)

Branch `perf/403-line-tracking` off origin/main **0ac33e82** (rebased from fb0ddc24
mid-session when origin moved +2: d185530c gh-#402 ml_doc face + 0ac33e82 gh-#408
surrogate fence). Worktree /Volumes/tmp/apwt/fx403. Never pushed.

## The lever is ALREADY LANDED — this leaf verified it and closed the last gap

gh #403's lever (lock-free per-frame line bookkeeping) is fully in origin/main:
fa567236 (three per-statement global mutexes -> frame.line_track cell) + fix-t121-2
bc9e9328 (frame_stack Mutex off the Stmt::Line hot path, fs_top_line mirror) +
4c16e7b3 (recursion_limit Mutex -> AtomicUsize) + T121-3 d909aa0f (per-thread
frame-top-line mirror; the per-statement SHARED WRITE was the coherence serializer) +
T121-4 49426f53 (marker-tracked frames skip the legacy ordinal path) + the profiler
wave it1-it4 (a01cb666 int_binop fast path 61%-of-worker floor, 4ff37ffb lock-free
Range cursor pull). Verified commit-by-commit against origin/main at session start.

## This branch's change (gh #403 completion: the last per-pull lock in the measured shape)

`crates/ap-run/src/iter.rs` — the T121-it2 lock-free Range protocol stopped at the
cursor: `next()` and `next_range_raw()` STILL took the per-iterator `state` Mutex on
EVERY pull to READ stop/step (the cont-check's operands). One lock/unlock round-trip
per loop step per worker, ~750k pulls x 4 workers on the sized leg — visible in the
session profile as pthread_mutex_lock leaves under PyIterator::next.

- New write-once `range_stop`/`range_step` AtomicI64 mirrors seeded at construction
  from the same values the state carries; both pull paths read them Relaxed.
- Byte-exactness argument: stop/step have NO writers anywhere (both IterState::Range
  constructors pass immutable bounds; next_slow mutates `cur` only; the `big` bigint
  escape hatch has zero producers per the #176 domain note), so a Relaxed load returns
  exactly the bytes the Mutex read returned. The old fast path's state-swap guard
  ("nobody does this today") had no producer either. next_slow's Range arm unchanged.
- The bytecode tier's Range arm (bytecode_interp.rs) already mutates `cur` under the
  mutex and mirror-syncs range_cursor (gh #261) — deliberately NOT extended there
  (needs a CAS cursor protocol; separate leaf scope).

## Measurements (release, T121 sized leg N=750000, interleaved A/B/A)

**QUIET-WINDOW POST numbers (load < 4.0, the 2026-12-15 ruling's gate condition) —
recorded at session end when the host finally went quiet:**

| window (load) | serial | parallel | ratio |
|---|---|---|---|
| quiet A (1.76-1.87) | 0.3121 | 0.2076 | **1.503x** |
| quiet B (3.17-3.56) | 0.3214 | 0.1974 | **1.628x** |
| load 3.97 round | 0.3369 | 0.1908 | 1.72x |

Quiet-window band: **1.50-1.72x** on the committed tip. The >=1.0x release gate is
comfortably green; >=3x NOT met (see verdict).

**Like-for-like A/B (contaminated window, load 4.0-4.6, disclosed):**

| build | serial | parallel | ratio |
|---|---|---|---|
| PRE (origin/main 0ac33e82) | 0.3379-0.3440 | min 0.192 / med ~0.261 | **1.31x med / 1.76x best** |
| POST (this branch) | 0.3366-0.3442 | min 0.1908 / med ~0.237 | **1.43x med / 1.72x best** |

- Isolated range-loop micro (750k pulls, single thread, in-process perf_counter,
  n=15 interleaved): PRE median 0.185828 / POST median 0.184643 = **1.006x median,
  1.012-1.014x min** — small but consistent, matches the ~15ms lock budget removed.
- Parallel-leg medians moved 0.261 -> 0.237 (~1.10x) and best-sample 0.19-0.19 on both
  sides; the leg is BIMODAL (documented in #190/fix-t121-3: parallel 0.84-3.37s band
  historically, +/-20% noise on this host) — the med ratio is the honest number.
- **The >=3x acceptance number did NOT reproduce on this tip in this window** (host
  never below load 4.0; recorded 3.3-3.9x came from the UNMERGED gh361-fix lazy-spawn
  branch 6cd0dd8b/e503b2be, measured with a 0.73s serial leg — this tip's serial is
  0.34s after the int_binop wave, so the SAME parallel absolute time now reads as a
  smaller ratio). Recorded honestly as the ceiling context.

## Gates (all on the branch build, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/fx403)

- `cargo test -p ap-run --release`: **72 suites, 1126 passed / 0 failed** in the final
  sweep, EXCEPT `tier_seam_differential::test_mixed_chain_forward_and_inverse_three_way`
  ("tier-1 fast path never installed (tier1=0)") — **CONFIRMED PRE-EXISTING**: rebuilt
  the UNCHANGED origin/main tip in a scratch worktree and the test fails identically
  (same assertion, same counter). Env-plumbing gotchas hit en route (facenames/kqueue
  suites resolve helpers via .cargo/config.toml target-dir "target-r20"; symlinked
  helper binaries into $WT/target-r20/{release,debug} — all green after).
- stdlib_modules_differential: **60/60** green.
- gc_differential: **10/10** green.
- Threading corpus: **22/22 byte-exact** vs tests/corpus/threading/expected/ pins.
- Byte-exact A/B vs the PRE binary (rc+stdout+stderr): **85/86 corpus sweep identical**
  (the 1 "diff" is the embedded scratch-worktree path inside a vendored_stdlib traceback,
  both sides byte-identical modulo the path); range-touching battery **13/13** identical.
- bughunt_surrogate_repr::i48_str_coercion_paths failed mid-session on a DISK-FULL
  corrupted build artifact; verified fail-identical on the pre-change binary (git stash
  round-trip) and the whole suite is green on the final build.

## Honest verdict

The recorded lever is fully landed on main (this leaf re-verified it); the branch adds
the completion piece (Range bounds join the lock-free pull protocol), measured byte-exact
with a small consistent serial lift and a favorable parallel-median move under a
contaminated window. The >=3x goal remains NOT MET on this tip in this window; the
dominant remaining floor is the scheduler pool-setup + first-touch cost inside the leg
(24 eager worker spawns measured ~60-90ms of the parallel leg; the lazy-spawn fix exists
on the unmerged gh361-fix branch) plus the documented memory-bandwidth tier-0 floor —
NOT a per-statement lock (profile: zero lock leaves on worker hot paths; the only
per-pull mutex left in the shape was the one this branch removed).

## Honest notes

0. **Quiet window arrived at session end** (load 1.76-1.87 for two full rounds) — the
   quiet-window POST table above is the gate-credible measurement per the ruling. A
   same-window PRE re-measure was attempted (scratch worktree rebuild) but a sibling
   filled /Volumes/tmp mid-build; the PRE A/B numbers above are from the disclosed
   contaminated window (like-for-like interleaved, so the DELTA direction holds).

1. The main session ran at load 4.0-4.6 (fleet baseline); quiet windows were only found
   at session end (see note 0). Best-of with per-round loads recorded throughout.
2. Disk-full event mid-session corrupted cargo artifacts (42 build scripts) — swept and
   rebuilt; the two false failures it produced (thiserror PermissionDenied,
   surrogate i48) were both re-verified against clean builds.
3. The gh223/facenames/kqueue helper ENOENTs are the documented target-dir trap
   (NEXT-T121FIX gotcha; 8374cf3a config-read), NOT regressions.
4. re_fuzz discovered 66 new regex seed cases while gating this branch (the harness
   appends on divergence; suite is GREEN after the seed-replay round, 12/12). The
   FUZZ_SEEDS.txt diff is deliberately LEFT UNCOMMITTED on this worktree (explicit
   pathspec commit; the robustness-ci lane owns that file) — the diff is saved at
   /tmp/fx403-fuzz-seeds-found.patch for whoever picks up that lane.
