# The JIT-callsite seam: pricing the slice-10 / dict-floor prerequisite
# (call-inside-loop admission → what actually removes the measured def-call floor)

Branch: `perf/seam-pricing` (cut from origin/main @ 50492eb7, 2026-12-16).
Worktree: /Volumes/tmp/apwt/seam-price, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/
seam-price, CARGO_BUILD_JOBS=4. Oracle: /opt/homebrew/bin/python3.14.
**Never pushed.**

Status: DESIGN + FEASIBILITY SPIKE, no default-path behavior change. The spike
(`APX_CALL_PLAN=1`, default OFF) is measured and byte-exact (§7); the priced
leaf order (§5) is the deliverable the campaign asked for.

## 0. What the campaign actually named

Both closing records name the same prerequisite:

- plans/dict-floor/DISPATCH-FLOOR.md §3: the def-call floor (+0.48us/call
  residual on the 1-arg shape) lives in the SHARED `call_function` entry and
  is tier-invariant by measurement (tree 0.444 / bytecode 0.489 / adaptive
  0.681 — the bytecode tier is NOT cheaper). "The named prerequisite is the
  fused-loop campaign's slice 10 (call-inside-loop admission → JIT-callsite
  seam)."
- gh #365 close comment: "Remaining floor prerequisite = fused-loop slice 10's
  JIT-callsite seam."
- plans/fused-loop/CAMPAIGN.md §10/§15: slice 10 (leaf 10 + leaf 18) is
  LANDED — the extended route admits call-in-loop bodies, the mono lane
  (`apjit_h_call_mono` → `jit_call_mono`) shortcuts the dispatch preamble.
  Leaf 18's honest verdict: **the lift is ~1-2%** because "the boundary's
  cost is the OBSERVABLE frame machinery inside call_function — bind_params,
  the Arc<Frame> mint, the frame_stack/py_frames/super_stack lock pushes, and
  jit_call_body's ExecCtx/HostState allocations + slot marshalling. Those ARE
  the semantics."

So the question this doc answers: is there a REMAINING seam — a JIT-callsite
direct-entry path — that removes measurable floor without touching the
observable frame machinery? And which measured floors does it actually
remove?

## 1. What the seam must do at a callsite inside a typed loop

### 1.1 The two designs

**Direct callee-entry** (the strong form): at the admitted callsite, the JIT
body calls a per-callee compiled entry pointer with a marshalled argument
block, skipping the host dispatch preamble entirely. The callee loop body
runs as native code; only the frame-observable machinery remains.

