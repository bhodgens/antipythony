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

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::path::{Path, PathBuf};
use std::process::Command;

const RUNS: usize = 20;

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
        "apcli-t5entries-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// True when the skip-to-fail policy is requested (CI sets this; same
/// contract as `common::reference_or_skip`). Any value other than
/// empty/"0" counts.
fn require_reference() -> bool {
    match std::env::var("AP_REQUIRE_REFERENCE") {
        Ok(v) => !v.is_empty() && v != "0",
        Err(_) => false,
    }
}

/// gh #115 (G09): header-prerequisite failure handler. The old shape
/// returned `None` on ANY python3.14-config failure and the test then
/// `return Ok(())`-equivalent succeeded with no skip line — a green CI run
/// that never compiled or executed the C extension face. Now: under
/// `AP_REQUIRE_REFERENCE=1` a failed headers helper is a HARD failure
/// (mirrors the interpreter contract in tests/common/mod.rs), and locally
/// the skip is visible with the helper's actual stderr surfaced instead of
/// every error treated as absent tooling.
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
        // gh #115: this branch now only runs on a LOCAL (non-AP_REQUIRE_REFERENCE)
        // box — the helper panics on prerequisite failure under CI strictness and
        // prints a visible SKIP: line with the tool's stderr otherwise.
        return;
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
    // gh #116 (G10): -undefined dynamic_lookup is the Darwin unresolved-symbol
    // form; GNU ld (Linux CI) does not accept it. Gate exactly like the
    // production build-ext arm (crates/ap-cli/src/build_ext.rs:188-190):
    // ELF -shared leaves undefined symbols legal by default.
    let mut cc_build = Command::new("cc");
    cc_build
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&ce_examples)
        .arg("-O2")
        .arg(&eo_c)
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
