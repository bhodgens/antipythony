//! gh460_memoryview_slot_differential — leaf sl-460 (gh #460): the
//! PYTHON-side memoryview() over a SPEC-SLOT buffer exporter.
//!
//! The C-side PyObject_GetBuffer was slot-routed by slice-A (gh #439);
//! the runtime ctor (buffers.rs exporter_of) only knew the payload face,
//! so `memoryview(instance)` from Python diverged. The fix routes the
//! ctor through the same handle->spec slot resolution (ap-ce
//! exports_buffer::slot_export_of_value) and gives the memoryview Opaque
//! model the N-D view face (ndim/shape/strides/nbytes/suboffsets), with
//! CPython-exact subscript/tolist/tobytes/cast/hash/iter texts pinned.
//!
//! RED (pre-fix, antipythony arm): every memoryview(NdBuf()) row raises
//! "TypeError: memoryview: a bytes-like object is required".
//! GREEN: byte-exact vs expected/gh460_cpython314_stdout.txt, both arms.
//!
//! Reuses the nd.c slot exporter (the slice-B/C extension). The CPython
//! arm compiles the same source against Python.h; the antipythony arm
//! builds it via the `build-ext` verb (the slice-A/B/C discipline).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::path::{Path, PathBuf};
use std::process::Command;

fn antipythony() -> String {
    let p = std::env::var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| probe_bin::target_root())
        .join("release")
        .join("antipythony");
    p.to_string_lossy().into_owned()
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn py_config() -> Option<String> {
    for prog in ["python3.14-config"] {
        if Command::new(prog)
            .arg("--includes")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some(prog.to_string());
        }
    }
    None
}

/// Build the nd extension BOTH arms into dir. Returns false (skip) when
/// a tool is missing.
fn build_both(dir: &Path) -> bool {
    let root = repo_root();
    let src = root.join("tests").join("ce-s1").join("nd.c");
    let driver = root.join("tests").join("ce-s1").join("gh460_driver.py");
    assert!(src.is_file() && driver.is_file());
    std::fs::copy(&driver, dir.join("gh460_driver.py")).expect("copy driver");

    // Antipythony arm: the verb (header dir from the repo).
    let ap_so = dir.join("nd.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&src)
        .arg("-o")
        .arg(&ap_so)
        .env("APX_INCLUDE", root.join("include"))
        .output()
        .expect("spawn antipythony build-ext");
    assert!(
        out.status.success(),
        "build-ext failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // CPython arm: same source vs real Python.h.
    let pycfg = match py_config() {
        Some(c) => c,
        None => {
            eprintln!("SKIP: no python3.14-config");
            return false;
        }
    };
    let inc = Command::new(&pycfg)
        .arg("--includes")
        .output()
        .expect("python3.14-config --includes");
    let cpy_dir = dir.join("cpy");
    std::fs::create_dir_all(&cpy_dir).unwrap();
    std::fs::copy(dir.join("gh460_driver.py"), cpy_dir.join("gh460_driver.py")).unwrap();
    let cpy_so = cpy_dir.join("nd.so");
    let mut cmd = Command::new("cc");
    cmd.arg("-shared").arg("-fPIC").arg("-DAPX_CPYTHON_BUILD");
    // -undefined dynamic_lookup is darwin-ld-only; linux's ld.bfd treats it
    // as an input file ('cannot find dynamic_lookup') - CI run 50590766192
    // died right there on the oracle arm. Same cfg gate as the gh418/t5
    // suites.
    if cfg!(target_os = "macos") {
        cmd.arg("-undefined").arg("dynamic_lookup");
    }
    cmd.args(String::from_utf8_lossy(&inc.stdout).split_whitespace())
        .arg("-I")
        .arg(root.join("tests").join("ce-s1"))
        .arg(&src)
        .arg("-o")
        .arg(&cpy_so);
    let cc = cmd.output().expect("spawn cc (CPython arm)");
    assert!(
        cc.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    true
}

#[test]
fn gh460_memoryview_slot_python_arm_matches_expected() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ap_gh460_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    if !build_both(&dir) {
        return; // skip-guarded inside (no python3.14-config)
    }
    let ap = common::fenced_output(Command::new(&bin).arg("gh460_driver.py").current_dir(&dir));
    assert_eq!(ap.status.code().unwrap_or(-999), 0, "ap arm signal-exit");
    let root = repo_root();
    let expected =
        std::fs::read_to_string(root.join("tests/ce-s1/expected/gh460_cpython314_stdout.txt"))
            .expect("expected pin");
    let got = String::from_utf8_lossy(&ap.stdout).to_string();
    assert_eq!(
        got, expected,
        "antipythony arm diverged from the CPython 3.14 pin"
    );
    // The CPython live arm (same source, real 3.14) must match too —
    // the oracle leg of the differential.
    let oracle = "/opt/homebrew/bin/python3.14";
    if Path::new(oracle).exists() {
        let cpy = common::fenced_output(
            Command::new(oracle)
                .arg("gh460_driver.py")
                .current_dir(dir.join("cpy")),
        );
        assert_eq!(cpy.status.code().unwrap_or(-999), 0, "cpython arm failed");
        assert_eq!(
            String::from_utf8_lossy(&cpy.stdout).to_string(),
            expected,
            "live CPython arm diverged from its own pin"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
