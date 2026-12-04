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
}

use imp::{md5_bytes, sha256_bytes};

fn hex_of(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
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
        }
        // Known vectors (FIPS 180-2 / RFC 1321).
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
    }

    #[test]
    fn backend_name_is_diagnostic() {
        assert!(matches!(
            backend_name(),
            "commoncrypto" | "openssl" | "rust"
        ));
    }
}
