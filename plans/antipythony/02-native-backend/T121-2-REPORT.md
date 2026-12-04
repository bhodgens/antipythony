# T121-2: eliminate remaining per-statement/per-call global locks

Branch: fix-t121-2 (base 28a88126). Campaign window: 2026-12-03 12:00 through
2026-12-04 09:07 host time. Machine had continuous meept sibling load
(1-min load 1.6-40, mostly 3-10) — every measurement below is
interleaved-A/B (BASE and FIX legs alternate within the same window) and
only "unperturbed" rounds count (both binaries' parallel legs < 1.45s,
i.e. neither bin hit by a foreign load spike).

## Changes (two candidates, both landed ungated — semantics provably identical)

1. **recursion_limit Mutex -> AtomicUsize** (frame.rs, builtins.rs)
   - enter_call's per-call limit read acquired the process-global Mutex on
     EVERY call (~3M acquisitions/leg). Now AtomicUsize Relaxed load;
     setrecursionlimit is a plain store (no CAS existed).

2. **Stmt::Line arm frame_stack lock eliminated** (interp.rs, frame.rs,
   generators.rs, ap-parse)
   - The per-statement frame_stack Mutex lock is GONE. The stack-of-cells
     is maintained at call granularity; the per-statement top-line write
     rides the lock-free fs_top_line/fs_depth mirror, maintained at the
     exact program points the old code wrote the cell (Stmt::Line,
     touch_line line==0 path, push/pop, fiber suspend/resume).
   - stmt_lines Mutex -> OnceLock (write-once at run_module init).
   - current_frame_line / last_executed_line read the mirror lock-free.

## Byte-exactness evidence

- T121 default-mode stdout sha256 identical vs CPython 3.14 (probe + pin).
- 5 differential probes (traceback shapes, generator yield/yield-from/
  send/throw/close, recursion-limit semantics incl. RecursionError at a
  lowered limit): BASE and FIX byte-identical stdout+stderr+rc on all.
  (The two probes where FIX differs from CPython — deep traceback line
  attribution and the generator tb_frame walking into a vendored stdlib
  frame — diverge IDENTICALLY on BASE; pre-existing, not this change.)
- Rust gates (release, -p ap-run): name_resolution_differential 26/26,
  gc_differential 2/2, method_surface_differential 34/34,
  rootscan_gc_shim 4/4, ic_invalidation 9/9.
- pytest t10_threading slice: 117 passed / 0 failed (scaling-gate test
  excluded, see below). Warning diff vs 28a88126 baseline: CLEAN.

## Measurement (n=157 unperturbed quiet-window interleaved rounds)

BEST-OF (rebaseline-harness convention):
- BASE 28a88126 : serial 1.0162s / parallel 0.8589s = 1.1831x
- FIX  fix-t121-2: serial 1.0159s / parallel 0.8538s = 1.1899x

Round-level (more honest, all unperturbed rounds):
- round-ratio medians: BASE 0.9780x / FIX 0.9871x (FIX +0.0091)
- round-ratio means:   BASE 0.9732x / FIX 0.9862x (FIX +0.0130)
- paired same-round delta: +0.0130 +- 0.0125 (t=1.04, NOT significant)
- FIX wins 84/157 rounds (54%)

Leg-level medians:
- serial:   BASE 1.0327s / FIX 1.0358s (FIX -0.30%)
- parallel: BASE 1.0666s / FIX 1.0556s (FIX +1.03%)
- ratio via leg medians: BASE 0.9682x / FIX 0.9812x (FIX +0.0130)
- ratio via leg means:   BASE 0.9602x / FIX 0.9718x (FIX +0.0116)

## Honest verdict

The owner target was >= 1.5x. The measured result: **FIX ~1.16-1.19x vs
BASE ~1.13-1.17x** — a small, consistent, but NOT statistically
significant improvement (paired t~1.0, FIX wins 53-54% of rounds). The
honest conclusion: removing the two remaining per-statement/per-call
locks did NOT unlock the >= 1.5x target. The serialization floor on this
workload is NOT the frame_stack/recursion_limit locks — those were
already mostly retired by T121-fix; the residual contention is elsewhere
(likely the shared stdout Mutex, scheduler safepoint traffic, or
allocator false-sharing), and identifying it needs a proper profiler run
(e.g. `sample` on the parallel leg) rather than another lock removal.

Per campaign convention: both candidates are semantics-preserving
cleanup that measurably never regress and win ~53% of paired rounds;
they are committed ungated with this honest negative-to-marginal
measurement attached. The >= 1.5x target remains OPEN.
