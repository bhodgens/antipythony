//! t5_fs93_differential — T5 build-ext FromSpec heaptype block (gh #93).
//!
//! RED-first differential pin: a build-ext-compiled C extension registers a
//! class through PyType_FromSpec carrying the FULL slot walk (tp_new,
//! tp_methods, tp_getset, tp_doc), then the probe instantiates, calls a
//! method, reads the getset, checks isinstance, and reads __name__ /
//! __module__ / __doc__. Byte-exact stdout/stderr/rc vs CPython 3.14.7.
//!
//! The identity face (the leaf's kill-criterion): the extension itself calls
//! apx_spec_heaptype_block(idx) and asserts the minted heaptype BLOCK
//! exists (non-zero) and that apx_spec_class_value(idx) answers the SAME
//! address — the identity bridge compiled-side, not just token-shaped.
//! Printed as C-IDENT lines the suite asserts on (both arms skip them via
//! the APX_CPYTHON_BUILD #ifndef — the CPython arm has no block face).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::path::{Path, PathBuf};
use std::process::Command;

const RUNS: usize = 3;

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
    let d = std::env::temp_dir().join(format!("apcli-t5fs93-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// True when the skip-to-fail policy is requested (CI sets this; same
/// contract as `common::reference_or_skip`).
fn require_reference() -> bool {
    match std::env::var("AP_REQUIRE_REFERENCE") {
        Ok(v) => !v.is_empty() && v != "0",
        Err(_) => false,
    }
}

/// gh #115 (G09): header-prerequisite failure handler (see the sibling
/// suites for the full contract; locally a visible SKIP line, under CI
/// strictness a hard failure).
fn headers_prereq_failed(why: &str) -> Option<(String, String)> {
    if require_reference() {
        panic!("python3.14 headers prerequisite failed ({why}) — AP_REQUIRE_REFERENCE=1");
    }
    eprintln!("SKIP: python3.14-config unavailable ({why})");
    None
}

fn cpy_compile_args() -> Option<(String, String)> {
    let inc = match Command::new("python3.14-config").arg("--includes").output() {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            return headers_prereq_failed(&format!(
                "--includes exited {}: {}",
                o.status,
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
        Err(e) => return headers_prereq_failed(&format!("--includes: {e}")),
    };
    let ld = match Command::new("python3.14-config")
        .arg("--ldflags")
        .arg("--embed")
        .output()
    {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            return headers_prereq_failed(&format!(
                "--ldflags --embed exited {}: {}",
                o.status,
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
        Err(e) => return headers_prereq_failed(&format!("--ldflags --embed: {e}")),
    };
    Some((
        String::from_utf8_lossy(&inc.stdout).trim().to_string(),
        String::from_utf8_lossy(&ld.stdout).trim().to_string(),
    ))
}

#[test]
fn t5_fs93_fromspec_build_ext_heaptype_block_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join("fs93.c");
    assert!(src.is_file(), "missing {}", src.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, _ldflags)) = cpy_compile_args() else {
        return;
    };
    let dir = scratch_dir("d1");
    let dir_str = dir.to_string_lossy().to_string();

    // Antipythony arm: the build-ext verb (module name fs93). The identity
    // probe fn (apx_spec_heaptype_block / apx_spec_class_value) is the
    // leaf's compile-side kill-criterion surface.
    let fs_c = dir.join("fs93.c");
    std::fs::copy(&src, &fs_c).expect("copy fs93.c");
    let ap_so = dir.join("libfs93.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&fs_c)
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

    // CPython arm: real Python.h (the compat header lives beside the source).
    let cpy_so = dir.join("fs93.so");
    let ce_examples = root.join("tests").join("ce-examples");
    let mut cc_build = Command::new("cc");
    cc_build
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&ce_examples)
        .arg("-O2")
        .arg(&fs_c)
        .arg("-o")
        .arg(&cpy_so);
    if cfg!(target_os = "macos") {
        cc_build.arg("-undefined").arg("dynamic_lookup");
    }
    let cc = cc_build.output().expect("spawn cc (CPython arm)");
    assert!(
        cc.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let probe = root.join("tests").join("ce-examples").join("fs93_probe.py");

    let cpy_dir = dir.join("cpydir");
    std::fs::create_dir_all(&cpy_dir).expect("cpydir");
    std::fs::copy(&cpy_so, cpy_dir.join("fs93.so")).expect("copy cpy so");
    std::fs::copy(&probe, cpy_dir.join("probe.py")).expect("copy probe");

    std::fs::copy(&probe, dir.join("probe.py")).expect("copy probe (ap arm)");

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
    assert_eq!(
        cpy_first.2,
        Some(0),
        "CPython arm failed: {}",
        String::from_utf8_lossy(&cpy_first.1)
    );

    // THE IDENTITY PROBE (antipythony-only): fs93.c prints `C-IDENT
    // block=<addr> class=<addr> same=1` — the minted heaptype block IS the
    // class handle (one PyObject on every crossing). Parse from the run
    // stderr-free stdout below; here we run the fenced probe RUNS times
    // asserting the full triple each run (the flake-window discipline).
    for run in 0..RUNS {
        let ap_out = common::fenced_output(
            Command::new(antipythony())
                .arg("run")
                .arg("probe.py")
                .current_dir(&dir)
                .env("LANG", "C")
                .env_remove("APX_EXT_DIR"),
        );
        let ap_stdout = String::from_utf8_lossy(&ap_out.stdout).to_string();

        // Byte-exact vs CPython on the probe lines (the C-IDENT line is
        // antipythony-only — split it off before comparing).
        let ap_py_stdout: String = ap_stdout
            .lines()
            .filter(|l| !l.starts_with("C-IDENT"))
            .map(|l| format!("{l}\n"))
            .collect();
        let cpy_stdout = String::from_utf8_lossy(&cpy_first.0).to_string();
        assert_eq!(
            ap_py_stdout, cpy_stdout,
            "fs93 stdout diverges (run {run}, antipythony vs CPython 3.14)\n\
             --- antipythony ---\n{ap_stdout}\n--- cpython ---\n{cpy_stdout}"
        );
        assert_eq!(
            ap_out.stderr,
            cpy_first.1,
            "fs93 stderr diverges (run {run})\n--- antipythony ---\n{}\n--- cpython ---\n{}",
            String::from_utf8_lossy(&ap_out.stderr),
            String::from_utf8_lossy(&cpy_first.1)
        );
        assert_eq!(
            ap_out.status.code(),
            cpy_first.2,
            "fs93 exit code diverges (run {run})"
        );

        // THE KILL-CRITERION: the block face exists compiled-side and is
        // identity-bridged (same=1: the block IS the class handle).
        let ident = ap_stdout
            .lines()
            .find(|l| l.starts_with("C-IDENT"))
            .unwrap_or_else(|| {
                panic!(
                    "run {run}: no C-IDENT identity line (the fs93.c FromSpec \
                     identity probe did not print — the build-ext heaptype \
                     block face is missing)"
                )
            })
            .to_string();
        assert!(
            ident.contains(" same=1"),
            "run {run}: identity bridge broken ({ident}) — \
             apx_spec_class_value != the minted heaptype block"
        );
        // The block address is a real pointer (not the 0 token-only shape).
        let block_word = ident
            .split_whitespace()
            .find_map(|t| t.strip_prefix("block="))
            .unwrap_or("0");
        let block = usize::from_str_radix(block_word.trim_start_matches("0x"), 16).unwrap_or(0);
        assert!(
            block > 0x10000,
            "run {run}: heaptype_block_for_spec answered 0 (the pre-#93 \
             token-only shape) — the eager mint did not run"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
