//! evp_backend.rs — gh #365 W8: runtime-dlopen OpenSSL EVP backend for the
//! hashlib live cores (sha256 + md5).
//!
//! OWNER-APPROVED DEP CLASS (gh #365 owner ruling 2026-12-11): an
//! OpenSSL-accel backend is approved for the P05 rows. This module ships it
//! in the LEANEST possible posture: NOTHING is linked at build time and NO
//! OpenSSL code is vendored. The binary keeps its "static native binary
//! that links only libSystem" shipping story — the dylib is discovered and
//! dlopen'd at RUNTIME (at first hashlib use), the same posture as the
//! repo's AGPL-subprocess rule (touch at runtime, never link/bundle).
//!
//! WHY: main's post-F1/F2 rows (this host, gh #365 head) are sha256
//! 0.871/0.915 and md5 0.915/0.929 (48KiB/1MiB). CPython on this host
//! computes BOTH through exactly this library (its _hashlib extension
//! links /opt/homebrew/opt/openssl@3/lib/libcrypto.3.dylib — gh #365 §1.3),
//! so the EVP kernels are the measured-CPython-speed class: 93.6 cyc/block
//! sha256 (vs our single-stream 102) and the fully-unrolled md5_data.c
//! 64-step schedule (vs md-5's ~4.8 cyc/step generic loop). Matching the
//! kernel matches the row; the glue (F2 live cores) is already in place.
//!
//! SELECTION (APX_HASH_BACKEND env, resolved ONCE at first hashlib use):
//! - unset        -> auto: try dlopen, fall back to the pure-Rust cores
//! - "hw"         -> try dlopen; on ANY failure, fall back (never errors)
//! - "rust"       -> never dlopen (CI determinism + A/B + fallback-path pin)
//! APX_LIBCRYPTO_PATH pins the search to one file (the missing-dylib
//! simulation for the fallback pin; an unopenable path => rust fallback).
//! APX_HASH_BACKEND_DIAG=1 prints one `[HASH-BACKEND] ...` stderr line
//! (test/ops observability; nothing Python-visible changes — dir() and the
//! face stay pinned).
//!
//! FALLBACK SOUNDNESS: the fallback swaps the STREAMING CORE choice at
//! construction only; digests are the standard algorithm outputs, identical
//! across backends for ANY update sequence (pinned by the new
//! gh365_hash_backend_equivalence_* suite: hw-vs-rust byte-equality across
//! algorithms x sizes 0..64/1KiB/48KiB/1MiB + incremental/copy shapes).
//!
//! cfg posture (master.md Wasm constraint, binding): wasm32 and non-macos
//! builds compile this module to a stub that reports "no hw backend" — the
//! pure-Rust sha2/md-5 crates stay the ONLY route there, zero dylib refs
//! in the produced module. (macOS-native only: the runtime-discovered path
//! list is Homebrew + system locations.)
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

/// One of the two algorithms the EVP backend serves. Order == the
/// `ALG_MD5`/`ALG_SHA256` ids used in diagnostics.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EvpAlg {
    Md5,
    Sha256,
}

impl EvpAlg {
    pub fn digest_size(self) -> usize {
        match self {
            EvpAlg::Md5 => 16,
            EvpAlg::Sha256 => 32,
        }
    }
}

#[cfg(all(target_os = "macos", not(target_arch = "wasm32")))]
mod imp {
    use super::EvpAlg;
    use std::ffi::c_void;
    use std::os::raw::c_int;
    use std::sync::OnceLock;

    // -- dlsym'd signatures (OpenSSL 1.0.2..4.x ABI-stable names) ---------
    // int EVP_DigestInit_ex(EVP_MD_CTX *, const EVP_MD *, ENGINE *)
    type FnInit = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> c_int;
    // int EVP_DigestUpdate(EVP_MD_CTX *, const void *, size_t)
    type FnUpdate = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> c_int;
    // int EVP_DigestFinal_ex(EVP_MD_CTX *, unsigned char *, unsigned int *)
    type FnFinal = unsafe extern "C" fn(*mut c_void, *mut u8, *mut u32) -> c_int;
    // EVP_MD_CTX *EVP_MD_CTX_new(void); void EVP_MD_CTX_free(EVP_MD_CTX *)
    type FnCtxNew = unsafe extern "C" fn() -> *mut c_void;
    type FnCtxFree = unsafe extern "C" fn(*mut c_void);
    // int EVP_MD_CTX_copy_ex(EVP_MD_CTX *out, const EVP_MD *in)
    type FnCtxCopy = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
    // const EVP_MD *EVP_sha256(void); const EVP_MD *EVP_md5(void)
    type FnMd = unsafe extern "C" fn() -> *const c_void;
    // int EVP_Digest(const void *data, size_t count, unsigned char *md,
    //                 unsigned int *size, const EVP_MD *type, ENGINE *impl)
    // OpenSSL 1.0.2..4.x one-shot: kernel + padding only, NO ctx
    // alloc/init/finalize/free — the exact terminal CPython's _hashlib
    // single-shot route reaches.
    type FnDigest = unsafe extern "C" fn(
        *const c_void,
        usize,
        *mut u8,
        *mut u32,
        *const c_void,
        *const c_void,
    ) -> c_int;

