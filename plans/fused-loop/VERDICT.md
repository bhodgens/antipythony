# fused-loop leaf 14 — the consolidated geomean verdict (campaign close)

Branch: `perf/osr-leaf14` (cut from origin/main, rebased onto 0335e6f3 mid-leaf
when origin advanced by two test/fmt-only commits). Worktree:
/Volumes/tmp/apwt/osr-l14, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/osr-l14.
Oracle: /opt/homebrew/bin/python3.14. Binary: release `antipythony` at commit
0335e6f3. APX_SYNC_TIERUP unset everywhere (the leaf-5 finding). **Never pushed.**

## The harness

`tests/bench/fusedloop/run_consolidated.py` — the consolidated bench the
campaign was missing. Shapes (14): the A-4 eight (intsum, intmul, divmod,
loop3d, widen, smi_calls, widened_calls — widened_calls_big dropped as a
duplicate of widened_calls at higher n) + the leaf-5 for-range pair (forsum,
twoloop) + the aug-only shape + the leaf-11 compare-exit trio (cmp_lt, cmp_ne,
truthy_exit) + the leaf-13 dictget shape. Configs per shape, median-of-3
subprocess legs each: cpython (`python3.14 -S`), cold-typed / cold-boxed
(adaptive tier, single cold call, `APX_OSR_TYPED` A/B), tier0 (tree), and the
warm discipline (10 cheap warmup calls + the timed call in one process) for
typed and boxed. Byte-exact precheck on every config (last-line compare for
multi-print shapes): a shape whose output diverges from CPython is SKIPPED,
never timed (this fired once — the regression finding below). Raw rows:
`results.tsv`; machine rows + geomeans: `results.json`.

## The consolidated numbers (2026-12-15 02:34, load 3-4, commit 0335e6f3)

Cold single-call (the A-4 discipline), seconds, median of 3; ratio = ours /
CPython 3.14:

| shape | typed | boxed | tier0 | CPython | typed/CPython |
| --- | --- | --- | --- | --- | --- |
| intsum | 0.0217 | 0.4490 | 0.7784 | 0.1038 | **0.21 (4.8x ahead)** |
| intmul | 0.0260 | 0.5275 | 0.8432 | 0.1228 | **0.21 (4.7x ahead)** |
| divmod | 0.0317 | 0.7536 | 1.1684 | 0.2279 | **0.14 (7.2x ahead)** |
| forsum | 0.1933 | 0.3049 | 0.3347 | 0.0811 | 2.38 behind |
| twoloop | 0.2506 | 0.3080 | 0.3317 | 0.0829 | 3.02 behind |
| aug | 0.0145 | 0.4296 | 0.7564 | 0.0961 | **0.15 (6.6x ahead)** |
| cmp_lt | 0.0145 | 0.4371 | 0.7596 | 0.0962 | **0.15 (6.6x ahead)** |
| cmp_ne | 0.0155 | 0.3304 | 0.8540 | 0.0990 | **0.16 (6.4x ahead)** |
| truthy_exit | 0.0179 | 0.3537 | 0.6301 | 0.1219 | **0.15 (6.8x ahead)** |
| loop3d | 0.0924 | 0.0919 | 0.1360 | 0.0273 | 3.38 behind |
| smi_calls | 0.1431 | 0.1440 | 0.1286 | 0.0280 | 5.11 behind |
| widened_calls | 0.1881 | 0.1891 | 0.1636 | 0.0378 | 4.97 behind |
| dictget | 0.1111 | 0.1103 | 0.1159 | 0.0478 | 2.33 behind |
| widen | SKIPPED — warm divergence (the regression below); cold rows byte-exact, typed≈boxed 1.0x, ≈5.4x behind |

**Geomean vs CPython over the 13 measurable shapes: cold-typed 0.661x
(1.51x ahead), cold-boxed 3.79x behind, tier0 5.34x behind. Warm discipline
geomean: typed 0.869x (1.15x ahead), boxed 4.87x behind.** Per-shape
typed/CPython ratios are stable cold→warm within noise on the lifted shapes.

## The verdict

The campaign's typed-OSR mechanism is real and consolidated: SEVEN of the
thirteen measurable shapes went from the A-4 baseline (22-36x BEHIND CPython)
to 4.7-7.2x AHEAD — intsum, intmul, divmod (the original A-4 wall shapes),
the augop body, and the leaf-11 compare-exit trio — with the geomean crossing
CPython (0.66x cold) for the first time on this benchmark family. The win is
the typed OSR body: typed/boxed = 0.03-0.06x on the lifted shapes (the boxed
per-op seam was 15-30x of the cost), and the cold first-poll install (leaf 12)
is what makes the A-4 harness's own single-call discipline measure the lift.

Six shapes stay behind, each with a NAMED blocker (never silent):

1. **loop3d (3.38x behind)** — the `n & 255` BinOp::BitAnd is outside the
   typed op set (region.rs::typed_binop: ADD/SUB/MUL/FLOORDIV/MOD only);
   the inner-loop blocks poison every admissible region. Blocker: BitAnd
   typed arm + admission. (Warm row also inflated by the same regression
   class — see below; cold is the honest number.)
