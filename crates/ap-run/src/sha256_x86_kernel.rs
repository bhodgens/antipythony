//! sha256_x86_kernel.rs — gh #197 (owner policy: hardware instructions
//! wherever available): x86-64 SHA-NI (Intel SHA Extensions) kernel for the
//! hashlib.sha256 compress function.
//!
//! Instructions: `sha256rnds2` / `sha256msg1` / `sha256msg2` (CPUID leaf 7
//! EBX bit 29), exposed by `std::arch::x86_64` behind the `sha` target
//! feature; runtime presence is checked with `is_x86_feature_detected!("sha")`
//! plus the sse2/ssse3/sse4.1 shuffles the kernel needs — the same probe the
//! sha2 crate's x86 backend performs via `cpufeatures`.
//!
//! cfg discipline (wasm safety, mirroring the sha1_kernel pattern): the whole
//! module is `#[cfg(target_arch = "x86_64")]` and registers only there — the
//! aarch64 authoring host and wasm32 never compile a line of it, so the
//! existing gates are structurally unaffected.
//!
//! NEEDS-OTHER-HOST: this code CANNOT be executed or measured on the M2-Ultra
//! aarch64 authoring host. Correctness is pinned by (a) the cross-check test
//! below, which runs ONLY on x86_64 hosts and diffs the kernel one-shot
//! against the sha2 crate (itself independently HW-accelerated there), and
//! (b) the standard-algorithm argument — SHA-256 digests are identical for
//! every conforming implementation, and fix_sha_zlib byte-exactness vs
//! CPython holds regardless of which compress produces them.
//!
//! Provenance + license: the compress is a faithful port of the sha2 crate
//! 0.10.9 x86 backend (`src/sha256/x86.rs`, RustCrypto, MIT OR Apache-2.0 —
//! same crate we already vendor through `asm-aarch64`); adapted to this
//! repo's kernel/dispatch shape. K32X4 constants likewise from the same
//! crate's consts. Attributed per the donor convention (docs/attribution.md);
//! both licenses are Apache-2.0-compatible and the crate already appears in
//! THIRD_PARTY_NOTICES (its notices entry covers this derived code).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! (sha2 is MIT OR Apache-2.0: see THIRD_PARTY_NOTICES "sha2 v0.10.9".)

#![allow(clippy::missing_safety_doc)]

#[cfg(target_arch = "x86_64")]
pub(crate) mod x86_64 {
    /// Runtime SHA-NI check (CPUID SHA + the SSSE3/SSE4.1 shuffles the
    /// kernel uses). Same predicate class as the aarch64 kernels' sysctl
    /// checks; `is_x86_feature_detected!` caches the CPUID result.
    pub fn sha256_kernel_available() -> bool {
        is_x86_feature_detected!("sha")
            && is_x86_feature_detected!("ssse3")
            && is_x86_feature_detected!("sse4.1")
    }

    /// SHA-256 round constants as the four-lane quad table the SIMD body
    /// consumes (K32 reversed per quad, exactly the sha2 crate's K32X4
    /// shape — `_mm_set_epi32` loads lanes right-to-left).
    const K32: [u32; 64] = [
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

    /// One full compress over `state` (host-order u32 words) across
    /// `blocks` (raw 64-byte SHA-256 blocks). Mirrors the sha1_kernel /
    /// sha256_kernel signatures so a future x86-64 call site swaps one
    /// symbol.
    ///
    /// # Safety
    /// (intrinsic block — the whole function is
    /// `target_feature(enable = "sha,sse2,ssse3,sse4.1")` and must only be
    /// called after the runtime `sha256_kernel_available()` check; the
    /// commit carries the [unsafe-ok: SHA-NI intrinsics] tag.)
    #[target_feature(enable = "sha,sse2,ssse3,sse4.1")]
    pub unsafe fn compress(state: &mut [u32; 8], blocks: &[[u8; 64]]) {
        use std::arch::x86_64::*;

        macro_rules! rounds4 {
            ($abef:ident, $cdgh:ident, $rest:expr, $i:expr) => {{
                let k = [
                    K32[4 * $i + 3],
                    K32[4 * $i + 2],
                    K32[4 * $i + 1],
                    K32[4 * $i],
                ];
                let kv = _mm_set_epi32(k[0] as i32, k[1] as i32, k[2] as i32, k[3] as i32);
                let t1 = _mm_add_epi32($rest, kv);
                $cdgh = _mm_sha256rnds2_epu32($cdgh, $abef, t1);
                let t2 = _mm_shuffle_epi32::<0x0E>(t1);
                $abef = _mm_sha256rnds2_epu32($abef, $cdgh, t2);
            }};
        }
        macro_rules! schedule {
            ($v0:expr, $v1:expr, $v2:expr, $v3:expr) => {
                _mm_sha256msg2_epu32(
                    _mm_add_epi32(
                        _mm_sha256msg1_epu32($v0, $v1),
                        _mm_alignr_epi8::<4>($v3, $v2),
                    ),
                    $v3,
                )
            };
        }
        macro_rules! schedule_rounds4 {
            (
                $abef:ident, $cdgh:ident,
                $w0:expr, $w1:expr, $w2:expr, $w3:expr, $w4:expr,
                $i: expr
            ) => {{
                $w4 = schedule!($w0, $w1, $w2, $w3);
                rounds4!($abef, $cdgh, $w4, $i);
            }};
        }

        // we use unaligned loads with `__m128i` pointers
        #[allow(clippy::cast_ptr_alignment)]
        let mask: __m128i = _mm_set_epi64x(
            0x0C0D_0E0F_0809_0A0Bu64 as i64,
            0x0405_0607_0001_0203u64 as i64,
        );

        let state_ptr = state.as_ptr() as *const __m128i;
        let dcba = _mm_loadu_si128(state_ptr.add(0));
        let efgh = _mm_loadu_si128(state_ptr.add(1));

        let cdab = _mm_shuffle_epi32::<0xB1>(dcba);
        let efgh = _mm_shuffle_epi32::<0x1B>(efgh);
        let mut abef = _mm_alignr_epi8::<8>(cdab, efgh);
        let mut cdgh = _mm_blend_epi16::<0xF0>(efgh, cdab);

        for block in blocks {
            let abef_save = abef;
            let cdgh_save = cdgh;

            let data_ptr = block.as_ptr() as *const __m128i;
            let mut w0 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(data_ptr.add(0)), mask);
            let mut w1 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(data_ptr.add(1)), mask);
            let mut w2 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(data_ptr.add(2)), mask);
            let mut w3 = _mm_shuffle_epi8::<0>(_mm_loadu_si128(data_ptr.add(3)), mask);
            let mut w4;

