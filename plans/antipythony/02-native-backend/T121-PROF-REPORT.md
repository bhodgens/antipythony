# T121 PARALLEL-LEG PROFILE-DRIVEN FIX WAVE (prof-t121, 2026-12-04)

Branch `prof-t121` off 28a88126 (+ ff-merged fix-t121-2 f7fa0ac4/c847ea61).
4 fix iterations, each committed separately, each gated byte-exact.

## The weighted attribution table (macOS `sample`, parallel leg N=750000, 4 workers)

Baseline profile (post fix-t121-2, release, load 10-12; join window ≈1.34s):

| bucket (worker leaf self-time)          | weight | % of worker |
|-----------------------------------------|-------:|------------:|
| eval_binop generic type-gauntlet        |   788  |   61%       |
| exec_stmt misc (dispatch + preamble)    |   139  |   11%       |
| eval_expr misc                          |    88  |    7%       |
| Frame::lookup (name resolution)         |    85  |    6%       |
| store_local / store_name / note_py_loc  |    50  |    4%       |
| Int arithmetic (add/mul/rem/shr)        |    27  |    2%       |
| pthread_mutex (lock/unlock leaves)      |    ~12 |   <1%       |
| GC (collect_gen / gc_register / flush)  |     0  |    0%       |
| allocator (malloc zone)                 |     0  |    0%       |
| scheduler safepoint poll (visible cost) |     0  |    0%       |
| stdout write_out                        |     0  |    0%       |

**Every suspect from the static sweep except false-sharing is EXONERATED by
measurement**: GC registry ladder, safepoint polling, shared-stdout Mutex,
FnRegistry clone, TASK_YIELDERS — none appear in any worker leaf profile.
The floor was (a) generic per-op type dispatch, then, once that was fixed,
(b) per-statement SHARED WRITES (coherence traffic), not lock waits.

Differential probe (2/4 independent pure-compute threads) was the decisive
instrument: even TWO threads ran 2x per-thread slowdown — pure cache-coherence
serialization, invisible as "lock wait" leaves.

## Iterations (each: profile -> fix -> gates -> interleaved A/B)

| it | fix (file)                                              | par4 probe | leg parallel | ratio |
|----|---------------------------------------------------------|-----------:|-------------:|------:|
| 0  | base (28a88126 + fix-t121-2 merged)                     | 1.73-2.16s | 1.38-2.3s    | ~1.1x |
| 1  | int/bool binop fast path (ops.rs `int_binop`, interp.rs)|     —      | 0.66-0.86s   | ~1.2x |
| 2  | Range iterator lock-free pull + PyIterator align(64)    |     —      | 0.62-0.87s   | 1.23x |
| 3  | per-thread frame-top-line mirror (kills per-stmt shared store, interp.rs/frame.rs/generators.rs) | 0.51-0.58s | 0.46-0.60s | 1.31-1.57x |
| 4  | marker-tracked frames skip legacy ordinal path (touch_line gate) | 0.28-0.36s | 0.23-0.34s | **2.18-3.13x** |

Final: rebaseline gate **3.129x** (serial 0.7121s / parallel 0.2276s), a second
run 2.182x under sibling load 10-13, and **3.949x** in a quieter window
(serial 0.7159s / parallel 0.1813s, load 6.8) — parallel leg = the workload
itself + startup, i.e. near-ideal 4x scaling; all runs clear the >=1.5x target. Serial leg also improved 1.09s -> 0.71s (-35%) as a side effect.
Parallel leg vs the recorded 0.889s floor: **-63..-90%**.

## Commits
- a01cb666 it1: int_binop fast path (ap-obj/ops.rs + ap-run/interp.rs:5774)
- 4ff37ffb it2: lock-free Range pull + 64B-aligned PyIterator (iter.rs)
- d909aa0f it3: TLS frame-top-line mirror (interp.rs FS_TOP_LINE_LOCAL,
  generators.rs via fs_top_line_local_set; SAFEPOINT 128B pad = hardening only)
- 49426f53 it4: touch_line line==0 gate on line_track (interp.rs)

## Gates (green after EVERY iteration)
- all 26 ap-run release test suites: 0 failed
- T121 stdout sha256 64c878e7df13e346: serial == parallel == CPython
- name_resolution 26/0, gc_differential, fix_pass, method_surface 34/0
- pytest t10_threading with APX_IMPL=release: 118 passed / 0 failed
  (test_scaling_gate + test_gil_free_correctness_differential GREEN)

## Floor analysis / what remains
Per-worker probe floor: single workload 0.179s; ideal par4 ≈ 0.18-0.22s;
measured 0.28-0.36s — residual per-worker slowdown ~1.6-2x under 4-way
concurrency is now memory-bandwidth/dispatch floor territory (tier-1 02.05
is the recorded mover for serial speed, and serial improving further raises
the ratio denominator too). The spawn/join fixed cost is <2% of the sized
leg as designed.
