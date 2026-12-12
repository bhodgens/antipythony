//! hasher_core.rs — gh #357/365 F2 (W5): incremental EVP-style hash state for
//! the hashlib hasher objects, replacing the recompute-from-`<data>` model.
//!
//! WHY: the composed hasher route (builtins_modules' `call_hashlib_hasher`)
//! stashed every update()'s bytes in the object's `<data>` attr and
//! RE-HASHED THE WHOLE BUFFER on every digest()/hexdigest()/update() call —
//! O(n·calls) for incremental shapes, and the wall #365 §3 S2 attribution:
//! the digest() path also paid a hex-String round-trip (encode 64 chars,
//! re-parse to bytes) per call. CPython's OpenSSL EVP cores compress AT
//! update() time: ctor(data) hashes once, digest() reads the (finalized
//! copy of the) state — O(1) per digest, O(total) across all updates.
//!
//! THIS MODULE is that shape: `LiveCore` wraps a streaming digest and rides
//! the hash object's `native_state` payload slot (ap-obj: typed Rust payload
//! on PyObject). The digest surface covers the P05 row algorithms plus the
//! rest of the fixed-size set (sha1/sha224/384/512, sha3 family, blake2
//! variable-size via VariableOutput cores) — every algorithm call_hashlib
//! mints a live hasher for. shake (XOF, length-arg digest) and the keyed/
//! parameterized blake2 attrs ride the OLD `<data>` recompute route: their
//! cores don't stream through this shape, and they carry no hot rows.
//!
//! F1 tie-in: the sha256 variant compresses through the next-block
//! lookahead kernel (`sha256_lookahead`) when FEAT_SHA256 is
//! runtime-detected (94.4 vs 97.4 cyc/block on this host, gh #365 kernel
//! sweep), falling back to sha2's crate core otherwise. Each variant's
//! `finalize` clones its state (digest() must not
//! consume the live state: CPython's HASH is reusable after digest, pinned
//! by s049 + gh208) and copies out the fixed-size digest; hexdigest uses the
//! 512-entry two-chars-per-byte table — no String round-trip anywhere.
//!
//! Byte-exactness: outputs are the standard algorithm digests, identical to
//! the recompute path for ANY update sequence (update(a); update(b) ≡
//! one-shot(a+b) is the streaming property); pinned by gh208 (12 differential
//! tests), the s049/tb002 corpus pins, and the new gh365_hasher_live_*
//! differential suite (incremental vs bulk equality, digest/hexdigest types,
//! copy() divergence, update-after-digest, dir() surface).

use ap_obj::object::PyObject;
use std::sync::{Arc, Mutex};

/// A streaming hash state under a lock (the object may be shared across the
/// GC-visible graph; every entry takes the lock exactly once per call).
type Locked = Arc<Mutex<LiveCore>>;

#[derive(Clone)]
pub(crate) enum LiveCore {
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha224(sha2::Sha224),
    Sha256(Sha256Core),
    Sha384(sha2::Sha384),
    Sha512(sha2::Sha512),
    Sha3_224(sha3::Sha3_224),
    Sha3_256(sha3::Sha3_256),
    Sha3_384(sha3::Sha3_384),
    Sha3_512(sha3::Sha3_512),
    // Variable-size blake2 (digest_size kwarg) streams through the Var cores
    // only in the UNKEYED/unparameterized shape — keyed/salt/person ride the
    // old recompute route (their exact semantics live in blake2_variable_hex).
    Blake2bVar(blake2::Blake2bVar),
    Blake2sVar(blake2::Blake2sVar),
    // gh #365 W8: runtime-dlopen OpenSSL EVP cores for the two hot rows
    // (sha256/md5). Selected at CORE CONSTRUCTION only: when the backend
    // resolves, the object streams through the CPython-parity EVP kernel;
    // when it does not (no dylib, APX_HASH_BACKEND=rust, wasm builds), the
    // Md5/Sha256 variants above serve the identical digests bit-for-bit.
    EvpMd5(crate::evp_backend::EvpCtx),
    EvpSha256(crate::evp_backend::EvpCtx),
}

