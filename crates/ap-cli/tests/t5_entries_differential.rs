//! t5_entries_differential — T5 __entries__ class-attr face (gh #84).
//!
//! RED-first differential pin: a C driver does the pybind enum_base::init
//! shape against a PyType_FromSpec type — `attr("__entries") = dict()`,
//! member attr write, `dict entries = attr("__entries")` read-back — then
//! the probe re-reads the class-dict attrs from Python. Byte-exact
//! stdout/stderr/rc vs CPython 3.14.7, N runs per invocation (the pre-fix
//! C-face setattr dropped the write on an address-dependent population, so
//! a single run can pass while the chain still fails — the loop closes the
//! flake window).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

const RUNS: usize = 20;

fn antipythony() -> String {
    let p = match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("release").join("antipythony"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-0304c/release")
            .join("antipythony"),
    };
    p.to_string_lossy().into_owned()
}

fn scratch_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = std::env::temp_dir().join(format!(
        "apcli-t5entries-{tag}-{}-{nanos}",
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
fn t5_entries_class_dict_attr_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join("entries.c");
    assert!(src.is_file(), "missing {}", src.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, _ldflags)) = cpy_compile_args() else {
        return; // python3.14-config absent — clean skip (suite convention).
    };
    let dir = scratch_dir("d1");
    let dir_str = dir.to_string_lossy().to_string();

    // Antipythony arm: the build-ext verb (module name entriesmod).
    let eo_c = dir.join("entriesmod.c");
    std::fs::copy(&src, &eo_c).expect("copy entries.c -> entriesmod.c");
    let ap_so = dir.join("libentriesmod.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&eo_c)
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

    // CPython arm: real Python.h (the compat header lives beside the source;
    // -I<ce-examples> so the #include "apx_cpython_compat.h" resolves).
    let cpy_so = dir.join("entriesmod.so");
    let ce_examples = root.join("tests").join("ce-examples");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&ce_examples)
        .arg("-O2")
        .arg(&eo_c)
        .arg("-o")
        .arg(&cpy_so)
        .arg("-undefined")
        .arg("dynamic_lookup")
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
        .join("entries_probe.py");

    // The antipythony arm runs in ITS dir (libentriesmod.so + APX_EXT_DIR);
    // the CPython arm in cpydir/ (entriesmod.so). N runs each — the flake
    // window gh #84 diagnosed was per-process, so assert every run.
    let cpy_dir = dir.join("cpydir");
    std::fs::create_dir_all(&cpy_dir).expect("cpydir");
    std::fs::copy(&cpy_so, cpy_dir.join("entriesmod.so")).expect("copy cpy so");
    std::fs::copy(&probe, cpy_dir.join("probe.py")).expect("copy probe");

    std::fs::copy(&probe, dir.join("probe.py")).expect("copy probe (ap arm)");

    let mut ap_first: Option<(Vec<u8>, Vec<u8>, Option<i32>)> = None;
    let cpy_first: (Vec<u8>, Vec<u8>, Option<i32>) = {
        let o = Command::new(&*py)
            .arg("probe.py")
            .current_dir(&cpy_dir)
            .env("LANG", "C")
            .env("PYTHONPATH", &cpy_dir)
            .output()
            .expect("spawn python3.14");
        (o.stdout, o.stderr, o.status.code())
    };

    for run in 0..RUNS {
        let ap_out = common::fenced_output(
            Command::new(antipythony())
                .arg("run")
                .arg("probe.py")
                .current_dir(&dir)
                .env("LANG", "C")
                .env_remove("APX_EXT_DIR"),
        );
        let triple = (
            ap_out.stdout.clone(),
            ap_out.stderr.clone(),
            ap_out.status.code(),
        );
        if ap_first.is_none() {
            ap_first = Some(triple.clone());
        }
        let (ap_stdout, ap_stderr, ap_rc) = triple;
        assert_eq!(
            ap_stdout,
            cpy_first.0,
            "entries stdout diverges on run {run} (antipythony vs CPython 3.14)\n\
             --- antipythony ---\n{}\n--- cpython ---\n{}",
            String::from_utf8_lossy(&ap_stdout),
            String::from_utf8_lossy(&cpy_first.0)
        );
        assert_eq!(
            ap_stderr,
            cpy_first.1,
            "entries stderr diverges on run {run}\n--- antipythony ---\n{}\n--- cpython ---\n{}",
            String::from_utf8_lossy(&ap_stderr),
            String::from_utf8_lossy(&cpy_first.1)
        );
        assert_eq!(
            ap_rc, cpy_first.2,
            "entries exit code diverges on run {run}"
        );
    }
    let _ = ap_first;
    let _ = std::fs::remove_dir_all(&dir);
}