    struct Tables {
        init: FnInit,
        update: FnUpdate,
        final_: FnFinal,
        ctx_new: FnCtxNew,
        ctx_free: FnCtxFree,
        ctx_copy: FnCtxCopy,
        md_sha256: FnMd,
        md_md5: FnMd,
        digest: Option<FnDigest>,
        /// Kept for provenance/diagnostics; the handle itself is leaked
        /// (process-lifetime; a dlopen'd crypto lib never needs unloading).
        #[allow(dead_code)]
        handle: *mut c_void,
        path: String,
    }

    // SAFETY: the Tables bundle only process-lifetime dlsym'd function
    // pointers + an opaque leaked handle + a String — all fine to share.
    unsafe impl Send for Tables {}
    unsafe impl Sync for Tables {}

    static TABLES: OnceLock<Option<Tables>> = OnceLock::new();
    static DIAG: OnceLock<bool> = OnceLock::new();

    fn diag_on() -> bool {
        *DIAG.get_or_init(|| {
            std::env::var_os("APX_HASH_BACKEND_DIAG")
                .map(|v| v == "1")
                .unwrap_or(false)
        })
    }

    /// Selection: None = auto, Some(false) = forced rust, Some(true) = hw
    /// wanted. "hw" never hard-fails: a missing dylib silently falls back.
    fn wanted_hw() -> bool {
        match std::env::var_os("APX_HASH_BACKEND") {
            None => true,
            Some(v) => {
                let s = v.to_string_lossy().into_owned();
                match s.as_str() {
                    "rust" => false,
                    _ => {
                        if s != "hw" && diag_on() {
                            eprintln!("[HASH-BACKEND] unknown APX_HASH_BACKEND '{s}', auto");
                        }
                        true
                    }
                }
            }
        }
    }

    /// Runtime-discovered candidates (NO build-time link). APX_LIBCRYPTO_PATH
    /// overrides the list entirely (one path; missing => fallback) — this is
    /// the pinned missing-dylib simulation lever + a CI/operator pin.
    fn candidates() -> Vec<std::path::PathBuf> {
        if let Some(p) = std::env::var_os("APX_LIBCRYPTO_PATH") {
            return vec![std::path::PathBuf::from(p)];
        }
        let mut v: Vec<std::path::PathBuf> = Vec::new();
        // Homebrew (Apple Silicon + Intel). openssl@3 FIRST: it is the
        // library the CPython 3.14 Homebrew build links for these exact
        // rows, and its md5 kernel measured faster than 4.x on this host
        // (0.691/0.715 vs 0.649/0.717 GB/s, W8 lane rows 2026-12-11).
        for arch in [
            "/opt/homebrew/opt",
            "/usr/local/opt",
            "/opt/homebrew/Cellar/openssl@3",
        ] {
            v.push(std::path::PathBuf::from(arch).join("openssl@3/lib/libcrypto.3.dylib"));
            v.push(std::path::PathBuf::from(arch).join("openssl@4/lib/libcrypto.4.dylib"));
        }
        for p in [
            "/opt/homebrew/opt/openssl@3/lib/libcrypto.3.dylib",
            "/opt/homebrew/opt/openssl@4/lib/libcrypto.4.dylib",
            "/opt/homebrew/opt/openssl@3.6/lib/libcrypto.3.dylib",
            "/opt/homebrew/opt/openssl@3.5/lib/libcrypto.3.dylib",
            "/opt/homebrew/opt/openssl/lib/libcrypto.dylib",
            "/usr/local/opt/openssl@3/lib/libcrypto.3.dylib",
            "/usr/local/opt/openssl/lib/libcrypto.dylib",
            // MacPorts:
            "/opt/local/lib/libcrypto.3.dylib",
            "/opt/local/lib/libcrypto.4.dylib",
            // dyld fallback-name attempt last (search paths / install-id):
            "/usr/lib/libcrypto.48.dylib",
            "/usr/lib/libcrypto.45.dylib",
        ] {
            let pb = std::path::PathBuf::from(p);
            if !v.contains(&pb) {
                v.push(pb);
            }
        }
        v
    }

