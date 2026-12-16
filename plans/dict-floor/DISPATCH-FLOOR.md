# TIER-1 DISPATCH FLOOR: leaf gh #358 (fused-call dispatch floor attack)

Branch: `perf/358-dispatch` (cut from origin/main @ af7811f5, 2026-12-16).
Worktree: /Volumes/tmp/apwt/p358, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/p358.
Oracle: /opt/homebrew/bin/python3.14. **Never pushed.**
Authority: gh #358 body §2/§5 + gh #365 comments 7747656436 / 7775693522 —
the p05 fused-call legs' residual was attributed to the ~1.7us/call fused-call
dispatch floor owned by this leaf.

## 0. Re-baselined floor on this tip (the #365 numbers were stale)

Fresh decomposition (median-of-3 paired legs, pre-change build @ af7811f5):

| probe (exact harness shape)         | CPython | ap @af7811f5 | delta |
|---|---|---|---|
| `hashlib.sha256(b"").digest()` chain | 0.335us | 0.706us | +0.37 |
| empty-def call `def f(): pass`       | 0.034us | 0.688us | +0.65 |
| 1-arg def call `f(x) -> x`           | 0.043us | 0.934us | +0.89 |
| module attr read `hashlib.sha256`    | 0.026us | 0.559us | +0.53 |
| module Name read `h`                 | 0.023us | 0.179us | +0.16 |
| inline (no-lambda) sha256-48K row    | 19.92us | 19.93us | **~0** |

Key corrections to the #365 attribution:

1. The 1.7us/call figure was the PRE-fused-arm number. The fused one-shot
   chain arm (interp.rs arm 3, `hashlib.<alg>(<arg>).digest()`) is already
   landed and firing on the bench shape (APX_FUSED_HASHLIB=1 trace proof),
   so the attr-read mint (candidate (b)) is NOT on the measured route at
   all — the chain never walks attr_get. Floor: 0.706us/call, not 1.7.
2. The p05 bench legs ride `emit(..., lambda: hashlib.sha256(data).digest())`
   — every timed window call pays the DEF-CALL floor (0.89us delta for the
   1-arg shape) ON TOP of the chain floor. Row delta sha-48K = 1.35us/call:
   ~0.89 lambda-call + ~0.37 chain + ~0.1 kernel jitter.
3. Kernel parity holds (inline row delta ~0us; EVP one-shot dlopen route
   `active=hw` via APX_HASH_BACKEND_DIAG). The rows are ~97% kernel; the
   fightable share is the fixed-call floor only.

## 1. Landed lifts (commit 42e7d3dd)

- **F1 — per-Call var_os hoist.** `APX_FUSED_HASHLIB` (interp.rs:4460) and
  `APX_FUSED_SPLIT` (interp.rs:4347) were read with `std::env::var_os` on
  EVERY Expr::Call eval — the exact tax the fused-clock arm's OnceLock
  comment names ("an env lookup per Expr::Call would ADD to the tax it
  removes"). Both hoisted to `static OnceLock<bool>` (env-snapshot
  discipline identical to debug_flags::snapshot; the trace path re-verified:
  APX_FUSED_HASHLIB=1 still prints [FUSED-HASHLIB] per hit).
- **F2 — cell-free zero-param bind fast path.** bind_params allocated two
  Vec collects per call even for `lambda: expr` (zero params) and built
  three NameMaps. Gated early-out: `params.is_empty() && args/kwargs empty
  && entry.scope pre-resolved with cells/frees/nonlocals all empty`. The
  closure gate is load-bearing: an ungated version dropped free-cell wiring
  and NameError'd `lambda: hashlib.sha256(data)` inside a def (caught by
  dbg probe, fixed before commit). Extra-args TypeError text byte-matched
  against the generic machinery AND CPython 3.14 live (`takes 0 positional
  arguments but 1 was given` — plural keyed on pos_slots=0, not args.len()).

Measured effect (same probes, post-change build):

| probe          | delta before | delta after | lift |
|---|---|---|---|
| empty-def call | +0.65us | +0.48us | -0.17 |
| 0-arg lambda   | +0.61us | +0.46us | -0.15 |
| 1-arg def call | +0.89us | +0.70us | -0.19 |
| fused chain    | +0.37us | +0.21us | -0.16 |
| sha256-48K row | +1.35us | +0.17us | row ratio 0.937 → 0.991-1.00 |

