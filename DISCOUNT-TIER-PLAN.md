# TIER-DISPATCH CAMPAIGN PLAN — PA / PB / PC / PD (gh #358)

**Scope:** the last remaining FAIL-row blocker in the perf waterfall (gh #357):
12 P09 dict rows (build/get/getitem/iter × 3 report blocks; 0.078–0.24 on the
default Tree route) + 2 P06 str.join/str.split 48KiB rows (0.708 / 0.971).
This document **prices** the four closure paths the owner asked for; it is the
decision artifact, not implementation. No code lands from this branch.

**Author:** tier-dispatch design leaf, 2026-12-11. Branch `docs-tier-plan`.
Reads: gh #358 (W1 profile + W1 fixer results), gh #362 (W2 build/iter),
gh #366 (W4 join), gh #359 (adaptive-comp anomaly), docs/development.md:38,
docs/tier1-bench.md, 02.05a–h records (AGENTS.md status block),
plans/primitive-perf/master.md.

---

## 0. Re-measured baseline on CURRENT main (evidence for every number below)

Binary: `/Volumes/tmp/wt-mainland/target-main/release/antipythony`
(mtime Dec 11 12:24, origin/main @ d7bb0d97 lineage — contains BOTH
`d5c50427` merge perf-dict-w1 (F-C bytecode (Dict,Smi) arm) and `69b49fd0`
merge perf-clock-fused (J1 fused clock arm)). No cargo builds were run;
this binary was verified fresh by symbol/string probe: `APX_FUSED_CLOCK=1`
prints `[FUSED-CLOCK]` (6/6 on a hand probe, 100 hits on p06_str.py) — J1 is
live. `nm`-free proof; the bytecode (Dict,Smi) arm is proven live by the
83 ns/op measurement below (pre-F-C was 87–91) and by main containing
03948dca. CPython 3.14.7 same host, same session windows. Host load was
~5–6 during the harness pass (noisy); route-pair probes were best-of-5
min-of-5 as per harness convention.

Committed harness (`run_bench.py --only P09,P06`), FAIL rows now:

| row | size | ratio vs cp | pre-campaign row |
|---|---|---|---|
| P06 str.join | 48KiB | **0.708** | 0.720/0.744 — J1 moved it only slightly (see §0b) |
| P06 str.split | 48KiB | **0.971** | 1.079 in W4 notes; below 1.0 on this noisier pass |
| P09 dict.getitem | 48KiB | **0.078–0.090** | 0.082 (reproduces) |
| P09 dict.get | 48KiB | **0.090–0.101** | 0.098 |
| P09 dict.build | 48KiB | **0.226–0.236** | 0.216 |
| P09 dict.iter | 48KiB | **0.120–0.132** | 0.129 |

(12 dict rows = 4 primitives × 3 report blocks: unlabelled, dup, `_32k`.)

Route pair, p09 shape (6144-key, 48KiB, ns/op, this binary):

| route | getitem | get | vs #358 original |
|---|---|---|---|
| tree (default) | 272–289 | 297–302 | unchanged (280/302) |
| APX_TIER=bytecode | **83.1** | 106.0 | **F-C arm live** (was 87–91 / 112) |
| APX_TIER=adaptive | **139.1** | 149.3 | W1 F-B landed (was 159–173 / 146) — **tier-1 STILL LOSES to the bytecode interpreter on this shape** |

### 0b. J1 reality check (important for the join rows)

The W4 prediction (join 0.72 → 0.96–1.02) **did not materialize**: measured
row is 0.708. Direct window probes (tree tier, best-of-5, µs/op):

| probe | tree | bytecode | adaptive | CPython |
|---|---|---|---|---|
| noop (loop + def-call) | 0.603 | 0.484 | 0.752 | 0.018 |
| clock_only (lambda-timed perf_counter) | 1.095 | 0.830 | 0.877 | 0.055 |
| window2 (perf_counter ×2 + sub + if, fn) | 1.736 | — | — | 0.125 |

J1 cut the per-clock cost ~0.97→~0.55 µs (fused arm fires), but the fused
arm still pays **tree-tier per-node dispatch around the Call node**
(interp.rs:4395–4495: eval of the Name receiver, module-identity gate,
ns-guard lock, marker checks, enter/exit_call). The residual join deficit
(~1.4 µs = 4.71 vs cp 3.33) is now **wrapper def-call + loop dispatch + the
fused-arm residual** — i.e. the same tier-dispatch floor as the dict rows.
Join is NOT a separate problem: it is a W1-shape consumer, as W4 flagged.

**Campaign target set (what any closure must deliver):** getitem/get/iter to
≥1.10x, build ≥1.10x (W2-priced, comp-pseudo-frame FB1 — out of scope here),
join ≥1.10x (structurally hard; §4).

---

## 1. PA — Hotness-triggered auto-promotion on the DEFAULT path

### Mechanism (real sites)

Today the default is static: `init_tier` (jit_hook.rs:371–377) resolves
APX_TIER→`TierMode::Tree` when unset; `call_function` (interp.rs:12896) reads
`effective_tier` (jit_hook.rs:1805–1820) — **a run-wide mode, not counters**;
there is no tree→tier upgrade arm and no per-function hotness counter
anywhere on the Tree path (gh #358 F-A comment, re-verified on d7bb0d97).
`warm_module_defs` (jit_hook.rs:2904) early-returns unless
`tier_mode().jit_enabled()`. The promotion machinery EXISTS but only inside
the adaptive route: call-boundary probe (`tier_up_step`, jit_hook.rs:2699,
poll-to-install at :2496–2510), background compiler (`TierUpDriver`,
ap-codegen-native/src/tierup.rs:323, `poll` :520), thrash backoff
(`DEOPT_THRASH_THRESHOLD = 64`, epoch-shifted, deopt.rs:50,192–195).

**PA-lite (recommended): tree → bytecode ladder, no tier-1 target.**

1. **Counters.** Two trip points:
   - *Call entry*: `FnEntry` (frame.rs:683) gains `hot_calls: AtomicU32`
     (relaxed fetch_add; ~1 ns, no lock) bumped where `call_function`
     resolves the tier (interp.rs:12896) — catches def-call-heavy shapes
     (join's emit-window wrapper).
   - *Loop back-edge*: `Stmt::For` (interp.rs:1453) body loop bumps a
     per-frame budget cell; trip = promote the *enclosing function body*.
     Catches the p09 shape where the dict loop lives inside a called def
     with only ~6 calls (call-count alone would never fire at any sane
     threshold; the 6144-iteration back-edge fires instantly).
2. **Promote arm.** On trip, set the entry's resolved tier to
   `EffectiveTier::Bytecode` for subsequent calls — the dispatch arm at
   interp.rs:12915 already does the rest, including the **free safety
   net**: `call_body_bytecode` returning `Ok(None)` falls back to the
   tree-walker byte-identically (existing lowerer-fallback contract).
   Per-function override plumbing precedent: `tier_override` (fp-rollout 03,
   same site).
3. **Deopt story: none needed for bytecode.** Tier change is
   semantics-preserving dispatch, not speculative code — no guards, no
   side-exits, no epoch discipline. The 02.05d backoff stays untouched.
   (A tier-1 leg of the ladder — bytecode→tier-1 at higher thresholds —
   is **deferred to post-PC**: today tier-1 is 139 vs bytecode 83 on the
   target shape, and the gh #359 anomaly is unpinned. Ship the ladder
   with the tier-1 rung behind `APX_AUTO_PROMOTE=tier1` off by default.)
4. **Kill-switch + policy:** `APX_AUTO_PROMOTE=0` pins pure tree (default
   ON post-landing); `APX_TIER=<mode>` (explicit) suppresses auto-promotion
   entirely, keeping today's opt-in knobs' meaning; harness env-scrub
   (docs/development.md:50–58) extended with the new key.
5. **Memory cost:** one bytecode vector per hot def (KBs); lowering is
   lazy + cached like `call_body_bytecode` already is. No new threads —
   deliberately NOT the TierUpDriver background compiler (that is
   tier-1-only machinery).

### Row arithmetic (measured routes, this binary)

| row | tree (now) | auto→bytecode (measured/est) | ratio after | cp ref |
|---|---|---|---|---|
| dict.getitem | 272–289 ns → 0.078–0.09 | 83.1 ns (F-C live) | **0.28–0.31** (W1 fixer measured 0.31–0.41 on the 32k dedup row) | 23.8 ns |
| dict.get | 297 → 0.09–0.10 | 106 ns | **0.22–0.27** | 29.5 ns |
| dict.iter | 111 ns (W2) → 0.12–0.13 | ~45 ns (W2 bytecode route) | **~0.32** | 14.2 ns |
| dict.build | 90 ns → 0.23 | **no lift** — comp pseudo-frame never leaves tree at ANY tier (no comp opcodes in bytecode_interp; W2/BT1: bytecode build 110 = WORSE) | 0.23 (needs FB1, separate lane gh #362) | 18.7 ns |
| str.join 48KiB | 4.71 µs → 0.708 | wrapper+window def-calls go bytecode (noop 0.60→0.48, clock 1.10→0.83; back-edge promotes the emit loop; callee-window ≈ −1.0..−1.3 µs) | **~0.85–0.95** | 3.33 µs |
| str.split 48KiB | 0.971 | same window tax removal | **~1.10–1.25** (kernel marginal 1.14, W4) | — |

PA-lite ceiling ≈ 0.3x dict / ~0.9x join. **It cannot close the ≥1.10x gate
alone** — that is PC's job (§3). But it is the only variant that lifts the
*shipping default binary*, and every subsequent number (PC gains) is measured
through the promoted route.

### Effort (session norms ~1–3 h/leaf)

| leaf | work |
|---|---|
| PA-1 | counters (FnEntry atomic + For back-edge cell), trip → bytecode re-dispatch; unit tests |
| PA-2 | threshold policy + `APX_AUTO_PROMOTE` kill-switch + env-scrub update + startup-overhead probe (empty-run regression guard) |
| PA-3 | parity: tier_mode_differential extension (35-suite re-gate), t08 byte-identity under promotion, race-stress (no-GIL: counter is on shared Arc<FnEntry> — verify no Cell/RefCell crosses threads) |
| PA-4 | fuzz/edge: promotion mid-loop, promotion + generator frames, exception traceback lines across promoted bodies |
| PA-5 | full bench re-measure + bench_report/chart regen + report doc |

**5–6 leaves ≈ 1–2 working days** of fixer time + orchestrator gate review.
Cheapest of the three code variants by >2x.

### Risks

- **Hot-path tax on cold runs:** every call pays one relaxed atomic add.
  F-A's comment flagged keeping default dispatch atomic-free — mitigation:
  trip-to-pinned state (once promoted, no more counting; cold runs pay
  ~1 ns/call, measurable in the 0.69x startup soft gate? check in PA-2).
- **Startup story:** promotion only fires after N loop iterations; startup
  benchmarks (docs/aot-binary-gate.md) unaffected (AoT path untouched).
- **gh #359 adaptive-comp anomaly: NOT touched** by PA-lite (bytecode-only
  target; the anomaly is TierUpDriver-background-install-on-comp-pseudo-frame).
  Becomes a hard prerequisite only if/when the tier-1 rung is enabled.
- **smi-residency / #176 / #172/#175 invariants: NOT touched** (no cache or
  hash changes on the PA route; F-C's inline arm already gated them).
- **Deopt soundness: N/A** for bytecode rung (no speculation).
- **Product-policy risk:** changes shipping default behavior — requires the
  docs/development.md amendment (§6) and owner sign-off. This is the whole
  point of the design question.

---

## 2. PB — Tree-walker fusion (reduce the ~225 ns/node floor)

### Mechanism

Generalize the fused-seam precedent already in the tree tier: the J1
FUSED-CLOCK arm (interp.rs:4395–4495) and the fp-join fast arm
(interp.rs:3943) prove the pattern — pattern-match a subtree, bypass
per-node `eval_expr` recursion (interp.rs:3720), call the specialized host
routine with gate discipline + byte-identical fallback. PB applies it to the
whole hot chain: `Stmt::For` (interp.rs:1453) loop-driver fusion — hoist
iterator pull (`pull_iter_cached`, interp.rs:15209) + `Expr::Name` global
load + `Expr::Subscript` (interp.rs:4762 → methods.rs:394) + compare into
one mega state machine per loop, with the (Dict,Smi) arm (F-C ported, = #358
F4) inside.

### Row arithmetic — why the ceiling is low

The floor is not just the dict node: global_notnone (loop + name load, NO
dict) = 225.6 ns tree. Loop-shape fusion can claw at most the dispatch
overhead of ~4–5 nodes × ~40–50 ns — realistically to tree-getitem
≈ 90–120 ns even with aggressive fusion → **0.20–0.26x ceiling**, i.e.
*still below what PA gets for free by routing 3 lines of policy into code
that already exists*. The cheap slice (F4 alone: hoist the (Dict,Smi) arm
above `subscript_key`) was measured at 0.082→~0.087 (6% of the gap) and
declined in #358. Every intermediate fusion (loop-only, name-only) hits the
same asymptote: the tree tier is a recursive AST walker; CPython's
equivalent is a C switch — you cannot fusion your way to parity without
becoming the bytecode interpreter, which the repo already has (and which
bytecode_interp.rs proves: 83 ns).

### Effort

8–12 leaves (pattern matcher infra, per-node-class fusions ×3–4, exception
line-publish parity s016 discipline at every seam, recursion accounting,
kill-switch, 35-suite gate, bench). All in interp.rs — **the hottest,
most-differentially-pinned file in the repo** (every prior wave rebases on
fresh main because of it; W4 note). High merge-contention cost with the
dict/clock/hashlib fixer lanes in flight.

### Verdict

**Decline.** PB is dominated by PA: same-or-worse ceiling, ~2x the effort,
concentrated in the worst file for conflicts. Keep the F4 cheap-arm as a
one-leaf concession only if PA is refused outright.

---

## 3. PC — Tier-1 emission-floor rework (the ≥1.10x path)

### Mechanism

W1 fixer V4 diagnostic (branch perf-dict-w1, commits e32b285d/1a7388d7,
merged d5c50427): a seam body replaced by a pure leaf that returns the key
with ZERO dict work still costs **117 ns/op tier-1** on the bench shape
(loop-only 26 ns). The ~91 ns is the **typed-region emission around the
Subscript call** — per-access: entry-guard block emission (`emit_fast_path`
guards, clif.rs:2141–2160, `h_slot_smi` per slot), the boxed/side-exit
call-site (`set_host_subscript_get`/`h_subscript_dict_t`,
jit_hook.rs:440–476/620–700; the raw lane exists at jit_hook.rs:655–660
but the p09 shape returns boxed for dict), region flush/temp store-back,
and the fail-closed guard→cold-twin hand-off per access.

PC = make the region *loop-shaped*, not *access-shaped*:
1. **Region-loop fusion (For-loop OSR).** Move the back-edge INSIDE the
   native region — loop over `pull → guard → probe → next` without exiting
   the fast path per iteration. The 02.05f OSR machinery exists
   (`OsrTransferBuffer`, back-edge poll in tier-0 code, OSR-BY-CALL,
   `poll_osr` tierup.rs:606); **For-loop OSR is explicitly FILED as a
   02.05f follow-up**, alongside the known emit bug (builtin Call(local-Name
   arg) feeding BinOp in a while loop fails Cranelift verify — must be
   fixed for any loop region containing the dict probe).
2. **Inlined probe emission.** Emit the smi identity-hash + open-addressed
   probe (dict.rs:831 `smi_get_arm` shape: one bounded try_lock, probe,
   clone) directly into the region instead of a host-call seam, with
   side-exit on every non-Smi/contention/abstain case (guard discipline
   per #172/#175: only Smi/Str admit; abstain → cold twin replay).
3. **Unboxed value lane** (TIER1-RAWLIST-STEPS / D5-unboxed precedent) —
   kill the boxed Err/Ok<String> marshalling the profile counted at 2/iter.
4. **Probe-cache ladder cardinality gate** (dict.rs:130 MK_SLOTS=64×2 vs
   6144 distinct keys → ~0% hits, −8 ns/op; #358 F2 tail) — already partly
   landed via W1's rolling-window gate (APX_DICT_LADDER_GATE).

### Row arithmetic

| stage | getitem tier-1 ns/op | row |
|---|---|---|
| today (post-W1) | 139–146 | 0.17x |
| + unboxed lane only (kill boxed marshalling) | ≈ 100–115 | 0.21–0.24x |
| + inlined probe (per-access floor ~117 → ~40–60) | ≈ 60–80 | **0.30–0.40x** |
| + region-loop fusion (≤25 ns/op target, #358 F2) | ≈ 25–45 | **≥0.55–0.95x** |
| CPython-equivalent ideal (hash+probe+clone ≈ 8 ns + loop) | ≤25 | **≥1.0x** |

The #358 claim "row ≥1.0x at ≤25 ns/op" is right **if** the ≤25 is
subscript-inclusive of loop dispatch — that requires all of (1)+(2)+(3)
and a tier-1 loop that beats the bytecode interpreter's 83. The honest
first-landing is 0.30–0.40x; the ≤25 target is real work at the far end of
the tail. **PC without PA is worse than useless for the default path**
(nobody runs adaptive today); PC rides on PA's route.

### Effort

Design leaf (region-loop architecture, 1) + For-loop OSR (2–3) + inlined
probe emitter (3–4) + unboxed dict lane (1–2) + deopt hardening
(side-exit↔cold-twin byte-identity, epoch/mid-loop-mutation fences; 2–3)
+ gates incl. tier1_* suites ×7, race-stress, t08 (2–3) =
**14–18 leaves ≈ 2–3 weeks**, emitter-scale (ap-codegen-native
clif.rs:3806 lines).

### Risks

- **gh #359 adaptive-comp anomaly is a HARD GATE**: deterministic
  TypeError + wrong-function traceback attribution on the build layout —
  likely TierUpDriver background install racing the comp pseudo-frame
  global snapshot. PC extends background promotion to the shipping default
  path, so the same race class reaches every user. Pin + fix first
  (2-leaf pre-PC lane).
- **Deopt soundness at loop-scale:** region-loop OSR multiplies the
  guard/side-exit surface; 02.05d backoff exists but has only been
  exercised by opt-in adaptive runs. Epoch monotonicity (bump_epoch
  Release/Acquire) + mid-loop dict mutation must stay byte-exact.
- **smi-residency:** inlined probe reads entry.value raw — no Gc handles in
  cache rows (W1 F2 invariant list), GC fence for unboxed lanes (02.09c).
- **#176-class invariants:** hash_i64 identity band |x|<2^59, −1→−2
  sentinel, i64-wrap edges — the inlined emitter must reproduce them or
  abstain.
- **The 117 ns number is shape-specific** — don't promise it decomposes the
  same way for str-key rows (getitem_str: adaptive 300 ns — str memoized
  hash path differs; PC v1 scope = int-key smi band only).

---

## 4. PD — Honest NOT-GATE declaration

### Content

Declare: the dict family's **default-tier** rows (0.08–0.24x) and the
sub-10µs-window rows (join 48KiB 0.71x) are a documented product
characteristic of the tree-interpreter default: we trade per-node AST-walk
speed for startup time, a single static binary, and a no-JIT runtime
posture (no background compiler thread, no W^X churn, deterministic memory).
Close the 14 rows as NOT-NOW with a measured waterfall record: "dict core
within 1.6–2.4x of CPython at the bytecode tier (#358 §2); kernel-level
primitives PASS; interpreter-dispatch floor is tier-policy territory."
Re-target the campaign at `APX_TIER=adaptive`/`bytecode` numbers.

### What it costs the narrative

- README.md:135 + `docs/primitive-perf-chart.svg` (the gh #267 consolidated
  chart, CLOSED) are the flagship "runtime vs CPython" visual. PD turns the
  headline into "kernel parity + JIT wins, default interpreter 0.1–0.2x on
  dict loops" — a hard sell for a project whose pitch is *performance above
  CPython* (master.md design intent, 2026-10-20). The 3.2x-vs-self gap
  (tree 280 → bytecode 83 ns, same binary, one env var) makes "default =
  slow mode" an indefensible footnote rather than a defensible tradeoff.
- PD is **coherent only bundled with PA-0** (a documented harness/route
  change) — i.e. the #358 F1 owner decision. PD alone strands the campaign
  with an unfixed default and a chart nobody leads with.
- Honest ceiling argument that survives PD: join ≥1.10x is provably out of
  reach on any route without wrapper tier-1'ing (W4 row_min ≈ 1.0–1.05x);
  PD-style re-scope is right for **join** specifically even if PA+PC ship.

### Effort

1–2 leaves (docs amendment + report re-scope + chart relabel). Cheapest —
and that is exactly the temptation to reject on grounds §1's existence
removes: the fix is already 90% built and costs 5–6 leaves.

---

## 5. RECOMMENDED PATH (phased combo) — owner decision box

```
Phase 0 (gate, 2 leaves)   Pin/fix gh #359 anomaly  ── not required for PA-lite;
                             required before any tier-1 rung or PC.
Phase 1  PA-lite  (5–6 leaves, ~1–2 days)
   Tree→bytecode auto-promotion (call-entry + loop-back-edge counters,
   APX_AUTO_PROMOTE kill-switch, docs amendment §6).
   Ships: getitem 0.09→~0.31, get →~0.23–0.27, iter →~0.32,
          split →~1.1–1.25, join →~0.85–0.95, build unchanged (FB1 lane).
Phase 2  PC  (14–18 leaves, ~2–3 weeks), on PA's route:
   unboxed dict lane → inlined probe emission → For-loop OSR region fusion.
   Ships: getitem/get 0.30→up to ≥1.0x as the 117→25 ns ladder lands;
          join closes ≥1.10x only when the wrapper def-call reaches tier-1
          (last PC rung) or via the W4 NOT-NOW clause below.
Phase 3  row-scope rulings (PD-lite, 1 leaf):
   dict.build stays FAIL (FB1/gh #362 owns it — comp pseudo-frame, not
   tier-dispatch); join re-scoped to ≥1.00x gate with the W4 row_min
   arithmetic cited; 1MiB rows unaffected.
```

**Why this order:** PA is the cheapest variant, needs no new codegen, has no
deopt surface (rung 1 is semantics-preserving dispatch), reuses only
merged-main machinery (F-C arm, lowerer fallback, tier_override), and every
PC measurement becomes meaningful only once the default route is promoted.
PB is dominated by PA (lower ceiling, higher cost, worst-file conflicts).
PD alone concedes the product's headline performance for 1–2 leaves —
indefensible while PA is 5–6 leaves; PD-lite is kept for the two rows PA+PC
genuinely cannot reach (build, join ceiling).

Decision needed from owner: (1) PA-lite sign-off + docs amendment (§6);
(2) confirm the tier-1 rung stays OFF pending Phase 2; (3) join re-scope to
≥1.00x (accept PD-lite clause for the ≥1.10 target).

## 6. docs/development.md amendment draft (for PA owner sign-off)

Insert after the current line 38 block ("Diagnostic env vars such as
`APX_TIER` / `APX_TIER_STATS` are opt-in knobs…"), and amend the
env-scrub command block (lines 50–58) to include `-u APX_AUTO_PROMOTE`:

```markdown
### Tier policy: opt-in knobs vs. auto-promotion (amendment, pending owner
sign-off — draft for gh #358 PA)

Historically all tiers beyond the default tree-walker were strictly opt-in:
`APX_TIER` selects a mode explicitly and the runtime never changes tier by
itself (`effective_tier` is a static, run-wide read). The primitive-perf
campaign (gh #358 W1) established that this makes the *shipping default*
dict-loop rows tree-dispatch-bound (280 ns/op vs 83 ns/op on the bytecode
route — a 3.4x gap inside one binary), i.e. the by-design opt-in stance was
itself the performance wall for the default product surface.

Amended policy:

1. The tree-walker remains the COLD default. Hot loop bodies and hot called
   defs are **auto-promoted to the bytecode interpreter** on the existing
   lowerer (tree→bytecode only — the rung is semantics-preserving dispatch
   with the standard `Ok(None)` tree fallback; no speculation, no deopt).
2. **Tier-1/JIT stays strictly opt-in** (`APX_TIER=adaptive|jit`, AoT
   pipeline unchanged) until the tier-1 emission-floor campaign lands and
   the gh #359 background-install anomaly is pinned. The product's
   no-JIT static-binary posture is unaffected.
3. `APX_AUTO_PROMOTE=0` pins the tree tier for the whole run (escape hatch,
   benchmark baselines, and any tier-policy debugging); an explicit
   `APX_TIER` value suppresses auto-promotion (explicit mode wins).
4. All auto-promotion state is observable via the existing
   `APX_TIER_STATS=1` line (`promos=` counter added).
5. Gates: `tier_mode_differential` extended with a promotion-on/off pair;
   the clean-env scrub list below grows `APX_AUTO_PROMOTE` alongside
   `APX_TIER`.
```

---

## Tree (planning convention)

```
DISCOUNT-TIER-PLAN (this doc)
├── PA-lite (tree→bytecode auto-promotion)          [5–6 leaves, ~1–2 days]
│   ├── PA-1 counters + trip + promote arm          [frame.rs:683, interp.rs:12896, :1453]
│   ├── PA-2 APX_AUTO_PROMOTE + thresholds + startup probe
│   ├── PA-3 tier_mode_differential/promo pair + race-stress + t08
│   ├── PA-4 edge suite (mid-loop promo, generators, traceback lines)
│   └── PA-5 bench re-measure + chart + report
├── #359 anomaly pin (pre-condition for PC / tier-1 rung)  [2 leaves]
├── PC tier-1 emission-floor rework                 [14–18 leaves, ~2–3 wks]
│   ├── PC-A design: region-loop architecture doc
│   ├── PC-B unboxed dict lane (jit_hook.rs:655 raw lane extend)
│   ├── PC-C inlined smi-probe emitter (clif.rs, dict.rs:831 mirror)
│   ├── PC-D For-loop OSR (02.05f follow-up + Cranelift-verify bug)
│   ├── PC-E deopt hardening (side-exit byte-identity, epoch fences)
│   └── PC-F gates (tier1_* ×7, race-stress, t08, bench)
├── PD-lite rulings                                 [1 leaf: join re-scope ≥1.00x; build→#362]
└── (PB declined — record in gh #358; F4 cheap arm reserved as PA-refusal fallback)
```
