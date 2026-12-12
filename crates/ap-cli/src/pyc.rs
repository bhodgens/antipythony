//! `antipythony build --pyc` — the #351 .pyc distribution verb.
//!
//! Pipeline: ap-parse → ap-ir + ScopeInfoModule →
//! [`ap_codegen_cpyc::compile_module`] → `.pyc` bytes (16-byte header +
//! marshal payload) written to the output path. Byte-stable output (zero
//! mtime/size header): identical source yields identical bytes.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::path::Path;

/// Build a CPython-3.14-loadable `.pyc` from Python source.
///
/// * `source` — the Python source text;
/// * `script_path` — invoked path (its file name feeds `co_filename`);
/// * `out_path` — where the .pyc lands (conventionally `<stem>.pyc`).
///
/// Errors are the CLI's fail-loud strings (SyntaxError / Unsupported / io).
pub fn build_pyc(source: &str, script_path: &str, out_path: &Path) -> Result<(), String> {
    let parsed = ap_parse::parse(source)
        .map_err(|e| format!("antipythony: SyntaxError: {} (line {})", e.message, e.line))?;
    let (module, scopes) =
        ap_parse::lower(&parsed).map_err(|e| format!("antipythony: lower: {e}"))?;

    // co_filename: the FILE NAME (corpus gates pass the case stem).
    let name = Path::new(script_path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| script_path.to_string());

    let bytes = ap_codegen_cpyc::compile_module(&module, &scopes, &name).map_err(|e| match e {
        ap_codegen_cpyc::CpycError::Unsupported(what) => format!(
            "antipythony: build --pyc: {what} (the construct runs under \
             `antipythony run`; the .pyc emitter does not serve it yet — \
             see plans/cpyc/DESIGN.md for the supported slice)"
        ),
        ap_codegen_cpyc::CpycError::Bug(what) => {
            format!("antipythony: build --pyc: internal bug: {what}")
        }
    })?;

    std::fs::write(out_path, &bytes)
        .map_err(|e| format!("antipythony: cannot write {}: {e}", out_path.display()))?;
    Ok(())
}
