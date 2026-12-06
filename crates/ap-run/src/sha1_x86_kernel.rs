//! sha1_x86_kernel.rs — gh #197 (owner policy: hardware instructions
//! wherever available): x86-64 SHA-NI (Intel SHA Extensions) kernel for the
//! hashlib.sha1 compress function.
//!
//! Instructions: `sha1rnds4` / `sha1nexte` / `sha1msg1` / `sha1msg2`
//! (same CPUID SHA bit as sha256's kernel), behind `std::arch::x86_64`'s
//! `sha` target feature; runtime presence via `is_x86_feature_detected!`.
//!
//! cfg discipline (wasm safety, mirroring the sha1_kernel pattern): the
//! whole module is `#[cfg(target_arch = "x86_64")]` and registers only
//! there — aarch64 and wasm32 never compile it.
//!
//! NEEDS-OTHER-HOST: cannot be executed or measured on the M2-Ultra
//! aarch64 authoring host (same row as sha256_x86_kernel). The x86_64
//! relevance row: the `sha1` crate ALREADY dispatches to an equivalent
//! SHA-NI backend on x86_64 (verified in the vendored registry source,
//! sha1-0.10.7/src/compress/x86.rs) and its aarch64 arm was replaced by
//! the FEAT_SHA1 sha1-asm kernel landed earlier on this branch — so the
//! default build is already HW on both major architectures and the
//! hashlib.sha1 SURFACE needs no further wiring. This module makes the
//! kernel available to the runtime's own dispatch layer for a future
//! x86-64 crypto_backend arm (the aarch64 sha1_kernel's twin), with the
//! identical differential gate shape so the first x86_64 host to run the
//! suite proves it.
//!
//! Provenance + license: faithful port of the sha1 crate 0.10.7 x86
//! backend (`src/compress/x86.rs`, RustCrypto, MIT OR Apache-2.0; original
//! SHA-NI design by Sean Gulley / Intel white paper). Attributed per the
//! donor convention; the crate already appears in THIRD_PARTY_NOTICES
//! ("sha1 v0.10.7"), which covers this derived code.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! (sha1 is MIT OR Apache-2.0: see THIRD_PARTY_NOTICES "sha1 v0.10.7".)

#![allow(clippy::missing_safety_doc)]

#[cfg(target_arch = "x86_64")]
pub(crate) mod x86_64 {
    /// Runtime SHA-NI check (same predicate as sha256_x86_kernel — the
    /// SHA1/SHA256 instruction groups ship as one CPUID feature bit).
    pub fn sha1_kernel_available() -> bool {
        is_x86_feature_detected!("sha")
            && is_x86_feature_detected!("ssse3")
            && is_x86_feature_detected!("sse4.1")
    }

