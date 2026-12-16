# fused-loop emission campaign: typed OSR bodies (gh #19 §3 / A-4 wall (a))

Branch: `perf/osr-typed` (cut from origin/main @ cefc78c2, 2026-12-13).
Worktree: /Volumes/tmp/apwt/osr-typed, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/osr-typed.
Oracle: /opt/homebrew/bin/python3.14. **Never pushed.**

## 0. The finding (A-4 verdict, wall (a))

A-4's measured verdict landed the honest negative: perf-mode P1 (machine-word
arith) delivers 1.2-1.3x ONLY on the widened per-call niche, because "single-call
loop bodies (the intsum/intmul/loop3d slice) never reach tier-1 at all — their
loops run in the boxed baseline/OSR path where typed regions never install
(OSR entries compile the BOXED baseline, not typed regions)". Loop shapes sit
22-36x behind CPython; the geomean lever is not the arith gate (2 icmps —
noise) but the per-op BOXED SEAM: every iteration of an OSR'd loop pays
helper-call dispatch + `Value` clone/alloc per BinOp/Compare/LoadLocal.

Mechanism, verified by code reading on cefc78c2:

- Tier-0 places `Inst::OsrPoll` at every loop back-edge (cfg stage). The poll
  (`clif.rs:1531`) calls `h_osr_poll`; when the registry holds a compiled
  entry it builds an `OsrTransferBuffer` and OSR-BY-CALLs the entry.
- The entry (`compile_osr_entry`, clif.rs:3515) is a BASELINE compile of the
  same cfg::Func in the OSR ABI: prologue transfers the boxed slots
  (`h_osr_load`), then `emit_cfg_with_osr` runs the FULL BOXED lowering to the
  function's end (polls disabled, osr_fn_key=0). Zero type specialization.
- Meanwhile the tier-1 typed fast path (`emit_fastpath_body`, clif.rs:2059)
  exists and is proven (D5 register residency, guard chains, write-through
  flush, strict+perf mode arms) — it just never fires for top-level while
  loops, because tier-1 compiles are call-boundary (def) events and the
  intsum shape is a single call whose entire cost is one loop.

**Target architecture**: an OSR entry whose LOOP BODY is emitted with the
typed machinery (guard chain at entry, register-resident locals, native
iadd/isub/imul + icmp per op, write-through flush on every exit) and whose
DEOPT TARGET is the boxed baseline emitted INTO THE SAME JIT MODULE — a
side-exit parks `ctx.twin_start = fail_block` and jumps the baseline's block-0
dispatcher (the 02.05c seam, reused verbatim in-function instead of across
functions). The deopt contract is preserved exactly: every failure edge
flushes resident registers into ctx slots (write-through) BEFORE the twin
continues, so the boxed recomputation reads fresh slot state and produces the
identical values. Class S untouched: values, control flow, exceptions, exit
codes identical by construction (guard + twin-recompute, the same soundness
argument the tier-1 fast path has run since 02.05c).

**Perf-mode interplay — DECISION: mode-uniform, not perf-gated.** The typed
OSR body compiles under whichever mode the run started with, using the
ALREADY-EXISTING per-mode arms: strict mode keeps the smi domain
(`h_slot_smi_v` loads, `check_smi_range_or_tail` after every op — byte-exact),
perf mode runs the P1 i64 domain (`h_slot_i64_v` loads, `sadd_overflow`/
`ssub_overflow`/`smul_overflow` with side-exit on overflow). No new
mode-specific code is introduced by this campaign; the OSR body simply gets
the same treatment the tier-1 fast path already has. Rationale: perf-gating
would fork the OSR story (the anti-goal "must not fragment the artifact
story") and the strict typed body is byte-exact by the existing gates, so
there is nothing to gate OFF.

Kill switch: `APX_OSR_TYPED=0` restores the boxed OSR entry verbatim
(default ON; fail-closed to boxed on any non-admissible shape).

## 1. Slice map (14 leaves, each leaf-sized; dependency order top→bottom)

Slice numbering = land order. Every leaf: byte-exact gates green
(stdlib_modules 60/60, facenames_tiny 15/15, gc 10/10, values corpus 53/53),
paired same-session bench legs, honest negative protocol on miss.

| # | leaf | what it changes | gate | deps | diff |
|---|---|---|---|---|---|
| 1 | **typed while-OSR (intsum shape)** | `compile_osr_entry_typed`: OSR prologue → entry guard chain → typed region body (reuse `emit_fastpath_body` arms) → boxed baseline IN-SAME-MODULE as deopt target. Gate: header ∈ region. Env kill switch. E2E test + bench. | typed body byte-exact vs CPython on intsum; measured lift vs boxed OSR (paired legs); all four gate suites green | — | M |
| 2 | **intmul/divmod/loop3d shapes** | widen the bench pins: the same mechanism must lift the other 3M-iter arith shapes; any shape that fails admission gets its blocking inst named (report, never silent) | per-shape lift or a NAMED admission blocker filed | 1 | S |
| 3 | **widen-shape strict admission** | strict-mode typed OSR side-exits at the smi range check when the loop crosses 2^59 → thrash-shaped re-deopt every iteration past the boundary. Fix: strict OSR bodies adopt the perf P1 overflow ops ONLY on the OSR path, or (decided per measurement) the widen shape deopts ONCE to baseline and stays there. Gate: values exact past 2^59 and past i64. | widen shape completes; promote exact | 1 | M |
| 4 | **deopt thrash for OSR bodies** | wire `h_deopt_note(fn_key)` into the typed OSR tail (the 02.05d per-function backoff): a shape that guard-fails every transfer stops OSRing instead of paying transfer+guard per re-entry. Gate: thrash suite analogue; no bench regression on thrash shapes | thrash table engages; intsum unaffected | 1 | S |
| 5 | **for-loop OSR heads** | `for k in range(n)` lowers as head (OsrPoll + IterNext) + body + latch; admit the head chain per the tier-1 for_head_chain rule so range-loop bodies compile typed (the dominant loop shape after while) | for-sum shape typed + lift; str/list iter stays boxed EXACT | 1 | M |
| 6 | **generator OSR** | `Suspend` terminators are region-ineligible; generator loops need a suspend-aware region exit (park state, flush, resume re-enters at the resume block). Gate: generator differential corpus | gen corpus green; lift on gen-loop bench | 1,5 | L |
| 7 | **no-GIL OSR registry** | OSR registry is thread-local RefCell; move to the shared registry shape so non-main threads OSR (filed post-02.05f) | multi-threaded loop bench OSRs | 1 | M |
| 8 | **live-set cap raise** | OSR_MAX_LIVE=16 excludes >17-live bodies (the dict-get loop shape). Raise cap / spill-to-stack plan for the transfer buffer (repr(C) layout pinned by asserts) | previously-ineligible shapes become eligible + typed | 1 | M |
| 9 | **augop hotness** | h_augop records no feedback tags → augop-only loops never signal hotness (pre-existing, filed in A-4 residuals). Wire the augop site into the OSR-request hotness path | `x += e`-only loop OSRs + types | 1 | S |
| 10 | **call-inside-loop admission** | bodies with `Inst::Call` are ineligible; admit MONO call sites through the existing call-site seam (P3) so `f(i)`-in-loop bodies type around the call | mono-call loop shape lifts | 1 | L |
| 11 | **Compare/Bool boxing on region exit** | loop-exit Branch conditions riding Bool temps: verify no re-box per iteration; if the exit path pays a per-iteration h_truthy_bit, hoist the bit (cfg already materializes; measure first — may be honest no-op) | measured; land even if negative | 1 | S |
| 12 | **multi-loop functions** | today one region per function (regions[0]); functions with 2+ loops type only the first. Extend to per-header region selection keyed by the OSR request's header | two-loop fn: BOTH loops typed | 1 | M |
| 13 | **AOT/bytecode parity** | the bytecode interp's OSR route (BC-STATS shapes) gets the same typed-entry treatment or an explicit documented divergence | bytecode-route loop parity bench | 1-5 | L |
| 14 | **campaign close: consolidated verdict** | re-run the full A-4 bench matrix (all 8 shapes, both modes), geomean vs CPython, land the honest verdict + docs/primitive-perf-report update | geomean documented; walls re-stated | 1-13 | S |

Class S is NEVER touched by any leaf. Byte-exact mode stays the DEFAULT and
the gate. Perf mode never runs in gate suites.

## 2. Slice 1 design (this branch, implemented)

New codegen route `compile_osr_entry_typed(func, header, fn_key)`:

1. Build the typed plan WITHOUT a cold twin module: `infer(func, &[])` (no
   feedback snapshots — Subscript sites stay Unknown → boxed, fail-closed),
   `plan_regions` + the existing guard/residency planning (extracted from
   `plan_function` so the two routes cannot drift).
2. Admission gate (fail-closed → boxed OSR entry): exactly one region, the
   region contains the OSR header block, region entry == 0 (prefix-empty
   shape; prefix+OSR is a later slice), no Raise/Suspend terminators (the
   finder already excludes).
3. One JIT module, one function (OSR ABI `(ctx, buf) -> i32`):
   - Prologue: `h_osr_load` transfers (locals then live-ins — the SAME
     `osr::OsrPlan` table, unchanged).
   - Entry guard chain: smi/i64 guards (mode-selective) on the region's
     guarded slots; failure parks `twin_start = HEADER` and jumps the
     baseline dispatcher (boxed-OSR-equivalent continuation).
   - Typed region body: the existing `emit_fastpath_body` member arms
     verbatim — D5 register residency for total/i, native arith + per-op
     exactness checks (strict: smi range gate; perf: overflow ops),
     block-local SSA, write-through `h_store_smi` on every side-exit and
     the region Return.
   - The BOXED baseline for ALL cfg blocks, emitted by `emit_cfg_with_osr`
     with osr_fn_key=0 into separate CLIF blocks; its block-0 twin_start
     dispatcher (unchanged code) serves as the in-function deopt target.
   - Deopt tail (OSR mode): jumps the baseline dispatcher after
     `guard_or_cont` has parked twin_start and flushed resident registers.
     No `h_deopt_note` in slice 1 (the OSR body deopts at most once per
     transfer — the baseline continuation runs the loop to completion with
     polls disabled; thrash wiring is leaf 4).
4. Tierup compiler route: OSR-ENTRY requests try the typed compile first;
   Err → log under APX_TIER_DEBUG and fall back to `compile_osr_entry`.
   `APX_OSR_TYPED=0` disables the attempt.

Why the deopt target must be in-module: the tier-1 fast path's deopt is a
CALL of the boxed twin function. An OSR body has no twin function — the
boxed lowering IS the fallback, and emitting it into the same CLIF function
lets the existing `twin_start` dispatcher do mid-loop continuation without
any new ABI.

## 3. Slice 1 verdict (2026-12-13, release binary, paired same-session legs)

IMPLEMENTATION LANDED: compile_osr_entry_typed (clif.rs) + the tierup
typed-first route with boxed fallback + APX_OSR_TYPED=0 kill switch.
In-crate: 28/28 ap-codegen-native suites green (3 new pins in
tests/osr_typed_entry.rs — typed compiles / byte-exact vs boxed+baseline
on a mid-loop transfer / fail-closed refusal of a Call-bearing body).

**The typed OSR body fires and lifts, gated on a warm call boundary.**
One mechanism note discovered by the bench leg: the OSR install drains at
jit_call_body boundaries (osr_poll_installs), so a single-call script
(intsum called ONCE on 3M) never observes the install — every poll stays
hit=false and the loop runs boxed the whole way. With the standard warm
shape (10 warmup calls, then the 3M call) the entry installs and every
subsequent loop iteration runs the typed body (OSRPOLL hit=true per
transfer; 199/200 transfers in the 200-call probe).

Measured (intsum 3M-iter while, total += i; i += 1 — the slice shape,
median of 3, identical-output precheck, load 8.8-9.6):

| config | seconds (10 warmup + 3M call) |
| --- | --- |
| typed OSR (this branch, default) | 0.039 |
| boxed OSR (APX_OSR_TYPED=0) | 0.463 |
| CPython 3.14 | 0.120 |

**typed/boxed = 0.084 (11.9x faster than the boxed OSR body); typed/CPython
= 0.33 (3.0x FASTER than CPython on the warm slice shape).** The A-4
intsum row (36.3x slower than CPython) is closed: the same shape now BEATS
CPython 3x when the entry installs. The win is the fused-loop mechanism
proof: one loop shape's OSR body compiles typed, proven exact (byte-exact
vs CPython on the shape, all three configs) and fast.

