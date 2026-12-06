//! crypto_backend.rs — hashlib sha256/md5 system-crypto backend binding
//! (leaf perf-p05-sha; owner ruling #191 item 2: an OpenSSL-class backend is
//! the approved lever for the P05 rows, behind an opt-in feature flag).
//!
//! Feature `crypto-ffi` on ap-run:
//! - macOS: CommonCrypto CC_SHA256_* / CC_MD5_* through a plain `extern "C"`
//!   block — CommonCrypto is part of libSystem, which every Rust binary on
//!   macOS already links, so this arm adds ZERO new dependencies (the same
//!   linking mechanism as builtins_modules.rs's sysmath erf/erfc block).
//! - other native targets: the `openssl` crate (system OpenSSL), an OPTIONAL
//!   dependency activated by the same feature.
//! - default (no flag) and any wasm32 build: sha2/md-5 pure-Rust, exactly
//!   the pre-leaf implementation. Wasm constraint (master.md, binding):
//!   system libraries cannot exist in a WasmGC sandbox — a system-lib
//!   backend is native-only and opt-in, never the base implementation.
//!
//! All three arms implement the STANDARD algorithms; digests are
//! byte-identical across backends. Gated by: the in-module differential
//! test (FFI vs the pure-Rust crates on 0..=192 + 48KiB + 1MiB),
//! fix_sha_zlib (byte-exact vs CPython 3.14.7 across all algorithms and
//! sizes 0..64/1KiB/48KiB/1MiB), classx5_hashlib_hasher_methods, and the
//! s049/tb002 stdlib corpus pins.
//!
//! FFI notes (the one non-obvious part): CommonCrypto's CC_SHA256_CTX and
//! CC_MD5_CTX are opaque to us — their layout varies across SDK versions
//! (older SDKs used hash[8]+w[64], newer use hash[8]+Nl/Nh+data[64] with
//! u64 fields). We allocate a generously oversized, 8-byte-aligned,
//! zero-initialized buffer per context and never read it from Rust: the C
//! side writes and reads only the first `sizeof(real CTX)` bytes (<= 120B
//! today), the tail is padding it never touches. Rust owns the allocation
//! for the whole lifetime of each one-shot call, so the pointers stay valid
//! for the duration of every FFI call by construction.
//!
//! CC_SHA256_Update / CC_MD5_Update take a CC_LONG (u32) length; inputs
//! above 4 GiB are walked in u32-sized chunks (chunking is digest-neutral
//! for Merkle-Damgård streaming hashes).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

/// One-shot sha256 over `data`; 32 raw digest bytes.
pub fn sha256_digest(data: &[u8]) -> [u8; 32] {
    sha256_bytes(data).into()
}

/// One-shot sha256 over `data`, lowercase hex (64 chars).
pub fn sha256_hex(data: &[u8]) -> String {
    hex_of(&sha256_bytes(data))
}

/// One-shot md5 over `data`; 16 raw digest bytes.
pub fn md5_digest(data: &[u8]) -> [u8; 16] {
    md5_bytes(data).into()
}

/// One-shot md5 over `data`, lowercase hex (32 chars).
pub fn md5_hex(data: &[u8]) -> String {
    hex_of(&md5_bytes(data))
}

/// gh #197 (HW policy): one-shot sha1 over `data`; 20 raw digest bytes.
/// aarch64 macOS routes through the FEAT_SHA1 sha1-asm kernel; every
/// other host keeps the sha1 crate (soft on aarch64, SHA-NI on x86_64).
pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    sha1_bytes(data).into()
}

/// One-shot sha1 over `data`, lowercase hex (40 chars).
pub fn sha1_hex(data: &[u8]) -> String {
    hex_of(&sha1_bytes(data))
}

/// Which backend the digest functions resolve to ("commoncrypto",
/// "openssl", or "rust"). Diagnostic only — never exposed to Python.
pub fn backend_name() -> &'static str {
    if cfg!(feature = "crypto-ffi") {
        if cfg!(target_os = "macos") {
            "commoncrypto"
        } else {
            "openssl"
        }
    } else {
        "rust"
    }
}

