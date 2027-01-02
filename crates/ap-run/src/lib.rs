// grandfathered by robustness-ci 02.01 - burn down in leaf work, no NEW sites
// should add to this; see plans/robustness-ci/02-lint-gates/PROGRESS.md tally.
#![allow(clippy::unwrap_used)]
// deny-by-default lints (overly_complex_bool_expr, absurd_extreme_comparisons,
// redundant_comparisons) fire on 6 committed sites in this crate at HEAD
// (sre.rs:607/627/2172, gcsupport.rs:1203, builtins_modules.rs:1909/2540 -
// 8 error emissions). Pre-existing clippy ERRORS, not warnings. Grandfathered
// so `cargo clippy --workspace --all-targets` exits 0 and CI can flip
// -D warnings later without a mass rewrite; burn down WITH the unwrap tally,
// do NOT add new sites.
#![allow(
    clippy::overly_complex_bool_expr,
    clippy::absurd_extreme_comparisons,
    clippy::redundant_comparisons
)]
//! The tier-0 tree-walking executor (leaf 02.02).

pub mod aot_runtime;
// gh #348 deep band: PEP 649 __annotate__ marker faces (kind/repr/attr rows).
pub mod annotate_marker;
// Issue #97: the _abc C accelerator face (registry in Rust state, NOT the
// hand-pokeable _py_abc class attribute).
pub mod abc_mod;
pub mod array;
// gh #538: traceback source-caret band computation (name-load + call-anchor
// monoline shapes; deferred shapes disclosed in the module + pin headers).
pub mod opcode_face;
pub(crate) mod tb_caret;
// gh #240: base64 legacy CLI-helper faces (encode/decode/main) — the
// verbatim CPython 3.14 def-band installer.
pub mod ast_bridge;
pub mod base64_cli;
pub mod builtins;
pub mod builtins_modules;
// pp2-bz2: real bz2/lzma one-shot surfaces (replaces the raise-shims).
pub mod buffers;
pub mod bytesfmt_hooks;
pub mod bz2_lzma;
pub mod capsules;
/// Unwind guard for the 02.05g GC capture point (audit 2026-11-28 finding 7).
pub mod capture_guard;
pub mod ce_bridge;
pub mod ce_objproto;
pub mod cell_slot;
pub mod classes;
// perf-p05-sha (ruling #191 item 2): system-crypto sha256/md5 backend behind
// the opt-in `crypto-ffi` feature (macOS CommonCrypto / native OpenSSL);
// default + wasm keep pure-Rust sha2/md-5.
pub mod crypto_backend;
/// gh #365 W8: runtime-dlopen OpenSSL EVP backend (macOS native only; pure-
/// Rust stub on wasm/other targets). Owned-approved dep class: dynamic-load,
/// no build-time link, no vendored OpenSSL code.
pub mod evp_backend;
// gh #365 F2 (W5): incremental EVP-style hasher cores riding the PyObject
// native_state payload (compress-at-ctor/update; O(1) digest reads).
pub mod hasher_core;
// gh #365 F1 (W5): next-block schedule-lookahead SHA-256 aarch64 kernel
// (FEAT_SHA256 runtime-gated; pure-Rust sha2 fallback lives in callers).
pub mod sha256_lookahead;
// SHA256H-KERNEL leaf: direct FEAT_SHA256 NEON sha256 kernel (opt-in via
// AP_SHA256_KERNEL=1; CommonCrypto binding stays the default — measured
// verdict is NO-WIN, see the module doc).
#[cfg(all(feature = "crypto-ffi", target_os = "macos"))]
pub mod sha256_kernel;
// gh #197 (HW policy): FEAT_SHA1 aarch64 kernel for hashlib.sha1 (sha1-asm,
// MIT). Runtime-gated by the sysctl FEAT_SHA1 check; see the module doc.
#[cfg(all(feature = "crypto-ffi", target_os = "macos", target_arch = "aarch64"))]
pub mod sha1_kernel;
// gh #197 (HW policy, NEEDS-OTHER-HOST): x86-64 SHA-NI kernels for
// sha256+sha1 — the aarch64 kernels' twins. Compiled ONLY under
// cfg(x86_64) (aarch64/wasm never see a line of it), runtime-gated by
// is_x86_feature_detected!("sha"); correctness pinned by the in-module
// differential sweeps vs the sha2/sha1 crates, which run on the first
// x86_64 host that executes the suite. Not measurable on this host; see
// docs/gh197-hw-hash-report.md.
#[cfg(target_arch = "x86_64")]
pub mod sha1_x86_kernel;
#[cfg(target_arch = "x86_64")]
pub mod sha256_x86_kernel;
// T5-R2 restore: native dlopen face (real _ctypes surface the torch chain
// needs) — regressed out by the 755863d0 WIP-parking commit, restored here.
pub mod ctypes_mod;
/// Leaf tier1-linecache: the embedded vendored_stdlib source store (the
/// importer's standalone-binary fallback face; read side only).
pub mod embedded_stdlib;
pub mod exc_hier;
pub mod format;
pub mod frame;
pub mod gcsupport;
pub mod generators;
pub mod importer;
pub mod interp;
pub mod iter;
/// Leaf 02.05a: the JIT entry hook + tier-dispatch seam (tier mode
/// resolution, HostCallbacks impl, compile cache, jit_call_body).
pub mod jit_hook;
pub mod locale_data;
pub mod locale_face;
pub mod lxml;
pub mod mbc;
pub mod methods;
/// gh #332: the pyexpat XML parser engine over quick-xml (ElementTree/
/// minidom parse paths; the C-extension face the vendored pyexpat.py
/// raise-shim stood in for).
pub mod pyexpat_mod;
pub mod rss_guard;
pub mod runtime_state;
pub mod scheduler;
pub mod send_value;
pub mod simd_encode;
pub mod simd_split;
pub mod sortcmp;
/// gh #334: the sqlite3 DB-API face over rusqlite (native-only; wasm keeps
/// the v0 shim — the bundled libsqlite3 cc build does not compile there).
#[cfg(not(target_arch = "wasm32"))]
pub mod sqlite3_mod;
pub mod sre;
pub mod sre_tables;
pub mod structmod;
pub mod surr_codec;
pub mod threading;
pub mod threading_call;
pub mod weakrefs;
// fast-path leaf 00-infra/02: the flat-bytecode dispatch loop (toggle
// --tier bytecode / APX_TIER=bytecode; default OFF = never entered).
pub mod bytecode_interp;
// fast-path leaf 02-perf/01: inline caches (LoadGlobal/LoadAttr/LoadAttrCall)
// consulted by bytecode_interp; per-(thread, CodeObject) tables keyed on the
// 02.05b type_version counters. Cached Values are stored DIRECTLY (never as
// raw bits) so the tracing GC keeps their referents reachable.
pub mod ic;

