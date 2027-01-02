//! ap-ir to Cranelift CLIF, JIT + AoT object files.
//!
//! Leaf 02.05 — tier-1 JIT substrate (see
//! plans/antipythony/02-native-backend/leaves/02.05-native-codegen.md).
//!
//! Pipeline: structured ap-ir → internal [`cfg::Func`] (basic blocks +
//! terminators, pon-ir/ir.rs-shaped, owned ENTIRELY inside this crate —
//! the ap-ir crate itself never changes, per the leaf's structured-IR
//! decision) → Cranelift CLIF → boxed-Value baseline machine code.
//!
//! pon license obligation (leaf T10): the cfg/feedback/osr stages are
//! adapted from pon (github.com/can1357/pon, rev d0a1717) — adapted files
//! carry the attribution header "adapted from pon, Copyright Can Bölük,
//! MIT/Apache-2.0"; license texts live in LICENSES/ (MIT.txt,
//! MIT-pon.txt, Apache-2.0.txt, pon-license-grant-email.txt).
//!
//! Fail-closed discipline: every construct this crate does not lower yet
//! is an explicit [`CodegenError::Unsupported`] — the codegen must never
//! silently miscompile (same port discipline as ap-codegen-wasm).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

pub mod aot;
pub mod link;

pub mod audit_probe;
pub mod cfg;
pub mod clif;
pub mod deopt;
pub mod feedback;
pub mod ghoist;
pub mod infer;
pub mod optimizing;
pub mod osr;
pub mod region;
pub mod runtime;
pub mod tierup;
pub mod worker_stack;

/// Amendment A-4 (gh #352): the opt-in perf-mode profile flag.
///
/// Read ONCE per process at the tier-init seam (jit_hook::init_tier ->
/// [`perf_mode_flags::init`]); codegen consults [`perf_mode_flags::enabled`]
/// at COMPILE time only — a perf-mode region is compiled under the profile
/// the run started with, never toggled mid-process (the amendment's
/// artifact-story anti-goal). Byte-exact (strict) mode is the DEFAULT:
/// `enabled() == false` compiles the exact historical lowering.
pub mod perf_mode_flags {
    use std::sync::atomic::{AtomicU8, Ordering};

    static PERF_MODE: AtomicU8 = AtomicU8::new(0);

    /// Initialize from the resolved flag (true = APX_PERF_MODE=1 / --perf).
    /// Called once from ap-run's tier-init seam; the flag is set once per
    /// process — one profile per run.
    pub fn init(on: bool) {
        PERF_MODE.store(if on { 1 } else { 0 }, Ordering::Relaxed);
    }

    /// Whether the perf-mode profile is active for this process. Codegen
    /// reads this at compile time to select the P1 machine-word lowering.
    pub fn enabled() -> bool {
        PERF_MODE.load(Ordering::Relaxed) == 1
    }
}

/// Codegen failure. Every unsupported construct is explicit — fail-closed,
/// never silent wrong-code (leaf gate).
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum CodegenError {
    /// The IR contains a node this stage does not lower yet.
    Unsupported(&'static str),
    /// An internal CFG verifier rule fired (e.g. PopExcInfo coverage).
    Verify(String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CodegenError::Unsupported(what) => write!(f, "unsupported IR node: {what}"),
            CodegenError::Verify(what) => write!(f, "cfg verifier: {what}"),
        }
    }
}

impl std::error::Error for CodegenError {}

pub use cfg::{lower_fn, Func as CfgFunc};