## 2. OFFICIAL MEASUREMENT (quiet window, load 3.39 flat all rounds)

Median-of-5 interleaved paired legs (CP-AP-CP-AP... per round), exact
harness shapes, /opt/homebrew/bin/python3.14, release binary @ 42e7d3dd:

| row | CPython med | ap med | ratio (median) | best-of-rounds | verdict |
|---|---|---|---|---|---|
| hashlib.sha256 48KiB | 20.20us | 20.27us | **0.997** | 1.034 | FAIL bar |
| hashlib.md5 48KiB    | 66.90us | 65.61us | **1.020** | 1.052 | PASS |
| hashlib.sha256 1MiB  | 420.7us | 429.7us | **0.979** | 1.058 | FAIL bar |
| hashlib.md5 1MiB     | 1416.3us | 1398.0us | **1.013** | 1.111 | PASS |

Owner bar = median AND best-of-rounds both > 1.0 on every named row.
md5 legs pass; sha legs sit at parity (0.979-0.997) — the bar is NOT met.

## 3. Irreducibility argument (the pinned honest negative)

The residual on the sha rows decomposes into three pieces, each measured:

1. **Kernel jitter (dominant, 1MiB fully).** Both interpreters compute
   through the same libcrypto (EVP dlopen route `active=hw` confirmed).
   The inline no-lambda row measured delta ~0us; the 1MiB rows swing
   ±5-9% round-to-run in BOTH interpreters (cp 393-440us across runs).
   No interpreter-side change can stabilize a same-dylib kernel race.
2. **Def-call floor (+0.48us/call residual).** Tier-invariant by
   measurement: `def f(): pass` runs 0.444us (tree) / 0.489us (bytecode)
   / 0.681us (adaptive) on the same binary — the floor lives in the
   SHARED call_function entry (frame construction, ~6 mutex pairs for
   frame_stack/py_frames/super_stack/pending_super_ctx/lambda_bodies,
   param slot allocs), which every tier rides. A tier re-route cannot
   fix it; the named prerequisite is the fused-loop campaign's slice 10
   (call-inside-loop admission → JIT-callsite seam, plans/fused-loop/
   CAMPAIGN.md leaf 10, owned elsewhere).
3. **Fused-chain floor (+0.21us/call residual).** Module-global Name
   read (+0.15us vs cp, frame.lookup machinery: locals borrow → epoch
   check → decidable probe) + enter/exit_call pair (+0.07us, recursion
   guard Mutex — kept deliberately per the fused-clock arm's measured
   RecursionError-at-the-boundary parity note). Candidate (a) — caching
   the callee handle at the callsite — would re-implement the glob_cache
   that lookup_name already serves; the residual is the cache-check
   machinery itself, not a miss. Ceilings the sha-48K row at ~+0.65%
   (~1.003 median) — below the robustness bar, not worth the
   byte-exactness risk.

Structural ceiling: even deleting the ENTIRE remaining fixed-call delta
(0.17us/call row residual on sha-48K) leaves the 1MiB sha rows where they
are (kernel-bound), so the "median AND best-of-rounds > 1.0 on EVERY named
row" bar is unreachable from the interpreter side without the slice-10
JIT-callsite seam. This leaf pins that as the honest negative.

## 4. Gates (all green @ 42e7d3dd, release)

- dict_store_raw 9/9 (test-threads=1, 104s)
- stdlib_modules 60/60
- gc 10/10
- values corpus 53/53 (probes/values_corpus_gate.py, byte-exact vs pins,
  AP_VALUES_BIN pointed at this build)
- ap-codegen-native full suite: 0 failures (35 suites, all `ok`)
- cargo fmt --check clean
- Byte-exact output precheck: values gate (byte-diff vs pins) + live
  dbg2 differential vs CPython stdout (closure counter, lambda capture,
  0-param arity TypeError text) — identical.

Kill switches: none added (F1/F2 are unconditional fast paths over
byte-identical fallbacks; no env knobs, no dead code).