            rounds4!(abef, cdgh, w0, 0);
            rounds4!(abef, cdgh, w1, 1);
            rounds4!(abef, cdgh, w2, 2);
            rounds4!(abef, cdgh, w3, 3);
            schedule_rounds4!(abef, cdgh, w0, w1, w2, w3, w4, 4);
            schedule_rounds4!(abef, cdgh, w1, w2, w3, w4, w0, 5);
            schedule_rounds4!(abef, cdgh, w2, w3, w4, w0, w1, 6);
            schedule_rounds4!(abef, cdgh, w3, w4, w0, w1, w2, 7);
            schedule_rounds4!(abef, cdgh, w4, w0, w1, w2, w3, 8);
            schedule_rounds4!(abef, cdgh, w0, w1, w2, w3, w4, 9);
            schedule_rounds4!(abef, cdgh, w1, w2, w3, w4, w0, 10);
            schedule_rounds4!(abef, cdgh, w2, w3, w4, w0, w1, 11);
            schedule_rounds4!(abef, cdgh, w3, w4, w0, w1, w2, 12);
            schedule_rounds4!(abef, cdgh, w4, w0, w1, w2, w3, 13);
            schedule_rounds4!(abef, cdgh, w0, w1, w2, w3, w4, 14);
            schedule_rounds4!(abef, cdgh, w1, w2, w3, w4, w0, 15);

            abef = _mm_add_epi32(abef, abef_save);
            cdgh = _mm_add_epi32(cdgh, cdgh_save);
        }

        let feba = _mm_shuffle_epi32::<0x1B>(abef);
        let dchg = _mm_shuffle_epi32::<0xB1>(cdgh);
        let dcba = _mm_blend_epi16::<0xF0>(feba, dchg);
        let hgef = _mm_alignr_epi8::<8>(dchg, feba);

        let state_ptr_mut = state.as_mut_ptr() as *mut __m128i;
        _mm_storeu_si128(state_ptr_mut.add(0), dcba);
        _mm_storeu_si128(state_ptr_mut.add(1), hgef);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sha256_ref(data: &[u8]) -> [u8; 32] {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(data);
            h.finalize().into()
        }

        /// One-shot SHA-256 through the SHA-NI kernel (Rust-side padding,
        /// the same shape as sha1_kernel's one-shot) for testing.
        fn sha256_hw(data: &[u8]) -> [u8; 32] {
            let n = data.len();
            let mut state: [u32; 8] = [
                0x6a09_e667,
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
            for i in 0..nblocks {
                // SAFETY: bp points at 64 in-bounds bytes of `data`.
                let bp = unsafe { base.add(i * 64) } as *const [u8; 64];
                // SAFETY: sha256_kernel_available() is asserted by the test.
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
            let mut out = [0u8; 32];
            for (i, w) in state.iter().enumerate() {
                out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
            }
            out
        }

        /// FIPS 180-4 vectors through the SHA-NI kernel. x86_64-only by the
        /// enclosing module's cfg; skipped (pass-through) if the running
        /// CPU lacks SHA-NI, so cross-compilation artifacts stay green.
        #[test]
        fn fips_vectors() {
            if !sha256_kernel_available() {
                return;
            }
            fn hex(b: &[u8]) -> String {
                b.iter().map(|x| format!("{x:02x}")).collect()
            }
            assert_eq!(
                hex(&sha256_hw(b"abc")),
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            );
            assert_eq!(
                hex(&sha256_hw(b"")),
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
            );
            assert_eq!(
                hex(&sha256_hw(&vec![b'a'; 1_000_000])),
                "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
            );
        }

        /// Differential sweep vs the sha2 crate: every block-boundary edge
        /// length plus the bench sizes. THE correctness pin for
        /// NEEDS-OTHER-HOST: it runs on any x86_64 host (the SHA-NI gate
        /// makes a no-SHA machine skip, but the sha2 reference itself
        /// compiles the identical SHA-NI dispatch there, so the pair is
        /// exactly what production would run).
        #[test]
        fn differential_sweep() {
            if !sha256_kernel_available() {
                return;
            }
            let mut sizes: Vec<usize> = (0usize..=192).collect();
            sizes.extend_from_slice(&[49152, 1048576]);
            let blob: Vec<u8> = (0..1048576usize).map(|i| (i % 251) as u8).collect();
            for n in sizes {
                let data = &blob[..n];
                assert_eq!(sha256_hw(data), sha256_ref(data), "n={n}");
            }
        }
    }
}