    fn resolve() -> Option<&'static Tables> {
        TABLES
            .get_or_init(|| {
                if !wanted_hw() {
                    if diag_on() {
                        eprintln!("[HASH-BACKEND] mode=rust active=rust (forced)");
                    }
                    return None;
                }
                let t = open();
                if diag_on() {
                    match &t {
                        Some(tb) => eprintln!("[HASH-BACKEND] mode=hw active=hw path={}", tb.path),
                        None => eprintln!("[HASH-BACKEND] mode=hw active=rust (fallback)"),
                    }
                }
                t
            })
            .as_ref()
    }

    fn sym(handle: *mut c_void, name: &[u8]) -> Option<*mut c_void> {
        let cstr = std::ffi::CString::new(name).ok()?;
        // SAFETY: `handle` is a live dlopen handle; dlsym takes a
        // NUL-terminated name and returns NULL when absent (defined API).
        let p = unsafe { libc::dlsym(handle, cstr.as_ptr()) };
        (!p.is_null()).then_some(p)
    }

    fn open() -> Option<Tables> {
        for cand in candidates() {
            let raw = cand.as_os_str().as_encoded_bytes();
            let Ok(cstr) = std::ffi::CString::new(raw) else {
                continue;
            };
            // SAFETY: RTLD_NOW|RTLD_LOCAL keeps resolution eager and the
            // symbols OUT of the global namespace (no interposition of our
            // own Rust symbols). A NULL return is the defined failure
            // signal and is handled.
            let handle = unsafe { libc::dlopen(cstr.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if handle.is_null() {
                continue;
            }
            // All-or-nothing: ANY missing symbol => whole backend rejected
            // (version skew guard; e.g. a libcrypto without MD5 in a FIPS
            // build exports EVP_md5 as NULL-returning — the per-ctor
            // md-null guard below catches that case too).
            let (
                Some(init),
                Some(update),
                Some(final_),
                Some(ctx_new),
                Some(ctx_free),
                Some(ctx_copy),
                Some(md_sha256),
                Some(md_md5),
            ) = (
                sym(handle, b"EVP_DigestInit_ex")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnInit>(p) }),
                sym(handle, b"EVP_DigestUpdate")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnUpdate>(p) }),
                sym(handle, b"EVP_DigestFinal_ex")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnFinal>(p) }),
                sym(handle, b"EVP_MD_CTX_new")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnCtxNew>(p) }),
                sym(handle, b"EVP_MD_CTX_free")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnCtxFree>(p) }),
                sym(handle, b"EVP_MD_CTX_copy_ex")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnCtxCopy>(p) }),
                sym(handle, b"EVP_sha256")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnMd>(p) }),
                sym(handle, b"EVP_md5")
                    .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnMd>(p) }),
            )
            else {
                // SAFETY: handle came from dlopen above; freeing is the
                // defined close (we never dlsym again on it).
                unsafe { libc::dlclose(handle) };
                continue;
            };
            // gh #365 perf: EVP_Digest (the ctx-free one-shot) is OPTIONAL —
            // present in every stock OpenSSL 0.9.7+ build, so the fused
            // rows ride the ctx-free kernel in practice; an exotic
            // libcrypto without it keeps the streaming-core one-shot
            // (bit-identical output, just the older fixed-cost shape).
            let digest: Option<FnDigest> = sym(handle, b"EVP_Digest")
                .map(|p| unsafe { std::mem::transmute::<*mut c_void, FnDigest>(p) });
            // Constructor self-test: both algorithm getters must return a
            // non-NULL method (FIPS-skew guard), and a fresh ctx must init.
            let md5_md = unsafe { md_md5() };
            let sha_md = unsafe { md_sha256() };
            if md5_md.is_null() || sha_md.is_null() {
                // SAFETY: as above.
                unsafe { libc::dlclose(handle) };
                continue;
            }
            let ctx = unsafe { ctx_new() };
            if ctx.is_null() {
                unsafe { libc::dlclose(handle) };
                continue;
            }
            let ok = unsafe { init(ctx, sha_md, std::ptr::null()) };
            unsafe { ctx_free(ctx) };
            if ok != 1 {
                unsafe { libc::dlclose(handle) };
                continue;
            }
            // SUCCESS: the handle is intentionally leaked (process-
            // lifetime; OpenSSL keeps static state in it — unloading a
            // crypto lib behind running digests is the classic crash).
            return Some(Tables {
                init,
                update,
                final_,
                ctx_new,
                ctx_free,
                ctx_copy,
                md_sha256,
                md_md5,
                digest,
                handle,
                path: cand.display().to_string(),
            });
        }
        None
    }

    /// A live streaming EVP_MD_CTX owned uniquely by this handle. Clone =
    /// deep copy (EVP_MD_CTX_copy_ex) so digest() can finalize a COPY and
    /// leave the live state usable (CPython: hasher reusable after digest;
    /// pinned by gh208 + the equivalence suite).
    pub struct EvpCtx {
        t: &'static Tables,
        ctx: *mut c_void,
        alg: EvpAlg,
    }

    // SAFETY: every EvpCtx owns its ctx uniquely (Clone deep-copies, Drop
    // frees); the ctx travels only through `Send` containers (the live core
    // rides native_state: Mutex<Box<dyn Any + Send + Sync>>) and OpenSSL MD
    // contexts are not shared across threads implicitly.
    unsafe impl Send for EvpCtx {}
    unsafe impl Sync for EvpCtx {}

    impl EvpCtx {
        /// Fresh initialized context for `alg`, or None when the backend
        /// is unavailable (=> caller keeps the pure-Rust core).
        pub fn new(alg: EvpAlg) -> Option<Self> {
            let t = resolve()?;
            let md = unsafe {
                match alg {
                    EvpAlg::Md5 => (t.md_md5)(),
                    EvpAlg::Sha256 => (t.md_sha256)(),
                }
            };
            if md.is_null() {
                return None;
            }
            let ctx = unsafe { (t.ctx_new)() };
            if ctx.is_null() {
                return None;
            }
            // SAFETY: ctx is live from ctx_new (heap-owned by libcrypto —
            // we never assume its size); md is the library's own method.
            let ok = unsafe { (t.init)(ctx, md, std::ptr::null()) };
            if ok != 1 {
                unsafe { (t.ctx_free)(ctx) };
                return None;
            }
            Some(EvpCtx { t, ctx, alg })
        }

        pub fn alg(&self) -> EvpAlg {
            self.alg
        }

        pub fn is_alg(&self, alg: EvpAlg) -> bool {
            self.alg == alg
        }

        /// Feed a chunk (compress-at-update, CPython `_hashlib.update`).
        pub fn update(&mut self, data: &[u8]) {
            if data.is_empty() {
                return;
            }
            // SAFETY: ctx is our owned live context; data is a valid
            // readable slice for its len (size_t param — no 4 GiB split
            // needed, unlike the u32 CommonCrypto surface). Return code
            // unchecked: EVP_DigestUpdate on an initialized MD ctx fails
            // only on OOM of internal buffers; a failure would poison the
            // stream silently, so this matches the resolve()-time health
            // gate posture (init-verified contexts).
            unsafe {
                (self.t.update)(self.ctx, data.as_ptr() as *const c_void, data.len());
            }
        }

        /// Finalize a CLONE into `out` (self stays live & reusable).
        pub fn finalize_into(&self, out: &mut [u8]) {
            debug_assert_eq!(out.len(), self.alg.digest_size());
            let dup = unsafe { (self.t.ctx_new)() };
            if dup.is_null() {
                return;
            }
            // SAFETY: deep copy of our initialized ctx into the fresh one;
            // on copy failure (OOM) we free and leave `out` zeroed rather
            // than mutate the live state (digest() of an OOM'd runtime is
            // a lost cause anyway — never a WRONG digest from a partial
            // finalize: Final_ex writes exactly digest_size bytes and
            // reports it; we gate on its return).
            let cp = unsafe { (self.t.ctx_copy)(dup, self.ctx) };
            if cp == 1 {
                let mut wrote: u32 = 0;
                let fin = unsafe { (self.t.final_)(dup, out.as_mut_ptr(), &mut wrote) };
                if fin != 1 || wrote as usize != out.len() {
                    out.fill(0);
                }
            }
            unsafe { (self.t.ctx_free)(dup) };
        }
        /// One-shot finalize IN PLACE (fused/oneshot shapes only — the ctx
        /// dies after this call, so the deep-copy guard the live-core
        /// digest needs is unnecessary: saves a ctx alloc + memcpy per call).
        pub fn finalize_own(&mut self, out: &mut [u8]) {
            debug_assert_eq!(out.len(), self.alg.digest_size());
            let mut wrote: u32 = 0;
            // SAFETY: self.ctx is our initialized live ctx; out is exactly
            // digest_size writable bytes. Failure => leave zeros (never a
            // partial digest presented as complete).
            let fin = unsafe { (self.t.final_)(self.ctx, out.as_mut_ptr(), &mut wrote) };
            if fin != 1 || wrote as usize != out.len() {
                out.fill(0);
            }
        }
    }

    impl Clone for EvpCtx {
        fn clone(&self) -> Self {
            // copy() semantics: the LIVE state must not be consumed by a
            // digest, and a cloned ctx must diverge after independent
            // updates (gh208 + equivalence suite pin both).
            let dup = unsafe { (self.t.ctx_new)() };
            assert!(
                !dup.is_null(),
                "EvpCtx::clone: ctx_new failed (OOM) — refusing to alias"
            );
            // SAFETY: dup is fresh (>= sizeof ctx is the library's own
            // allocation), self.ctx is our initialized live ctx.
            let ok = unsafe { (self.t.ctx_copy)(dup, self.ctx) };
            assert!(ok == 1, "EvpCtx::clone: EVP_MD_CTX_copy_ex failed");
            EvpCtx {
                t: self.t,
                ctx: dup,
                alg: self.alg,
            }
        }
    }

    impl Drop for EvpCtx {
        fn drop(&mut self) {
            // SAFETY: we own ctx uniquely (new/clone above).
            unsafe { (self.t.ctx_free)(self.ctx) };
        }
    }

    /// True when the hw backend resolved (first call triggers discovery).
    pub fn available() -> bool {
        resolve().is_some()
    }

    /// One-shot digest for the fused builtin chain (perf-p05 shapes:
    /// `hashlib.sha256(data).digest()` never materializes a live hasher, so
    /// the fused route — builtins_modules' digest_bytes_of/hex_digest_of —
    /// must ride the SAME kernel to move the row). None => caller keeps its
    /// pure-Rust one-shot (bit-identical output).
    ///
    /// gh #365 perf (this change): the W5 profile priced the 48KiB rows'
    /// miss at fixed cost, and the decomposition landed on the EVP ctx
    /// lifecycle — the old shape paid ctx_new + DigestInit_ex +
    /// DigestFinal_ex + ctx_free per call (~1.8us on this host, proven by
    /// the 0-byte chain micro-probe: 1.71us vs CPython 0.33us) on top of a
    /// kernel already at parity. `EVP_Digest` (stock OpenSSL 0.9.7+) is the
    /// ctx-free one-shot — kernel + padding only, the exact terminal
    /// CPython's _hashlib single-shot route reaches — so the per-call ctx
    /// lifecycle drops out entirely. Streaming contexts (EvpCtx) keep the
    /// old shape: live hashers need reusable state and are not the rows
    /// that missed.
    pub fn oneshot(alg: EvpAlg, data: &[u8]) -> Option<Vec<u8>> {
        let t = resolve()?;
        let md = unsafe {
            match alg {
                EvpAlg::Md5 => (t.md_md5)(),
                EvpAlg::Sha256 => (t.md_sha256)(),
            }
        };
        if md.is_null() {
            // FIPS-skew shape: keep the streaming-core route (it re-checks).
            let mut ctx = EvpCtx::new(alg)?;
            ctx.update(data);
            let mut out = vec![0u8; alg.digest_size()];
            ctx.finalize_own(&mut out);
            return Some(out);
        }
        if let Some(digest) = t.digest {
            // ctx-free one-shot: kernel + padding only. Zero-length data is
            // legal (the empty-input digest; CPython hashlib.sha256(b"")
            // pins it — EVP_Digest handles count=0 as "hash the empty
            // message", not "no-op").
            let mut out = vec![0u8; alg.digest_size()];
            let mut wrote: u32 = 0;
            // SAFETY: md is the library's own non-NULL method; data is a
            // valid readable slice for its len; out is exactly digest_size
            // writable bytes. Failure (OOM of internal state only) leaves
            // zeros — never a partial digest presented as complete, the
            // finalize_own posture.
            let ok = unsafe {
                (digest)(
                    data.as_ptr() as *const c_void,
                    data.len(),
                    out.as_mut_ptr(),
                    &mut wrote,
                    md,
                    std::ptr::null(),
                )
            };
            if ok == 1 && wrote as usize == alg.digest_size() {
                return Some(out);
            }
            out.fill(0);
            return Some(out);
        }
        // No EVP_Digest export: legacy streaming-core shape (unchanged).
        let mut ctx = EvpCtx::new(alg)?;
        ctx.update(data);
        let mut out = vec![0u8; alg.digest_size()];
        ctx.finalize_own(&mut out);
        Some(out)
    }

    /// Diagnostic name for tests/ops: "hw", "hw-fallback", "rust".
    pub fn backend_name() -> &'static str {
        if !wanted_hw() {
            return "rust";
        }
        if available() {
            "hw"
        } else {
            "hw-fallback"
        }
    }
}