    /// One full compress over `state` (host-order u32 words) across
    /// `blocks` (raw 64-byte SHA-1 blocks). Mirrors sha1_kernel::aarch64's
    /// signature so an x86-64 call site swaps one symbol.
    ///
    /// # Safety
    /// (intrinsic block — the whole function is
    /// `target_feature(enable = "sha,sse2,ssse3,sse4.1")` and must only be
    /// called after the runtime `sha1_kernel_available()` check; the
    /// commit carries the [unsafe-ok: SHA-NI intrinsics] tag.)
    #[target_feature(enable = "sha,sse2,ssse3,sse4.1")]
    pub unsafe fn compress(state: &mut [u32; 5], blocks: &[[u8; 64]]) {
        use std::arch::x86_64::*;

        macro_rules! rounds4 {
            ($h0:ident, $h1:ident, $wk:expr, $i:expr) => {
                _mm_sha1rnds4_epu32($h0, _mm_sha1nexte_epu32($h1, $wk), $i)
            };
        }
        macro_rules! schedule {
            ($v0:expr, $v1:expr, $v2:expr, $v3:expr) => {
                _mm_sha1msg2_epu32(_mm_xor_si128(_mm_sha1msg1_epu32($v0, $v1), $v2), $v3)
            };
        }
        macro_rules! schedule_rounds4 {
            (
                $h0:ident, $h1:ident,
                $w0:expr, $w1:expr, $w2:expr, $w3:expr, $w4:expr,
                $i:expr
            ) => {
                $w4 = schedule!($w0, $w1, $w2, $w3);
                $h1 = rounds4!($h0, $h1, $w4, $i);
            };
        }

        let mask: __m128i = _mm_set_epi64x(0x0001_0203_0405_0607, 0x0809_0A0B_0C0D_0E0F);

        let mut state_abcd = _mm_set_epi32(
            state[0] as i32,
            state[1] as i32,
            state[2] as i32,
            state[3] as i32,
        );
        let mut state_e = _mm_set_epi32(state[4] as i32, 0, 0, 0);

        for block in blocks {
            // SAFETY: we use only unaligned loads with this pointer
            #[allow(clippy::cast_ptr_alignment)]
            let block_ptr = block.as_ptr() as *const __m128i;

            let mut w0 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(block_ptr.offset(0)), mask);
            let mut w1 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(block_ptr.offset(1)), mask);
            let mut w2 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(block_ptr.offset(2)), mask);
            let mut w3 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(block_ptr.offset(3)), mask);
            let mut w4;

            let mut h0 = state_abcd;
            let mut h1 = _mm_add_epi32(state_e, w0);

            // Rounds 0..20
            h1 = _mm_sha1rnds4_epu32(h0, h1, 0);
            h0 = rounds4!(h1, h0, w1, 0);
            h1 = rounds4!(h0, h1, w2, 0);
            h0 = rounds4!(h1, h0, w3, 0);
            schedule_rounds4!(h0, h1, w0, w1, w2, w3, w4, 0);

            // Rounds 20..40
            schedule_rounds4!(h1, h0, w1, w2, w3, w4, w0, 1);
            schedule_rounds4!(h0, h1, w2, w3, w4, w0, w1, 1);
            schedule_rounds4!(h1, h0, w3, w4, w0, w1, w2, 1);
            schedule_rounds4!(h0, h1, w4, w0, w1, w2, w3, 1);
            schedule_rounds4!(h1, h0, w0, w1, w2, w3, w4, 1);

            // Rounds 40..60
            schedule_rounds4!(h0, h1, w1, w2, w3, w4, w0, 2);
            schedule_rounds4!(h1, h0, w2, w3, w4, w0, w1, 2);
            schedule_rounds4!(h0, h1, w3, w4, w0, w1, w2, 2);
            schedule_rounds4!(h1, h0, w4, w0, w1, w2, w3, 2);
            schedule_rounds4!(h0, h1, w0, w1, w2, w3, w4, 2);

            // Rounds 60..80
            schedule_rounds4!(h1, h0, w1, w2, w3, w4, w0, 3);
            schedule_rounds4!(h0, h1, w2, w3, w4, w0, w1, 3);
            schedule_rounds4!(h1, h0, w3, w4, w0, w1, w2, 3);
            schedule_rounds4!(h0, h1, w4, w0, w1, w2, w3, 3);
            schedule_rounds4!(h1, h0, w0, w1, w2, w3, w4, 3);

            state_abcd = _mm_add_epi32(state_abcd, h0);
            state_e = _mm_sha1nexte_epu32(h1, state_e);
        }

        state[0] = _mm_extract_epi32(state_abcd, 3) as u32;
        state[1] = _mm_extract_epi32(state_abcd, 2) as u32;
        state[2] = _mm_extract_epi32(state_abcd, 1) as u32;
        state[3] = _mm_extract_epi32(state_abcd, 0) as u32;
        state[4] = _mm_extract_epi32(state_e, 3) as u32;
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sha1_ref(data: &[u8]) -> [u8; 20] {
            use sha1::Digest;
            let mut h = sha1::Sha1::new();
            h.update(data);
            h.finalize().into()
        }

        /// One-shot SHA-1 through the SHA-NI kernel (Rust-side padding,
        /// the same shape as sha1_kernel's one-shot) for testing.
        fn sha1_hw(data: &[u8]) -> [u8; 20] {
            let n = data.len();
            let mut state: [u32; 5] = [
                0x6745_2301,
                0xefcd_ab89,
                0x98ba_dcfe,
                0x1032_5476,
                0xc3d2_e1f0,
            ];
            let nblocks = n / 64;
            let base = data.as_ptr();
            for i in 0..nblocks {
                // SAFETY: bp points at 64 in-bounds bytes of `data`.
                let bp = unsafe { base.add(i * 64) } as *const [u8; 64];
                // SAFETY: sha1_kernel_available() is asserted by the test.
                unsafe { compress(&mut state, &[*bp]) };
            }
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
                // SAFETY: same feature gate as above.
                unsafe { compress(&mut state, &[b]) };
                off += 64;
            }
            let mut out = [0u8; 20];
            for (i, w) in state.iter().enumerate() {
                out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
            }
            out
        }

        /// FIPS 180-1 vectors through the SHA-NI kernel. x86_64-only by
        /// the enclosing cfg; no-op (pass) on CPUs without SHA-NI.
        #[test]
        fn fips_vectors() {
            if !sha1_kernel_available() {
                return;
            }
            fn hex(b: &[u8]) -> String {
                b.iter().map(|x| format!("{x:02x}")).collect()
            }
            assert_eq!(
                hex(&sha1_hw(b"abc")),
                "a9993e364706816aba3e25717850c26c9cd0d89d"
            );
            assert_eq!(
                hex(&sha1_hw(b"")),
                "da39a3ee5e6b4b0d3255bfef95601890afd80709"
            );
            assert_eq!(
                hex(&sha1_hw(&vec![b'a'; 1_000_000])),
                "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
            );
        }

        /// Differential sweep vs the sha1 crate — on x86_64 hosts the
        /// reference itself compiles the identical SHA-NI dispatch, so the
        /// pair pins the kernel exactly where production runs it.
        #[test]
        fn differential_sweep() {
            if !sha1_kernel_available() {
                return;
            }
            let mut sizes: Vec<usize> = (0usize..=192).collect();
            sizes.extend_from_slice(&[49152, 1048576]);
            let blob: Vec<u8> = (0..1048576usize).map(|i| (i % 251) as u8).collect();
            for n in sizes {
                let data = &blob[..n];
                assert_eq!(sha1_hw(data), sha1_ref(data), "n={n}");
            }
        }
    }
}
