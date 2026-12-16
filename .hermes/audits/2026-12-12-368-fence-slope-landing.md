# gh #368 landing record — plateau-slope fence (branch fix/368-fence-slope)

## What landed

`crates/ap-cli/tests/ast_getattr_fence.rs` — the leak fence now measures the
plateau slope, not the absolute peak (gh #368; the #372 attribution
a840f166 proved the probe RSS is deferred-collection churn, not a leak):

- LAYER 1 (primary leak verdict): sample RSS for the whole run; after a
  healthy exit, fit a least-squares slope over the trailing 60s window
  (`trailing_slope_mb_per_sec`). Fail only if slope > 0.5 MB/s sustained at
  end-of-run (the monotonic-growth leak signature). Env knobs:
  AP_AST_FENCE_SLOPE_MB_PER_SEC / _WINDOW_SECS / _MIN_RUN_SECS.
- LAYER 2 (secondary runaway tripwire): the absolute cap stays, re-priced
  512 -> 720MB (see pricing note below). In-loop kill only; the leak
  verdict never rides on it. Knobs: AP_AST_FENCE_SPIKE_CAP_MB (new), legacy
  AP_AST_FENCE_RSS_MB now aliases the spike cap.
- LAYER 3 (deadline): RELEASE_DEADLINE_SECS 600 -> 900 in
  `crates/ap-cli/tests/common/probe_bin.rs` (measured release walls
  219-272s + the full run the 240s wall watchdog killed left 600 under
  2.5x headroom); debug = 9000s, clearing the documented 1594s debug run
  with >5x headroom. Pins updated to the new numbers.
- Fence contract documented in the suite header (three layers + knobs +
  #372 citation).
- New unit pins: flat plateau not-a-leak, transient spike that reclaims
  not-a-leak, monotonic end-of-run growth IS a leak, single-sample window
  no-verdict, spike-cap value pin.

## Spike-cap pricing note (deviation from the dispatch's 640)

The dispatch priced the secondary tripwire at 640MB from the #372
1s-sampled evidence (worst healthy 568MB). The fence's OWN sampler runs at
100ms and its first run read a healthy 646MB burst (~100ms-scale allocation
burst above the 1s-sampled 556-558MB plateau; the same binary sampled at 1s
in the same window tops at 557.6MB, holds a 25s plateau at 556-558, drops
to 414MB (reclaim) and finishes 432-434MB, final-60s slope -1.0 MB/s).
640 would have left the fence breaching on healthy run 1 — re-priced to
720MB (1.11x the fence-sampled worst healthy value, ~13x under any
plausible churn, and the leak verdict does not ride on it).

## Gate evidence (this worktree, target dir /Volumes/tmp/aptarget/fx368)

- Full suite `cargo test -p ap-cli --test ast_getattr_fence`:
  20 passed / 0 failed. Two full leak-fence runs to completion:
  - run 1: peak 654MB (90% of cap), trailing 60s slope -3.167 MB/s,
    262s wall, 2360 samples.
  - run 2 (full-suite pass): peak 572MB (79%), slope -2.967 MB/s, 258s.
  `fence_kill_path_is_live` green (kill path fired at 38MB vs the 8MB hog
  cap — the self-test keeps its ABSOLUTE cap by design).
- stdlib_modules_differential: 60/60 (separate run, same tree).
- rustfmt --check clean on both touched files (workspace-wide fmt drift on
  main is pre-existing, untouched here).
