# gh #197 — aarch64 hardware-instruction audit + sha1 HW landing (fix-197)

Date: 2026-12-06 · Host: Mac M2 Ultra (aarch64, FEAT_SHA256/SHA1/SHA512 + CRC32x
confirmed via sysctl). Branch `fix-197` off main `7152727b`. Build:
`cargo build --release -p ap-cli --bin antipythony --features ap-run/crypto-ffi`,
`CARGO_TARGET_DIR=$PWD/target-f197` (fresh), CARGO_BUILD_JOBS=4, one heavy lane.
Reference interpreter: `/opt/homebrew/bin/python3.14` (3.14.7) — every probe
names it by absolute path.

## Audit result per primitive (owner policy: HW instructions wherever available)

| primitive | aarch64 HW state BEFORE this branch | verdict |
|---|---|---|
| hashlib.sha256 | **already HW, two ways**: (a) default builds — `sha2` 0.10.9 with `asm-aarch64` (SHA256H/H2/SU0/SU1 intrinsics, runtime `hw.capabilities` FEAT check) — enabled since W5; (b) `crypto-ffi` builds — CommonCrypto `CC_SHA256` (Apple hand-scheduled FEAT_SHA1/SHA256 asm). Prior leaf SHA256H-KERNEL (38e08a49) measured the direct-intrinsic kernel at 0.88-0.93x of CC and kept CC default under the flag. | NO WORK — already on HW; the 0.89-0.99x-vs-CPython residual is CPython's thin one-shot C path vs our object chain (fused route already minimizes it), not the compress |
| hashlib.md5 | **no HW instruction exists** — aarch64 has no MD5 accelerator (FEAT_SHA3/SHA512 cover SHA-3/SHA-512 families only); `md-5` 0.10.6 `asm` is x86-only. Both sides run scalar. NEON-MD5 leaf (NEXT-NEON-MD5.md) already proved the honest NO-WIN: single-message MD5 sits at the serial-dependency silicon floor (~0.65-0.7 GB/s); packed-NEON is 3x SLOWER, 4-way multi-buffer is structurally inapplicable to one message. CC_MD5 (crypto-ffi) already sits AT the floor. | NO WORK — no HW path exists to take; prior NO-WIN record stands |
| zlib/bz2/lzma crc32 | **already HW by default**: `crc32fast` 1.5.3 `specialized/aarch64` uses `crc32cx/crc32cw` (FEAT_CRC32) selected by `is_aarch64_feature_detected!("crc")`; verified in the vendored registry source. Wired in builtins_modules (`pp2-crc`), `fix_crc.py` gate 58/58 byte-exact. | NO WORK — audit-only, already hardware |
| zlib.adler32 (adjacent) | simd-adler32 NEON — already vector HW | NO WORK |
| hashlib.sha1 | **REAL MISS — FIXED HERE.** `sha1` 0.10.7 compiles the SOFT compress on aarch64: its `asm` feature is an EMPTY stub (unlike sha2's `asm-aarch64`, no aarch64 backend ever shipped in sha1 0.10.x; its x86_64 arm DOES use SHA-NI). Every aarch64 build ran scalar SHA-1 while the silicon has FEAT_SHA1. | LANDED — see below |

## What landed (the sha1 FEAT_SHA1 kernel)

- `crates/ap-run/src/sha1_kernel.rs` (new): FEAT_SHA1 dispatch for the SHA-1
  compress via `sha1-asm` 0.5.3 (RustCrypto asm-hashes, **MIT** — new dep,
  THIRD_PARTY_NOTICES regenerated via `xtask notices`, gate OK). Runtime
  check: `sysctlbyname hw.optional.arm.FEAT_SHA1` (macOS arm only; Linux
  aarch64 would need a getauxval HWCAP_SHA1 arm — filed NEEDS-OTHER-HOST).
  Unit tests: FIPS 180-1 vectors (incl. 1M×'a') + differential sweep vs the
  sha1 crate (0..=192 + 48KiB + 1MiB).
- `crypto_backend.rs`: new `sha1_bytes/sha1_digest/sha1_hex/sha1_hex_fixed`
  with three arms — macOS crypto-ffi: FEAT_SHA1 kernel (OnceLock-cached
  sysctl gate) with CC_SHA1 as the non-FEAT fallback; non-macOS crypto-ffi:
  system OpenSSL (its aarch64 build uses FEAT_SHA1 asm; x86_64 SHA-NI) —
  NEEDS-OTHER-HOST, not measurable here; default/no-ffi: sha1 crate
  (unchanged; x86_64 stays SHA-NI via the crate).
- `builtins_modules.rs`: hashlib sha1 routes through the backend in
  `hex_digest_of` + `digest_bytes_of`; sha1 added to `fused_hex_digest_fixed`
  (40-hex table encode); `interp.rs` fused-chain ctor gate now matches
  `attr == "sha1"` (path-proven via APX_FUSED_HASHLIB=1: `[FUSED-HASHLIB]
  ctor sha1` fires).
- crypto_backend unit suite extended: sha1 rides the length-sweep +
  FIPS 180-1 known vectors on every build/backend.

## Measured (P05-shape probes, alternating legs, quiet-ish window load 2.5-5.5)

sha1 standalone compress (best-of-5, 3 runs, thin-LTO microbench):

| kernel | GB/s (48KiB) | GB/s (1MiB) |
|---|---|---|
| sha1 crate SOFT (old path) | 1.05 | 1.05-1.07 |
| sha1-asm FEAT_SHA1 | 2.35 | 2.29-2.36 |
| CC_SHA1 (CommonCrypto) | 2.63 | 2.61-2.66 |

hashlib.sha1 one-shot chain, in-binary (`hashlib.sha1(data).digest()`):

| row | CPython 3.14.7 | before | after | vs CPython |
|---|---|---|---|---|
| 48KiB | 2.50-2.61 GB/s | 0.40-0.93 (cold) / ~0.9 warm | 1.86-1.95 | ~0.75x |
| 1MiB | 2.56-2.67 GB/s | 0.56-1.07 | 2.33-2.36 | ~0.88x |

sha1 compress itself went **~2.2x** (soft → FEAT_SHA1 asm); the remaining
gap to CPython is the object-chain wrapper tax (same residual class the
md5 rows carry), not the primitive.

P05 harness (frozen run_bench.py, final binary, crypto-ffi): sha256 0.94x /
0.99x, md5 0.91x / 0.94x — both unchanged from their backends' ceilings
(sha256 = CommonCrypto HW; md5 = serial floor). sha1 is not a P05 row in
the frozen harness (probes/p05_hash.py covers sha256+md5 only); the sha1
rows above come from a shape-identical side probe (/tmp harness run).

## Byte-exact proof

- `fix_sha_zlib.py` vs CPython 3.14.7 (sizes 0..64, 1KiB, 48KiB, 1MiB; 68
  hashlib lines incl. every sha1 digest): **zero hashlib divergences**; the
  only diffs are the 25 documented pre-existing zlib-rs CORRUPT message-text
  rows (unchanged from the pre-branch baseline diff of the same file).
- `fix_crc.py` (crc32/adler32/chains/seed semantics): **58 cases, 0
  mismatches** on the final binary.
- crypto_backend unit suite: 3/3 (incl. sha1 sweep vs the sha1 crate);
  sha1_kernel 2/2 (FIPS + sweep); fused_hashlib_differential 17/17;
  full `cargo test -p ap-run --release --features ap-run/crypto-ffi`:
  **682 passed / 0 failed** (after building the debug `ap-run-eval` helper
  the fix_pass_differential setup requires).

## NEEDS-OTHER-HOST rows (implemented, not measurable on this host)

- OpenSSL arm (non-macOS crypto-ffi) sha1/sha256/md5: implement-side only.
- x86-64 SHA-NI: sha2 crate + sha1 crate already carry SHA-NI on x86_64
  (verified in registry source) — default + crypto-ffi builds inherit it;
  no new code needed, cannot be measured here.
- Linux aarch64 FEAT_SHA1/FEAT_CRC gate: crc32fast uses getauxval already;
  sha1 kernel needs a getauxval HWCAP_SHA1 arm before it can serve there.

## Commits

Commits: 46edcd07 (FEAT_SHA1 kernel + routing), 5ce1f11f (report commit),
27c2c8a3 (target-gate the sha1-asm dep for wasm safety). The sha256/md5/
crc32 rows are audit-NO-WORK — documented here rather than in code commits.
(The earlier sed edit before 5ce1f11f already substituted this line in the
committed report; this version records all three.)
