# Amendment A-4 implementation design: perf-mode profile (gh #352)

Branch: `perf/a4-perfmode` (worktree /Volumes/tmp/apwt/a4-perf,
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/a4-perf). Oracle:
`/opt/homebrew/bin/python3.14`. **Never pushed.**

## 1. Spec (from gh #352) and non-goals

Opt-in profile, default OFF, that relaxes SPECIFIC byte-exactness rules to
unlock tier-1 codegen. Permitted relaxations, individually tracked:

1. **P1 — machine-word int arithmetic with overflow → deopt-to-tier-0
   promote.** Never silent wrap; never silent bigint. The VALUES are
   preserved (Class S untouched); only the repr/promotion path differs on
   overflow edges, and only until the promote lands.
2. **P2 — NO float reassociation.** Excluded by the spec; this leaf does
   not touch float lowering.
3. **P3 — call-site type specialization with deopt guards** — already the
   tier-1 plan (strict mode has it); perf mode adds nothing here in this
   leaf. Recorded as "already present, unguarded fast paths NOT taken in
   this leaf".

Class S semantics (values, control flow, exceptions, exit codes) NEVER
touched. Byte-exact mode stays the DEFAULT and the gate. Perf mode never
runs in gate suites.

## 2. Where the byte-exact rule bites today (code reading)

The strict tier-1 typed-region path (crates/ap-codegen-native) already
runs machine-word arithmetic — but confined to the **60-bit smi domain**
(`ap_obj::int::SMI_MIN..=SMI_MAX` = [-2^59, 2^59)):

- `emit_typed_binop` (clif.rs:~3624): Add/Sub emit bare `iadd`/`isub`,
  Mul goes through the exact checked helper `apjit_h_mul_smi`
  (runtime.rs:837, `checked_mul` → GUARD_FAIL_SENTINEL); then EVERY op
  pays `check_smi_range_or_tail` (clif.rs:3730): a 2-compare range gate
  against SMI_MIN/SMI_MAX, out-of-range → side-exit to the boxed twin.
- Entry/mid-region slot loads (`apjit_h_slot_smi_v`, runtime.rs:825)
  gate loaded values into the smi domain.
- Write-through stores (`apjit_h_store_smi`) and flushes re-box with
  `Int::from_i64`.

So on int-heavy loops the strict cost is: 2 icmps + band + branch per
arith op (range check), plus the smi-confinement of every load. That is
the wall perf-mode relaxes.