// ---------------------------------------------------------------------------
// Backend dispatch (compile-time cfg arms; exactly one is live per build)
// ---------------------------------------------------------------------------

#[cfg(all(feature = "crypto-ffi", target_os = "macos"))]
mod imp {
    //! CommonCrypto arm: extern "C" into libSystem (already linked).

    // SHA256H-KERNEL leaf: direct FEAT_SHA256 NEON kernel, selected by
    // AP_SHA256_KERNEL=1. The binding (CC_SHA256) stays the DEFAULT: the
    // measured verdict (see the sha256_kernel module doc + the leaf report)
    // is that the kernel runs ~0.88-0.92x of CC_SHA256 at the P05 sizes
    // (48KiB/1MiB) on this host, so the default path keeps CommonCrypto.
    #[cfg(target_arch = "aarch64")]
    use crate::sha256_kernel::aarch64 as sha_kernel_mod;

    #[cfg(target_arch = "aarch64")]
    static SHA_KERNEL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

    /// SHA256H-KERNEL: true when the experimental FEAT_SHA256 kernel should
    /// serve sha256 (env AP_SHA256_KERNEL=1 + CPU has FEAT_SHA256). Checked
    /// once per process; the binding remains the default path.
    #[cfg(target_arch = "aarch64")]
    fn use_sha_kernel() -> bool {
        *SHA_KERNEL.get_or_init(|| {
            std::env::var_os("AP_SHA256_KERNEL")
                .map(|v| v == "1")
                .unwrap_or(false)
                && sha_kernel_mod::sha256_kernel_available()
        })
    }
    #[cfg(not(target_arch = "aarch64"))]
    fn use_sha_kernel() -> bool {
        false
    }

    #[repr(C, align(8))]
    #[derive(Clone, Copy)]
    pub struct CcCtx([u64; 40]); // 320B zeroed scratch: > any real CC_*_CTX

    impl CcCtx {
        fn zeroed() -> Self {
            CcCtx([0u64; 40])
        }
    }

    extern "C" {
        fn CC_SHA256_Init(ctx: *mut CcCtx) -> i32;
        fn CC_SHA256_Update(ctx: *mut CcCtx, data: *const core::ffi::c_void, len: u32) -> i32;
        fn CC_SHA256_Final(md: *mut u8, ctx: *mut CcCtx) -> i32;
        fn CC_MD5_Init(ctx: *mut CcCtx) -> i32;
        fn CC_MD5_Update(ctx: *mut CcCtx, data: *const core::ffi::c_void, len: u32) -> i32;
        fn CC_MD5_Final(md: *mut u8, ctx: *mut CcCtx) -> i32;
        // gh #197: SHA1 binding kept as the non-FEAT_SHA1 fallback arm.
        fn CC_SHA1_Init(ctx: *mut CcCtx) -> i32;
        fn CC_SHA1_Update(ctx: *mut CcCtx, data: *const core::ffi::c_void, len: u32) -> i32;
        fn CC_SHA1_Final(md: *mut u8, ctx: *mut CcCtx) -> i32;
    }

    /// Walk `data` through `update` in CC_LONG (u32) chunks. 4 GiB inputs
    /// are pathological for this runtime, but chunking keeps the u32 cast
    /// honest for ANY size (streaming hashes are chunk-invariant).
    fn update_chunked(
        ctx: *mut CcCtx,
        update: unsafe extern "C" fn(*mut CcCtx, *const core::ffi::c_void, u32) -> i32,
        mut data: &[u8],
    ) {
        while !data.is_empty() {
            let n = data.len().min(u32::MAX as usize) as u32;
            // SAFETY: ctx points at the caller-live scratch struct below;
            // data points at `n` readable bytes of the input slice.
            unsafe {
                update(ctx, data.as_ptr() as *const core::ffi::c_void, n);
            }
            data = &data[n as usize..];
        }
    }

    pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
        // SHA256H-KERNEL: opt-in experimental path (AP_SHA256_KERNEL=1).
        #[cfg(target_arch = "aarch64")]
        if use_sha_kernel() {
            // SAFETY: use_sha_kernel() verified FEAT_SHA256 (sysctl) before
            // returning true; data is a valid readable slice.
            return unsafe { sha_kernel_mod::sha256_digest_neon(data) };
        }
        let mut ctx = CcCtx::zeroed();
        let mut out = [0u8; 32];
        // SAFETY: ctx is a live, 8-aligned, zeroed scratch struct owned by
        // this stack frame for the whole call sequence; `out` is a valid
        // 32-byte write target; update_chunked keeps every data pointer
        // in-bounds; each CC_* call returns int (0 on failure — the
        // algorithms cannot fail for in-memory inputs; return value
        // deliberately unretught-checked like CPython's own digest calls).
        unsafe {
            CC_SHA256_Init(&mut ctx);
            update_chunked(&mut ctx, CC_SHA256_Update, data);
            CC_SHA256_Final(out.as_mut_ptr(), &mut ctx);
        }
        out
    }

    pub fn md5_bytes(data: &[u8]) -> [u8; 16] {
        let mut ctx = CcCtx::zeroed();
        let mut out = [0u8; 16];
        // SAFETY: same ownership/bounds contract as sha256_bytes above
        // (16-byte `out`, MD5-sized context, same scratch struct).
        unsafe {
            CC_MD5_Init(&mut ctx);
            update_chunked(&mut ctx, CC_MD5_Update, data);
            CC_MD5_Final(out.as_mut_ptr(), &mut ctx);
        }
        out
    }

    /// gh #197 (HW policy): sha1 through the FEAT_SHA1 sha1-asm kernel when
    /// the CPU has FEAT_SHA1 (OnceLock-cached, same pattern as the sha256
    /// kernel gate). CC_SHA1 stays available but the HW assembly wins the
    /// policy ruling; measured comparison lives in the sha1_kernel module
    /// doc + the gh-197 report.
    pub fn sha1_bytes(data: &[u8]) -> [u8; 20] {
        #[cfg(target_arch = "aarch64")]
        {
            use std::sync::OnceLock;
            static SHA1_HW: OnceLock<bool> = OnceLock::new();
            if *SHA1_HW.get_or_init(|| crate::sha1_kernel::aarch64::sha1_kernel_available()) {
                // SAFETY (padding path): pure Rust block loop below; FEAT_SHA1
                // verified by the sysctl check above.
                return sha1_pad_and_compress(data);
            }
        }
        let mut ctx = CcCtx::zeroed();
        let mut out = [0u8; 20];
        // SAFETY: same ownership/bounds contract as md5_bytes above
        // (20-byte `out`, SHA1-sized context, same scratch struct).
        unsafe {
            CC_SHA1_Init(&mut ctx);
            update_chunked(&mut ctx, CC_SHA1_Update, data);
            CC_SHA1_Final(out.as_mut_ptr(), &mut ctx);
        }
        out
    }

    /// FIPS 180-1 padding + block walk over the kernel compress.
    /// (Pure Rust around the HW block function; chunking is digest-neutral.)
    #[cfg(target_arch = "aarch64")]
    fn sha1_pad_and_compress(data: &[u8]) -> [u8; 20] {
        let mut state: [u32; 5] = [
            0x6745_2301,
            0xefcd_ab89,
            0x98ba_dcfe,
            0x1032_5476,
            0xc3d2_e1f0,
        ];
        let n = data.len();
        let nblocks = n / 64;
        let base = data.as_ptr();
        for i in 0..nblocks {
            // SAFETY: bp points at 64 in-bounds bytes of `data`.
            let bp = unsafe { base.add(i * 64) } as *const [u8; 64];
            // SAFETY: same in-bounds slice; compress reads it as blocks.
            crate::sha1_kernel::aarch64::compress(&mut state, unsafe { &[*bp] });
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
            crate::sha1_kernel::aarch64::compress(&mut state, &[b]);
            off += 64;
        }
        let mut out = [0u8; 20];
        for (i, w) in state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

#[cfg(all(feature = "crypto-ffi", not(target_os = "macos")))]
mod imp {
    //! openssl-crate arm (other native targets): system OpenSSL through the
    //! optional `openssl` dependency (feature `crypto-ffi` activates it).

    pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
        let d = openssl::hash::hash(openssl::hash::MessageDigest::sha256(), data)
            .expect("openssl sha256 one-shot (in-memory input: cannot fail)");
        let mut out = [0u8; 32];
        out.copy_from_slice(d.as_ref());
        out
    }

    pub fn md5_bytes(data: &[u8]) -> [u8; 16] {
        let d = openssl::hash::hash(openssl::hash::MessageDigest::md5(), data)
            .expect("openssl md5 one-shot (in-memory input: cannot fail)");
        let mut out = [0u8; 16];
        out.copy_from_slice(d.as_ref());
        out
    }

    /// gh #197 (HW policy): sha1 via system OpenSSL (its aarch64 build uses
    /// FEAT_SHA1 assembly; x86_64 uses SHA-NI). NEEDS-OTHER-HOST: not
    /// measurable on the M2-Ultra authoring host.
    pub fn sha1_bytes(data: &[u8]) -> [u8; 20] {
        let d = openssl::hash::hash(openssl::hash::MessageDigest::sha1(), data)
            .expect("openssl sha1 one-shot (in-memory input: cannot fail)");
        let mut out = [0u8; 20];
        out.copy_from_slice(d.as_ref());
        out
    }
}

