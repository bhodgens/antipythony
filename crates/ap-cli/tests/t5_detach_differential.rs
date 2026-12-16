//! t5_detach_differential — the gh #188 'str' object has no attribute
//! 'detach' wall (torch/_tensor.py:799, the update_wrapper recursion).
//!
//! ROOT CAUSE (this leaf): torch's PyInit adds THPVariableClass
//! (torch._C.TensorBase — a FOREIGN static type image whose metaclass
//! ob_type is _TensorMeta, NOT our PyType_Type cell) through
//! PyModule_AddObject. The bridge's to_value walked the UNMINTED arm and
//! answered the synthetic repr STR ("<foreign object at 0x...>"); the
//! module ns then held a plain str under "TensorBase", and the class
//! body's `_C.TensorBase.detach` read raised AttributeError on the str.
//!
//! THE PIN: a C module adds a static type image whose ob_type is a
//! second static image (the foreign-metaclass posture). The ns entry
//! must be the TYPE OBJECT: PIN-IDENT=1 (AddObject identity),
//! PIN-ISSUB=1 (it is a type), PIN-NAME-OK resolves. Byte-exact vs
//! CPython 3.14.7.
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
        "apcli-t5detach-{tag}-{}-{nanos}",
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

/// THE gh #188 pin: a static type image with a FOREIGN STATIC METACLASS
/// ob_type added through PyModule_AddObject keeps its type-object
/// identity in the module ns (the TensorBase posture). Byte-exact vs
/// CPython 3.14.7.
#[test]
fn t5_detach_foreign_metatype_addobject_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join("detach.c");
    assert!(src.is_file(), "missing {}", src.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, _ldflags)) = cpy_compile_args() else {
        return; // python3.14-config absent — clean skip (suite convention).
    };
    let dir = scratch_dir("d1");
    let dir_str = dir.to_string_lossy().to_string();

    // Antipythony arm: the build-ext verb (module name _pin — the source
    // file must be named _pin.c for the PyInit_<name> loader probe).
    let dir_pin = dir.join("_pin");
    std::fs::create_dir_all(&dir_pin).expect("scratch _pin dir");
    // The compat shim (build-ext's cc line has only the Python include dir;
    // the quoted include resolves next to the SOURCE — copy it alongside).
    std::fs::copy(
        root.join("tests")
            .join("ce-examples")
            .join("apx_cpython_compat.h"),
        dir_pin.join("apx_cpython_compat.h"),
    )
    .expect("copy compat shim");
    let dc = dir_pin.join("_pin.c");
    std::fs::copy(&src, &dc).expect("copy detach.c");
    let ap_so = dir.join("lib_pin.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&dc)
        .arg("-o")
        .arg(&ap_so)
        .env("CARGO_TARGET_DIR", root.join("target"))
        // Real CPython headers (the pin's static-type-image C needs the
        // full PyTypeObject layout — compile-time only; the .so's undefined
        // Py* symbols resolve against the runtime at dlopen).
        .env(
            "APX_INCLUDE",
            includes
                .split_whitespace()
                .find(|a| a.starts_with("-I"))
                .map(|a| a[2..].to_string())
                .unwrap_or_default(),
        )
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
    let cpy_so = dir.join("_pin.so");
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
        // ldflags already link libpython (the extension resolves against it).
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
        .join("detach_probe.py");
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
    // THE gh #188 contract: the ns entry is the type object — never the
    // synthetic repr str. The old bridge failed these via
    // AttributeError: 'str' object has no attribute '__name__' shape
    // (PIN-NAME-ERR AttributeError) and PIN-IDENT 0.
    assert!(
        !ap_stdout.contains("PIN-NAME-ERR"),
        "the gh #188 str-instead-of-type stop reproduced:\n{ap_stdout}"
    );
    assert!(
        ap_stdout.contains("PIN-IDENT 1"),
        "AddObject identity lost (the ns entry is not the added object):\n{ap_stdout}"
    );
    // Byte-exact vs CPython on the pinned census lines.
    let pin = |s: &str| -> Vec<String> {
        s.lines()
            .filter(|l| {
                l.starts_with("PIN-TYPE")
                    || l.starts_with("PIN-IDENT")
                    || l.starts_with("PIN-ISSUB")
                    || l.starts_with("PIN-NAME")
            })
            .map(|l| l.to_string())
            .collect()
    };
    assert_eq!(
        pin(&ap_stdout),
        pin(&String::from_utf8_lossy(&cpy_out.stdout)),
        "detach pinned lines diverge (antipythony vs CPython 3.14)\n--- antipythony ---\n{ap_stdout}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&cpy_out.stdout)
    );
    assert_eq!(
        ap_out.status.code(),
        cpy_out.status.code(),
        "detach exit code diverges"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// THE CHAIN GATE: the torch import's 'str' object has no attribute
/// 'detach' stop is GONE — the chain stops somewhere strictly later (or
/// imports fully).
#[test]
fn t5_detach_torch_chain_past_str_detach() {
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
    let tmp = std::env::temp_dir().join("ap_t5_detach_torch.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(std::process::Command::new(bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        !stdout.contains("has no attribute 'detach'"),
        "the gh #188 'str' object has no attribute 'detach' stop is back:\n{stdout}"
    );
}
