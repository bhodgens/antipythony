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

## x86-64 SHA-NI kernels (this wave, NEEDS-OTHER-HOST)

New files (this commit wave):

- `crates/ap-run/src/sha256_x86_kernel.rs`: SHA-NI (Intel SHA Extensions)
  compress kernel for sha256 — faithful port of the sha2 crate 0.10.9 x86
  backend (`sha256rnds2/msg1/msg2`, `target_feature(enable="sha,sse2,ssse3,sse4.1")`,
  K32X4 quad table), attributed per the donor convention (sha2 is
  MIT OR Apache-2.0 and already in THIRD_PARTY_NOTICES — no new dep, no
  notices drift; `xtask notices --check` OK).
- `crates/ap-run/src/sha1_x86_kernel.rs`: the sha1 twin — port of the
  sha1 crate 0.10.7 x86 backend (`sha1rnds4/nexte/msg1/msg2`), same
  license situation (already-vendored crate; no new dep).
- `lib.rs`: both registered under `#[cfg(target_arch = "x86_64")]` ONLY —
  aarch64 and wasm32 never compile a line of them, so this host's builds
  and gates are structurally unaffected (verified: zero clippy/test-suite
  delta from the two files on this host).

Dispatch/verification contract (mirrors sha1_kernel.rs):

- runtime gate: `is_x86_feature_detected!("sha"|"ssse3"|"sse4.1")`
  (CPUID leaf 7 EBX bit 29 — the same probe the upstream backends use).
- in-module tests: FIPS 180-4/180-1 vectors + a 0..=192/48KiB/1MiB
  differential sweep vs the sha2/sha1 crates — on an x86_64 host the
  reference crates compile the identical SHA-NI dispatch, so the sweep
  pins the kernels exactly where production would run them. Tests
  self-skip on a CPU without SHA-NI so cross-compiled artifacts stay
  green.
- NEEDS-OTHER-HOST rows: execution + GB/s measurement of both kernels
  (first x86_64 host to run the ap-run suite closes the row); wiring
  into an x86-64 crypto_backend arm (the current backend arms are
  macOS-CommonCrypto / OpenSSL / pure-Rust, all of which already reach
  HW on x86_64 through their own paths — the kernels are the runtime's
  OWN dispatch layer, ready for a fused-one-shot x86 arm if the OpenSSL
  arm ever measures behind). Until then the x86-64 hashlib surface is
  ALREADY HW: sha1/sha256 via the crates' SHA-NI (default builds) and
  via OpenSSL SHA-NI (crypto-ffi builds).

## crc32 audit (documentation row — NO WORK, already hardware)

`zlib.crc32`/`binascii.crc32` route through `crc32fast` 1.5.3
(`builtins_modules.rs`, pp2-crc wiring): its `specialized/aarch64`
backend executes the FEAT_CRC32 instructions (`crc32cx`/`crc32cw`)
selected at runtime by `is_aarch64_feature_detected!("crc")` — verified
in the vendored registry source. Byte-exactness is pinned by
`tests/bench/primitive/fix_crc.py` (58 cases, 0 mismatches on this
branch's binary — re-verified this wave). `zlib.adler32` rides
simd-adler32's NEON vector path (adjacent, also HW). The gzip-trailer
scalar `crc32_walk` in the one-shot decompress arm processes only the
trailing 8 bytes of already-inflated data — not a throughput row. The
Linux-aarch64 gate is getauxval-based inside crc32fast itself (no work
owed). Verdict: crc32 is fully hardware-served on every path; nothing to
change.

## FEAT_AES surface probe (NO-WORK verdict)

Probed both interpreters byte-identically (CPython 3.14.7 vs this
branch's binary; probe script preserved in the session record — stdout
diff = empty):

- hashlib: `algorithms_available` on CPython 3.14.7 contains NO AES-named
  digest; `hashlib.new("aes")` raises ValueError on both. AES is a block
  CIPHER — CPython exposes it only through third-party packages
  (cryptography/PyCryptodome) and the TLS plumbing of `ssl`, never as a
  stdlib primitive surface.
- ssl: our surface is the v0 deviation shim (vendored_stdlib/ssl.py —
  constant surfaces only, `get_ciphers` absent, no TLS performed), so no
  OpenSSL AES cipher materializes on our side either (CPython's
  `SSLContext.get_ciphers()` lists 14 AES suites; ours is a deviation
  shim by design — recorded, not a gh #197 gap).
- hmac/secrets/random/zlib/binascii: digest- or MT19937/NEON-based, no
  AES (the vendored hmac bytes.ljust shim gap hit during probing is
  unrelated to AES — out of scope here).
- FEAT_SHA3/SHA512 (the other aarch64 crypto extensions): sha3_*/shake_*
  ride RustCrypto sha3 (no ARMv8 CE backend exists in any RustCrypto
  crate — both sides software, parity class, recorded NO-WIN in the
  earlier audit); sha512's sha2-crate backend is soft-asm-x86-only, and
  hashlib.sha512 parity stands (same wrapper-tax class as md5).

Verdict: there is NO AES-based primitive in the stdlib surface this
runtime implements, so the owner's "hardware instructions everywhere
possible" policy has nothing to act on — FEAT_AES acceleration would
only become relevant if a cipher surface (e.g. `ssl` TLS or a
`cryptography` shim) is ever added (filed as the trigger condition).

## NEEDS-OTHER-HOST rows (implemented, not measurable on this host)

- OpenSSL arm (non-macOS crypto-ffi) sha1/sha256/md5: implement-side only.
- x86-64 SHA-NI kernels (sha256_x86_kernel / sha1_x86_kernel, this
  wave): implemented + test-gated, execution/GB/s measurement waits for
  an x86_64 host (see the x86 section above).
- x86-64 default + crypto-ffi builds already inherit SHA-NI through the
  sha2/sha1 crates and OpenSSL respectively — the hashlib surface is HW
  there regardless of the kernel wiring.
- Linux aarch64 FEAT_SHA1/FEAT_CRC gate: crc32fast uses getauxval already;
  sha1 kernel needs a getauxval HWCAP_SHA1 arm before it can serve there.

## Commits

Commits: 46edcd07 (FEAT_SHA1 kernel + routing), 5ce1f11f (report commit),
27c2c8a3 (target-gate the sha1-asm dep for wasm safety), then this wave's
x86-64 SHA-NI kernel commit (sha256_x86_kernel.rs + sha1_x86_kernel.rs,
cfg(x86_64)-gated, NEEDS-OTHER-HOST) + this report commit. The sha256/md5/
crc32/FEAT_AES rows are audit-NO-WORK — documented here rather than in code
commits.