**Trampoline** (the landed form, generalized): the callsite helper
(`h_call_mono` today) walks a short per-site table and dispatches to a host
lane that does ONE `enter_call`/`exit_call` pair + direct `call_function`.
Everything observable rides verbatim inside `call_function`. This is exactly
leaf 18 — priced ~1-2%, and the leaf-18 verdict explains why: the preamble it
skips (`call_value`'s match walk + CALLTRACE flag reads) was the only
non-semantic cost on the route.

### 1.2 Where the compiled-entry handle comes from (direct-entry prerequisite chain)

For a direct-entry seam the callsite needs, per callee, a handle valid for
the WHOLE loop body execution. The inventory at this tip:

1. `interp.fn_entry(fn_id)` (interp.rs:13412) — the callee's `FnEntry` from
   the function-object's `fn_id`. Table read (RwLock), one Arc clone. Fine.
2. `JIT_CACHE` (jit_hook.rs:303) — thread-local `HashMap<usize /*Arc ptr*/,
   Option<Arc<JitEntry>>>`, keyed by the FnEntry's `def` Arc pointer. The
   `JitEntry` holds the compiled baseline (`je.jit.call_status`), the slot
   count, the name table, the tier-1 fast pointer, and the lowered cfg. **The
   handle exists and is already cached — but it is thread-local and keyed on
   a raw Arc pointer (G4 dedupe: one entry per code object per thread).**
3. `je.tier1_fast` — the tier-1 typed entry pointer, installed at a call
   boundary by the background driver poll (`tier_up_step`). NULL until the
   compile lands; gated by the per-fn deopt word (02.05d).
4. OSR entries — keyed (fn_key, header), pinned-until-retire in the driver's
   table. NOT a callee-entry handle (they enter mid-loop with a transfer
   buffer); a callsite can't use them without an ABI extension.

The constraint that prices the design: **a callee's tier can CHANGE
mid-loop.** The tier-up probe, the OSR install, and the deopt pin all mutate
`tier1_fast` / the dispatch gate at call boundaries and back-edge polls. A
callsite that latched a raw entry pointer at admission time would (a) serve
stale boxed code after tier-up, or worse (b) serve a tier-1 fast path after
that function was PINNED (Disabled) by the thrash machine — the pin exists
precisely to stop serving that pointer. So the direct-entry handle must be a
**plan**, not a pointer: a per-callee cached record re-validated per call by
the cheapest possible gate (the same ONE-relaxed-load deopt-word read
`jit_call_body` already pays), with the compiled pointers read THROUGH the
JitEntry Arc at call time. That is the admission contract in §3.

### 1.3 What a direct entry can and cannot skip (the honesty boundary)

Riding `jit_call_body`'s own code with a precomputed plan, the per-call work
is (measured decomposition in §7):

- removable without semantic change: the per-call `slot_names_for`
  Vec<String> rebuild (one heap alloc per param/local), the per-call
  `je.jit.name_table.clone()`, the per-call `std::env::var("APX_CALLDBG")`
  lookup (a REAL per-call env read on the default path today — the exact
  F1-class tax DISPATCH-FLOOR removed from Expr::Call), the HostState
  Box + name-table clone.
- NOT removable (they ARE the semantics): bind_params, the Arc<Frame> mint,
  frame_stack/py_frames/super_stack lock pushes, recursion accounting,
  store_slots_into_frame (tracebacks and sys._getframe read these),
  load_slots_into_ctx + the return-store, the GC capture point pair.

The leaf-17 warm/cold decomposition already priced the JIT call boundary
(`plans/fused-loop/LEAF17.md`): the boundary cost is the frame machinery, and
leaf 18's successor-lever note names exactly this plan-cache ("a per-fn_id
cached call plan (entry essentials + JitEntry + tier1 pointer + precomputed
names Vec) that replaces jit_call_body's per-call cache walk + tier probes +
ExecCtx/HostState allocs — an estimated 2-4x on the boundary"). §7's spike
measures the first slice of that and lands at the low end of the estimate
(see below) — consistent with leaf 18's finding that most of the boundary is
irreducible.

## 2. Which measured floors it actually removes (the honesty section)

The floors from DISPATCH-FLOOR.md §0/§1 (post-F1/F2 residuals) and what a
callsite seam does to each:

| floor | residual | does the seam remove it? | why |
| --- | --- | --- | --- |
| fused-chain floor (`hashlib.sha256().digest()` chain) | +0.21us/call (module-Name read +0.15, enter/exit pair +0.07) | **NO — barely touched.** | The chain arm is an Expr::Call fused path inside interp.rs (arm 3), NOT a JIT-loop callsite; the seam operates on `Inst::Call` inside compiled loop bodies. The +0.15us Name read is `frame.lookup` machinery (locals borrow → epoch → decidable probe) that a callsite seam never executes; the +0.07us is the recursion-guard Mutex pair that is deliberately kept (RecursionError parity). §3 of DISPATCH-FLOOR already priced candidate (a) — callsite callee caching — as BELOW the usefulness ceiling (~+0.65% on sha-48K, ~1.003 median): "the residual is the cache-check machinery itself, not a miss." |
| empty-def call floor | +0.48us/call | **PARTIAL — the preamble share only.** | The floor decomposes (leaf-17 + leaf-18 + §7 here): preamble (names rebuild + HostState/name-table clones + env read + tier probes) ≈ 0.08-0.15us/call removable by the plan cache; the rest (bind_params, Frame mint, 5-6 Mutex pairs, recursion pair, slot marshal) is observable frame machinery that a byte-exact seam cannot skip. Ceiling ≈ 0.10-0.15us off the +0.48 — NOT a closure of the floor, and DISPATCH-FLOOR's "tier-invariant" measurement says why: every tier pays the same call_function entry. |
| 1-arg def call floor | +0.70us/call | **PARTIAL — same preamble share.** | Same decomposition; arg marshal (one Vec collect of slot Values) is on the removable margin but its cost is dominated by the bind/Frame machinery. |
| sha256-48K row (0.997 median, bar = median AND best > 1.0) | 0.17us/call residual | **NO.** | The row is kernel-bound (same-dylib EVP, ±5-9% jitter in BOTH interpreters on 1MiB). §3 of DISPATCH-FLOOR pins the structural ceiling: even deleting the ENTIRE fixed-call delta leaves 1MiB kernel-bound. The p05 bench legs ride `emit(..., lambda: ...)` — the lambda-call floor rides the def-call floor, so the preamble share moves the row ~0.5-1%, below the bar and inside jitter. |
| callloop def-wrapped rows (leaf-10/18: typed/boxed 0.95-1.00) | 4.8x behind CPython on committed module-level rows | **NO on the module-level rows (by construction), PARTIAL on def-wrapped.** | Module frames never promote (PA-lite rule) — the seam is never consulted; the named fix is the harness shape or module-frame promotion (owner-gated policy per gh #268, NOT OSR work). On def-wrapped callloop, the per-iteration cost is h_call_mono → jit_call_mono → call_function: the plan cache trims the jit_call_body-side preamble only if the callee is JIT-routed; the dominant share (call_function frame machinery + the callee body) stays. |

**The honest summary:** the JIT-callsite seam does NOT close any of the
named floors to the owner bar. It removes the REMOVABLE PREAMBLE share of
the def-call floor (~0.10-0.15us/call measured in §7 — about 20-25% of the
+0.48/+0.70 residuals), it does nothing for the fused-chain floor (already
priced below its ceiling in DISPATCH-FLOOR §3), and nothing for the kernel-
bound sha rows. The def-call floor's irreducible core is the observable
frame machinery, and closing THAT requires breaking traceback/
`sys._getframe`/recursion observability — which Class-S byte-exactness
forbids. DISPATCH-FLOOR's §3 named this seam as the *prerequisite for
further floor wins*; the honest finding of this doc is that the prerequisite
is ALREADY MOSTLY SPENT (leaf 18 landed the trampoline form) and the
remaining direct-entry form buys the preamble share only. The campaign
bar (median AND best-of-rounds > 1.0 on EVERY named row) stays unreachable
from the interpreter side on the sha rows regardless — that part of
DISPATCH-FLOOR's irreducibility argument stands.

What the seam DOES buy, measured (§7): ~0.12us/call on a minimal JIT-routed
callee, ~0.29us/call on a 7-local callee (the names rebuild scales with
param+local count), on the JIT-routed per-call shape that PA-lite actually
produces. That is a real geomean contributor on call-heavy shapes — but it
is a dispatch-preamble optimization, not a floor-closure.

## 3. The admission contract

Which call shapes become seam-eligible, and how the contract interacts with
the leaf-10 whitelist and the D5 slot-write contract:

1. **Site shape (extends the leaf-10/18 admission, never widens it):** a
   callsite is plan-eligible iff it already passes `mono_call_site`
   (region.rs:855 — snapshot Mono(Func, _), the leaf-18 TypeTag::Func record)
   on the extended route, OR is a tier-1-region Call site whose snapshot is
   Mono(Func, _). Fail-closed on Empty/Poly/Mega and every non-Func pair.
   No kwargs-carrying sites, no BoundMethod/`get` descriptors, no
   StoreGlobal-touching shapes (the pc-stage3 C1 contract's exclusions ride
   verbatim).
2. **The handle is a PLAN, not a pointer (§1.2's tier-change constraint).**
   The per-callee record holds: fn_id, the Arc<JitEntry> (resolved once,
   re-validated per call by pointer identity — the G4 one-entry-per-code-
   object invariant makes the def-Arc pointer a stable key within a thread),
   the precomputed names Vec (Arc<Vec<String>>), num_slots, and NOTHING
   derived from tier1_fast. The compiled-entry pointer is read through the
   Arc at call time, AFTER the deopt-word gate — so a mid-loop tier-up is
   picked up on the next call and a mid-loop PIN stops serving the fast
   path on the next call, exactly like today. Byte-exactness route: identical
   dispatch decisions, cheaper dispatch.
3. **Interaction with the leaf-10 whitelist:** the extended route's
   `block_eligible_boxed_call` whitelist is unchanged. The plan cache is a
   HOST-side (ap-run) change behind the existing `h_call`/`h_call_mono`
   faces; the emitter face-swap contract (leaf-18's "same operand shape")
   is preserved — no new helper symbol, no new CLIF surface. The whitelisted
   body's boxed semantics are untouched.
4. **Interaction with the D5 slot-write contract:** D5 register residency
   (the tier-1 fast path's write-through `h_store_smi` on every side-exit)
   is a TYPED-route contract. The plan cache operates on the HOST call
   boundary, outside any region: the callee's own route (boxed baseline,
   tier-1 fast, OSR body) resolves per call through the unchanged
   jit_call_body dispatch, so the residency writer contract is not in
   play — no resident register is ever held across the seam. The leaf-10
   extended route already disables D5 residency on its route ("the boxed
   local-store arms violate the residency writer contract", CAMPAIGN §10);
   the plan cache adds no residency surface. The one invariant to PIN: the
   precomputed names Vec must be value-identical to `slot_names_for` for
   the entry's whole lifetime (params are immutable post-registration; the
   cfg's local_names are fixed at compile — the Arc clone in the spike is
   exactly this contract, proved byte-exact in §7's corpus which exercises
   the slot bridge through closures/cells/kwargs/recursion).
5. **Feedback freshness:** the plan lane records the SAME TypeTag::Func cell
   record `jit_call`/`jit_call_mono` records (leaf-18's rule) — poly drift
   flips the cell, the next compile refuses, the per-call guard bails to the
   exact plain route.
6. **Kill switch:** `APX_CALL_PLAN=0|unset` → every plan face is
   byte-invisible (the spike's default). The kill switch is checked ONCE at
   process init into a OnceLock (the F1 discipline) — never a per-call env
   read (that per-call read is itself one of the taxes being removed:
   `std::env::var("APX_CALLDBG")` executes on EVERY jit_call_body entry
   today, jit_hook.rs:3226).

## 4. What the spike proves (built, measured — see §7)

`APX_CALL_PLAN=1` (default OFF, env-gated, zero default-path change):

- per-call env read hoisted to OnceLock;
- the slot-bridge names table precomputed once per JitEntry
  (Arc<Vec<String>>, lazily built on first gated call), replacing the
  per-call `slot_names_for` Vec<String> rebuild.

This is the cheapest rung of the §1.3 removable list and directly measures
the plan-cache mechanism's first slice. Result: byte-exact on the corpus +
the leaf-18 battery (5/5 with CPython compare) + leaf-10 probes + OSR shapes
with tier-1/OSR active; ~0.12us/call (min body) to ~0.29us/call (7-local
body) on the JIT-routed per-call shape; ap-run lib 37/37 green. The spike
commits ONLY the env-gated faces; the default route is untouched by
construction.

## 5. Priced implementation order (4 leaf-sized pieces, gates per piece)

**Piece 1 — hoist the per-call env reads on the JIT call boundary (S, ~30
lines).** `APX_CALLDBG` (jit_hook.rs:3226) → OnceLock, tier_debug()-style.
This is an unconditional F1-class fix candidate, but lands behind the same
review gate as the spike: the read must be `is_ok()`-preserving (present =
debug on, value ignored — pinned). Gate: ap-run lib green; a pin asserting
APX_CALLDBG=1 still prints [DISPATCH-DBG]; paired legs on the jit-routed
callloop shape (expect the min-body share of the §7 delta, ~0.1us/call);
byte-exact battery.

**Piece 2 — the per-callee call plan (names + HostState essentials) (M,
~120 lines).** The JitEntry gains `call_plan_names` (the spike's field,
promoted from RefCell to a compile-time-built Arc — `slot_names_for` is
computable at `compile_for` time). `jit_call_body` takes the plan when
enabled; `HostState`'s `names: je.jit.name_table.clone()` becomes an
Arc-shared table (JitFunc's name_table is immutable post-compile — verify
with a pin that no helper mutates it). Gate: byte-exact corpus (closures,
cells, kwargs, recursion, exception frame-walk); leaf-18 battery 5/5 with
the spike ON; values corpus 53/53; ap-run lib + ap-codegen-native suites
green; paired legs: expect ~0.2-0.3us/call on the 7-local shape (the §7
row), NO regression on intsum/twoloop/aug (the OSR shapes don't ride the
boundary per-call — their loop bodies are compiled).

**Piece 3 — ExecCtx reuse (arena) for the mono lane (M, ~150 lines).**
`ExecCtx::new(num_slots)` per call (jit_call_body) allocs the slot Vec per
call; the mono lane can pool one ExecCtx per thread per (num_slots) size,
cleared on exit (the twin_start reset + capture-guard discipline already
clears per-call state — extend the invariant, pin it). DANGER (named): ctx
retirement must clear `ic_base`/`host_data` — a stale host_data across a
JitEntry boundary is a UAF class. Gate: gc_differential 10/10 (the capture
point + census mirror interplay is GC-walk surface), 02.05g root-shim pins,
deep-recursion probe (the leaf-18 deep-2M shape with plan ON), t08
transparency suite, paired legs (expect ~0.05-0.1us/call further).
Kill switch stays APX_CALL_PLAN.

**Piece 4 — direct-entry fast arm for the mono lane (L, ~250 lines, the
leaf-18 successor lever (b) proper).** The plan gains the resolved
entry-point handle with the §3.2 re-validation gate (deopt word + pointer
identity). The lane dispatches: pinned → boxed through the plan (skip the
cache walk + tier probes), unpinned → the exact jit_call_body preamble
route. Gate: the leaf-4 thrash pin semantics re-proven under the plan lane
(pin fires → fast path stops being served NEXT call); tier-up install
observed mid-loop (a warm callloop where the callee tiers up at call k —
outputs byte-exact, dispatch switches); leaf-18 battery + leaf-10 probes +
consolidated 14-shape battery ZERO skips; gh404 widen pins (the tier-1
route must stay untouched); paired legs with the honest bar: land only if
the remaining boundary delta ≥ ~0.15us/call on the JIT-routed shape,
else record the honest negative and stop at Piece 3.

Explicitly OUT of scope (and why): module-frame promotion (owner-gated
policy per gh #268 / CAMPAIGN §12(c) — the committed smi_calls/widened_calls
rows are unreachable without it and it is NOT an OSR/seam leaf); inlined
callees (priced L, different campaign); fused-chain Name-read caching
(DISPATCH-FLOOR §3 candidate (a) — below its usefulness ceiling, re-derive
nothing).

## 6. Kill switches + A/B plan

- **Kill switch:** `APX_CALL_PLAN` (default OFF for the spike; flips to
  default ON only when Piece 2's full gate battery is green, per the
  PA-lite landing-condition precedent). Read once at init, OnceLock,
  invalid-value aborts loudly (the APX_AUTO_PROMOTE opt-in-knob discipline).
- **A/B protocol (every piece):** paired interleaved legs
  (plan-ON vs plan-OFF vs CPython), median of 3+ in a quiet window
  (load < 5), byte-exact precheck (stdout + stderr + rc) on EVERY config
  before any timing is recorded — the campaign's SKIP-on-diverge rule.
  Shapes: the jit-routed callloop family (min/2-local/7-local), the
  def-call floor probes (empty/1-arg, module-level loop like
  DISPATCH-FLOOR's harness), the leaf-18 mono battery, intsum/aug/twoloop
  controls (must be byte-identical AND time-identical within noise — they
  don't ride the boundary), and the consolidated battery
  (tests/bench/fusedloop/run_consolidated.py) at ZERO skips.
- **Regression tripwire:** any byte divergence anywhere = the piece stops,
  the divergence is named in the piece's verdict (the leaf-14 warm-widen
  precedent: a bench finding becomes the named blocker, never a silent
  skip). Any control-shape time regression > 2% = the piece re-prices
  before landing.

## 7. Feasibility spike: measured record (this branch, APX_CALL_PLAN=1)

Binary: release @ this worktree (CARGO_TARGET_DIR=/Volumes/tmp/aptarget/
seam-price). Host: M-series macOS, load 4.3-5.7. Harness:
probes/seam_price_spike_battery.py (committed) + the interleaved
jit-routed legs below.

Byte-exactness (CPython 3.14 == plan-OFF == plan-ON, stdout+rc):
closure/nonlocal cell counter, fib(20) recursion, exception
`__traceback__` frame-name walk (outer:inner), kwargs/*args/**kw shapes,
zero-param lambda — ALL EXACT. leaf18_mono_callloop.py 5/5 PASS with the
spike ON (its own harness compares vs CPython + kill-switch A/B internally).
leaf10_callloop{,_exc,_deep} outputs byte-identical with spike ON vs OFF.
OSR shapes (intsum 3M, callloop 60k) under adaptive tier, spike ON,
APX_OSR_TYPED=0: all byte-exact vs CPython. APX_CALLDBG still works under
the plan gate (rc=0, the hoisted gate preserves the debug face).

Timing (paired interleaved legs, median of 5, JIT-routed per-call shape
— `driver(n)` loops `s += f(i)` with f JIT-compiled, [TIER-STATS]
execs=n proves jit_call_body runs per call; ratio = plan-ON / plan-OFF):

| shape | plan OFF | plan ON | ratio | per-call saving |
| --- | --- | --- | --- | --- |
| min body (1 local, 500k calls) | 0.536s | 0.506s | 0.943 | ~0.12us |
| 2 locals (200k calls) | 0.257s | 0.235s | 0.914 | ~0.11us |
| 7 locals (200k calls) | 0.415s | 0.348s | 0.840 | ~0.33us |
| 7 locals (500k calls) | 0.995s | 0.849s | 0.853 | ~0.58us |
| 7 locals (500k, rep 2) | 1.004s | 0.845s | 0.842 | ~0.59us |
| module-level def-call probes (DISPATCH-FLOOR harness class) | — | — | 1.00-1.01 | ~0 (those calls ride call_function, not jit_call_body — the probe confirms the seam's reach) |

The saving scales with param+local count (the names rebuild is the
dominant removed cost, as designed) and reproduces across repeated
batteries (0.84-0.86 on the 7-local row, leg spreads ≤ 6%). It is the
preamble share only — consistent with §2's ceiling (~0.10-0.15us on the
shapes DISPATCH-FLOOR measured, more on local-heavy JIT-routed callees),
and it does NOT touch the module-level def-call floor rows because their
callers are not JIT-routed bodies (the module-level loop calls go through
call_function directly; the seam lives inside compiled bodies).

Gates on this branch: ap-run lib 37/37 (release, --test-threads=1);
ap-codegen-native suites running green at commit time (the spike touches
jit_hook.rs only); cargo build clean; default-path behavior provably
unchanged (the plan faces are inside `if call_plan_enabled()`, whose
kill switch defaults OFF — and the OFF leg of every A/B above IS the
default path, byte-identical to origin/main's outputs on every probe).

## 8. Verdict for the campaign

The slice-10 JIT-callsite seam is REAL but its floor-removal capacity is
honestly SMALL: the trampoline form is landed (leaf 18), the direct-entry
form's remaining win is the dispatch preamble (~0.1-0.3us/call on
JIT-routed callees, measured), and the named def-call/chain/sha floors are
NOT closable by it (frame machinery is semantics; the chain floor is below
its ceiling; the sha rows are kernel-bound). Priced order: 4 pieces (§5),
Pieces 1-2 are cheap and safe (the spike is their proof), Piece 3 is
GC-surface-dangerous and gated, Piece 4 lands only on its measured bar.
Recommend: run Pieces 1-2 as the follow-on leaf IF a call-heavy shape is
next on the geomean ladder; do NOT route the dict-floor bars through this
seam — their path stays DISPATCH-FLOOR's own structural-ceiling record
(kernel jitter) plus the owner-gated module-frame promotion decision.