Byte-exactness: intsum/intmul/divmod/loop3d/widen all BYTE-EXACT
(CPython == typed == boxed == perf, release binary).

Honest boundary (filed for later slices): the single-call cold shape does
not lift (install drain timing — leaf 12/4 territory: install at
first-poll, not first-call-boundary). The A-4 bench harness's 36.3x row
measured exactly that cold shape; the fused-loop win needs the harness's
call pattern updated to the warm discipline (which is what real loop
workloads look like) OR a first-poll install (a later leaf).


## 4. Leaves 2 + 4 verdict (2026-12-13, branch perf/osr-leafs-2-4, release binary, warm discipline)

LEAF 2 — mul/divmod typed OSR pins: the slice-1 mechanism extends to intmul
and divmod UNCHANGED (no new codegen; the existing typed BinOp arms cover
Mul via h_mul_smi checked exact, FloorDiv/Mod via the sdiv + floor-sign-fixup
block). Pins landed in tests/osr_leaf24_pins.rs: compile + byte-exact
(typed == boxed OSR == baseline) on mid-loop transfers at i=57 for both
shapes, the floor-div fixup edges included (57//3 exact, 58//3 round-down,
57%7). loop3d (bench_mandel): HONEST NEGATIVE, blocker NAMED — the body's
`n & 255` is BinOp::BitAnd, outside the typed op set (region.rs::typed_binop:
ADD/SUB/MUL/FLOORDIV/MOD only), which poisons the inner-loop blocks; the
three headers (1/5/9) fall outside every admissible region (entry != 0) and
the typed route refuses with the reason printed under APX_TIER_DEBUG. Stays
boxed, byte-exact (CPython == typed == boxed == perf all identical on all
four shapes).

Warm-shape bench (10 cheap warmup calls + one 3M call, median of 3, wall
clock, APX_SYNC_TIERUP unset, load 5.7-8.4):

| shape | typed OSR | boxed OSR | CPython 3.14 | typed/boxed | typed/CPython |
| --- | --- | --- | --- | --- | --- |
| intsum | 0.026 | 0.443 | 0.112 | 17.3x faster | 4.4x faster |
| intmul | 0.027 | 0.511 | 0.131 | 19.1x faster | 4.9x faster |
| divmod | 0.032 | 0.723 | 0.239 | 22.8x faster | 7.5x faster |
| loop3d | 0.111 | 0.110 | 0.038 | 1.0x (boxed; refused admission) | 0.34x |

divmod/CPython closed from 1.8x-behind to 7.5x-AHEAD; intmul from 1.3x-behind
to 4.9x-AHEAD.

Mechanism note (discovered while pinning, filed for leaf 12): the typed OSR
body currently enters at the REGION ENTRY (block 0 — admission requires
region.entry == 0), so a mid-loop transfer RE-RUNS the loop from the function
top with the transferred locals, discarding the pre-transfer partial state.
For loop-local accumulators this is value-identical (total re-derives from
0) but it re-pays the first half of the loop; the boxed OSR continues at the
header. Byte-exactness is unaffected (all pins pass); the re-run is wasted
work, not wrong values.

LEAF 4 — deopt-thrash wiring: `h_deopt_note(fn_key)` now sits in the typed
OSR deopt tail (clif.rs emit_typed_osr_body); the tierup typed route arms
the per-function word (deopt::note_tier1_installed(fn_key)) at compile
success, and osr_registry_lookup (ap-run/jit_hook.rs) stops handing out an
entry whose fn_key pinned `Disabled` (fail-open: only the final pin cuts
off; Deferred still OSRs). E2E proof (thrash2.py: int-loop body, then 600
poisoned float-k calls): pin fires at epoch 8 (`[TIER1-STATS] pin key=…
epochs=8`) and OSRPOLL hit=true count AFTER the pin is 0 (343k polls stayed
tier-0); clean intmul run: zero pins, entry installs and stays. All results
byte-exact vs CPython on every A/B config.

Gates on this branch: ap-codegen-native 29/29 suites green (4 new pins),
stdlib_modules 60/60, facenames_tiny 15/15, gc pinned 10/10 (gc001-010;
gc011-020 19/20 with gc018's `<locals>` fn-repr divergence PRE-EXISTING on
origin/main — verified against a fresh origin/main build, not caused by this
branch), values corpus 53/53, kill-switch A/B byte-exact per shape.



## 5. Leaves 5 + 12 verdict (2026-12-13, branch perf/osr-leafs-5-12, release binary, cold single-call discipline, APX_SYNC_TIERUP unset)

LEAF 5 — for-range typed OSR heads: the for-head-chain region admits through
the OSR route with the typed body ENTERING AT THE HEADER (the head block:
OsrPoll + IterNext). The head's IterNext rides the typed seam h_iter_next_t
(the same raw classification the tier-1 fast path uses): fast edge re-parks
val/st in SSA; slow classification routes EXC → status 1, EXH → the
baseline's copy of the exhausted edge, SENTINEL → boxed truthy(st) with the
deopt parked at the body block (never a restart). No pre-header code runs on
a transfer: the prefix-execution route was PROBED AND REJECTED — re-running
block 0 on a mid-loop transfer resets loop-init locals and mints a FRESH
iterator (the s023 cursor-reset hazard; the widen probe caught it producing
byte-WRONG output before the fix).

THE TRANSFER-CONTRACT ENTRY RULE (the leaf-12 probe's root-cause fix, now
the admission gate): the typed body enters at region.entry when entry == 0
(the prefix-empty while shape — init consts re-run, value-identical
re-derivation for accumulator bodies, the documented leaf-2 contract), or
when entry == the requested header exactly (exact mid-loop continuation; the
for-head and multi-loop shapes). Any other shape refuses (boxed fallback).
The entry GUARD CHAIN deopts WITHOUT flushing the resident homes (entry_flush_ctx
= empty): at chain failure no register has mutated — the ctx slots hold the
exact transfer state, and flushing the never-established homes wrote stack
garbage into the slots (the widen corruption, second half of the same probe).
Mid-region failures keep the full flush (registers hold live values there).