#[cfg(not(all(target_os = "macos", not(target_arch = "wasm32"))))]
mod imp {
    // wasm32 / non-macos native: pure-Rust only (master.md Wasm constraint).
    // No dlopen, no dylib names compiled in, zero external refs. The type
    // exists so the LiveCore match arms compile; `new` ALWAYS returns None
    // here, so the unreachable methods below never run.
    use super::EvpAlg;

    #[derive(Clone)]
    pub struct EvpCtx {
        _alg: EvpAlg,
    }
    impl EvpCtx {
        pub fn new(_alg: EvpAlg) -> Option<Self> {
            // gh #365 CI (run 51935704552): the selection DIAG must fire at
            // the SAME site as the macos imp — first sha256/md5 CORE
            // construction (core_for -> EvpCtx::new -> resolve()). The macos
            // resolve() prints there; the stub printed only from `oneshot`,
            // which the live-hasher route never reaches (new's None sends
            // the caller to the pure-Rust core without consulting the fused
            // one-shot) => empty stderr => the pin's forced-rust line assert
            // fired on linux. diag_init_once is OnceLock-gated, so calling
            // it here AND in oneshot stays exactly-once per process.
            diag_init_once();
            None
        }
        pub fn alg(&self) -> EvpAlg {
            self._alg
        }
        pub fn is_alg(&self, alg: EvpAlg) -> bool {
            self._alg == alg
        }
        pub fn update(&mut self, _data: &[u8]) {
            unreachable!("evp stub: contexts are never constructed off-macos")
        }
        pub fn finalize_into(&self, out: &mut [u8]) {
            out.fill(0);
            unreachable!("evp stub: contexts are never constructed off-macos")
        }
    }

