//! ap-ir → CPython 3.14 `.pyc` emitter (leaf #351).
//!
//! Pipeline: ap_parse::parse → ap_parse::lower → (ap_ir::Module,
//! ScopeInfoModule) → [`compile_module`] → `.pyc` bytes (16-byte header +
//! marshal payload). Everything the v1 slice does not lower is an explicit
//! [`CpycError::Unsupported`] — the module is NEVER emitted with a silent
//! miscompile (same discipline as ap-codegen-wasm).
//!
//! Format ground truth in plans/cpyc/DESIGN.md (§2), probed against the
//! live 3.14.7 oracle: magic 3627 (`2b 0e 0d 0a`), 16-byte header,
//! marshal v5 code-object field order, localsplus kind flags, per-opcode
//! inline-cache unit counts, linetable and exception-table encodings.

#![forbid(unsafe_code)]

pub mod emitter;
pub mod marshal;
pub mod opcodes;
pub mod scopes;

/// Codegen failure. Anything this leaf does not lower is named here —
/// the .pyc is never emitted for a partially-supported module.
#[derive(Debug, PartialEq, Eq)]
pub enum CpycError {
    /// The IR contains a node this leaf does not lower yet.
    Unsupported(&'static str),
    /// Internal invariant violation (jump fixup, table bounds).
    Bug(&'static str),
}

impl std::fmt::Display for CpycError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CpycError::Unsupported(what) => {
                write!(f, "unsupported construct in the cpyc backend: {what}")
            }
            CpycError::Bug(what) => write!(f, "cpyc internal bug: {what}"),
        }
    }
}

impl std::error::Error for CpycError {}

pub use emitter::compile_module;