LEAF 12 — first-poll install + per-header region selection: (a) the OSR
registry installs at the back-edge poll itself — the requesting poll drains
its own key and every subsequent poll retries the install for its key (a
cold single-call fn has no later call boundary; this is the A-4 36.3x row's
mechanism fix); (b) compile_osr_entry_typed selects the region CONTAINING
the requested header and (with entry==header) compiles a typed entry PER
LOOP HEADER — both loops of a two-loop fn admit their own typed entry.

HONEST RUNTIME BOUNDARY (named, never silent): only the FIRST header's
entry installs in a cold two-loop run — after the loop-1 transfer, loop 2
executes inside the typed OSR body's IN-MODULE BASELINE whose polls are
disabled (osr_fn_key=0: the OSR body never re-OSRs — the same discipline as
the boxed entry). Both loops typed needs polls inside the typed body =
later-slice scope (leaf-6/10 suspend-aware territory). Byte-exactness
unaffected (the baseline continuation is the boxed-exact lowering).

MECHANISM NOTE (bench discipline): APX_SYNC_TIERUP=1 (the differential-
debug mode) has NO OSR compiler thread — request_osr fails silently and the
poll re-enqueues forever; the cold install ONLY works in async mode. All
cold-row benches run with APX_SYNC_TIERUP unset (the campaign discipline).

Measured (release binary, direct run, median of 5, byte-exact output
precheck vs CPython 3.14 passed on EVERY config — CPython == typed == boxed
== perf on all 7 shapes, kill switch included; load 4.2-4.9):

