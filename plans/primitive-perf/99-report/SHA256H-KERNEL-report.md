# Report — SHA256H NEON kernel for hashlib.sha256 (leaf SHA256H-KERNEL)

Branch `perf-sha256h`, commit **38e08a49** on base 2db2fd4e.
Worktree `/Users/caimlas/git/.wt/perf-sha256h`, fresh `target-sha256h/`
CARGO_TARGET_DIR. Build: `cargo build --release -p ap-cli -p ap-run
--features ap-run/crypto-ffi`, CARGO_BUILD_JOBS=4, one heavy lane.

## Verdict: NO-WIN — CommonCrypto binding stays the default

The kernel is byte-exact and lands clean, but it cannot beat CC_SHA256
at the P05 sizes on this host (FEAT_SHA256=1, sysctl-confirmed):

| row (3-run GB/s medians, load < 10) | CPython | CC binding (default) | NEON kernel (AP_SHA256_KERNEL=1) | kern/CC |
|---|---|---|---|---|
| hashlib.sha256 48KiB | 2.542 | 2.264 | 2.129 | **0.94x** |
| hashlib.sha256 1MiB | 2.631 | 2.682 | 2.384 | **0.89x** |

Standalone kernel microbench (best-of-5, 3 independent runs, direct
`CC_SHA256` one-shot as the opponent): kernel 2.24-2.42 GB/s vs CC
2.49-2.70 -> 0.88-0.90x at BOTH 48KiB and 1MiB. The binding path is
already thin (raw CC one-shot 20.3µs ≈ our full chain 20.0µs at 48KiB),
so no call-layer saving can offset the raw compress deficit.

Kernel-shape exploration (all byte-exact, all within noise of each
other, all ~0.89x):
- Bitcoin-core arm-shani bracketing (SU0/SU1 around HQ/H2)
- gostsum order (SU0+SU1 before the rounds)
- `pldl1strm` software prefetch 8 blocks ahead
Disassembly confirmed the real SHA256H/H2/SU0/SU1 instructions are
emitted (80 HQ / 80 H2 / 58 SU0 / 60 SU1 across the inlined copies).
Apple's hand-scheduled CommonCrypto compress holds a ~10% steady-state
SHA-pipeline edge that no intrinsic sequence reached; a single-stream
SHA256H kernel cannot beat the binding on this silicon. (Multi-buffer
4-way interleaving is a NEON-software technique, not available via the
FEAT_SHA256 unit, and out of this leaf's scope.)

## What landed (38e08a49)

- `crates/ap-run/src/sha256_kernel.rs` (new): FEAT_SHA256 compress
  kernel + one-shot `sha256_digest_neon` (Rust-side FIPS padding),
  runtime check via `sysctlbyname hw.optional.arm.FEAT_SHA256`, module
  doc carries the measurement record. Unit tests: FIPS 180-4 vectors +
  0..192/48KiB/1MiB differential vs pure-Rust sha2 — green.
- `crates/ap-run/src/crypto_backend.rs`: macOS crypto-ffi arm dispatches
  sha256 through the kernel ONLY when `AP_SHA256_KERNEL=1` and the CPU
  has FEAT_SHA256 (OnceLock-cached); default path untouched.
- `crates/ap-run/src/lib.rs`: module registration (crypto-ffi + macos
  gated).

## Gates (all green, first-hand)

- crypto_backend unit suite: 3/3 (crypto-ffi release build).
- sha256_kernel unit tests: 2/2 (FIPS + differential sweep).
- Full ap-run release suite, crypto-ffi build: **677 passed / 0 failed**
  (debug helper bins built into target-sha256h/debug per the documented
  gh #71 setup; one stale release antipythony rebuild en route).
- fix_sha_zlib 818-line differential vs CPython 3.14.7: binding mode and
  kernel mode each show ONLY the 26 documented pre-existing zlib
  error-text divergences (CORRUPT rows, zlib-rs message granularity);
  zero hash-row divergences; **binding-vs-kernel diff = 0 lines**.
- fused_hashlib_differential **17/0**; method_surface_differential
  **42/0** (the leaf's exact gate numbers).

## Notes for the tracker

- P05 sha256 rows stay: binding default at 0.89x/1.02x of CPython
  (backend-class gap, unchanged by this leaf).
- The kernel remains in-tree behind `AP_SHA256_KERNEL=1` as the leaf
  spec's "keep the kernel behind a flag" option — it is the measurement
  record and a base if a future multi-buffer lane wants the shape.
- md5 rows (0.67-0.75 GB/s, ~0.9x CPython) are the NEON-MD5-KERNEL
  leaf's territory, untouched here.
