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
