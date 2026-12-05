# Leaf: NEON multi-buffer MD5 kernel for hashlib.md5 (P05 rows)

Owner policy (gh #191 ruling 2026-12-04, item 4): use hardware instructions
wherever available. MD5 has NO ARM hardware instruction (FEAT list covers
SHA1/SHA256/SHA512 only), so the path to >1.0x is a hand-written NEON
multi-buffer kernel: MD5 over 4 independent messages in parallel using
4-lane NEON integer ops (the classic multi-buffer technique used by
maSSL/dropbear/intel's multi-buffer lib for SHA - same shape applies to
MD5's simpler round function).

## Scope

1. Write a 4-lane NEON MD5 kernel in `std::arch::aarch64` behind
   `#[cfg(target_arch = "aarch64")]` in `crates/ap-run/src/crypto_backend.rs`:
   the 64 MD5 rounds are add-xor-rotate over 4 state words - each round is
   one `vaddq_u32` + `vqtbl1q_u8` (shift-table) + `vbslq_u32` (F/G/H/I
   functions select) op chain, all 4 messages in parallel across the lanes.
2. Multi-buffer only pays when hashing 4+ independent messages. The
   hashlib surface hashes ONE message per call - so the kernel applies
   only when the row shape allows splitting one large message into
   independent chunks, which MD5 does NOT allow (chained).
   THEREFORE: the honest scope is a single-message NEON kernel where the
   64-round loop is vectorized per-message over its 4 state words
   (a,b,c,d each in one u32x4 lane position) + the message schedule as a
   64-entry rotated table. Realistic gain over scalar: 1.5-2.5x from
   ILP (the scalar chain is serially dependent; NEON removes the
   register-pressure stalls, not the dependency chain).
   If the math shows the dependency chain is unbreakable and the gain
   is <10%, report NO-WIN honestly.
3. x86-64: same kernel via SSE `_mm_...` intrinsics behind
   `#[cfg(target_arch = "x86_64")]`, or leave scalar and document.
4. Wire into `crypto-ffi` feature path alongside CC_MD5/OpenSSL (kernel
   preferred when available).
5. Byte-exactness: RFC 1321 test vectors + fix_sha_zlib + crypto_backend
   unit suite in all modes.
6. Bench: hashlib.md5 48KiB + 1MiB rows, 3-run medians vs the current
   binding (0.908x/0.953x baseline).

## Known facts

- Current md5 rows: 48KiB = 0.908x CPython, 1MiB = 0.953x (post
  crypto-ffi binding a1e71b27 + wrapper round 8d337e99). The binding is
  already at OpenSSL class; the question is whether a tuned kernel beats
  the C library.
- MD5's round function: F(b,c,d) = (b&c)|(~b&d) etc. - the vbslq select
  maps directly to NEON. 64 rounds x 4 ops each = the whole schedule is
  NEON-expressible.

## Gates

- crypto_backend unit suite (all vectors, all modes), fix_sha_zlib
  byte-exact, fused_hashlib_differential 17/0.
- 3-run GB/s medians at 48KiB + 1MiB, load <10.
- Commit pathspec-explicit; [unsafe-ok] tag for intrinsics blocks.
- NO-WIN is a valid landing: if the NEON kernel cannot beat the CC_MD5
  binding, keep the binding, report the measured numbers.