/// sha256 core: F1-switchable streaming state. The Lookahead variant keeps
/// the running kernel state + the un-compressed tail (<64B) — padding only
/// ever happens at finalize, so update() stays O(chunk). The Crate variant
/// is the sha2 fallback for hosts without FEAT_SHA256 (and non-aarch64:
/// wasm/x86 keep the pure-Rust route unchanged).
#[derive(Clone)]
pub(crate) enum Sha256Core {
    #[cfg(target_arch = "aarch64")]
    Lookahead {
        state: [u32; 8],
        buf: Vec<u8>,
        total: u64,
    },
    Crate(sha2::Sha256),
}

impl Sha256Core {
    fn new() -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            if crate::sha256_lookahead::sha256_lookahead_available() {
                return Sha256Core::Lookahead {
                    state: [
                        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                        0x1f83d9ab, 0x5be0cd19,
                    ],
                    buf: Vec::with_capacity(128),
                    total: 0,
                };
            }
        }
        use sha2::Digest;
        Sha256Core::Crate(sha2::Sha256::new())
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Sha256Core::Crate(h) => {
                use sha2::Digest;
                h.update(data);
            }
            #[cfg(target_arch = "aarch64")]
            Sha256Core::Lookahead { state, buf, total } => {
                *total += data.len() as u64;
                buf.extend_from_slice(data);
                let mut off = 0;
                while buf.len() - off >= 64 {
                    // SAFETY: [u8; 64] has align 1 and the window is fully
                    // in-bounds (loop condition); FEAT_SHA256 was verified
                    // at construction (sha256_lookahead_available gate).
                    let block = unsafe { &*(buf.as_ptr().add(off) as *const [u8; 64]) };
                    // SAFETY: FEAT_SHA256 verified at construction.
                    unsafe {
                        crate::sha256_lookahead::aarch64::compress(
                            state,
                            std::slice::from_ref(block),
                        )
                    };
                    off += 64;
                }
                if off > 0 {
                    buf.drain(..off);
                }
            }
        }
    }

    fn finalize(&self) -> [u8; 32] {
        match self {
            Sha256Core::Crate(h) => {
                use sha2::Digest;
                h.clone().finalize().into()
            }
            #[cfg(target_arch = "aarch64")]
            Sha256Core::Lookahead { state, buf, total } => {
                let mut st = *state;
                let n = buf.len();
                // FIPS 180-4 padding over the tail: 0x80, zeros, BE bitlen.
                let mut tail = [0u8; 128];
                tail[..n].copy_from_slice(buf);
                tail[n] = 0x80;
                let bitlen = total * 8;
                let padded_len = if n + 9 <= 64 { 64 } else { 128 };
                tail[padded_len - 8..padded_len].copy_from_slice(&bitlen.to_be_bytes());
                let mut off = 0;
                while off < padded_len {
                    let block: &[u8; 64] = unsafe {
                        // SAFETY: tail is 128 bytes; window stays in bounds;
                        // FEAT_SHA256 verified at construction.
                        &*(tail.as_ptr().add(off) as *const [u8; 64])
                    };
                    // SAFETY: FEAT_SHA256 verified at construction.
                    unsafe {
                        crate::sha256_lookahead::aarch64::compress(
                            &mut st,
                            std::slice::from_ref(block),
                        )
                    };
                    off += 64;
                }
                let mut out = [0u8; 32];
                for (i, w) in st.iter().enumerate() {
                    out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
                }
                out
            }
        }
    }
}

/// The algorithms that stream through LiveCore. Kept in lockstep with
/// call_hashlib's live-hasher ctor list minus the shake XOFs.
pub fn live_alg(name: &str) -> bool {
    matches!(
        name,
        "md5"
            | "sha1"
            | "sha224"
            | "sha256"
            | "sha384"
            | "sha512"
            | "sha3_224"
            | "sha3_256"
            | "sha3_384"
            | "sha3_512"
            | "blake2b"
            | "blake2s"
    )
}

