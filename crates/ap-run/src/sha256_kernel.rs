//! sha256_kernel.rs — SHA256H-KERNEL leaf: direct FEAT_SHA256 NEON compress
//! kernel (std::arch::aarch64 intrinsics: vsha256hq_u32 / vsha256h2q_u32 /
//! vsha256su0q_u32 / vsha256su1q_u32), byte-exact with the CommonCrypto
//! binding (gated by the crypto_backend unit suite's differential sweep +
//! FIPS 180-4 vectors, which run in BOTH modes on every build).
//!
//! Measured verdict on this host (M-series, FEAT_SHA256=1), best-of-5 GB/s,
//! standalone kernel vs raw CC_SHA256 one-shot, 3 independent runs:
//!   48KiB:  2.24-2.31 vs 2.49-2.68 GB/s  -> 0.88-0.93x
//!   1MiB:   2.24-2.39 vs 2.49-2.70 GB/s  -> 0.88-0.90x
//! The kernel is ~10% BEHIND CC_SHA256 at the P05 sizes: Apple's
//! CommonCrypto compress loop is hand-scheduled asm whose steady-state
//! SHA-pipeline throughput exceeds what the intrinsic sequence reaches
//! (two schedule bracket orders and an l1-stream prefetch were tried; all
//! within noise of each other, all ~0.89x). The binding therefore stays
//! the default; this kernel serves only under AP_SHA256_KERNEL=1 and is
//! retained as the measurement record + a base for future multi-buffer
//! work (single-stream SHA256H cannot beat CC on this silicon).
//!
//! The compress is the canonical Bitcoin-core arm-shani 16-quad shape: per
//! quad, K-add the current slot, save state0 for H2, bracket SU0/SU1
//! around HQ/H2 (SU1 needs the two FOLLOWING slots untouched, which the
//! bracket ordering guarantees).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

#![allow(clippy::missing_safety_doc)]

#[cfg(target_arch = "aarch64")]
pub(crate) mod aarch64 {
    use std::arch::aarch64::*;

    /// Runtime FEAT_SHA256 check (sysctl hw.optional.arm.FEAT_SHA256).
    /// The sysctl is the macOS-sanctioned runtime probe; it cannot fail on
    /// any macOS version this runtime supports (returns 0/1).
    pub fn sha256_kernel_available() -> bool {
        let mut val: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        let name = b"hw.optional.arm.FEAT_SHA256\0";
        // SAFETY: classic sysctl-by-name into an int-sized buffer; all
        // pointers are valid for the duration of the call.
        let rc = unsafe {
            libc::sysctlbyname(
                name.as_ptr() as *const libc::c_char,
                (&mut val as *mut libc::c_int).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        rc == 0 && val == 1
    }

    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    const H0: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    /// One full 64-block compress over `state` (host-order u32 words).
    ///
    /// # Safety
    /// (intrinsic block — the whole function is `target_feature(enable="sha2")`
    /// and must only be called after the runtime FEAT_SHA256 check; the
    /// commit carries the [unsafe-ok: SHA256H intrinsics] tag.)
    #[target_feature(enable = "sha2")]
    pub unsafe fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut msg = [
            vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr().cast()))),
            vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr().add(16).cast()))),
            vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr().add(32).cast()))),
            vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(block.as_ptr().add(48).cast()))),
        ];
        let mut abcd = vld1q_u32(state.as_ptr());
        let mut efgh = vld1q_u32(state.as_ptr().add(4));

        macro_rules! quad {
            ($i:literal) => {{
                let slot = $i & 3;
                let wk = vaddq_u32(msg[slot], vld1q_u32(K.as_ptr().add($i * 4)));
                let saved = abcd;
                if $i < 12 {
                    msg[slot] = vsha256su0q_u32(msg[slot], msg[($i + 1) & 3]);
                }
                abcd = vsha256hq_u32(abcd, efgh, wk);
                efgh = vsha256h2q_u32(efgh, saved, wk);
                if $i < 12 {
                    msg[slot] = vsha256su1q_u32(msg[slot], msg[($i + 2) & 3], msg[($i + 3) & 3]);
                }
            }};
        }
        quad!(0);
        quad!(1);
        quad!(2);
        quad!(3);
        quad!(4);
        quad!(5);
        quad!(6);
        quad!(7);
        quad!(8);
        quad!(9);
        quad!(10);
        quad!(11);
        quad!(12);
        quad!(13);
        quad!(14);
        quad!(15);

        vst1q_u32(
            state.as_mut_ptr(),
            vaddq_u32(abcd, vld1q_u32(state.as_ptr())),
        );
        vst1q_u32(
            state.as_mut_ptr().add(4),
            vaddq_u32(efgh, vld1q_u32(state.as_ptr().add(4))),
        );
    }

    /// One-shot sha256, FEAT_SHA256 path. Byte-exact with CC_SHA256.
    ///
    /// # Safety
    /// Caller must have verified FEAT_SHA256 (see sha256_kernel_available).
    pub unsafe fn sha256_digest_neon(data: &[u8]) -> [u8; 32] {
        let n = data.len();
        let mut state = H0;
        let nblocks = n / 64;
        let base = data.as_ptr();
        for i in 0..nblocks {
            let bp = base.add(i * 64) as *const [u8; 64];
            // SAFETY: bp points at 64 in-bounds bytes of `data`; FEAT_SHA256
            // verified by the caller.
            compress(&mut state, &*bp);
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
            compress(&mut state, &b);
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

        fn sha(data: &[u8]) -> [u8; 32] {
            assert!(sha256_kernel_available());
            unsafe { sha256_digest_neon(data) }
        }
        fn rust_sha(data: &[u8]) -> [u8; 32] {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(data);
            h.finalize().into()
        }

        /// FIPS 180-4 vectors through the kernel.
        #[test]
        fn fips_vectors() {
            fn hex(b: &[u8]) -> String {
                b.iter().map(|x| format!("{x:02x}")).collect()
            }
            assert_eq!(
                hex(&sha(b"abc")),
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            );
            assert_eq!(
                hex(&sha(b"")),
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
            );
            assert_eq!(
                hex(&sha(&vec![b'a'; 1_000_000])),
                "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
            );
        }

        /// Differential sweep vs the pure-Rust reference: every block-boundary
        /// edge length plus the bench sizes (mirrors crypto_backend's gate).
        #[test]
        fn differential_sweep() {
            let mut sizes: Vec<usize> = (0usize..=192).collect();
            sizes.extend_from_slice(&[49152, 1048576]);
            let blob: Vec<u8> = (0..1048576usize).map(|i| (i % 251) as u8).collect();
            for n in sizes {
                let data = &blob[..n];
                assert_eq!(sha(data), rust_sha(data), "n={n}");
            }
        }
    }
}
