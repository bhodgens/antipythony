# Leaf: SHA256H NEON kernel for hashlib.sha256 (48KiB row, P05)

Owner policy (gh #191 ruling 2026-12-04, item 4): use hardware instructions
wherever available. This machine has FEAT_SHA256 (ARMv8.2 SHA256H/SHA256H2
instructions, sysctl-confirmed). CPython's OpenSSL backend uses the same
instructions on aarch64 - our current CommonCrypto binding runs at silicon
parity (raw CC one-shot 20.3µs ≈ our full chain 20.0µs vs CPython OpenSSL
19.3µs at 48KiB). The question this leaf answers: can a direct SHA256H NEON
kernel with fewer call layers beat the CommonCrypto binding?

## Scope

1. Write a SHA256H/SHA256H2 kernel in `std::arch::aarch64` intrinsics
   (`vsha256hq_u32`, `vsha256h2q_u32`, `vsha256su0q_u32`, `vsha256su1q_u32`)
   behind `#[cfg(target_arch = "aarch64")]` + runtime `FEAT_SHA256` check,
   in `crates/ap-run/src/crypto_backend.rs` (or a sibling module).
2. Wire into the `crypto-ffi` feature path for hashlib.sha256 (single-shot
   and hasher-object update/digest/copy surfaces). CommonCrypto stays the
   fallback if the kernel is unavailable.
3. Byte-exactness: FIPS 180-4 test vectors + the existing
   fix_sha_zlib differential + crypto_backend unit suite must stay green
   in both kernel and binding modes.
4. Bench: hashlib.sha256 48KiB row, 3-run medians vs the CommonCrypto
   binding (the row's current incumbent), load <10.
5. Honest verdict: report whether SHA256H beats CC_SHA256 at 48KiB/1MiB.
   If it does not, keep the binding, keep the kernel behind a flag or
   delete it, and file the measurement as the record.

## Known facts

- Single-stream SHA256 ceiling on this host: OpenSSL/CommonCrypto both
  ~2.5-2.6 GB/s. The SHA256H instructions dual-issue rounds (2 rounds per
  instruction pair) and skip the message-schedule scalar work (SU0/SU1
  intrinsics), so the kernel can exceed the C-library call+overhead path
  at small-to-medium sizes if the schedule is tight.
- The 48KiB row's deficit vs CPython is wrapper-call overhead + backend
  entry, not raw hash throughput (the p05-wrap2 leaf measured the raw
  CC one-shot at 20.3µs vs our full chain 20.0µs - both ≈ CPython 19.3µs).
- aarch64 SHA256H needs the message schedule in specific q-register
  groups: SU0/SU1 produce the schedule, HQ/H2 apply 4 rounds per pair.

## Gates

- fix_sha_zlib byte-exact (both modes), crypto_backend unit suite,
  fused_hashlib_differential 17/0, method_surface 42/0.
- 3-run GB/s medians at 48KiB + 1MiB, load <10.
- Commit pathspec-explicit; [unsafe-ok] tag for the intrinsics block.