fn core_for(name: &str, ds: usize) -> Option<LiveCore> {
    use sha2::Digest as _;
    // gh #365 W8: sha256/md5 construction consults the runtime-dlopen EVP
    // backend FIRST (resolved once per process at first hashlib use; env
    // APX_HASH_BACKEND=rust or a missing dylib => None => the pure-Rust
    // core below serves the identical digest).
    if name == "sha256" {
        if let Some(ctx) = crate::evp_backend::EvpCtx::new(crate::evp_backend::EvpAlg::Sha256) {
            return Some(LiveCore::EvpSha256(ctx));
        }
    } else if name == "md5" {
        if let Some(ctx) = crate::evp_backend::EvpCtx::new(crate::evp_backend::EvpAlg::Md5) {
            return Some(LiveCore::EvpMd5(ctx));
        }
    }
    Some(match name {
        "md5" => {
            use md5::Digest as _;
            LiveCore::Md5(md5::Md5::new())
        }
        "sha1" => {
            use sha1::Digest as _;
            LiveCore::Sha1(sha1::Sha1::new())
        }
        "sha224" => LiveCore::Sha224(sha2::Sha224::new()),
        "sha256" => LiveCore::Sha256(Sha256Core::new()),
        "sha384" => LiveCore::Sha384(sha2::Sha384::new()),
        "sha512" => LiveCore::Sha512(sha2::Sha512::new()),
        "sha3_224" => {
            use sha3::Digest as _;
            LiveCore::Sha3_224(sha3::Sha3_224::new())
        }
        "sha3_256" => {
            use sha3::Digest as _;
            LiveCore::Sha3_256(sha3::Sha3_256::new())
        }
        "sha3_384" => {
            use sha3::Digest as _;
            LiveCore::Sha3_384(sha3::Sha3_384::new())
        }
        "sha3_512" => {
            use sha3::Digest as _;
            LiveCore::Sha3_512(sha3::Sha3_512::new())
        }
        "blake2b" => {
            use blake2::digest::VariableOutput;
            LiveCore::Blake2bVar(blake2::Blake2bVar::new(ds).ok()?)
        }
        "blake2s" => {
            use blake2::digest::VariableOutput;
            LiveCore::Blake2sVar(blake2::Blake2sVar::new(ds).ok()?)
        }
        _ => return None,
    })
}

/// Lowercase hex via the 512-entry two-chars-per-byte table (const-built;
/// the payload is proven ASCII, mint sites use new_ascii where they own the
/// PyString).
pub fn hex_lower(bytes: &[u8]) -> String {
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
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let i = (b as usize) * 2;
        out.push(HEX2[i] as char);
        out.push(HEX2[i + 1] as char);
    }
    out
}

/// Attach a fresh live core to a hasher object (call at CTOR, before the
/// object escapes to Python). `data` is hashed INSIDE the core here — CPython
/// semantics: the ctor hashes its argument once (measured ctor@48KiB ≈ full
/// kernel time), which is what kills both the digest-time full re-walk and
/// the O(n·calls) update hazard.
pub fn attach(obj: &Arc<PyObject>, name: &str, ds: usize, data: &[u8]) -> Option<()> {
    let mut core = core_for(name, ds)?;
    core.feed(data);
    let slot: Locked = Arc::new(Mutex::new(core));
    *obj.native_state.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(slot));
    Some(())
}

fn handle(obj: &Arc<PyObject>) -> Option<Locked> {
    let guard = obj.native_state.lock().unwrap_or_else(|p| p.into_inner());
    guard.as_ref()?.downcast_ref::<Locked>().cloned()
}

/// update(): compress NOW (EVP-style). Returns false when the object has no
/// live core (caller falls back to the old <data> route).
pub fn update(obj: &Arc<PyObject>, data: &[u8]) -> bool {
    let Some(slot) = handle(obj) else {
        return false;
    };
    let mut core = slot.lock().unwrap_or_else(|p| p.into_inner());
    core.feed(data);
    true
}

