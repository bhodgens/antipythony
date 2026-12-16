# fused-loop leaf-16: loop3d BitAnd blocker — VERIFIED NEGATIVE (already landed)

Date: 2026-12-15. Branch fl-leaf16 (base 6d884786, verified through current
origin/main 6eb63737). Worktree /Volumes/tmp/apwt/fl-leaf16, target
/Users/caimlas/tmp-target/fl-leaf16 (release).

## Finding

**Remaining-work item 2 (loop3d BitAnd typed arm + admission) is ALREADY
LANDED on origin/main.** Landing commit: `c95863cb`
"perf(fused-loop) leaf (a): BitAnd/BitOr/BitXor typed OSR admission —
loop3d closed 3.38x-BEHIND to 1.98x-AHEAD CPython, byte-exact".
`git merge-base --is-ancestor c95863cb origin/main` → true; still present at
current main tip 6eb63737 (the 6d884786..6eb63737 delta touches only
test-infra/os-face files, nothing in codegen).

Product evidence on current main (this worktree's own inspection):
- `region.rs::typed_binop` now admits OP_BOR/OP_BXOR/OP_BAND (line ~378-380).
- `clif.rs::emit_typed_binop` has plain bor/bxor/band arms (closed-on-i64
  contract, strict smi-band tail owns exactness).
- `crates/ap-codegen-native/tests/osr_bitand_pins.rs` 7/7 green.
- `probes/osrbitand_battery.py` byte-exact vs CPython 3.14 on ALL configs
  (typed default, boxed, perf, perf+boxed, sync/tree).

## Measured (release, current main build, cold single-call, median of 3,
byte-exact precheck per leg, host load 8.7-9.4 — one leg near the gate):

loop3d row (tests/bench/fusedloop/shapes/loop3d.py, bench_mandel(0,0,120)):
- cpython 3.14:        0.0257-0.0285s (multi-leg spread under load)
- cold-typed:          0.0197-0.0204s  → **0.71-0.79x CPython = AHEAD**
- cold-boxed:          0.0908-0.0919s  → 3.18-3.58x behind
- tier0:               0.1325s (consolidated run)

Focused legs (leaf16_measure.py, three repeats across a load window):
0.790x / 0.735x / 0.714x / 0.749x typed vs CPython — consistently AHEAD.
Landing commit claimed 1.98x ahead at load 4-6; we measure 0.71-0.79x ratio
(typed faster than CPython) at load 9-14 — direction confirmed: the wall is
dissolved. Absolute seconds differ from the landing record because this
shape's legs are ~20ms and process startup dominates (the landing's 0.088s
leg used a larger iteration count under osrbitand_loop3d_bench.py).

Consolidated harness re-run at 6d884786 AND at 6eb63737 (results.tsv/json):
- geomeans cold-typed 0.703x/0.705x, cold-boxed 3.86x/3.92x, tier0
  5.63x/5.76x vs CPython — consistent with the leaf-17 record (0.682x).
- loop3d cold-typed AHEAD (0.73x/0.77x); the 7 previously-AHEAD shapes
  (intsum/intmul/divmod/aug/cmp_lt/cmp_ne/truthy_exit) all stay AHEAD
  (0.137x-0.213x); behind shapes unchanged (forsum/twoloop/widen/
  smi_calls/widened_calls/dictget, same named blockers).
- [OSR-TYPED] debug trace: bench_mandel headers 1, 5, 9 all compile TYPED.

## Verdict

VERIFIED NEGATIVE — no code change landed. Remaining-work item 2 is closed
by c95863cb. VERDICT.md's remaining-work map (line 135) predates the landing
and should be annotated (left untouched here: docs-only edit excluded from a
measured verified-negative per the leaf's no-code-change contract; parent may
annotate).

## Gates on this branch (current main 6eb63737, zero product changes)

- ap-codegen-native: 241/241 (39 suites, release)
- ap-run lib: 36/36
- stdlib_modules 60/60, facenames_tiny 15/15, osr_gate 2/2
- ap-gc: 41/41 across its suites (28+1+9+3)
- osr_bitand_pins 7/7
- osrbitand_battery.py: CPython == typed == boxed == perf == sync, byte-exact
