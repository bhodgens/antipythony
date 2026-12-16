# fused-loop leaf 17 — warm-vs-cold install-cost decomposition (measurement-only)

Branch `fl-leaf17` (cut from origin/main @ 6d884786). Worktree
`/Volumes/tmp/apwt/fl-leaf17`, binary release
`/Users/caimlas/tmp-target/fl-leaf17/release/antipythony`, oracle
`/opt/homebrew/bin/python3.14` (3.14.7). Battery:
`probes/leaf17_warm_cold_decomp.py` (commit-only; zero product commits).
Raw rows: `probes/leaf17_results.json` + `probes/leaf17_results.tsv`.
APX_SYNC_TIERUP unset everywhere; load 3-6; 2026-12-15.

## HEADLINE FIRST: the leaf-14 warm harness had a generator bug

The leaf-14 warm-wrapper generator shrank ONLY a single bare-int argument:
`re.sub(r"\((\d+)\)", "(10000)", call)`. Two shapes match nothing:

- `loop3d`: the timed call is `bench_mandel(0, 0, 120)` — three args, no
  `(<int>)` pattern → the 10 "warmups" were 10 FULL-SIZE mandel runs.
  Warm row = 11 full executions. Leaf-14's loop3d warm 0.844s ≈ 11 ×
  0.092s cold; tier0 warm 1.389s ≈ 11 × 0.136s. The "30.9x warm row"
  and the "regression-adjacent warm inflation" in the VERDICT were this
  arithmetic, not a runtime behavior.
- `dictget`: `op_getitem(D, 200000)` — identifier-led arg → unshrunk;
  the warm row summed ~4 full 200k-iteration prints (leaf-14 warm
  0.422s vs cold 0.111s). Same bug.

Leaf-17 regenerated every warm file with ALL integer literals in the
timed call shrunk to 10 (`re.sub(r"\b\d+\b", "10", call)`), so the warm
discipline measures warmup-then-time as intended. **Remediation for the
bench owner:** fold the `\b\d+\b` shrink into
`run_consolidated.py::warm_file` and delete the stale committed
`shapes/_warm_*.py` files (they are not in git — they were on disk in
the osr-l14 worktree and reproduced here from that stale state; the
regenerated files are gitignored/untracked in this worktree too).

## The corrected battery (14 shapes × 7 configs, median of 3)

Configs: cold-typed / cold-boxed / cold-noosr (APX_OSR_OFF=1 — no OSR or
tier-1 compile ever fires) / warm-typed / warm-boxed / warm-noinst /
tier0 (APX_TIER=tree). All rows byte-exact vs CPython pre-timed (including
warm on the fixed files; the known warm-widen wrong-value regression did
NOT reproduce at 6d884786 — widen warm prints the exact value now).

Seconds, typed rows (full A/B in leaf17_results.json):

| shape | cold | warm | warmup-only | warm/cold | /CPython cold | /CPython warm |
| --- | --- | --- | --- | --- | --- | --- |
| intsum | 0.0240 | 0.0231 | 0.0159 | 0.96 | 0.242 | 0.233 |
| intmul | 0.0267 | 0.0264 | 0.0149 | 0.99 | 0.224 | 0.222 |
| divmod | 0.0316 | 0.0328 | 0.0155 | 1.04 | 0.146 | 0.151 |
| forsum | 0.1875 | 0.1872 | 0.0122 | 1.00 | 2.266 | 2.262 |
| twoloop | 0.2392 | 0.2415 | 0.0138 | 1.01 | 2.935 | 2.963 |
| aug | 0.0153 | 0.0154 | 0.0100 | 1.01 | 0.157 | 0.158 |
| cmp_lt | 0.0156 | 0.0177 | 0.0097 | 1.13 | 0.159 | 0.180 |
| cmp_ne | 0.0158 | 0.0169 | 0.0098 | 1.07 | 0.159 | 0.169 |
| truthy_exit | 0.0171 | 0.0184 | 0.0102 | 1.08 | 0.147 | 0.158 |
| loop3d | 0.0213 | 0.1605 | 0.0826 | 7.53 | 0.876 | 6.600 |
| widen | 0.6073 | 0.6113 | 0.0157 | 1.01 | 6.105 | 6.145 |
| smi_calls | 0.1219 | 0.1217 | 0.1223 | 1.00 | 4.785 | 4.777 |
| widened_calls | 0.1636 | 0.1664 | 0.1662 | 1.02 | 4.531 | 4.608 |
| dictget | 0.1034 | 0.1034 | 0.0781 | 1.00 | 2.297 | 2.298 |

Geomean vs CPython: cold-typed **0.709x**, warm-typed **0.837x**.
Geomean warm/cold: **1.179x**; without loop3d: **1.022x** (the whole
warm deficit that survives the harness fix is loop3d plus a ≤13% tax on
the three compare-exit shapes).

Note vs leaf-14: loop3d cold is now 0.88x (AHEAD) — leaf (a) c95863cb
(BitAnd/BitOr/BitXor typed admission) landed on main since leaf-14 and
closed the 3.38x-behind cold row; leaf 10 (call-in-loop admission) also
landed.