| shape (cold single-call) | typed OSR | boxed OSR | CPython 3.14 | typed/boxed | typed/CPython |
| --- | --- | --- | --- | --- | --- |
| intsum (3M while) | 0.020 | 0.433 | 0.101 | 21.7x faster | 5.1x faster |
| intmul (3M while) | 0.024 | 0.497 | 0.121 | 20.7x faster | 5.0x faster |
| divmod (3M // %) | 0.031 | 0.708 | 0.222 | 22.8x faster | 7.2x faster |
| forsum (3M for-range) | 0.197 | 0.294 | 0.088 | 1.5x faster | 0.45x |
| twoloop (2x1.5M for-range) | 0.245 | 0.293 | 0.085 | 1.2x faster | 0.35x |
| widen (3M past 2^59, cold) | 0.566 | 0.573 | 0.106 | 1.0x (entry guard deopts: boxed-identical) | 0.19x |
| loop3d (named BitAnd blocker) | 0.087 | 0.085 | 0.026 | 1.0x (boxed; refused admission) | 0.30x |

Counter proof (APX_OSR_STATS=1 / APX_TIER_STATS=1): transfers=1 on every
shape (the cold install landed mid-loop in the single-call shape the A-4
harness measured); forsum TIER1-ELEM-STEPS=2995744 of 3M (the typed head
stepped ~99.86% of elements); twoloop 1494780 (loop 1 typed, loop 2 in the
in-module baseline per the named boundary). THE A-4 36.3x COLD ROW IS
CLOSED: intsum cold went from 36.3x BEHIND CPython to 5.1x AHEAD (typed),
and the install now lands in the cold single-call shape. The widen cold row
also gained exactness: the old route produced garbage on the 2^59 entry
deopt; the enter-at-header route is byte-exact (boxed-identical, 0.99x).

Pins: tests/osr_leaf5_12_pins.rs (6 tests — admission, byte-exact mid-loop
transfer vs boxed+baseline, exhaustion → baseline exit edge, no-host
fail-parity typed==boxed, per-header selection both loops compile, Call-body
fail-closed re-pin). ap-codegen-native 32 suites green on this branch.

## 6. Leaves 6 + 9 + 10 salvage verdict (2026-12-14, branch perf/osr-leafs-6-9-10)

The wedged WIP (session-storage failure, recovered UNCOMMITTED on this branch)
was GATED AND REJECTED — the WIP built clean but failed runtime soundness at
the first honest A/B:

**Leaf 10 (call-inside-loop admission): mechanism incomplete — REVERTED.**
The WIP's region-side admission (MonoCallSite analysis: same-block LoadGlobal
callee mint, fixed positional args, result not a Branch condition, plus the
RegionCtx walk-order identity matching) was well-formed and fail-closed — but
the emit_typed_osr_body member arms have NO Inst::Call arm: any body the
admission admitted would fail closed at emit ("typed OSR region terminator
... — finder bug" territory / unknown inst). The probes showed callloop
byte-exact only because the admission never fired in the cold single-call
path. Landing admission without the emitter is dead code that poisons future
bisection. The hunk is reverted; the analysis is sound and can be re-landed
WITH the emitter (boxed h_call through the twin site-id walk, the leaf-5
prefix Call precedent) in a follow-up leaf.

**Leaf 9 (augop hotness): NOT PRESENT in the WIP — verdict NOT ATTEMPTED
(unchanged blocker).** The diff touches no augop/hotness site (verified by
diff grep). The aug probe (total += i; i += 1 while-loop) does OSR and now
runs TYPED (42x vs boxed OSR: 0.01s vs 0.42s, CPython 0.109 — the aug body
rides the existing BinOp/AugOp shared arm), but that is the slice-1 mechanism
working on an AugOp-bearing body, NOT the leaf-9 hotness-tag wiring; the
leaf-9 blocker (h_augop records no feedback tags) is untouched.

**Leaf 6 (generator OSR): NOT PRESENT in the WIP — verdict NOT ATTEMPTED.**
No Suspend/resume handling anywhere in the diff. gen probe stays byte-exact
(CPython == typed == boxed == perf) with NO lift (Suspend terminators remain
region-ineligible per the plan; 0.71-0.73s adaptive vs CPython 0.080).

**The in-typed-body poll arm: FATAL — REVERTED (the correctness kill).** The
WIP kept the header poll LIVE inside the typed OSR body with a fast arm that
re-entered the body's OWN entry via OSR-by-call. That is an unsound
mechanism, not a tuning miss: the fast arm calls h_osr_poll, which returns
the ALREADY-INSTALLED entry for (fn_key, header), and the transfer
call_indirect's that entry — re-entering the loop body from inside itself,
one C-level frame chain per ITERATION. Falsified twice: (1) the intsum A/B
control (a shape leaves 1-12 all pass) stack-overflows at n>=~4000 on the
WIP while passing at every n on the parent; (2) an lldb backtrace at the
crash shows 30-deep recursion at the SAME JIT address through
apjit_h_osr_poll -> osr_registry_lookup. Every poll-frame pair grows the
stack; no deopt/exit path unwinds it. The clear()/SSA-writeback companion
hunks were separately broken (the clear dropped SSA names the same emit
walk still loaded — "typed region reads an undefined SSA temp" panics in the
leaf-2/4 pins; removing the clear exposed the writeback itself as ILLEGAL
CLIF: load_ssa_temp Values from non-dominating sibling blocks, Cranelift
Verifier "uses value from non-dominating inst"). ALL poll hunks reverted to
the parent (7c3487f7): the documented leaf-12 boundary stands (loop 2 runs
in the in-module baseline, polls disabled) until a poll design exists whose
re-entry does not grow the stack per iteration.

**What WAS salvaged and committed (b6788c52): pc-stage3 leaf 03-b — the bare
dict-get VALUE seam, cherry-picked from sibling pc-s3b WIP salvage commit
e370ee53 (that commit fixed exactly the 2 RED C1 admit pins this branch's
parent showed; verified RED at 7c3487f7, GREEN after the pick): infer.rs
DictGet typing arm (Mono(Dict,IntI64) -> SmiBin, Subscript no-pre-advance
discipline), region.rs mono_dict_int_site admission on the DictGet +
bare-get Call arms, clif.rs h_dict_get_val_t typed seam (raw-i64 hit,
write-through boxed handle, miss/None -> sentinel -> twin — get semantics
exact), jit_hook host body (get_i64_raw_unboxed, #176 identity band,
abstain -> twin).

Gates on the committed state (b6788c52): ap-codegen-native 144/144 (18
suites), stdlib_modules 60/60, facenames_tiny 15/15, gc pinned 10/10, values
corpus 53/53, kill-switch A/B byte-identical, leaf probes byte-exact
(CPython == typed == boxed == perf on gen/aug/callloop/twoloop/intsum).

Bench (median of 3, release, APX_SYNC_TIERUP unset, probes as-committed):

| shape | typed OSR | boxed OSR | CPython 3.14 | verdict |
| --- | --- | --- | --- | --- |
| aug (3M while, augop-only) | 0.01 | 0.42 | 0.109 | 42x vs boxed, 10.9x vs CPython (slice-1 mechanism on AugOp body) |
| gen (1M gen loop) | 0.72 | 0.74 | 0.080 | no lift (leaf-6 blocker stands) |
| callloop (2M call-in-loop) | 2.59 | 2.60 | 0.138 | no lift (leaf-10 blocker stands) |
| twoloop (2x1M for-range) | byte-exact, no-regression | | | leaf-12 boundary unchanged |
| intsum control | 0.01 | 0.43 | 0.110 | parent behavior intact |

Leaf verdicts: leaf 6 NOT ATTEMPTED (no WIP code), leaf 9 NOT ATTEMPTED (no
WIP code; aug lift is real but is the slice-1 mechanism, not the hotness
wiring), leaf 10 REJECTED (admission without emitter = dead code; poll
re-entry = unsound). The branch now carries leaf 03-b instead. Never pushed.

## 7. Leaves 7 + 8 verdict (2026-12-14, branch perf/osr-leafs-7-8)

LEAF 7 — no-GIL OSR registry: **HONEST N/A — SKIPPED, mechanism boundary
documented, no code change.** The registry (jit_hook.rs OSR_ENTRIES /
OSR_REQUESTED) is indeed thread-local RefCell, but under the current
dispatch it is UNREACHABLE from non-main threads, so there is no
multi-threaded OSR traffic to make lock-free: (a) TIER_MODE is a
thread-local set once by init_tier on the interpreter thread — a worker
thread resolves Tree and every call dispatches to the tree-walker
(effective_tier → tier_mode, jit_hook.rs), so jit_call_body / the OSR
poll path never run on workers; (b) the runtime's own thread pools
(scheduler workers, worker_bootstrap) install only the interp/GC
thread-locals, never the tier mode. Probes confirm the boundary:
worker-thread hot loops (def hotloop(n) called only inside
threading.Thread targets) produce ZERO OSRPOLL lines and execs stay
stdlib-only ([TIER-STATS] execs unchanged, transfers=0), byte-exact
throughout. The one sanctioned mixed-tier seam (fp-rollout 03's
APX_TIER_SEAM_OVERRIDE, a process-global OnceLock) DOES let worker
threads reach the JIT: with `--tier bytecode --tier-seam
adaptive:hotloop`, worker-thread loops OSR fully — typed entries compile,
transfers fire on the worker thread (worker_seam.py 2 threads: transfers
21-24, 0.03 s vs 1.40 s boxed vs 0.09 s CPython, byte-exact vs CPython on
every config; 8-thread x mixed-n stress byte-exact 5/5). One real
multi-thread finding from that probe: OSR_REQUESTED is per-thread, so two
threads racing the same cold (fn_key, header) each enqueue the compile —
the driver compiles the entry twice and each thread installs its own
handle (two [OSR-TYPED] lines for one key, observed). Sound (entries are
independent blobs, pin-until-retire; both pointers valid; byte-exact) but
wasteful — filed as the leaf-13+ follow-up note below. Verdict: leaf 7's
lock-free-registry work is gated on workers reaching the JIT at all (the
TIER_MODE thread-local flip, a dispatch-model change outside this
leaf's scope); documented, not attempted. The duplicate-compile note is
the deliverable.

LEAF 8 — OSR_MAX_LIVE cap: **RAISED 16 → 64, measured, byte-exact.**
The audit found the fixed cost is the repr(C) OsrTransferBuffer Explicit
stack slot in every poll-bearing tier-0 frame: 8 + 16*N bytes = 264 B at
16, 1032 B at 64 (layout assert untouched). The leaf-brief dict-get loop
shape (24 live slots at the header) was refused under the old cap —
verified live: `[OSR] INELIGIBLE live_count=24` on the 18c66440 build.
At 64 the shape becomes eligible, transfers (10 transfers on the warm
probe; all 24 slots round-trip through OSRFILL/OSRLOAD under APX_OSRDBG),
and stays byte-exact (CPython == tier0 == typed == boxed == perf). An
adaptive/LRU design was considered and rejected: the buffer is per-FRAME
stack, not a heap cache — eviction has nothing to evict; the cap is a
compile-time constant and stays one.

RSS evidence (120 distinct loop fns, each 11 warmups + one 100k-iter
call, all OSR-eligible, transfers=120 on both builds, fence-run peak
RSS, release, median of 3):

| build | peak RSS |
| --- | --- |
| cap 16 (origin/main 18c66440) | 28.7 / 32.1 / 32.1 MB |
| cap 64 (this branch) | 32.0 / 31.7 / 32.0 MB |
| tier-0 floor (same probe, no OSR) | 12.9 MB |

Identical within noise — registry/entry memory dominates; the extra 768
B per polled frame is invisible at this scale.

Gates on 488f4950: ap-codegen-native 227/227 (buffer_layout_is_fixed
re-pinned to 64), ap-cli osr_gate 2/2 (the ineligible probe widened to 72
locals so the refusal arm stays exercised over the new cap),
stdlib_modules 60/60, facenames_tiny 15/15, values corpus 53/53, gc
pinned gc001-010 10/10 (gc014 + stdlib s016/s020/s025/s036/s047/tb001
fail sets verified FAIL-IDENTICAL on a fresh origin/main build —
pre-existing), ast_getattr fence 20/20. Byte-exact A/B on 7 probes
(intsum, cold_intsum, dictget_warm, many_loops, wide70, 2-thread
worker-warm, 8-thread worker stress): CPython == tier0 == typed ==
boxed == perf on every one. wide70 (74 live slots) stays INELIGIBLE and
reported — the gate arm is alive. Never pushed.

Leaf-13+ follow-up note (from the leaf-7 probe): OSR_REQUESTED should
move into the driver (process-global, already Mutex'd) when workers
reach the JIT, so a cold (fn_key, header) compiles exactly once across
racing threads.

## 8. Leaves 11 + 13 verdict (2026-12-14, branch perf/osr-leafs-11-13)

LEAF 11 — Compare/Bool boxing on region exit: **MEASURED NO-OP — the typed
OSR body already exits compare/bool branches on the native bit; documented
+ pinned, no codegen change.** The measure-first question ("does the exit
path pay a per-iteration h_truthy_bit?") answers NO by code reading
confirmed by measurement: in `emit_typed_osr_body` (clif.rs) `Inst::Compare`
emits the raw icmp into the block-local SSA map and the `Terminator::Branch`
arm `brif`s that bit DIRECTLY — no boxing, no helper call, per iteration.
`Inst::Truthy` folds identically (`!= 0` on the raw register). The only
`h_truthy_bit` calls in the OSR entry are the boxed lowering's own
terminator (by design — the baseline IS boxed) and the leaf-5 for-head
SENTINEL slow path (once per TRANSFER, never per iteration). A Bool-typed
temp that would need re-boxing (stored to a local) is refused at admission
(`Inferred::Bool` is not unboxable — region.rs `temp_unboxable`), so the
boxed lowering keeps it exact. Compare-exit shapes were already typed by
the slice-1 admission (region.rs admits relational Compare over unboxable
operands; `cmp_cc` maps Lt/LtE/Gt/GtE/Eq/NotEq to native IntCCs).

Measured (probes/leaf11_cmpexit_fn.py + leaf11_shape_{lt,ne,truthy}.py,
adaptive tier, cold single-call, median of 3, byte-exact output precheck
vs CPython 3.14 on EVERY config, load 8.5-11.8):

| shape (3M-iter) | typed OSR | boxed OSR | typed/boxed |
| --- | --- | --- | --- |
| cmp_lt (`while i < n`) | 0.017 | 0.464 | 27x faster (0.037x) |
| cmp_ne (`while i != n`) | 0.018 | 0.349 | 19x faster (0.051x) |
| truthy (`while n - i`) | 0.019 | 0.361 | 19x faster (0.053x) |
| all three (one probe) | 0.037 | 1.168 | 32x faster (0.032x); typed/CPython 0.116 (8.6x ahead) |

Counter proof: `[OSR-STATS] transfers=3` on the combined probe (every
compare-exit shape installs and transfers typed). The lift is far over the
1.1x land bar — and it is the EXISTING slice-1 mechanism, not a new one;
the leaf's honest verdict is "no re-box existed to remove". Pins:
tests/osr_leaf11_cmpexit_pins.rs (compile + mid-loop transfer at i=57
byte-exact typed == boxed == baseline for all three shapes).

LEAF 13 — bytecode-route dict op parity: **PARITY HOLDS on every route —
verified + pinned; zero code change needed.** Route inventory at this tip
(the tier-route leaf's R3 getitem parity arm was the last missing piece):

| op | bytecode route | tree route | shared terminal? |
| --- | --- | --- | --- |
| getitem `d[k]` | smi arm (get_hashed, identity hash, -1→-2) + A1 i64 arm (get_i64_raw_arm, KeyError payload = the key object) | subscript_get Dict arm: R3 i64 arm (SAME get_i64_raw_arm, SAME KeyError) + ops::hash-once get_hashed | YES (dict.rs terminals, shared APX_DICT_BC_I64 knob) |
| get `d.get(k[,dv])` | LoadAttrCall fast arm → dict_get_terminal | call_method arm + the fused issue-#39 arm → dict_get_terminal | YES (one function, B1 arm inside) |
| contains `k in d` | Instr::Compare In → compare_values_pub → interp::contains Dict arm | identical | YES (one function: hash once + contains_hashed + the V043 dict-key TypeError phrasing) |
| store `d[k]=v` | Instr::StoreSubscript → subscript_set | Stmt::Assign → subscript_set | YES (one function) |
| delitem `del d[k]` | lowerer REFUSES Stmt::Del (lower.rs) — the del-in-loop shape only exists on the tree route; a promoted module keeps del fns tree-dispatched | interp.rs → subscript_del | YES (no bytecode del route exists to diverge) |
| build | BuildDict (R2 bulk-face, kill-switched to the verbatim per-pair loop) | dictcomp FB2 / display per-pair→FB2 | SAME FB2 terminal both sides |

Tier-up therefore cannot change observable behavior mid-loop: the arms the
bytecode loop runs and the functions the tree walker calls converge on the
same dict.rs / methods.rs terminals with identical tri-state replay
contracts (hit = value verbatim; definitive miss = the identical
KeyError/default; abstain = fall through to the generic body verbatim).
Differential proof (crates/ap-run/tests/
leaf13_dict_route_parity_differential.rs): a loop battery over
get/getitem/contains/store/delitem + an error-path battery (KeyError
payload on getitem/del miss, the dict-key TypeError phrasing through
get/contains/store) run under tier0/tree, bytecode, adaptive (tier-up +
typed OSR mid-loop), adaptive+APX_OSR_TYPED=0, adaptive+APX_DICT_BC_I64=0,
adaptive+APX_DICT_SMI_TERMINAL=0, adaptive+APX_DICT_ROUTE_BULKBUILD=0 and
adaptive+APX_NO_FUSED_FORLOOP=1 — EVERY config byte-identical to live
CPython 3.14 (stdout + stderr + rc), 10/10 tests green.

Supplementary (manual, release binary): 2M-iter dict loop battery byte-exact
on adaptive (transfers=4, dict_helper=1999999 generic=1), bytecode
(BC-STATS compiles=4 execs=4), tree, and default (PA-lite) routes;
leaf13 perf rows typed-vs-boxed 0.99-1.00x (parity rows are dispatch-floor
bound, no typed dict arm in the OSR body — the slice-1 admission refuses
Subscript sites with no snapshots, so dict-op loops OSR into the boxed
in-module baseline; byte-identical by the baseline-is-the-boxed-lowering
contract).

Gates on this branch: ap-codegen-native 228/228 (37 suites, 1 new pin
file), leaf13 differential 10/10 (new suite), stdlib_modules 60/60,
facenames_tiny 15/15, gc 10/10, values corpus 53/53, kill-switch A/B +
7-shape battery (intsum/intmul/divmod/aug + cmp_lt/cmp_ne/truthy) all
CPython == tier0 == bytecode == typed == boxed == perf byte-identical.
Never pushed.

## 9. LEAF 14 — the consolidated geomean verdict (2026-12-15, branch
perf/osr-leaf14, release binary at 0335e6f3, cold single-call + warm
10-call disciplines, APX_SYNC_TIERUP unset, load 3-4)

THE CONSOLIDATED BENCH IS THE DELIVERABLE: tests/bench/fusedloop/
run_consolidated.py — 14 shapes (the A-4 eight minus the widened_calls_big
duplicate + forsum/twoloop + aug + the leaf-11 compare-exit trio + dictget),
5 config families (cpython, cold-typed, cold-boxed, tier0, warm typed/boxed),
median of 3, byte-exact precheck with SKIP-on-diverge. Results:
results.tsv + results.json (machine rows); full analysis +
tables: VERDICT.md (same dir).

GEOMEAN vs CPython 3.14 over the 13 measurable shapes: **cold-typed 0.661x
(1.51x AHEAD)**, cold-boxed 3.79x behind, tier0 5.34x behind; warm geomean
typed 0.869x / boxed 4.87x. Seven shapes AHEAD 4.7-7.2x (intsum 0.21x,
intmul 0.21x, divmod 0.14x, aug 0.15x, cmp_lt 0.15x, cmp_ne 0.16x,
truthy_exit 0.15x) — the A-4 wall shapes went from 22-36x BEHIND to
ahead-of-CPython. Six shapes BEHIND with named blockers: loop3d 3.38x
(BitAnd outside the typed op set), forsum 2.38x / twoloop 3.02x (for-head
entry cost floor + the leaf-12 no-poll-in-typed-body boundary), smi_calls
5.11x / widened_calls 4.97x (call-in-loop: leaf-10 admission still has no
emitter), dictget 2.33x (dispatch-floor bound, leaf-13 verdict unchanged),
widen (cold exact boxed-identical; the strict tier-1 smi-gate never
re-arms past 2^59 — the leaf-3 row unlanded on the tier-1 route).

**REGRESSION FOUND BY THIS BENCH (the warm config did what no cold
battery could):** warm widen under strict adaptive on any binary carrying
leaf 9 (18c66440) prints the WRONG result (3000000 where CPython prints
576463752303423488). Deterministic. Bisected: eafc0077 EXACT -> 5372b869
WRONG; the mechanism is leaf 9's augop hotness tags letting the widen body
reach has_int_hotness -> a TIER-1 fast path compiles for the first time,
and the strict tier-1 smi-range side-exit mishandles the 2^59-crossing
accumulator. NOT an OSR bug: APX_OSR_OFF=1 still wrong (transfers=0,
tier1=1); tree/bytecode exact; PERF MODE EXACT (no smi gate in the i64
domain). Probe: probes/leaf14_warm_widen_repro.py (exit 1 = diverged, as
on this tip — the fix leaf flips it). Filed here as the named blocker;
fix scope in VERDICT.md.

Gates on this branch: ap-codegen-native 228/228 (36 suites), ap-run lib
36/36, stdlib_modules 60/60, facenames_tiny 15/15, gc 10/10, osr_gate 2/2,
leaf13 differential 10/10, values corpus 53/53. Never pushed.


## 10. Leaf 10 verdict (2026-12-15, branch perf/osr-leaf10, release binary,
cold single-call discipline, APX_SYNC_TIERUP unset, host load 7-8 — paired
interleaved A/B legs, medians post-cold)

LEAF 10 — call-inside-loop admission with BOXED calls + typed loop control:
**LANDED, sound, byte-exact; the lift is small and honestly priced.** The
lldb constraint from the leaves-6/9/10 salvage (no per-back-edge C-frame
re-entry) holds by construction: the typed body's header poll stays the
NO-OP arm and the loop cycles member blocks — zero host re-entry.

Mechanism (region.rs `find_boxed_call_region` + optimizing.rs
`plan_osr_extended_guards` + clif.rs extended arms in
`emit_typed_osr_body`): when no typed region contains the OSR header, the
extended route admits a contiguous forward stretch from the header whose
body blocks are all boxed-slot-helper-white-listed (LoadLocal/StoreLocal/
Const(Int)/LoadGlobal/Call/typed-op-set BinOp/AugOp, Goto-only terminators,
no Return/exception machinery/subscript surfaces). The HEADER rides the
typed register machinery (native icmp + brif — zero helper calls per
iteration of loop control); every BODY inst rides the EXISTING boxed faces
(h_load_local / h_const_int / h_load_global / h_stage_arg + h_call /
h_binop / h_augop / h_store_local) — exact boxed semantics by construction,
with the twin's site ids (the SlotPlan walk) and name ids so the feedback
cells stay aligned. D5 residency is DISABLED on the extended route (the
boxed local-store arms violate the residency writer contract). A
boxed-helper failure (exception) flushes nothing, parks nothing, and
returns status 1 — the OSR frame boundary propagates the parked exception;
NO restart edge exists after a call executed (the header LoadLocal smi
guards' failure edge is provably dead for the admitted shape: header-loaded
region-written slots are only ever written by h_store_smi, and a transfer
can never carry a non-Int counter — the poll fires only after the previous
iteration's augop succeeded).

Kill switch: `APX_OSR_BOXED_CALL=0` restores the pre-leaf refusal verbatim
(pinned). The leaf-12 `leaf12_call_body_still_refuses_fail_closed` pin and
the slice-1 `typed_osr_refuses_non_int_body_fail_closed` pin are
SUPERSEDED (documented in-file): their shapes now admit through the
extended route.

Byte-exactness: probes/leaf10_callloop{,_wide,_exc,_deep}.py are
CPython == typed == boxed-fallback byte-identical (stdout + stderr + rc)
on every config; the wide-const-arg shape (arg >= 2^59) crosses the smi
band through h_const_int exactly; the exception probe propagates the
raise through the OSR frame with the identical traceback as the boxed
route. The committed-shape controls (intsum, twoloop, aug) unchanged.

Measured (def-wrapped while-callloop, 60k iterations, f = 6-op int body,
paired interleaved legs, post-cold medians):

| shape | typed (leaf-10) | boxed fallback | ratio | CPython |
| --- | --- | --- | --- | --- |
| callloop (60k) | 0.1011 | 0.1063 | 0.951 | 0.0318 |
| callloop_wide (60k) | 0.1465 | 0.1515 | 0.967 | 0.0401 |
| smi_calls (committed shape) | 0.122 | 0.1218 | 1.00 — NO LIFT, blocker named | 0.0292 |
| intsum control | 0.0192 | 0.019 | 1.01 (unchanged parent behavior) | 0.1083 |

THE HONEST BLOCKER ON THE COMMITTED ROWS: the bench smi_calls/widened_calls
shapes carry the loop at MODULE level (`for k in range(60000):` under
module code, only `f` is a def) — module frames never promote (the PA-lite
rule), so those loops never OSR at all and the leaf-10 admission is never
consulted; typed == boxed == tier0 on them by construction. The named
successor lever for those rows is a def-wrapped harness shape (or a
module-frame promotion decision — an owner call per the gh #268 posture),
NOT further OSR admission work. On the def-wrapped shape the loop-control
typing alone buys ~3-5% (the per-iteration h_compare + h_truthy helper
pair saved); the per-call boxed seam (h_call + stage + the callee's own
execution) dominates the row and stays — exactly what A-4 priced. The
4.8x-behind committed rows will NOT close on this leaf; the mechanism
lands for the follow-on slices that can act on it (inlined callees, or a
future boxed-call-cost lever).

Gates on this branch: ap-codegen-native 234/234 (38 suites incl. the 4 new
osr_leaf10_pins), stdlib_modules 60/60, facenames_tiny 15/15,
gc_differential 10/10, osr_gate 2/2, values corpus 53/53
(AP_VALUES_BIN=this release). Kill-switch A/B byte-identical on every
probe. Never pushed.


## 11. Leaf (a) — bitwise typed OSR admission (2026-12-15, branch
perf/osr-bitand, cut from origin/main @ 27a36cd3, release binary, cold
single-call discipline, APX_SYNC_TIERUP unset, host load 4-6)

LEAF (a) — BitAnd/BitOr/BitXor typed admission: **LANDED, byte-exact, the
loop3d blocker is GONE and the shape lifts past CPython.** The typed op set
widens to the bitwise family with the SAME overflow-exactness contract as
Add/Sub/Mul — mechanically STRICTER, because bitwise ops are CLOSED on i64
(band/bor/bxor cannot overflow; the two's-complement i64 result IS
CPython's infinite-two's-complement result for any i64 operands), so the
only exactness edge is the smi band: strict mode's common
`check_smi_range_or_tail` tail now gates the bitwise result too
(out-of-band → side-exit → boxed twin recomputes bigint-exact), and perf
mode's full-i64 domain is exact by construction (no overflow op exists or
is needed). Two sites changed: `region.rs::typed_binop` (+OP_BOR/OP_BXOR/
OP_BAND — this automatically widens the region admission, the leaf-10
boxed-call whitelist, AND typed_augop, which is defined as typed_binop) and
`clif.rs::emit_typed_binop` (three plain band/bor/bxor arms). Shifts stay
EXCLUDED (rhs-range guards are a different shape — LShift's unbounded
result needs a pre-shift range argument, not a post-op band check); Pow,
Div stay boxed (the #177 true-division rule unchanged). Admission still
requires both operands unboxable, so bool/float/dict operands keep the
boxed twin exactly as before.

In-crate pins: tests/osr_bitand_pins.rs (7 tests — admission units
incl. the shift-still-refused control, bitand/or/xor shape compiles,
loop3d per-header answers, byte-exact mid-loop transfers at i=57 with
negative-operand and continuation-state edges verified against live
CPython 3.14). The tier1_tests pin `typed_binop_table_covers_arith_family`
SUPERSEDED to the new boundary (bitops IN, shifts/Pow/Div OUT) —
documented in-file.

loop3d admission (the leaf-2 named blocker, resolved): headers 1 and 5
(the two OUTER loops) now admit TYPED with the `n & 255` exit in the body;
the innermost header (9) still refuses with the reason NAMED
("no typed region contains the OSR header") — the innermost while is a
degenerate 1-block body the region finder doesn't shape a region around;
byte-exact boxed there, named, never silent.

Byte-exact battery (probes/osrbitand_battery.py + .sh, fenced release
binary): loop3d + bitops(or/xor/and chain) + negative-operand + 2^59-wide
accumulator + intsum control — **CPython == typed == boxed == perf ==
sync on EVERY config** (5 configs byte-identical vs
/opt/homebrew/bin/python3.14).

Counter proof: APX_TIER=adaptive on the loop3d bench shape prints
`[OSR-TYPED] fn bench_mandel header 1/5/9 compiled (typed body)` and
`[OSR-STATS] transfers=1`; with `APX_OSR_TYPED=0` zero OSR-TYPED lines
(the boxed route serves the same transfer, byte-identical output).

Measured (release binary, median of 3, identical-output precheck on every
leg, RSS-watchdog run harness; the fence's 2s polling loop is NOT in these
numbers):

| shape (cold single-call) | typed OSR | boxed OSR | tier-0 | CPython 3.14 | typed/boxed | typed/CPython |
| --- | --- | --- | --- | --- | --- | --- |
| loop3d (3M inner iters, the campaign shape) | 0.088 | 0.599 | 0.912 | 0.174 | **6.8x faster** | **1.98x AHEAD** (was 0.30x / 3.38x BEHIND) |
| intsum (3M while, control) | 0.088 | 0.505 | — | 0.169 | 5.7x faster | 1.9x ahead (unchanged parent behavior) |

The leaf-14 loop3d row (3.38x behind, the consolidated geomean's named
blocker) is CLOSED: same shape, same cold single-call discipline, now
1.98x ahead of CPython 3.14.

Gates on this branch: ap-codegen-native 241/241 (39 suites incl. the 7 new
osr_bitand_pins; the 2 superseded tier1_tests pins re-pinned), stdlib_modules
60/60, facenames_tiny 15/15, gc_differential 10/10, values corpus 53/53
(AP_VALUES_BIN=this release). Kill-switch A/B byte-identical on every probe.
Never pushed.

## 12. Pricing (b) + (c) — honest, no code landed

**(b) multi-loop re-OSR (polls at loop headers inside the typed body) —
priced: SOUND SHAPE IDENTIFIED, MECHANISM COST = M, PAYOFF LIMITED.**
The leaves-6/9/10 salvage falsified the naive design (a live poll whose
fast arm OSR-by-calls the body's own entry grows one C-frame pair per
iteration — stack overflow at n>=4k, lldb-proven). The sound shape the
poll must take: the header poll inside a typed OSR body checks for an
entry for a DIFFERENT (fn_key, header) key — loop 2's header — and if
present CALLS IT (a call into a fresh JIT frame, exactly like the tier-1
call seam), deopting INTO the in-module baseline only for a mismatched
key; the re-entry never targets the frame already executing, so no
per-iteration stack growth. Cost: one new poll arm in emit_typed_osr_body
(lookup-by-other-key via the existing osr_registry_lookup), a header-key
table threaded through the OSR ABI (the buf already carries loop_header;
the body needs the fn's OTHER headers), plus thrash semantics per header
(leaf-4's machine is already per-fn-key — needs a key widening to
(fn_key, header) or a second word). Estimated diff M (~100-150 lines,
clif.rs + osr.rs + jit_hook.rs), one new pin file. PAYOFF, honestly: the
leaf-5/12 table shows twoloop typed 0.245 vs boxed 0.293 = only 1.2x,
because loop 2 in the in-module baseline is ALREADY cheap relative to
loop 1 typed — the second typed loop can recover at most ~15% on the
2-equal-loop shape and proportionally less as loop bodies dominate.
NOT a geomean lever; worth landing only with (a)-class admission work
that makes loops 2+ actually lift. Recommend: defer behind any slice
that raises the per-loop lift.

**(c) module-frame promotion (smi_calls/widened_calls sit at MODULE level
and never promote) — priced: OWNER-GATED, MECHANISM = M-L, HONEST RECOMMENDATION
= DO NOT LAND AS OSR SCOPE.** Today `auto_promote_note_loop(fn_key)` never
counts for the module frame BY DESIGN (fn_key == 0 = "never counts", the
gh #362 rationale: the module frame runs ONCE per process — there is no
second call to amortize a promotion into, and the PA-lite promotion path
pins per-code-object tier that would then persist for the whole run). The
leaf-10 verdict priced the def-wrapped shape honestly: loop-control typing
buys ~3-5%; the per-call boxed seam dominates. For the MODULE-frame rows
the arithmetic is worse: promoting the module frame to bytecode/tier-1
would let the loop OSR (the leaf-10 admission consults), but the rows'
cost is h_call per iteration — which OSR admission does NOT touch (the
leaf-10 boxed calls stay boxed by design). Upper bound on the committed
smi_calls row: the A-4/leaf-10 measurements put the same shape def-wrapped
at 0.95-1.00x vs boxed — i.e. even WITH promotion, the leaf-10 mechanism
delivers ~0-5% on it. The real lever for those rows is callee inlining or
a boxed-call-cost reduction (both priced L, both outside this campaign's
typed-OSR charter). Owner-call framing (per the gh #268 posture recorded
in the leaf-10 verdict): module-frame promotion changes the PA-lite
promotion POLICY (a process-global tier-pin semantic), not the OSR
mechanism; landing it inside an OSR leaf would couple two independently
gated decisions. Recommend: keep the harness-side fix (def-wrapped bench
shapes) as the measuring instrument, file module-frame promotion as its
own owner-gated policy leaf, and route the actual smi_calls/widened_calls
perf work to the boxed-call-cost lever (inlined callees), NOT to OSR
admission.

## 13. Leaf 6 verdict (2026-12-15, branch perf/osr-leaf6, release binary at
1b105d77, cold single-call + warm disciplines, APX_SYNC_TIERUP unset, host
load 5.8-7.2)

LEAF 6 — generator OSR (typed loop segments between yields): **HONEST
NOT_ATTEMPTED — the route is UNREACHABLE from generator bodies at this
tip; the sound slice as briefed cannot be exercised, and every gate that
would price it measures nothing. No code landed.**

THE SUBSTRATE FACT (code-reading, verified live): generator bodies never
reach ANY compiled tier, so there is no OSR request to admit:

1. Dispatch bypass: `interp.rs::call_function` routes
   `def.is_generator && !def.is_async` to `start_generator(...)` and
   RETURNS (line ~13391) — BEFORE `effective_tier` is consulted
   (line ~13615). The tier dispatch arms (bytecode / Adaptive / tree)
   sit below the generator early-return and are dead code for generator
   bodies. Yield-bodied lambdas take the same route.
2. Fiber body: `generators.rs::gen_fiber_body` runs
   `interp::exec_block` (the tree walker) directly — not
   `jit_call_body`, not `call_body_bytecode`. Generators never appear in
   the JIT cache.
3. Lowering refuses: `cfg.rs::lower_expr` has no Yield arm — a generator
   body reaches the catch-all `Unsupported("expression form")`. The
   `[TIER-WARM] fn gen lower-reject` line confirms this live (see below).
   The state-machine machinery that exists (`Terminator::Suspend`,
   `Inst::SuspendMarker`, `transform_generator`'s dense-state numbering,
   the boxed `h_suspend` helper, the emit_cfg Suspend arm at clif.rs:1815)
   is scaffolding with NO PRODUCER: nothing in the lowerer mints a
   Suspend terminator from a `yield` today.

Live counter-proof (release binary, APX_TIER=adaptive — the config where
the JIT/OSR machinery arms at all):

- gen shape (probes/gen.py, 1M-iter yield loop; /tmp warm variant,
  300k): `[TIER-STATS] compiles=0 fallbacks=1 execs=0; [OSR-STATS]
  transfers=0` — one lower-reject fallback, ZERO tier-1 compiles, ZERO
  OSR transfers. The generator's 300k-iteration loop is a
  tier-0-priority... actually a TREE-walk loop inside its fiber: no poll
  site ever executes, so nothing can request a typed OSR entry, and a
  "typed segment between yields" would need the tier-1 arm machinery
  (D5 residency / typed binops) to lower a body that the lowerer
  refuses outright.
- intsum control, same config: `compiles=1 execs=11 transfers=1` — the
  control proves the counters see OSR when a def (non-generator) loop
  runs, so the generator zeros are the route being unreachable, not a
  stats bug.

THE SOUND-SLICE DESIGN ASSESSED AGAINST THIS TIP: the campaign's
leaf-10 salvage proved the constraint (no per-back-edge C-frame
re-entry; the sound shape = typed loop control + boxed body calls). For
generators the analogous shape is: yield as a region EXIT (like the
leaf-10 Call treatment), typed loop control between resumes. Two
preconditions are missing, and both are OUTSIDE leaf-6 scope:

(a) Generator bodies must lower through cfg at all (the yield arm +
    transform_generator's real frame spill/reload — the module doc
    itself marks the spill pass "lands with boxed OSR sharing, leaf
    phase 5");
(b) The generator dispatch route must reach a compiled body (fiber body
    calling a jit/bytecode entry instead of exec_block, with the
    suspend/resume round-trip riding that boundary).

With (a)+(b) absent, any leaf-6 "implementation" would be admission
code for a region finder over functions that never lower — exactly the
leaf-10-salvage failure mode (admission without an emitter/executor is
dead code that poisons bisection). NOT LANDED, deliberately.

The precise successor work, in order: (1) the cfg Yield-lowering +
state-machine spill pass (the transform's fail-closed scan is already
written to receive it); (2) the fiber-body dispatch seam
(gen_fiber_body → jit_call_body-equivalent with the GenInput/GenOutput
round-trip at the helper boundary — h_suspend's `state` argument is
already parked for this); (3) THEN leaf 6's region admission (Suspend
as region exit) becomes exercisable and measurable. Each is its own
leaf-sized piece; (1)+(2) are prerequisite infrastructure leaves, not
OSR admission work.

Measured (release binary, paired interleaved legs, median of 3, load
5.8-7.2 — the no-lift rows are the point):

- gen 300k warm: ours adaptive 0.228s / CPython 3.14.7 0.046s (0.20x —
  the campaign's gen row unchanged: no lift, blocker stands);
- intsum control 3M: ours adaptive 0.021s / CPython 0.116s (5.5x ahead
  — the slice-1 mechanism intact on this branch's base).

BYTE-EXACTNESS on every probe and config (CPython == typed == boxed ==
perf on gen + intsum + gen-warm + intsum-warm; stdout + rc identical;
kill-switch A/B included). Gates on this branch (= origin/main tip
1b105d77, zero source changes): ap-codegen-native 241/241 (39 suites),
stdlib_modules 60/60, facenames_tiny 15/15, gc corpus 20/20 (gc001-020
full family), values corpus 53/53. Never pushed.

## 14. Leaf 15 verdict (2026-12-16, branch fl-leaf15, base 6d884786, release
binary at /Users/caimlas/tmp-target/fl-leaf15, cold + warm disciplines,
APX_SYNC_TIERUP unset, host load 4.2-8.6)

LEAF 15 — the warm-widen strict tier-1 fix: **ALREADY FIXED UPSTREAM —
the fix commit landed before this leaf's base; this leaf's work is the
verification pass + the honest record. No code change was needed or
made.**

THE STATE FACT: the brief pointed at `check_smi_range_or_tail`'s strict
tier-1 side-exit (clif.rs:4880 + call sites ~2671/2843/2889) as the
live bug. On this base (6d884786) the regression is already closed by
f4a07d2e (fix(gh#404), `fix/widen-regression`, merged before the
fused-loop leaf-(a)/6 verdicts): the tier-1 fast path's ENTRY GUARD
CHAIN was flushing the full D5 flush_ctx on its fail edge — resident
CLIF stack homes are UNINITIALIZED at chain-fail time (a resident slot
is parked only after its guard passes) — so the fail edge wrote stack
garbage over the ctx slots and handed the twin a mid-function start.
That entry-guard fix is upstream; the MID-LOOP side-exit the brief
traced was audited and found SOUND on this base:

1. `check_smi_range_or_tail` (clif.rs:5111) compares the typed result
   against SMI_MIN/SMI_MAX and on out-of-band calls guard_or_cont,
   which flushes every resident register home through `h_store_smi`
   and sets twin_start = the failing block before the status-2
   hand-off.
2. `h_store_smi` (runtime.rs:888) boxes via `Int::from_i64`, which
   promotes out-of-band i64 to `Int::Big` EXACTLY (int.rs:143) — the
   "h_store_smi is smi-by-construction" comment is stale but the code
   is exact for the full i64 domain.
3. The twin resumes at the FAILING BLOCK and recomputes the op
   boxed-exact (bigint promote) — the value computed in the typed
   register before the side-exit is discarded, never re-read stale.
4. Strict mode does NOT need the P1 overflow-op adoption here: strict
   ops are value-preserving by construction (Add/Sub on ≤2^59 operands
   cannot wrap i64; Mul rides the exact checked helper h_mul_smi;
   bitwise ops are closed on i64; FloorDiv/Mod guard the sdiv trap).
   The smi-range gate on every op result catches the band exit and
   side-exits BEFORE any wrong value can be stored or returned.

REPRODUCTION (the mandated step 1): probes/leaf14_warm_widen_repro.py
against this base's release binary (AP_FUSED_BIN) prints EXACT — the
warmup-then-big warm discipline reproduces the correct accumulator
(576460762303423488 / 576460762303423488 / 576463752303423488) on both
strict and perf adaptive. Additional mid-loop corners probed and exact
(strict adaptive): in-band start crossing out mid-loop; warmup-in-band
/ big-call-crossing; i64-overflowing mul chains mid-loop (10^30, 3^40);
negative underflow crossing SMI_MIN then i64::MIN. All byte-exact vs
CPython 3.14.7.

THE PINS (mandated step 4): both gh404 suites pass on this base —
crates/ap-codegen-native/tests/gh404_warm_widen_pins.rs (2/2: the
strict entry gate sentinels the banded-out value; the widen region
plans entry guards before any resident-home park) and
crates/ap-run/tests/gh404_warm_widen_differential.rs (1/1, driven with
AP_GH404_BIN at this target dir: the real-binary warm-widen repro is
byte-exact on every route — tree, bytecode, adaptive-strict,
adaptive-perf, adaptive-osr-off — for while, for-range, and sub-band
variants). RED pin = GREEN, nothing flipped: it was already green here.

BYTE-EXACTNESS cold+warm (mandated step 5): the leaf-14 consolidated
harness (tests/bench/fusedloop/run_consolidated.py, 14 shapes x 5
configs, byte-exact precheck incl. the warm-typed/warm-boxed legs,
SKIP-on-diverge) ran clean on this binary: ZERO shapes skipped, all 14
shapes byte-exact vs CPython 3.14.7 in cold AND warm disciplines.
Results re-recorded at this commit (results.tsv / results.json).

NO NEW REGRESSIONS (mandated step 6): ap-codegen-native 241/241
passed, 0 failed (39 suites, release). ap-run lib 36/36.
stdlib_modules 60/60, facenames_tiny 15/15, osr_gate 2/2, gc corpus
10/10, leaf13 dict-route differential 10/10 (debug helper built at
this target dir), values corpus 53/53. The 7 AHEAD shapes stay AHEAD
(cold-typed vs CPython: intsum 0.218x, intmul 0.208x, divmod 0.136x,
aug 0.169x, cmp_lt 0.166x, cmp_ne 0.171x, truthy_exit 0.145x) and the
APX_OSR_TYPED A/B holds the lift (typed vs boxed cold: 19.4x-26.7x
across the seven — the smi-range machinery's lift survives intact).
Consolidated geomeans on this base: cold-typed 0.682x vs CPython,
cold-boxed 3.798x, tier0 5.555x (consistent with the leaf-14 verdict
rows; loop3d/dictget still behind with their named blockers).

FIX CHOSEN (disclosure): NEITHER new mechanism was needed — the P1
overflow-op adoption is already the PERF-mode behavior, and strict
mode's soundness is guaranteed by the existing entry-guard fix
(upstream f4a07d2e) plus the exact-promote side-exit chain audited
above. Choosing either the P1 adoption or a once-only deopt-and-stay
for strict tier-1 would change strict-mode lowering on every shape for
zero behavioral gain; the smaller sound change is the one already
landed. This leaf lands docs + re-recorded bench rows only.

Docs-only change. Never pushed (parent lands).

## 15. Leaf 18 verdict (2026-12-16, branch fl-leaf18, base 543ca3b8 — the
leaf-19 merge; worktree /Volumes/tmp/apwt/fl-leaf18, release binary
CARGO_TARGET_DIR=/Users/caimlas/tmp-target/fl-leaf18; oracle python3.14.7;
APX_SYNC_TIERUP unset; host load 3-7)

LEAF 18 — mono-call admission + emitter for call-in-loop bodies:
**LANDED, sound, byte-exact cold+warm; the lift is the dispatch-shortcut
floor (~1-2% on the def-wrapped row), honestly priced below.**

Mechanism (four seams):
1. FEEDBACK (feedback.rs + jit_hook.rs): `TypeTag::Func` (8) — a RECORD
   marker the leaf-9 IterVal precedent (never produced by TypeTag::of);
   h_call records it at every def-shaped callee (ObjKind::Function or
   BuiltinFn-with-fn_id) instead of the coarse `Other`. Non-def callees
   keep the exact pre-leaf-18 record. Nothing else writes the tag, so the
   (Func, _) Mono pair unambiguously means "this call site's warmup
   traffic was all def-shaped callees".
2. ADMISSION (region.rs `mono_call_site`): the extended-route Call site's
   snapshot must read Mono(Func, _) — fail-closed on Empty/Poly/Mega and
   every non-Func pair. ADMISSION EVIDENCE, not a guard (the lane
   re-checks per call).
3. EMITTER (clif.rs extended-route Inst::Call arm): the admitted site
   emits `apjit_h_call_mono` — SAME operand shape as h_call (slot,
   callee, arg_start, argc, dst), a pure face swap. Unwired (codegen
   unit tests / AOT pre-init) the mono face's body IS the h_call body
   verbatim — byte-invisible fallback. Kill switch `APX_OSR_MONO_CALL=0`
   refuses the admission (the plain face is emitted verbatim; the
   compile itself is unaffected — pinned).
4. HOST LANE (ap-run `jit_call_mono`, installed via
   `set_host_call_mono` at JIT init): per-call def-shape guard (any
   other callee value bails to the EXACT jit_call body — byte-identical
   to the plain route), the SAME feedback record (cell freshness — poly
   drift flips the cell and the next compile refuses), then ONE
   enter_call/exit_call pair + direct `call_function` dispatch. Skipping
   ONLY call_value's inner match walk + CALLTRACE flag reads; every
   observable surface (bind_params errors, frame/py_frames/super_stack
   pushes, recursion accounting, tracebacks, the callee's own JIT route)
   rides VERBATIM inside call_function.
5. THE EVIDENCE GATE (jit_hook.rs osr_registry_lookup +
   region.rs `region_has_empty_call_site`): the OSR enqueue fires on the
   FIRST back-edge poll — before the baseline body's first h_call has
   recorded — and OSR_REQUESTED is one-shot, so admitting then would
   one-shot-compile the whole loop's typed body with mono=false at the
   call site. When the candidate region carries a Call site whose cell
   is still Empty, the enqueue DELAYS one poll (null return, NOT marked
   requested); the next poll enqueues with Mono(Func, _) evidence.
   Pure-arith regions have no Call sites and never delay (byte-identical
   with the leaf-12 first-poll install). Starvation bound: 8 delayed
   polls, then the enqueue proceeds on whatever the cells hold.

Soundness of the leaf-10 constraint: the mono call is a NORMAL nested
call — one C frame per CALL, popped at return — never a per-back-edge
re-entry. The loop cycle itself still has zero host re-entry (the poll
stays the no-op arm). The deep-2M probe runs byte-exact at 2,000,000
iterations (the WIP's unsound poll re-entry overflowed at ~4k).

Byte-exactness: probes/leaf18_mono_callloop.py 5/5 (callloop 60k+600k,
poly-drift mid-loop, callee-raise propagation, deep-2M) — stdout + rc
exact vs CPython 3.14 AND kill-switch A/B identical on every probe. The
committed consolidated battery ran ZERO skips (every shape byte-exact
cold AND warm incl. the warm legs): the committed smi_calls/widened_calls
rows are unchanged within noise (ON 0.1190/0.1660 vs OFF 0.1186/0.1713)
— by construction: those loops sit at MODULE level, module frames never
promote (the PA-lite rule), they never OSR, and the mono emitter is
never consulted. Geomean cold-typed on this leaf: 0.691x vs CPython
(was 0.682-0.705x on the parents) — the 7 AHEAD shapes stay AHEAD
(intsum 0.222x, intmul 0.223x, divmod 0.144x, aug 0.158x, cmp_lt 0.165x,
cmp_ne 0.170x, truthy_exit 0.148x).

THE HONEST LIFT (paired interleaved A/B legs, medians, def-wrapped
callloop the extended route serves):

| shape | mono ON | mono OFF (kill switch) | ratio | CPython |
| --- | --- | --- | --- | --- |
| callloop 60k | 0.0934 | 0.0936 | 0.997 | 0.0276 |
| callloop 600k | 0.8492 | 0.8657 | 0.981 | 0.1171 |
| smi_calls (committed, module-level) | 0.1190 | 0.1186 | 1.00 | 0.0294 |

**The win is ~1-2%, the dispatch-shortcut floor.** The row is
call-boundary bound (leaf-17's TIER-1 call-boundary finding), and the
boundary's cost is the OBSERVABLE frame machinery inside call_function —
bind_params, the Arc<Frame> mint, the frame_stack/py_frames/super_stack
lock pushes, and jit_call_body's ExecCtx/HostState allocations +
slot marshalling. Those ARE the semantics: tracebacks name those frames,
sys._getframe sees them, recursion accounting counts them, super()
resolves through the stack. A mono lane that bypassed them would break
byte-exactness on every traceback; the lane that keeps them exact can
only shave the dispatch preamble — which is what the numbers show.

Verdict for VERDICT remaining-work item 4: the mechanism lands COMPLETE
(admission + emitter + host lane + evidence gate + pins), byte-exact
cold+warm, sound under post-compile polymorphism — but it does NOT close
the 4.8x rows. Two named successor levers, both priced:
(a) the committed rows need the loop in a JIT-routable frame (the
    leaf-10 verdict's owner-call: a def-wrapped bench shape or a
    module-frame promotion decision) — no OSR work can move them until
    then;
(b) closing the def-wrapped row needs the DEEPER lane: a per-fn_id
    cached call plan (entry essentials + JitEntry + tier1 pointer +
    precomputed names Vec) that replaces jit_call_body's per-call
    cache walk + tier probes + ExecCtx/HostState allocs — an estimated
    2-4x on the boundary from leaf-17's decomposition, and a much
    larger byte-exactness surface (the probes + pins this leaf landed
    are its skeleton).

Gates on this branch: ap-codegen-native 248/248 (39 suites incl. the 7
new osr_leaf18_pins), ap-run lib 36/36, stdlib_modules_differential
60/60, classes_differential 37/37, osr_gate 2/2, gc_differential 10/10,
values corpus 53/53 (AP_VALUES_BIN at this target dir). Never pushed
(parent lands).


## 16. Slice 6 closure (2026-12-16, branch fused-loop-slice6 @ b8825bcf, landed main)

HONEST-NEGATIVE confirmed with live pins (fl6_gen_route_differential 3/3): generator bodies never reach ANY
compiled tier at this tip. Blockers verified by code reading AND pinned: (1) call_function early-returns
start_generator BEFORE effective_tier (interp.rs ~13419 vs ~13648); (2) gen_fiber_body runs exec_block
directly, never a JIT entry; (3) cfg lowerer has no Expr::Yield arm (Unsupported lower-reject live).
Counter-proof: gen adaptive compiles=0 transfers=0 vs intsum control compiles=1 transfers=1 under identical
env. Bench: gen 0.22s typed==boxed vs CPython 0.04s (5.5x behind); intsum control 44x/10x (parent intact).
Byte-exact all 6 routes x for-range and while yield loops.

Prerequisites (each leaf-sized, revisit conditions - not scheduled): (1) cfg Yield-lowering arm +
transform_generator frame spill/reload pass; (2) fiber-body dispatch seam (gen_fiber_body ->
jit_call_body-equivalent, GenInput/GenOutput round-trip at h_suspend); (3) then region admission
(Suspend as region exit). Evidence: gh #365 comment 7784496051.
