//! sha256_lookahead.rs — gh #357/365 F1 (W5): next-block schedule-lookahead
//! SHA-256 compress kernel for aarch64 (FEAT_SHA256 runtime-gated).
//!
//! WHY: both sides of the P05 sha256 row run the same ARMv8 SHA-2 extension
//! instructions (gh #365 §1), and the single-stream SHA256H chain is strictly
//! serial — a genuine 2-way interleave of two blocks of ONE message is
//! impossible (verified against sha2 0.11.3's aarch64_sha2 backend: same
//! 1-stream shape, bench-identical to 0.10.9's polyfill loop). The residual
//! gap to OpenSSL's kernel is the message-SCHEDULE latency inside the loop:
//! the sha2 0.10/0.11 block loop issues block N+1's loads/SU quads only
//! AFTER block N's serial H chain drains, and 0.10.9's `asm!` polyfills fence
//! the scheduler out of crossing that boundary at all.
//!
//! The fix is the lookahead shape from the gh #365 kernel sweep
//! (/Users/caimlas/git/w5-kernelbench, 5-variant differential-benched,
//! best-of-3 stable rank on this M2 Ultra): block N's H-chain quads are
//! interleaved with block N+1's schedule generation (loads + rev32 issued up
//! front, one SHA256SU0/SU1 quad produced before every tail H quad), so
//! block N+1 starts with its full W window staged and the H chain is the
//! only critical path. Measured 94.4 cyc/64B-block vs 97.4 (shipped
//! sha2-asm path) / 90.9 (CPython openssl control) — closes ~half the S1
//! wall.
//!
//! SAFETY CONTRACT: every entry point is `unsafe` and requires a verified
//! FEAT_SHA256 runtime check (`sha256_lookahead_available()`, backed by
//! `std::arch::is_aarch64_feature_detected!("sha2")` — stable, no libc).
//! The pure-Rust sha2-crate fallback lives in the CALLERS (builtins_modules'
//! hex_digest_of / hasher_state's Sha2 crate variants), which never touch
//! this module when the gate is off or the arch is not aarch64.
//!
//! Byte-exactness: standard FIPS 180-4 SHA-256; pinned by the in-module
//! differential sweep vs sha2::Sha256 (lengths 0..=192 + block boundaries +
//! 48KiB/1MiB), the FIPS vectors, and the repo-wide hashlib gates
//! (gh208 / s049 / fix_sha_zlib vs CPython 3.14).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! (kernel shape is a restructuring of the sha2 crate's aarch64 backend,
//! RustCrypto, MIT OR Apache-2.0 — see THIRD_PARTY_NOTICES "sha2 v0.10.9".)

#![allow(clippy::missing_safety_doc)]

#[cfg(target_arch = "aarch64")]
pub(crate) mod aarch64 {
    use core::arch::aarch64::*;

    type V = uint32x4_t;

    /// Runtime FEAT_SHA256 gate (once per process; the detect macro caches).
    pub fn sha256_lookahead_available() -> bool {
        static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *AVAILABLE.get_or_init(|| std::arch::is_aarch64_feature_detected!("sha2"))
    }

    pub(super) const K32: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    #[inline(always)]
    unsafe fn rk(i: usize) -> V {
        // SAFETY: i < 60 always (call sites step t over 0..64 by 4); K32 is
        // 64 entries, so the 16-byte load stays in bounds.
        unsafe { vld1q_u32(K32[i..].as_ptr()) }
    }

