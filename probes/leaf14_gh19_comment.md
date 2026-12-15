**fused-loop leaf 14 — consolidated geomean verdict (campaign close)**

Branch `perf/osr-leaf14` (rebased onto 0335e6f3; never pushed). Deliverables: `tests/bench/fusedloop/run_consolidated.py` (the consolidated harness), `plans/fused-loop/VERDICT.md`, CAMPAIGN.md §14, probe `probes/leaf14_warm_widen_repro.py`. Gates: ap-codegen-native 228/228, ap-run lib 36/36, stdlib 60/60, facenames 15/15, gc 10/10, osr_gate 2/2, leaf13 differential 10/10, values corpus 53/53.

**Geomean vs CPython 3.14 over 13 measurable shapes: cold-typed 0.661x (1.51× AHEAD), cold-boxed 3.79× behind, tier0 5.34× behind. Warm discipline: typed 0.869x, boxed 4.87×.** Cold single-call, median of 3, byte-exact precheck on every config:

| shape | typed | boxed | tier0 | CPython | typed/CPython |
|---|---|---|---|---|---|
| intsum | 0.0217 | 0.4490 | 0.7784 | 0.1038 | **0.21 (4.8× ahead)** |
| intmul | 0.0260 | 0.5275 | 0.8432 | 0.1228 | **0.21 (4.7× ahead)** |
| divmod | 0.0317 | 0.7536 | 1.1684 | 0.2279 | **0.14 (7.2× ahead)** |
| aug | 0.0145 | 0.4296 | 0.7564 | 0.0961 | **0.15 (6.6× ahead)** |
| cmp_lt | 0.0145 | 0.4371 | 0.7596 | 0.0962 | **0.15 (6.6× ahead)** |
| cmp_ne | 0.0155 | 0.3304 | 0.8540 | 0.0990 | **0.16 (6.4× ahead)** |
| truthy_exit | 0.0179 | 0.3537 | 0.6301 | 0.1219 | **0.15 (6.8× ahead)** |
| dictget | 0.1111 | 0.1103 | 0.1159 | 0.0478 | 2.33 behind |
| forsum | 0.1933 | 0.3049 | 0.3347 | 0.0811 | 2.38 behind |
| twoloop | 0.2506 | 0.3080 | 0.3317 | 0.0829 | 3.02 behind |
| loop3d | 0.0924 | 0.0919 | 0.1360 | 0.0273 | 3.38 behind |
| widened_calls | 0.1881 | 0.1891 | 0.1636 | 0.0378 | 4.97 behind |
| smi_calls | 0.1431 | 0.1440 | 0.1286 | 0.0280 | 5.11 behind |
| widen | SKIPPED — see the regression below; cold rows byte-exact, typed≈boxed 1.0×, ≈5.4× behind |

The A-4 wall is closed: intsum/intmul/divmod (measured 22-36× behind in A-4) are now 4.7-7.2× AHEAD of CPython 3.14 on the same cold single-call discipline, via the typed OSR body + the leaf-12 first-poll install. The mechanism's worth is visible in typed/boxed = 0.03-0.06 on the lifted shapes.

**REGRESSION found by this bench (the warm config did what no cold battery could):** on any binary carrying leaf 9 (18c66440), a warm-then-time run of the widen shape under strict adaptive prints the WRONG result (`3000000` where CPython prints `576463752303423488`). Deterministic; repro `probes/leaf14_warm_widen_repro.py`. Bisected eafc0077 (exact) → 5372b869 (wrong): leaf 9's augop hotness tags let the widen body reach `has_int_hotness`, so a **tier-1 fast path compiles for the first time**, and the strict tier-1 smi-range side-exit (`check_smi_range_or_tail` → twin continuation) corrupts the 2^59-crossing accumulator. NOT an OSR bug: `APX_OSR_OFF=1` still wrong (transfers=0, tier1=1); tree/bytecode exact; **perf mode exact** (no smi gate in the i64 domain). Fix scope: strict tier-1 adopts the P1 overflow ops or deopts once-and-stays (the leaf-3 design row, never landed on the tier-1 route), + pin the warm-widen shape.

**Remaining work (the honest map):**
1. Warm-widen strict tier-1 fix + pin (repro committed, leaf-15 sized).
2. loop3d BitAnd typed arm + admission (the one op outside the typed set).
3. Multi-loop re-OSR: a sound in-typed-body poll design (the leaf-6/9/10 stack-growth proof is the constraint).
4. Mono-call admission + emitter for call-in-loop bodies (leaf-10 redo WITH the emitter).
5. Cold vs warm install semantics: one measurement leaf to split install-timing cost from shape behavior (warm geomean 0.869 vs cold 0.661, mostly loop3d's warm row).
6. Typed dict seam in the OSR body (dictget 2.33×, dispatch-floor bound per leaf 13).