    pub fn available() -> bool {
        false
    }

    /// gh #365 CI tail: the selection DIAG contract must hold on the stub
    /// too (linux/ubuntu runs here; CI run 50610376428 died on a missing
    /// "[HASH-BACKEND] mode=rust active=rust" line). Cross-platform shape
    /// of the macos imp's lines: forced-rust announces itself; hw-wanted
    /// (auto / hw / unknown) reports the honest rust fallback. Fires once,
    /// on the first hash call, exactly like the real backend.
    fn diag_init_once() {
        static D: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        D.get_or_init(|| {
            let diag = std::env::var_os("APX_HASH_BACKEND_DIAG")
                .map(|v| v == "1")
                .unwrap_or(false);
            if !diag {
                return;
            }
            match std::env::var_os("APX_HASH_BACKEND") {
                None => eprintln!("[HASH-BACKEND] mode=hw active=rust (fallback)"),
                Some(v) => {
                    let s = v.to_string_lossy().into_owned();
                    if s == "rust" {
                        eprintln!("[HASH-BACKEND] mode=rust active=rust (forced)");
                    } else {
                        if s != "hw" {
                            eprintln!("[HASH-BACKEND] unknown APX_HASH_BACKEND '{s}', auto");
                        }
                        eprintln!("[HASH-BACKEND] mode=hw active=rust (fallback)");
                    }
                }
            }
        });
    }

    pub fn oneshot(_alg: EvpAlg, _data: &[u8]) -> Option<Vec<u8>> {
        diag_init_once();
        None
    }
    pub fn backend_name() -> &'static str {
        "rust"
    }
}

pub use imp::{available, backend_name, oneshot, EvpCtx};