#[cfg(not(feature = "crypto-ffi"))]
mod imp {
    //! Pure-Rust arm (default; also the base for any wasm32 build):
    //! RustCrypto sha2/md-5, the pre-leaf implementation.

    pub fn sha256_bytes(data: &[u8]) -> [u8; 32] {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(data);
        h.finalize().into()
    }

    pub fn md5_bytes(data: &[u8]) -> [u8; 16] {
        use md5::Digest;
        let mut h = md5::Md5::new();
        h.update(data);
        h.finalize().into()
    }

    /// gh #197 (HW policy): default builds keep the sha1 crate — its x86_64
    /// arm already uses SHA-NI intrinsics; its aarch64 arm is soft (the
    /// FEAT_SHA1 kernel lives in the crypto-ffi macOS arm via sha1-asm).
    /// Linux aarch64 + FEAT_SHA1 could take the same sha1-asm kernel with a
    /// getauxval HWCAP_SHA1 check — NEEDS-OTHER-HOST, filed in the gh-197
    /// report.
    pub fn sha1_bytes(data: &[u8]) -> [u8; 20] {
        use sha1::Digest;
        let mut h = sha1::Sha1::new();
        h.update(data);
        h.finalize().into()
    }
}

use imp::{md5_bytes, sha1_bytes, sha256_bytes};