    #[inline(always)]
    unsafe fn load_block(block: &[u8; 64]) -> [V; 4] {
        // SAFETY: block is exactly 64 bytes by type; the four 16-byte loads
        // stay in bounds.
        unsafe {
            [
                vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr()))),
                vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr().add(16)))),
                vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr().add(32)))),
                vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr().add(48)))),
            ]
        }
    }

    /// One H quad = rounds [t, t+4) of the SHA256H/H2 serial chain.
    #[inline(always)]
    unsafe fn hquad(abcd: &mut V, efgh: &mut V, w: V, t: usize) {
        let tmp = vaddq_u32(w, rk(t));
        let prev = *abcd;
        // SAFETY: caller has the sha2 target feature enabled (the whole
        // module body runs under #[target_feature(enable = "sha2")]).
        unsafe {
            *abcd = vsha256hq_u32(prev, *efgh, tmp);
            *efgh = vsha256h2q_u32(*efgh, prev, tmp);
        }
    }

    /// Advance the rolling W window by one quad and return the new quad.
    /// Exactly the sha2 dependency order: su1(su0(w0,w1), w2, w3).
    #[inline(always)]
    unsafe fn su_step(s: &mut [V; 4]) -> V {
        unsafe {
            let a = vsha256su1q_u32(vsha256su0q_u32(s[0], s[1]), s[2], s[3]);
            s[0] = s[1];
            s[1] = s[2];
            s[2] = s[3];
            s[3] = a;
            a
        }
    }

    /// Fully expand one block's schedule into a 16-quad array.
    #[inline(always)]
    unsafe fn sched_into(block: &[u8; 64], w: &mut [V; 16]) {
        let mut s = load_block(block);
        w[0] = s[0];
        w[1] = s[1];
        w[2] = s[2];
        w[3] = s[3];
        for k in 0..12 {
            w[4 + k] = su_step(&mut s);
        }
    }

    /// Pure H chain over a pre-computed schedule.
    #[inline(always)]
    unsafe fn h_chain(abcd: &mut V, efgh: &mut V, w: &[V; 16]) {
        for k in 0..16 {
            hquad(abcd, efgh, w[k], k * 4);
        }
    }

    /// Block N's H chain (from staged schedule `wa`) with block N+1's
    /// schedule generation interleaved: the next block's W0..W3 loads are
    /// issued up front and one SU quad is produced before every H quad of
    /// the tail, so N+1's schedule is fully staged in `wb` when N's serial
    /// chain completes.
    #[inline(always)]
    unsafe fn h_with_lookahead_sched(
        abcd: &mut V,
        efgh: &mut V,
        wa: &[V; 16],
        next: &[u8; 64],
        wb: &mut [V; 16],
    ) {
        let mut s = load_block(next);
        wb[0] = s[0];
        wb[1] = s[1];
        wb[2] = s[2];
        wb[3] = s[3];
        hquad(abcd, efgh, wa[0], 0);
        hquad(abcd, efgh, wa[1], 4);
        hquad(abcd, efgh, wa[2], 8);
        hquad(abcd, efgh, wa[3], 12);
        hquad(abcd, efgh, wa[4], 16);
        wb[4] = su_step(&mut s);
        hquad(abcd, efgh, wa[5], 20);
        wb[5] = su_step(&mut s);
        hquad(abcd, efgh, wa[6], 24);
        wb[6] = su_step(&mut s);
        hquad(abcd, efgh, wa[7], 28);
        wb[7] = su_step(&mut s);
        hquad(abcd, efgh, wa[8], 32);
        wb[8] = su_step(&mut s);
        hquad(abcd, efgh, wa[9], 36);
        wb[9] = su_step(&mut s);
        hquad(abcd, efgh, wa[10], 40);
        wb[10] = su_step(&mut s);
        hquad(abcd, efgh, wa[11], 44);
        wb[11] = su_step(&mut s);
        hquad(abcd, efgh, wa[12], 48);
        wb[12] = su_step(&mut s);
        hquad(abcd, efgh, wa[13], 52);
        wb[13] = su_step(&mut s);
        hquad(abcd, efgh, wa[14], 56);
        wb[14] = su_step(&mut s);
        hquad(abcd, efgh, wa[15], 60);
        wb[15] = su_step(&mut s);
    }

    /// Lookahead compress over `blocks` (64-byte each).
    ///
    /// # Safety
    /// Requires a verified FEAT_SHA256 runtime check by the caller.
    #[target_feature(enable = "sha2")]
    pub unsafe fn compress(state: &mut [u32; 8], blocks: &[[u8; 64]]) {
        let n = blocks.len();
        if n == 0 {
            return;
        }
        let mut abcd = unsafe { vld1q_u32(state.as_ptr()) };
        let mut efgh = unsafe { vld1q_u32(state.as_ptr().add(4)) };

        let zero = unsafe { vdupq_n_u32(0) };
        let mut wa = [zero; 16];
        let mut wb = [zero; 16];
        unsafe { sched_into(&blocks[0], &mut wa) };

        for i in 0..n - 1 {
            let abcd_orig = abcd;
            let efgh_orig = efgh;
            unsafe { h_with_lookahead_sched(&mut abcd, &mut efgh, &wa, &blocks[i + 1], &mut wb) };
            abcd = unsafe { vaddq_u32(abcd, abcd_orig) };
            efgh = unsafe { vaddq_u32(efgh, efgh_orig) };
            wa = wb;
        }

        let abcd_orig = abcd;
        let efgh_orig = efgh;
        unsafe { h_chain(&mut abcd, &mut efgh, &wa) };
        abcd = unsafe { vaddq_u32(abcd, abcd_orig) };
        efgh = unsafe { vaddq_u32(efgh, efgh_orig) };

        unsafe {
            vst1q_u32(state.as_mut_ptr(), abcd);
            vst1q_u32(state.as_mut_ptr().add(4), efgh);
        }
    }

    /// One-shot SHA-256 through the lookahead kernel. Caller must have
    /// checked `sha256_lookahead_available()`.
    ///
    /// # Safety
    /// Requires a verified FEAT_SHA256 runtime check.
    pub unsafe fn sha256_oneshot(data: &[u8]) -> [u8; 32] {
        let n = data.len();
        let mut state: [u32; 8] = [
            0x6a09e667,
            0xbb67_ae85,
            0x3c6e_f372,
            0xa54f_f53a,
            0x510e_527f,
            0x9b05_688c,
            0x1f83_d9ab,
            0x5be0_cd19,
        ];
        let nblocks = n / 64;
        let base = data.as_ptr();
        if nblocks > 0 {
            // SAFETY: [u8; 64] has align 1; head spans exactly nblocks*64
            // in-bounds bytes of `data` (same cast the child bench crate
            // used, pattern-repeated in sha256_kernel.rs).
            let blocks: &[[u8; 64]] =
                unsafe { std::slice::from_raw_parts(base as *const [u8; 64], nblocks) };
            unsafe { compress(&mut state, blocks) };
        }
        // FIPS 180-4 padding: 0x80, zeros, 64-bit BE bit length.
        let remn = n % 64;
        let mut tail = [0u8; 128];
        tail[..remn].copy_from_slice(&data[nblocks * 64..]);
        tail[remn] = 0x80;
        let bitlen = (n as u64) * 8;
        let padded_len = if remn + 9 <= 64 { 64 } else { 128 };
        tail[padded_len - 8..padded_len].copy_from_slice(&bitlen.to_be_bytes());
        let mut off = 0;
        while off < padded_len {
            let mut b = [0u8; 64];
            b.copy_from_slice(&tail[off..off + 64]);
            unsafe { compress(&mut state, std::slice::from_ref(&b)) };
            off += 64;
        }
        let mut out = [0u8; 32];
        for (i, w) in state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn rust_sha(data: &[u8]) -> [u8; 32] {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(data);
            h.finalize().into()
        }

        fn hex(b: &[u8]) -> String {
            b.iter().map(|x| format!("{x:02x}")).collect()
        }

        #[test]
        fn fips_vectors() {
            assert!(sha256_lookahead_available());
            assert_eq!(
                hex(&unsafe { sha256_oneshot(b"abc") }),
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            );
            assert_eq!(
                hex(&unsafe { sha256_oneshot(b"") }),
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
            );
            assert_eq!(
                hex(&unsafe { sha256_oneshot(&vec![b'a'; 1_000_000]) }),
                "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
            );
        }

        #[test]
        fn differential_sweep() {
            assert!(sha256_lookahead_available());
            let mut sizes: Vec<usize> = (0usize..=192).collect();
            sizes.extend_from_slice(&[49152, 1048576]);
            let blob: Vec<u8> = (0..1048576usize).map(|i| (i % 251) as u8).collect();
            for n in sizes {
                let data = &blob[..n];
                assert_eq!(unsafe { sha256_oneshot(data) }, rust_sha(data), "n={n}");
            }
        }
    }
}

#[cfg(target_arch = "aarch64")]
pub(crate) use aarch64::sha256_lookahead_available;

/// Public one-shot entry: Some(bytes) when the lookahead kernel is live on
/// this host, None otherwise (caller falls back to the sha2 crate path).
#[cfg(target_arch = "aarch64")]
pub fn sha256_oneshot_fast(data: &[u8]) -> Option<[u8; 32]> {
    if aarch64::sha256_lookahead_available() {
        // SAFETY: FEAT_SHA256 verified by the runtime gate above.
        Some(unsafe { aarch64::sha256_oneshot(data) })
    } else {
        None
    }
}

/// Non-aarch64 (wasm32/x86-64 hash lanes): never live — callers keep the
/// pure-Rust sha2/md-5 route.
#[cfg(not(target_arch = "aarch64"))]
pub fn sha256_oneshot_fast(_data: &[u8]) -> Option<[u8; 32]> {
    None
}