2. **forsum (2.38x) / twoloop (3.02x)** — the for-head chain admits and
   transfers typed (leaf 5: ~99.86% of elements stepped typed on forsum),
   but the typed IterNext seam + per-transfer head entry costs more than
   CPython's specialized FOR_ITER on this shape; twoloop additionally runs
   loop 2 in the in-module baseline (the leaf-12 boundary: no polls inside
   the typed body — the in-typed-body poll re-entry was lldb-proven
   unsound in the leaf-6/9/10 salvage and stays reverted). Blockers: the
   head-entry cost floor; multi-loop re-OSR needs a sound poll design.
3. **smi_calls (5.11x) / widened_calls (4.97x)** — call-in-loop bodies:
   the leaf-10 admission has no emitter (landed admission would be dead
   code; the salvage rejected exactly that). Blocker: mono-call admission
   + the boxed h_call through the twin site-id walk (leaf-5 prefix Call
   precedent), a follow-up leaf.
4. **dictget (2.33x)** — leaf-13's verdict stands: dict-op loops OSR into
   the boxed in-module baseline (admission refuses Subscript sites without
   snapshots; no typed dict arm in the OSR body), so the row is
   dispatch-floor bound; typed≈boxed 1.01x confirms it. Blocker: typed
   dict seam in the OSR body.
5. **widen** — cold: entry-guard deopts once, boxed-identical exact (1.0x
   vs boxed, ≈5.4x behind — the strict smi band gate refuses the typed
   body at 2^59 and never re-arms; that is the leaf-3 design row still
   unlanded on the tier-1 route). WARM: diverges — the regression below.

## REGRESSION FOUND BY THIS BENCH: the warm-widen break (filed; FIXED upstream by f4a07d2e, verified by leaf-15)

The consolidated harness's WARM config caught what every prior leaf's
cold-single-call battery missed: on any binary carrying leaf 9 (18c66440),
a warmup-then-time run of the widen shape under strict adaptive prints the
WRONG result (`3000000` — the loop bound — where CPython prints
576463752303423488). Deterministic. Probe: `probes/leaf14_warm_widen_repro.py`
(exit 1 = diverged, as on this tip).

Bisect: eafc0077 (leaves 1-5+12) EXACT → 5372b869 (leaves 7+8) WRONG;
the delta is leaf 9's augop hotness tags (18c66440). Mechanism: the
(cur,rhs) tags let the augop-bearing widen body reach `has_int_hotness`
for the first time, so the fn compiles a TIER-1 fast path at the call
boundary — and the strict-mode tier-1 path mis-executes the 2^59-crossing
loop. NOT an OSR bug (`APX_OSR_OFF=1` still wrong with transfers=0,
tier1=1; `APX_TIER=tree`/bytecode exact; PERF MODE EXACT — the i64
domain has no smi gate to break). Pre-leaf-9 binaries are exact because
widen never reached tier-1 before the tags existed.

Root-cause pointer for the fix leaf: the leaf-3 design row ("strict OSR
bodies adopt the perf P1 overflow ops, or the shape deopts ONCE to
baseline") was scoped to OSR bodies; leaf 9 unlocked the TIER-1 route for
augop bodies and exposed that the strict tier-1 smi-range side-exit
(`check_smi_range_or_tail` → twin continuation, clif.rs:4880) mishandles
an accumulator that leaves the smi band mid-loop. Fix scope: strict tier-1
adopts the P1 overflow ops or a once-only deopt-and-stay, plus a pin on
the warm-widen shape (the repro script is ready to become one).

## Gates on this branch (0335e6f3 + docs/bench/probe files only)

- ap-codegen-native: 228/228 passed, 0 failed (36 suites, release).
- ap-run lib: 36/36.
- stdlib_modules 60/60, facenames_tiny 15/15, gc 10/10, osr_gate 2/2.
- leaf13 dict-route differential: 10/10.
- values corpus: 53/53 (probes/values_corpus_gate.py, AP_VALUES_BIN at this
  target dir).
- The warm-widen repro diverges on this tip BY DESIGN of the probe (it is
  the regression record; the fix leaf flips it to exact).

## Remaining work (the honest map)

1. Warm-widen strict tier-1 fix + pin (leaf-15 sized; repro committed) —
   RESOLVED before leaf-15 ran: f4a07d2e (fix/gh#404, entry-guard fail-edge
   empty flush) landed upstream; leaf-15's verification pass (CAMPAIGN.md
   section 14) found the pin already green and the mid-loop side-exit sound.
2. loop3d BitAnd typed arm + admission.
3. Multi-loop re-OSR: a sound in-typed-body poll design (the leaf-6/9/10
   salvage's stack-growth proof is the constraint any design must beat).
4. Mono-call admission + emitter for call-in-loop bodies (leaf-10 redo
   WITH the emitter this time) — LANDED by leaf-18 (CAMPAIGN.md section
   15): mechanism complete, byte-exact cold+warm, sound; the lift is the
   dispatch-shortcut floor (~1-2% on the def-wrapped row) because the
   call-boundary cost IS the observable frame machinery (tracebacks,
   sys._getframe, recursion accounting). The committed module-level rows
   are untouched by construction (module frames never OSR); the two
   priced successor levers live in the leaf-18 section.
5. Cold vs warm install semantics: both the cold first-poll install
   (leaf 12) and the warm call-boundary drain work; the warm geomean
   (0.869x) sits below cold (0.661x) mostly on loop3d's warm row
   (30.9x — it pays the regression-adjacent warm inflation on an
   already-behind shape); worth one measurement leaf to split
   install-timing cost from shape behavior before optimizing anything.
6. dictget typed dict arm in the OSR body (leaf-13 follow-up).

Never pushed.
