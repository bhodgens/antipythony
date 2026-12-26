# perf-sha256-ffi leaf report — VERIFIED-NEGATIVE (backend wiring is done; parity already reached)

Branch: `perf-sha256-ffi` (from origin/main @ 400e9bf7, zero source changes).
Host: Mac M2 Ultra, macOS 26.7. CPython reference: /opt/homebrew/bin/python3.14
(3.14.7). CARGO_TARGET_DIR=/Volumes/tmp/aptarget/perf-sha256-ffi, jobs=4,
loadavg gated (<9) before formal runs.

## 1. Audit result — all three backend layers are FULLY WIRED on macOS, nothing stubbed

- `crates/ap-run/src/crypto_backend.rs`: the `crypto-ffi` macOS arm is NOT a
  dlopen of a private framework — it is a plain `extern "C"` block into
  CommonCrypto (CC_SHA256_*/CC_MD5_*/CC_SHA1_*), which is part of libSystem
  and already linked by every Rust macOS binary (zero new deps). Oversized
  320B zeroed CcCtx scratch, u32 chunked updates, SAFETY comments per call.
  The non-macOS arm is the openssl crate; the default/wasm arm is pure-Rust
  sha2 (asm-aarch64 ON in Cargo.toml) + md-5 + sha1.
- `crates/ap-run/src/evp_backend.rs` (gh #365 W8, PRE-EXISTING on main): the
  RUNTIME-dlopen OpenSSL EVP backend (APX_HASH_BACKEND env, default auto =
  hw), resolved at first hashlib use from Homebrew/system libcrypto paths,
  with the ctx-free `EVP_Digest` one-shot (the exact terminal CPython's
  _hashlib single-shot route reaches). This is the "dlopen APX_LIBCRYPTO_PATH
  path" the brief names — it lives here, not in crypto_backend.rs.
- Dispatch order in `builtins_modules.rs` (hex_digest_of AND digest_bytes_of):
  evp_backend::oneshot FIRST -> crypto_backend (only with --features
  crypto-ffi) -> pure-Rust fallback. The fused `hashlib.sha256(x).digest()`
  arm in interp.rs (arm 3) feeds these same terminals zero-copy with a
  single enter/exit guard frame.
- Runtime proof (default build, no features): `APX_HASH_BACKEND_DIAG=1` →
  `[HASH-BACKEND] mode=hw active=hw
  path=/opt/homebrew/opt/openssl@3/lib/libcrypto.3.dylib` — the default
  build ALREADY rides the same libcrypto kernel class CPython 3.14 uses.

## 2. Measured backend matrix (P05 probe, best-of-N, GB/s)

Harness rows (tests/bench/primitive/run_bench.py --only P05, quiet window,
loadavg 3.6-4.2):

| build mode            | backend active        | sha256 48KiB | sha256 1MiB | md5 48KiB | md5 1MiB |
|-----------------------|-----------------------|--------------|-------------|-----------|----------|
| CPython 3.14.7        | _hashlib/libcrypto@3  | 2.515        | 2.554       | 0.735     | 0.730    |
| DEFAULT (no features) | evp hw (libcrypto@3)  | 2.300 (0.91x)| 2.515 (0.98x)| 0.721 (0.98x)| 0.730 (1.00x)|
| --features crypto-ffi | evp hw FIRST (same)   | 2.295 (0.92x)| 2.497 (0.99x)| 0.701 (0.96x)| 0.730 (0.97x)|

Committed bench_report.json on origin/main (2026-12-21 run): sha256 0.98x
(48KiB) / 1.05x (1MiB) — parity already PASSED before this leaf; the
0.67-0.91x baseline in the brief was pre-gh#365-W8.

Fixed-cost decomposition (micro-probe, best-of-300, 3 rounds, both builds
identical within noise):
- 0-byte one-shot chain: ours 1.71us vs CPython 0.37us → ~1.34us fixed
  interpreter-side dispatch/mint cost (NOT backend: APX_HASH_BACKEND=rust
  forced shows 2.08us vs hw 2.33us — the backend adds only ~0.25us).
- 4KiB: 3.21us vs 1.92us (same fixed cost, now the whole gap).
- 48KiB: 19.9us vs 19.0us → the 0.91-0.92x row is exactly the fixed cost
  amortized over one ~19us call.
- 1MiB: 390us vs 389us → kernel parity (2.687 vs 2.696 GB/s steady-state;
  both rides are the same ARMv8 crypto-ext kernel in libcrypto@3).

## 3. Why crypto-ffi is not default — landing recommendation: KEEP IT NON-DEFAULT (tradeoff stated)

Cargo.toml + evp_backend.rs header name the reasons:
1. Wasm constraint (master.md, binding): system libraries cannot exist in a
   WasmGC sandbox — system-lib backends must be native-only and opt-in.
   crypto-ffi activates the optional openssl crate dep; flipping it on by
   default would break the wasm32 build story and pull a new graph node into
   every default build.
2. The runtime-dlopen evp_backend (default auto) ALREADY gives every default
   native build the same kernel class without any build-time link — the
   binary keeps its "links only libSystem" shipping posture.
3. Measured verdict: crypto-ffi adds NOTHING on macOS (evp wins the dispatch
   race by matching first) and its CommonCrypto CC_SHA256 kernel is the
   older/slower class vs OpenSSL's ARMv8 crypto-ext path anyway; on
   non-macOS native hosts it is the only system-backend route and stays
   available behind the flag.
   → No default flip. Verified-negative; the wiring exists as designed.

## 4. Seam check (brief's step 3) — no fix needed, seam already closed by gh #365 W8

The named seam candidates: (a) stubbed resolve() — does not exist; evp
resolve() is a real dlopen+dlsym+health-gated resolver, active=hw at runtime
on this host. (b) fixed ~3.4us native-path dispatch cost (#365) — now
measured at ~1.34us (the ctx-free EVP_Digest one-shot removed the ~1.8us
ctx lifecycle; the residual is the interpreter's Value/Gc mint + call floor,
the same class documented for P01/P06, NOT crypto-reachable). No seam fix
lands; the byte-exactness pins all pass (below).

## 5. Gates (BOTH build modes measured)

- cargo fmt --all --check: CLEAN.
- gh365_hash_backend_equivalence (12 tests incl. selection pins) +
  fused_hashlib_differential (17 tests): GREEN default AND
  --features ap-run/crypto-ffi.
- crypto_backend lib unit tests (3, incl. cross-backend differential +
  FIPS/RFC vectors + fixed-table hex): GREEN both modes.
- classx5_hashlib_hasher_methods (fix_pass_differential): GREEN (after
  building the missing ap-run-eval debug helper — setup-only failure,
  not a regression).
- ap-conform stdlib s049_hashlib_hashers + tb002_hashlib_hash_type_name:
  PASS on BOTH binaries, --tier 0.
- ap-conform stdlib corpus spot (55 cases: 49 pass) + values (53: 52 pass):
  7 failures, ALL pre-existing on the untouched origin/main tree, all
  non-crypto (s016 abc-isinstance, s020 inspect, s023 ast, s025 dataclasses,
  s047 importlib, tb001 traceback, V071 str-subclass) — out of leaf scope.
- sha256/md5/sha1 hex byte-exact vs CPython via the differential suites
  (0..=192 + 48KiB + 1MiB sweep + known vectors) in both modes.

## 6. Deliverable

Verified-negative + landing recommendation. NO source changes, NO new
unsafe, no commit of code; this report + the doc-row disposition update are
the artifacts. Final sha256 ratio vs CPython: 0.91-0.92x @48KiB
(fixed ~1.34us interpreter dispatch floor), 0.98-0.99x @1MiB (kernel
parity) — same numbers default and crypto-ffi.