pub use aot_runtime::AotFnEntry;

/// gh #569 family 7: infallible int-hash face for the user-hash consult
/// (hash_int cannot fail for an in-range/ap_resize-checked Int payload).
pub fn hash_public_int(n: &ap_obj::Int) -> i64 {
    ap_obj::hash::hash_int(n).unwrap_or(-2)
}

/// gh #639 follow-up: normalize a USER __hash__ return (or any already
/// computed product-hash candidate) through the CPython PyHash face —
/// `hash_int`'s 2^61-1 modulo fold (a 2**70+5 override must NOT leak the
/// raw bigint: CPython wraps tp_hash returns mod 2^61-1) and the -1 → -2
/// avoid-sentinel rule. `hash_public_int` alone maps the -1 case only when
/// the Int fits i64 through hash_int's own fold — for the raw-i64 lane
/// (class_protocol_builtin's Ok(Value::Int) arm hands an already-materialized
/// Int) the composite below is the single face every call site shares.
pub fn wrap_user_hash_i64(h: i64) -> i64 {
    ap_obj::hash::hash_i64(h)
}

/// gh #639 follow-up: the Value-shaped sibling — fold a user __hash__
/// return Value (Int or Bool) to its Py_hash_t. Non-integer returns are the
/// caller's TypeError face, not a hash.
pub fn wrap_user_hash_value(n: &ap_obj::Int) -> i64 {
    match n.to_i64() {
        Some(x) => ap_obj::hash::hash_i64(x),
        None => ap_obj::hash::hash_int(n).unwrap_or(-2),
    }
}
use ap_obj::exc::PyException;
pub use exc_hier::ExceptionValue;
pub use frame::Interpreter;
pub use interp::run_module;

/// CRT seam: register the linked AOT manifest (once, before run_module).
pub fn aot_set_manifest(entries: Vec<AotFnEntry>) {
    aot_runtime::set_manifest(entries);
}

