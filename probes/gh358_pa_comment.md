## PA-lite landed on branch `perf-autopromote-pa` (phase 1 of DISCOUNT-TIER-PLAN, worktree off `f8c6715a`)

Tree→bytecode hotness auto-promotion on the DEFAULT path, per plan §1: call-entry (trip 4) + tree-walker `for` back-edge (trip 8) counters per code object in a thread-local table keyed on the `Arc<FnDef>` pointer (same identity key `tier_override`/BC_CACHE use); trip pins `EffectiveTier::Bytecode` for SUBSEQUENT calls through the existing dispatch arm; lowerer `Ok(None)` tree fallback keeps the rung semantics-preserving — no deopt surface, no tier-1 rung, no background compiler. Kill-switch `APX_AUTO_PROMOTE=0` (OnceLock precedent), explicit `--tier`/`APX_TIER` suppresses promotion, `APX_AUTO_PROMOTE=tier1` rejected loudly, `APX_AUTO_PROMOTE_TRIPS` tuning hook, `APX_AUTO_PROMOTE_STATS=1` → `[AUTO-PROMO] promos=N lower_fallbacks=N`. Module/comprehension frames (promo_key 0) never count → **dict.build unaffected** (gh #362 posture preserved).

### Row battery (best-of-3 vs fresh `f8c6715a` base binary, load 7.8 window, ratios vs CPython 3.14.7)

| row | base | head (default path) | plan estimate | verdict |
|---|---|---|---|---|
| P09 dict.getitem 48KiB | 0.085 | **0.294** | 0.28–0.31 | **HIT** |
| P09 dict.get 48KiB | 0.101 | **0.265** | 0.22–0.27 | **HIT** |
| P09 dict.iter 48KiB | 0.136 | **0.319** | ~0.32 | **HIT** |
| P09 dict.build 48KiB | 0.237 | 0.251 | no lift | unaffected ✓ |
| P06 str.split 48KiB | 0.997 | **1.046** | 1.1–1.25 | crossed 1.0, below est. |
| P06 str.join 48KiB | 0.773 | 0.766 | 0.85–0.95 | **NOT lifted — see note** |

Head spreads 0.8–5.2%. p09-shape ns/op: getitem 293→81, get 300→110, iter 116→44 — bytecode-route parity (83/106/45) on the shipping default, plan §0 arithmetic confirmed.

**Join honesty note**: promo fires on p06 (`[AUTO-PROMO] promos=6`) but `emit()` itself is **lowerer-rejected on current main** (BC-STATS fallbacks=1 on both promo-on and forced-`APX_TIER=bytecode` runs — the ternary at `gbs = nbytes / best / 1e9 if best > 0 else 0.0` / `min(...)` shape; str_join/str_split themselves are NOT the deficit — forced bytecode shows join 4.71–4.96 µs == tree 4.71–4.79 µs on this lineage). The plan's "wrapper+window def-calls go bytecode" assumption doesn't hold until the lowerer covers the emit shape; that's a bytecode-lowering-coverage item (B-class, gh #362 lane family), not a tier-dispatch mechanism gap. Split's lift lands below estimate because the 48KiB split kernel is already native-dominated.

### Gates (all sequential, `--test-threads=1`, jobs=4, pinned CARGO_TARGET_DIR)

- **gh358_autopromote pins: 21/21 GREEN** (new suite): cold-run equivalence (kill-switch OFF → zero [AUTO-PROMO]/[BC-STATS] footprint + byte-exact vs explicit tree AND vs the **base binary** — values 53/53 triplet-identical, stdlib 54/54 modulo the embedded checkout-path string), trip shapes with `[BC-STATS] execs>0` proof (back-edge + call-entry independently), stability (1000 calls → promos=1 exactly, lower_fallbacks=0), gh #359-class comp shapes under `APX_AUTO_PROMOTE=1` byte-exact (no anomaly reaches the bytecode ladder — promo-on == kill-switch-off == forced-bytecode output), recursion, generators/mid-loop break, module-frame exclusion, TRIPS override, explicit-tier suppression, tier1 rejection, traceback fidelity (promoted-route stderr **byte-identical to the tree route** incl. frame lines; CPython structure match — the bytecode route is exact where adaptive degrades per 02.05e).
- values **53/53 × 2 modes** (`--tier 0`, `--tier adaptive` via ap-run-eval seam, promo default on) ✓; stdlib corpus 48/54 — **identical fail-set to the base binary** (6 pre-existing); `stdlib_modules_differential` **60/60** ✓; `t5_strdtype` **11/0** ✓.
- W-suites: gh176 13/0, tier1_iter_i64 5/0, iter_i64 9/0, tier_mode_differential 3/0, gh359 10/0, gh365 12/0, gh366 15/0, gh367 10/0 ✓; tier_seam 12/0, import_guard 17/0, gh254 9/0, dict_smi_terminal 11/0, issue172 13/0, tierup_race_stress 10/0, ic_invalidation 17/0, re_fuzz 12/0 ✓.
- **ap-run full: 72 targets, 3 failing — all 3 reproduce identically on the base binary** (bughunt_surrogate i48_str_coercion, fw2_misc email_policy, locale×1: env/branch-state failures, not PA regressions). ap-ce 18/18 targets green. ap-cli suites match base suite-for-suite (incl. the `ast_getattr_leak_fence` 512MB fence trip and `wasm_build_gate` reds — base is strictly WORSE there: 0/3 vs head 1/3). t08 under promo-on: 226 passed / 432 xfailed, 0 failures.
- Startup-overhead probe: tiny-run delta within noise (base 8.0 vs head-on 8.4 ms median @ load 12+; module-scaled run −4.4%); cold runs pay only a thread-local Cell read per call/back-edge.

### Bug found + fixed on this branch (bytecode_interp)

`fast_bound_mint` preempted the numbers-tower **getset values**: `int/bool .real/.imag/.numerator/.denominator` and `float .real/.imag` came back as BoundMethod markers on the bytecode route where the tree route (and CPython) answer plain numbers. Latent since fp-calls — provably broken on `f8c6715a` + `APX_TIER=bytecode` (decimal_int_comparisons RED on base under the tier) — but PA-lite promotion makes that route default-reachable, so the fix ships with this branch: getset names skip the fast mint and ride the full `attr_get_public`. Pin 13 added (getset values/types/arithmetic exact on promo + forced bytecode; `_pydecimal` comparison chain covered).

Docs: `docs/development.md` tier-policy section added per plan §6 draft; env-scrub list + `[AUTO-PROMO]` line prefix extended in `diagnostic_env.rs`. No main merge; branch pushed (`03de0872..`+4). Default stays ON — full battery green per the plan's landing condition.