**Latent strict-mode soundness note (out of A-4 scope, filed in notes):**
the h_subscript_dict_t seam (runtime.rs:1614) pulls dict values through
the FULL i64 domain (`Int::to_i64`, Stage B' removed the range gate), so
a register can hold a value outside the smi band while the BinOp comment
("operands ≤2^59, cannot wrap") assumes otherwise. `iadd` of two such
values CAN wrap silently today. Perf-mode's overflow-checked ops remove
the silent-wrap hazard on their own sites; the strict-mode residual is
reported separately, NOT fixed here (fixing it would change strict
byte-exact codegen mid-leaf).

## 3. Perf-mode flag plumbing

- Env: `APX_PERF_MODE=1` (exactly "1"/"true" case-insensitive; any other
  non-empty value aborts loudly at init — APX_AUTO_PROMOTE precedent).
- CLI: `--perf` on `antipythony run` — the ap-cli main.rs pre-scan
  (same shape as `--tier`), forwarded as a one-shot cell
  `perf_flag::set()` in ap-run lib.rs beside `tier_flag`, consumed by
  `jit_hook::init_tier`'s seam. CLI flag wins over env; both OFF by
  default.
- Process-global store: `OnceLock<u8>` + thread-local gate in
  ap-codegen-native (`perf_mode()` free fn), set once at init_tier.
  Codegen reads it at COMPILE time (a compile-time choice, not a runtime
  toggle mid-process — the anti-goal "must not fragment the artifact
  story" is respected: one binary, but a perf-mode-compiled region is
  compiled under the flag the run started with).
- Diagnostic-env note: APX_PERF_MODE is NOT added to
  DIAGNOSTIC_ENV_KEYS (it is a semantics profile, not a stats emitter),
  but every test/bench harness that spawns probes scrubs it explicitly
  so a shell leak cannot flip a byte-exact differential.

## 4. P1 implementation: overflow-checked machine-word ops

New codegen mode in `emit_typed_binop` + the guard chains, active when
`perf_mode()` is set at compile time:

| op | strict mode | perf mode (P1) |
| --- | --- | --- |
| Add | `iadd` + smi range check | `sadd_overflow(va, vb)` → (res, of); `of` → side-exit (twin recomputes exact) |
| Sub | `isub` + smi range check | `ssub_overflow(va, vb)` → (res, of); `of` → side-exit |
| Mul | `apjit_h_mul_smi` (checked) + range check | `smul_overflow(va, vb)` → (res, of); `of` → side-exit (inline, no helper call) |
| FloorDiv | zero-check + `sdiv` + range check + floor fixup | unchanged (div-zero → twin; i64::MIN / -1 overflow → twin via explicit guard: sdiv of MIN/-1 traps — strict relied on the smi range check to exclude it, so perf mode MUST add the MIN/-1 compare) |
| Mod | zero-check + `sdiv`-based rem + range check + floor fixup | unchanged + the same MIN/-1 guard |
| smi range check after every op | yes | **GONE** (values live in the full i64 word; overflow is caught by the *_overflow ops themselves) |
| slot entry/mid loads | smi-gated (`h_slot_smi_v`) | widened: new `apjit_h_slot_i64_v` — accepts Smi AND Big-fits-i64 (`to_i64()`), sentinel otherwise |
| write-through stores / flushes | `Int::from_i64` (identical for full i64 — Smi or Big(small)) | unchanged (`from_i64` already canonicalizes both) |

Deopt path on overflow: identical mechanics to the existing
GUARD_FAIL_SENTINEL side-exit (twin continuation at fail_block; the twin
recomputes the op with boxed bigint semantics and the run promotes the
deopt-state per the 02.05d thrash backoff). The overflow edge NEVER
produces a wrong value: either the exact boxed result (twin) or, after
repeated overflow, permanent tier-0 execution.

Why this is P1-conformant: a value that leaves i64 deopts (promote), a
value inside i64 but outside smi keeps running on the machine word —
that is exactly the "repr/promotion path differs on overflow edges"
relaxation, and the eventual `Int::from_i64` boxing on any exit keeps
VALUES exact.

## 5. Perf-mode differential suite (new, in crates/ap-cli/tests/)

`perf_mode_differential.rs` — asserts the DOCUMENTED relaxations and
S-preservation, vs `/opt/homebrew/bin/python3.14` (absolute path in
bench/probe code; the suite uses the common::reference seam):

- ints stay machine-word: a loop summing past 2^59 but under 2^62
  completes in tier-1 with side_exits=0 (strict mode would side-exit at
  the range check — this is THE observable relaxation);
- overflow promote: a loop that crosses i64 deopts and the FINAL value
  equals CPython byte-exactly (values preserved; a wrong wrapped value
  would fail this pin);
- values preserved across the boundary: perf-mode output == CPython
  output for the whole arith corpus slice (P1 must never change a
  printed value vs CPython in these cases);
- strict-mode invariance: with the flag off, the SAME suite asserts
  byte-exactness AND that behavior is bit-identical to pre-flag builds
  (the flag-off path compiles the old lowering verbatim).

The suite is NOT a gate suite; it runs only when APX_PERF_MODE tests are
requested (`cargo test -p ap-cli --test perf_mode_differential`).

## 6. Byte-exact gate plan (the regression fence)

The flag-off default must be untouched: the ONLY flag-sensitive code is
behind `perf_mode()` at compile time; flag-off compiles the exact
existing lowering. Gates re-run on this branch before landing:

1. `cargo test -p ap-cli --test stdlib_modules_differential` (60 cases)
2. `cargo test -p ap-cli --test facenames_tiny_differential` (15)
3. `cargo test -p ap-run --test gc_differential` (10)
4. ap-conform values corpus (`tests/corpus/values`) minus documented
   reds (i48/io19/locale/site_imports classes) — via
   `ap-conform run --corpus tests/corpus/values/*.py`

Any byte-exact regression = the relaxation leaked; fix or revert.

## 7. Benchmark plan (honest win-or-negative)

`tests/bench/perfmode/bench_perfmode.py` + a release-binary driver:
three configs on int-heavy loop shapes (the issue's arith/loop slice):

- perf-mode (`APX_PERF_MODE=1 APX_TIER=adaptive APX_SYNC_TIERUP=1`,
  JIT-routed through a def, tier stats prove tier-1 retention),
- byte-exact (same tier flags, no perf mode),
- CPython 3.14 (`/opt/homebrew/bin/python3.14`).

Method per repo rules: RELEASE binary, fence-run (8 GB RSS kill,
240s watchdog), identical stdout verified before timing, median of 3+,
`uptime` recorded per row, tier stats prove the fast path actually ran
(`fallbacks=0`). Verdict rule: measured geomean < 1.1x over byte-exact
→ land the honest negative (design doc + capture + numbers), per the
negative-result protocol.

## 8. Commit sequence

1. design doc (this file) — BEFORE any code.
2. flag plumbing (ap-cli pre-scan + ap-run perf_flag + jit_hook init +
   codegen perf_mode() read).
3. P1 lowering (clif.rs emit_typed_binop perf arms + widened slot load
   helper + MIN/-1 floor-div guard) + perf-mode differential suite.
4. bench + measured results + verdict appended to this doc.

## 9. MEASURED RESULTS + VERDICT (2026-12-12, release binary,
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/a4-perf, fence-routed,
median-of-3, output-verified byte-identical across all three
interpreters, load 3.3-3.9; full TSV tests/bench/perfmode/results.tsv)

| shape | perf/strict | strict/cpython | perf/cpython |
| --- | --- | --- | --- |
| intsum (3M-iter while, smi) | 1.00 | 36.3x slower | 36.2x |
| intmul (3M-iter while, smi) | 1.01 | 32.0x | 32.4x |
| loop3d (nested while, smi) | 0.99 | 29.3x | 29.1x |
| widen (3M-iter past 2^59) | 1.00 | 35.5x | 35.6x |
| divmod (3M-iter // %) | 0.99 | 22.3x | 22.0x |
| smi_calls (60k calls, smi args) | 1.05 | 3.8x | 4.0x |
| widened_calls (60k calls, 10^18 args) | **1.20** | 3.9x | 3.3x |
| widened_calls_big (400k calls, 10^18) | **1.27** | 6.8x | 5.4x |

**GEOMEAN perf/strict = 0.95** (below 1.1 → the amendment's 1.3-2x
expectation FAILS on this tree). Widened-domain-only geomean = 1.24x.

Mechanism (verified by APX_CALLDBG status counters + the
perf_mode_exec pin): in STRICT mode a widened-domain call site
thrash-pins the function to DISABLED after 512 side-exits — every call
runs the boxed twin. In PERF mode the same shape runs 100% fast-path
completions (status=0, e.g. 399999/399999). The win is real but
concentrated in one niche: per-call tier-1 shapes whose arguments live
in (2^59, i64). Single-call loop bodies (the intsum/intmul/loop3d
slice) never reach tier-1 at all on this tree — their loops run in the
boxed baseline/OSR path where typed regions never install (OSR entries
compile the BOXED baseline, not typed regions), so P1 has nothing to
accelerate there. The smi range gate itself (2 icmps) is noise.

VERDICT: **honest negative on the 1.3-2x geomean claim** — landed
per the negative-result protocol. Perf mode is SAFE (byte-exact gates
all green, values preserved, no Class S change) and delivers 1.2-1.3x
on the widened per-call niche; it does not move the geomean. The
amendment's real walls are: (a) OSR bodies are boxed baseline (typed
regions never install mid-loop), (b) object-model/dispatch floors
(22-36x behind CPython on loop shapes) — both Class S territory, out
of A-4 scope.

Residual observations (filed, not fixed here):
- strict-mode latent hazard: h_subscript_dict_t pulls dict values
  through the FULL i64 domain into registers where emit_typed_binop's
  strict Add/Sub ("operands ≤2^59, cannot wrap") assumption can break —
  a silent-wrap hazard in STRICT mode, independent of A-4. Warrants its
  own issue.
- h_augop records no feedback tags: augop-only loops never record the
  int-hotness signal, so they never tier-up (pre-existing).