impl LiveCore {
    /// Feed one chunk into the streaming state (compress-at-update).
    fn feed(&mut self, data: &[u8]) {
        match self {
            LiveCore::Md5(h) => {
                use md5::Digest;
                h.update(data)
            }
            LiveCore::Sha1(h) => {
                use sha1::Digest;
                h.update(data)
            }
            LiveCore::Sha224(h) => {
                use sha2::Digest;
                h.update(data)
            }
            LiveCore::Sha256(h) => h.update(data),
            LiveCore::Sha384(h) => {
                use sha2::Digest;
                h.update(data)
            }
            LiveCore::Sha512(h) => {
                use sha2::Digest;
                h.update(data)
            }
            LiveCore::Sha3_224(h) => {
                use sha3::Digest;
                h.update(data)
            }
            LiveCore::Sha3_256(h) => {
                use sha3::Digest;
                h.update(data)
            }
            LiveCore::Sha3_384(h) => {
                use sha3::Digest;
                h.update(data)
            }
            LiveCore::Sha3_512(h) => {
                use sha3::Digest;
                h.update(data)
            }
            LiveCore::Blake2bVar(h) => {
                use blake2::digest::Update;
                h.update(data)
            }
            LiveCore::Blake2sVar(h) => {
                use blake2::digest::Update;
                h.update(data)
            }
            LiveCore::EvpMd5(ctx) | LiveCore::EvpSha256(ctx) => ctx.update(data),
        }
    }
}

/// digest(): fixed-size cores write straight into a stack array; blake2 Var
/// cores finalize_boxed. Clone-then-finalize: the LIVE state stays usable
/// (CPython: digest() twice, update after digest — pinned).
pub fn digest(obj: &Arc<PyObject>) -> Option<Vec<u8>> {
    let slot = handle(obj)?;
    let core = slot.lock().unwrap_or_else(|p| p.into_inner());
    let out = match &*core {
        LiveCore::Md5(h) => {
            use md5::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha1(h) => {
            use sha1::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha224(h) => {
            use sha2::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha256(h) => h.finalize().to_vec(),
        LiveCore::Sha384(h) => {
            use sha2::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha512(h) => {
            use sha2::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha3_224(h) => {
            use sha3::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha3_256(h) => {
            use sha3::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha3_384(h) => {
            use sha3::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Sha3_512(h) => {
            use sha3::Digest;
            h.clone().finalize().to_vec()
        }
        LiveCore::Blake2bVar(h) => {
            use blake2::digest::VariableOutput;
            h.clone().finalize_boxed().to_vec()
        }
        LiveCore::Blake2sVar(h) => {
            use blake2::digest::VariableOutput;
            h.clone().finalize_boxed().to_vec()
        }
        // gh #365 W8: finalize a DEEP COPY of the EVP ctx (clone above) —
        // the live state stays usable (digest twice, update-after-digest).
        LiveCore::EvpMd5(ctx) => {
            let mut out = vec![0u8; 16];
            ctx.finalize_into(&mut out);
            out
        }
        LiveCore::EvpSha256(ctx) => {
            let mut out = vec![0u8; 32];
            ctx.finalize_into(&mut out);
            out
        }
    };
    Some(out)
}

pub fn hexdigest(obj: &Arc<PyObject>) -> Option<String> {
    Some(hex_lower(&digest(obj)?))
}

/// copy(): a NEW object with an INDEPENDENT core clone (CPython HASH.copy).
pub fn copy_state(src: &Arc<PyObject>, dst: &Arc<PyObject>) -> bool {
    let Some(slot) = handle(src) else {
        return false;
    };
    let core = slot.lock().unwrap_or_else(|p| p.into_inner());
    let cloned: Locked = Arc::new(Mutex::new(core.clone()));
    drop(core);
    *dst.native_state.lock().unwrap_or_else(|p| p.into_inner()) = Some(Box::new(cloned));
    true
}