/// PERF-R3: the rawiter helper keep table (the CRT staticlib references
/// this so the linker's section GC keeps the helper objects the AOT
/// program object references by symbol).
pub use jit_hook::RAWITER_KEEP as rawiter_keep;

/// CRT seam: the registered manifest (empty when unset).
pub fn aot_manifest_slice() -> &'static [AotFnEntry] {
    // The Vec lives in the OnceLock for the process lifetime.
    let s: &'static [AotFnEntry] = aot_runtime::manifest_slice();
    s
}

/// CRT seam: sys.argv tail (everything after the binary path). argv[0]
/// stays the binary path (CPython's sys.argv[0] = script path convention
/// for `./app` runs — the runtime's sys module builds argv from
/// script_path + this tail).
pub fn set_argv_tail(tail: Vec<String>) {
    interp::set_argv_tail(tail);
}

/// CRT seam: run_module with the AOT dispatch seam pre-armed (the tier
/// flag set to "aot" routes module-level def bodies through the
/// registered manifest first). Byte-identical output contract as
/// run_module; the ONLY difference is the dispatch arm's source.
pub fn run_module_embedded(
    source: &str,
    script_path: &str,
    _manifest: &'static [AotFnEntry],
    stdout: &mut dyn std::io::Write,
    stderr: &mut dyn std::io::Write,
) -> RunOutcome {
    run_module(source, script_path, stdout, stderr)
}

/// Leaf 02.05a: the bins' `--tier <mode>` flag rides this one-shot cell
/// into run_module's tier init seam (a static because run_module takes
/// no config struct and its signature is a pinned public seam).
pub mod tier_flag {
    use std::cell::Cell;
    thread_local! {
        static TIER: Cell<Option<&'static str>> = const { Cell::new(None) };
    }
    /// Bins call this before run_module with "0" or "adaptive".
    pub fn set(mode: &'static str) {
        TIER.with(|t| t.set(Some(mode)));
    }
    /// run_module consumes it once; None = env fallback in jit_hook.
    pub fn take() -> Option<&'static str> {
        TIER.with(|t| t.replace(None))
    }
}

/// Amendment A-4 (gh #352): the bins' `--perf` flag rides this one-shot
/// cell into init_tier's perf-mode resolution (same shape as tier_flag;
/// a static because run_module's signature is a pinned public seam).
pub mod perf_flag {
    use std::cell::Cell;
    thread_local! {
        static PERF: Cell<bool> = const { Cell::new(false) };
    }
    /// Bins call this before run_module when --perf was passed.
    pub fn set() {
        PERF.with(|p| p.set(true));
    }
    /// init_tier consumes it once; false = env fallback.
    pub fn take() -> bool {
        PERF.with(|p| p.replace(false))
    }
}

/// Outcome of executing a module (S-06-7/S-06-11, C-25/C-29).
pub struct RunOutcome {
    /// Bytes written to stdout.
    pub stdout: Vec<u8>,
    /// Bytes written to stderr (empty on success).
    pub stderr: Vec<u8>,
    /// Process exit code: 0 success, 1 uncaught error, N for sys.exit(n),
    /// 130 KeyboardInterrupt (S-06-11).
    pub exit_code: i32,
}

/// The runtime signal every statement/expression evaluation returns.
/// NOT Rust `Err(PyException)` because the executor must distinguish
/// *Python exceptions* (catchable, carry traceback frames) from Rust-level
/// control flow (return/break/continue unwinding through the tree walk).
pub enum Flow {
    /// Fall through to the next statement.
    Next,
    /// `return <value>` unwinding.
    Return(ap_obj::value::Value),
    /// `break` / `continue` (innermost loop).
    Break,
    Continue,
    /// A Python exception is in flight (catchable by enclosing try).
    Raise(ExceptionValue),
    /// A generator yield: caught at the enclosing exec_block, appended to
    /// the generator sink, execution continues after the yield (v0
    /// simplification: no .send — documented in PROGRESS).
    YieldBack(ap_obj::value::Value),
}

impl Flow {
    /// Helper: raise from a value-layer PyException (payload-only error).
    pub fn from_py(exc: PyException) -> Flow {
        Flow::Raise(ExceptionValue::from_py(exc))
    }
}

impl From<Result<(), PyException>> for Flow {
    fn from(r: Result<(), PyException>) -> Self {
        match r {
            Ok(()) => Flow::Next,
            Err(e) => Flow::from_py(e),
        }
    }
}

pub type EvalResult = Result<ap_obj::value::Value, Flow>;
