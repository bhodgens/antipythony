//! t5_docstr_differential — T5 docstr leaf (gh #185).
//!
//! RED-first differential pin: a module-level C function (a layout
//! PyCFunctionObject block, ml_doc NULL) receives add_docstring — the
//! numpy `add_docstring(fn, doc)` / torch `_torch_docs.py
//! add_docstr(torch.abs, ...)` receiver shape whose MISS stopped the torch
//! chain with "TypeError: don't know how to add docstring to type ..." —
//! then the doc is read back C-side (POST_FN_DOC) and Python-side
//! (PY_FN_DOC: the m_ml->ml_doc face). Byte-exact vs CPython 3.14.7.
//!
//! The FromSpec-TYPE arm's PYTHON-side __doc__ readback is the leaf's
//! filed residual (the C-side POST_TYPE_DOC write-face marker is pinned;
//! the python read of a FromSpec class's __doc__ misses — see the
//! session record NEXT-T5-DOCSTR.md).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::path::{Path, PathBuf};
use std::process::Command;

fn antipythony() -> String {
    // config-redirect ladder (shared helper): CARGO_TARGET_DIR first, else the
    // workspace .cargo/config.toml target-dir (probe_bin.rs::target_root).
    let p = std::env::var("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| probe_bin::target_root())
        .join("release")
        .join("antipythony");
    p.to_string_lossy().into_owned()
}

fn scratch_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = std::env::temp_dir().join(format!(
        "apcli-t5docstr-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn cpy_compile_args() -> Option<(String, String)> {
    let inc = Command::new("python3.14-config")
        .arg("--includes")
        .output()
        .ok()?;
    let ld = Command::new("python3.14-config")
        .arg("--ldflags")
        .arg("--embed")
        .output()
        .ok()?;
    if !(inc.status.success() && ld.status.success()) {
        return None;
    }
    Some((
        String::from_utf8_lossy(&inc.stdout).trim().to_string(),
        String::from_utf8_lossy(&ld.stdout).trim().to_string(),
    ))
}

#[test]
fn t5_docstr_pycfunc_arm_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join("docstr.c");
    assert!(src.is_file(), "missing {}", src.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, _ldflags)) = cpy_compile_args() else {
        return; // python3.14-config absent — clean skip (suite convention).
    };
    let dir = scratch_dir("d1");
    let dir_str = dir.to_string_lossy().to_string();

    // Antipythony arm: the build-ext verb (module name docstr).
    let dc = dir.join("docstr.c");
    std::fs::copy(&src, &dc).expect("copy docstr.c");
    let ap_so = dir.join("libdocstr.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&dc)
        .arg("-o")
        .arg(&ap_so)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .expect("spawn antipythony build-ext");
    assert!(
        out.status.success(),
        "build-ext failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ap_so.is_file(), "verb wrote no {}", ap_so.display());

    // CPython arm: real Python.h.
    let cpy_so = dir.join("docstr.so");
    let ce_examples = root.join("tests").join("ce-examples");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&ce_examples)
        .arg("-O2")
        .arg(&dc)
        .arg("-o")
        .arg(&cpy_so)
        // -undefined dynamic_lookup is darwin-ld-only; on linux the embed
        // ldflags already link libpython.
        .args(if cfg!(target_os = "macos") {
            vec!["-undefined".to_string(), "dynamic_lookup".to_string()]
        } else {
            Vec::new()
        })
        .output()
        .expect("spawn cc (CPython arm)");
    assert!(
        cc.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let probe = root
        .join("tests")
        .join("ce-examples")
        .join("docstr_probe.py");
    let ap_out = common::fenced_output(
        Command::new(antipythony())
            .arg("run")
            .arg(&probe)
            .current_dir(&dir)
            .env("LANG", "C")
            .env_remove("APX_EXT_DIR"),
    );
    let cpy_out = Command::new(&*py)
        .arg(&probe)
        .current_dir(&dir)
        .env("LANG", "C")
        .env("PYTHONPATH", &dir_str)
        .output()
        .expect("spawn python3.14");

    let ap_stdout = String::from_utf8_lossy(&ap_out.stdout).to_string();
    // The PyCFunction arm's doc write + readback must succeed on OUR runtime.
    assert!(
        ap_stdout.contains("POST_FN_DOC doc_eq=1"),
        "the add_docstring PyCFunction arm failed on antipythony (ml_doc write          or __doc__ readback):\n{ap_stdout}"
    );
    assert!(
        ap_stdout.contains("PY_FN_DOC Thing fn docstring."),
        "the python-side PyCFunction __doc__ face missed the ml_doc doc:\n{ap_stdout}"
    );
    // Byte-exact vs CPython on the pinned lines.
    let pin = |s: &str| -> Vec<String> {
        s.lines()
            .filter(|l| {
                l.starts_with("DOCSTR-START")
                    || l.starts_with("POST_TYPE_DOC")
                    || l.starts_with("POST_FN_DOC")
                    || l.starts_with("PY_FN_DOC")
                    || l.starts_with("DOCSTR-END")
            })
            .map(|l| l.to_string())
            .collect()
    };
    assert_eq!(
        pin(&ap_stdout),
        pin(&String::from_utf8_lossy(&cpy_out.stdout)),
        "docstr pinned lines diverge (antipythony vs CPython 3.14)\n--- antipythony ---\n{ap_stdout}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&cpy_out.stdout)
    );
    assert_eq!(
        ap_out.status.code(),
        cpy_out.status.code(),
        "docstr exit code diverges"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// THE CHAIN GATE: the torch import's OLD _add_docstr TypeError stop is
/// GONE. Whatever the new stop is, "don't know how to add docstring" must
/// not appear (the torch/_torch_docs.py add_docstr(torch.abs, ...) walk
/// now succeeds through the foreign-fn PyCFunction face).
#[test]
fn t5_docstr_torch_chain_past_add_docstr_typeerror() {
    common::interpreter_gate();
    let torch_site = "/opt/homebrew/lib/python3.14/site-packages";
    if !std::path::Path::new(&format!("{torch_site}/torch/__init__.py")).exists() {
        return; // torch wheel not staged — skip silently (suite convention).
    }
    let bin = match std::env::var("APX_RELEASE_BIN") {
        Ok(b) => b,
        Err(_) => antipythony(),
    };
    if !std::path::Path::new(&bin).exists() {
        return; // release binary not built — skip silently (suite convention).
    }
    let src = r#"
import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/lib/python3.14")
try:
    import torch
    print("TORCH-OK")
except Exception as e:
    print("TORCH-STOP", type(e).__name__, str(e)[:120])
"#;
    let tmp = std::env::temp_dir().join("ap_t5_docstr_torch.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(std::process::Command::new(bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        !stdout.contains("don't know how to add docstring"),
        "the gh #185 _add_docstr TypeError stop is back:\n{stdout}"
    );
}