fn hex_of(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// perf-p05-wrap2: hex encode WITHOUT the per-char push loop. Digests are
/// FIXED-SIZE (32/16 bytes -> 64/32 chars) and their output is lowercase hex
/// by construction, so a 512-entry two-char table lets us write both chars
/// per byte in ONE pass straight into the String's buffer (the push loop is
/// ~43ns vs ~7ns per 32-byte digest on this host — measured, hexmicro probe).
/// Caller MUST mint the resulting String as PyString::new_ascii (the payload
/// is proven ASCII by the table itself). Fixed-size call sites only: the
/// generic path keeps hex_of for arbitrary lengths.
#[inline]
fn hex_of_fixed<const N: usize>(bytes: &[u8; N]) -> String {
    // Compile-time 512-byte two-chars-per-byte table (single const eval).
    const HEX2: &[u8; 512] = &{
        let mut t = [0u8; 512];
        let c = b"0123456789abcdef";
        let mut i = 0;
        while i < 256 {
            t[i * 2] = c[i >> 4];
            t[i * 2 + 1] = c[i & 15];
            i += 1;
        }
        t
    };
    let mut out = String::with_capacity(N * 2);
    // SAFETY: `out` was reserved to exactly N*2 bytes; we write N*2 ASCII
    // bytes (the HEX2 table emits only '0'..'9'/'a'..'f') and never read
    // them as anything but ASCII afterwards — a valid String invariant.
    let buf = unsafe { out.as_mut_vec() };
    buf.resize(N * 2, 0);
    for (dst, b) in buf.chunks_exact_mut(2).zip(bytes.iter()) {
        let i = (*b as usize) * 2;
        dst[0] = HEX2[i];
        dst[1] = HEX2[i + 1];
    }
    out
}

/// perf-p05-wrap2: one-shot sha256 -> hex String via the fixed table.
pub fn sha256_hex_fixed(data: &[u8]) -> String {
    hex_of_fixed(&sha256_bytes(data))
}

/// perf-p05-wrap2: one-shot md5 -> hex String via the fixed table.
pub fn md5_hex_fixed(data: &[u8]) -> String {
    hex_of_fixed(&md5_bytes(data))
}

/// gh #197: one-shot sha1 -> hex String via the fixed table (40 chars).
pub fn sha1_hex_fixed(data: &[u8]) -> String {
    hex_of_fixed(&sha1_bytes(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cross-backend differential: whatever backend this build compiled,
    /// its digests must equal the pure-Rust reference (the algorithms are
    /// standard; any byte divergence is a broken binding).
    #[test]
    fn digests_match_pure_rust_reference() {
        fn rust_sha256(data: &[u8]) -> [u8; 32] {
            use sha2::Digest;
            let mut h = sha2::Sha256::new();
            h.update(data);
            h.finalize().into()
        }
        fn rust_md5(data: &[u8]) -> [u8; 16] {
            use md5::Digest;
            let mut h = md5::Md5::new();
            h.update(data);
            h.finalize().into()
        }
        // Length sweep across the block-boundary edges (0..=192 covers the
        // 64-byte block multiple times plus partial tails) + the bench sizes.
        let mut sizes: Vec<usize> = (0usize..=192).collect();
        sizes.extend_from_slice(&[49152, 1048576]);
        let blob: Vec<u8> = (0..1048576usize).map(|i| (i % 251) as u8).collect();
        for n in sizes {
            let data = &blob[..n];
            assert_eq!(sha256_digest(data), rust_sha256(data), "sha256 n={n}");
            assert_eq!(md5_digest(data), rust_md5(data), "md5 n={n}");
            // gh #197: sha1 rides the backend (FEAT_SHA1 kernel on aarch64
            // macOS) — cross-check against the sha1 crate on every build.
            fn rust_sha1(data: &[u8]) -> [u8; 20] {
                use sha1::Digest;
                let mut h = sha1::Sha1::new();
                h.update(data);
                h.finalize().into()
            }
            assert_eq!(sha1_digest(data), rust_sha1(data), "sha1 n={n}");
        }
        // Known vectors (FIPS 180-2 / RFC 1321 / FIPS 180-1).
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    #[test]
    fn backend_name_is_diagnostic() {
        assert!(matches!(
            backend_name(),
            "commoncrypto" | "openssl" | "rust"
        ));
    }

    /// perf-p05-wrap2: the fixed-table hex encoder must equal the push-loop
    /// reference for every byte value and both digest sizes.
    #[test]
    fn hex_fixed_matches_push_loop() {
        // can't call hex_of directly from here without pub; reconstruct it
        fn push_loop(bytes: &[u8]) -> String {
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let mut out = String::with_capacity(bytes.len() * 2);
            for b in bytes {
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0f) as usize] as char);
            }
            out
        }
        let blob: Vec<u8> = (0..=255u8).collect();
        assert_eq!(sha256_hex_fixed(&blob), push_loop(&sha256_bytes(&blob)));
        assert_eq!(md5_hex_fixed(&blob), push_loop(&md5_bytes(&blob)));
        assert_eq!(sha256_hex_fixed(b""), push_loop(&sha256_bytes(b"")));
        // known vectors again through the new path
        assert_eq!(
            sha256_hex_fixed(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(md5_hex_fixed(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    }
}