## Where the warm deficit lives (the decomposition)

**One-time install cost is NOT the warm deficit — it is ~1-3 ms total,
and the warm discipline hides it entirely.** Measured via warmup-only
files (the 10 warmup calls, no timed call) typed vs APX_OSR_OFF=1:

- install delta = warmup_only[typed] − warmup_only[noinst] is
  +0.6 ms to +2.5 ms on every normally-shaped body (intsum 2.5 ms,
  divmod 1.1 ms, cmp_lt 0.7 ms) — the tier-1/OSR compile cost.
- The warm regime amortizes it: warmup-only typed < warmup-only noinst
  on the call-in-loop shapes even WITH the compile inside (loop3d
  0.0826 vs 0.1285; dictget 0.0781 vs 0.1145) — one-time install is
  paid back inside the warmups on those shapes.

**Transfer-buffer cost is not separately visible at these n** — the
cold single-call rows already include the fill (the OSR-BY-CALL entry
fills the buffer before the body runs), and cold ≈ warm on 12 of 14
shapes within noise. No config split isolates a per-transfer tax.

**Steady-state body throughput explains every remaining warm gap:**

1. **loop3d warm 7.53x cold — the installed TIER-1 path is slower than
   the cold OSR path on this shape.** Controls: a single fresh call in
   a fresh process = 0.0202s typed vs 0.1346s noosr (the OSR body is
   6.7x faster than baseline — the mechanism works); but the 10-warmup
   regime compiles a TIER-1 fast path at the call boundary
   (`[TIER1-STATS] install fn=bench_mandel regions=1 installs=1
   side_exits=1`, tierup retained=1, transfers=11) and the timed call
   then runs through THAT path (marginal timed-call cost in the warmed
   process ≈ 0.078s vs 0.005-0.017s for every other shape — 5-15x
   worse). This is the leaf-14 regression class (strict tier-1 route,
   `check_smi_range_or_tail` family / tier-1 body admission) now
   observable on loop3d through a CLEAN harness — the shape's warm row
   in leaf-14 was 30.9x from the generator bug; the honest warm row is
   6.6x vs CPython, and the deficit is the tier-1-serves-worse-than-OSR
   split, not install timing. NOT the warm-widen wrong-value bug
   (byte-exact here); the sibling fix leaf's mechanism (tier-1 strict
   route) is the same seam.
2. **cmp_lt/cmp_ne/truthy_exit warm/cold 1.07-1.13x** — small steady
   warm tax (~2-3 ms on a 16-19 ms cold row), same direction on all
   three compare-exit shapes; plausibly the warmed tier-1 boundary
   execs (compiles=7, execs=13 in the warm file vs 3 on cold) paying
   guard checks the cold OSR body doesn't. Within noise of the geomean
   but consistent. Shape behavior, not install.
3. **widen warm/cold 1.01x** — the wrong-value regression is fixed at
   this tip (byte-exact warm), and warm ≈ cold ≈ boxed ≈ 6.1x behind:
   the smi-band refusal + single deopt design row, unchanged by warmth.

## Verdict (VERDICT remaining-work item 5, answered)

- The leaf-14 warm geomean deficit (0.869x vs cold 0.661x) was
  **~90% harness artifact**: the unshrunk warm files on loop3d+dictget.
  Corrected: warm 0.837x vs cold 0.709x; excluding loop3d the warm
  geomean is 1.022x/1.014x ≈ cold. **There is no general
  warm-install-cost deficit to optimize.**
- **Install timing (compile) cost is real but trivial: 0.6-2.5 ms
  per shape, always amortized inside 10 warmup calls.** Nobody should
  optimize the OSR/tier-1 compiler for speed on this evidence.
- **The one real warm deficit is loop3d: warm-typed 7.53x its own cold
  row (6.6x CPython), caused by the warmed call-boundary TIER-1 path
  serving the timed call ~8x slower than the cold OSR body** — shape +
  tier-route interaction, adjacent to the strict tier-1 seam the
  sibling widen-fix leaf is repairing, but a DIFFERENT symptom (slow,
  not wrong). Recommend the widen-fix leaf's tier-1 smi/range work be
  followed by a loop3d-warm pin; the repro is `shapes/_warm_loop3d.py`
  regenerated by the committed probe.
- forsum/twoloop (2.3-2.9x behind), smi/widened_calls (4.5-4.8x),
  dictget (2.3x) are warm-invariant — their deficits are the known
  cold blockers (head-entry floor, mono-call emitter, typed dict seam),
  unchanged by the warm/cold split. widen 6.1x is the smi-band design
  row. These need the named product work, not warm-path work.

## Files on this branch

- `probes/leaf17_warm_cold_decomp.py` — the probe/battery (product-free).
- `probes/leaf17_results.json` — full rows: 7 configs × 14 shapes +
  warmup-only + controls + stats lines.
- `probes/leaf17_results.tsv` — raw timing rows.

Never pushed to main; measurement-only leaf, no product commits.
