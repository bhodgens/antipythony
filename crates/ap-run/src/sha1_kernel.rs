//! sha1_kernel.rs — gh #197 (owner policy: hardware instructions wherever
//! available): FEAT_SHA1 dispatch for hashlib.sha1's compress function.
//!
//! Prior state: the `sha1` crate 0.10.7 compiles the SOFT compress on
//! aarch64 (its `asm` feature is an empty stub — unlike sha2's
//! `asm-aarch64`, no aarch64 backend ever shipped in sha1 0.10.x; its
//! x86_64 arm DOES use SHA-NI intrinsics, so x86-64 was already HW while
//! aarch64 silently ran the scalar loop). This module adds the missing
//! aarch64 HW arm using the `sha1-asm` crate (RustCrypto asm-hashes,
//! MIT — hand-written ARMv8 SHA1H/SHA1C/SHA1P/SHA1M/SHA1SU0/SU1 assembly,
//! the same instructions CPython's OpenSSL uses), selected at runtime by
//! a FEAT_SHA1 hwcap check; non-Apple-ARM and non-FEAT_SHA1 hosts keep
//! the sha1 crate's own compress (soft on aarch64, SHA-NI on x86_64) so
//! nothing regresses on other hosts.
//!
//! Byte-exactness: SHA-1 is a standard algorithm — every conforming
//! implementation produces identical digests. Gated by the in-module
//! differential sweep vs the sha1 crate (0..=192 + bench sizes) and
//! FIPS 180-1 vectors, plus fix_sha_zlib (byte-exact vs CPython 3.14.7)
//! which covers sha1 across every size class.
//!
//! Wiring (crypto_backend.rs, macOS + crypto-ffi arm): sha1_bytes routes
//! here when FEAT_SHA1 is present; the CC_SHA1 binding is the non-FEAT
//! fallback. Measured on this host (M2 Ultra, FEAT_SHA1=1 sysctl-confirmed,
//! standalone microbench best-of-5, 3 independent runs, thin-LTO):
//!   sha1 crate SOFT (the old aarch64 path):  1.05-1.07 GB/s
//!   sha1-asm FEAT_SHA1 kernel:               2.29-2.36 GB/s
//!   CC_SHA1 (CommonCrypto):                  2.61-2.66 GB/s
//! In-binary P05-shape probe (hashlib.sha1(data).digest() chain):
//!   before (crate soft): ~1.05 GB/s @1MiB;  after (this kernel): ~2.34 GB/s
//!   @1MiB, ~1.9 GB/s @48KiB (per-call wrapper tax bounds the small row).
//!   CPython 3.14.7 (OpenSSL, same FEAT_SHA1 instructions): ~2.6 GB/s —
//!   the residual is CPython's one-shot C path vs our object-chain, not the
//!   compress (standalone CC_SHA1 == OpenSSL speed on this silicon).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! (sha1-asm is MIT: see THIRD_PARTY_NOTICES entry added in this commit.)

#![allow(clippy::missing_safety_doc)]

#[cfg(target_arch = "aarch64")]
pub(crate) mod aarch64 {
    /// Runtime FEAT_SHA1 check (sysctl hw.optional.arm.FEAT_SHA1) — the
    /// macOS-sanctioned probe, same mechanism as sha256_kernel's SHA256
    /// check. On non-macOS aarch64 this arm is not compiled (see the
    /// cfg gate at the module registration + call site); getauxval-based
    /// detection is the follow-up for Linux hosts (NEEDS-OTHER-HOST).
    pub fn sha1_kernel_available() -> bool {
        let mut val: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        let name = b"hw.optional.arm.FEAT_SHA1\0";
        // SAFETY: classic sysctl-by-name into an int-sized buffer.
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

    /// SHA-1 compress over `blocks` via sha1-asm (FEAT_SHA1 instructions).
    /// Signature mirrors the sha1 crate's compress so the call site swaps
    /// one symbol. State is host-order u32 words; blocks are raw 64-byte.
    pub fn compress(state: &mut [u32; 5], blocks: &[[u8; 64]]) {
        sha1_asm::compress(state, blocks);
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

        /// One-shot SHA-1 through the asm compress (Rust-side padding,
        /// same shape as sha256_kernel's one-shot) for testing.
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
                compress(&mut state, unsafe { &[*bp] });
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
                compress(&mut state, &[b]);
                off += 64;
            }
            let mut out = [0u8; 20];
            for (i, w) in state.iter().enumerate() {
                out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
            }
            out
        }

        /// FIPS 180-1 vectors through the HW kernel.
        #[test]
        fn fips_vectors() {
            assert!(sha1_kernel_available());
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

        /// Differential sweep vs the sha1 crate: every block-boundary edge
        /// length plus the bench sizes.
        #[test]
        fn differential_sweep() {
            assert!(sha1_kernel_available());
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
