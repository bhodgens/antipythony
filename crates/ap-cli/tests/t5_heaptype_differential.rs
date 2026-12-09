//! t5_heaptype_differential — T5 heaptype leaf (gh #82).
//!
//! RED-first differential pin: a C driver calls PyType_FromSpec (the
//! htmod.HT spec with tp_new + getset), then the probe INSTANTIATES through
//! the returned type and checks isinstance + the getset attr — the
//! type_caster_generic::cast shape (make_new_instance → tinfo->type
//! slots) that SIGSEGV'd the torch chain.
//!
//! Byte-exact vs CPython 3.14.7: stdout/stderr/rc triple.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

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
        "apcli-t5heaptype-{tag}-{}-{nanos}",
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
fn t5_heaptype_fromspec_instantiate_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join("heaptype.c");
    assert!(src.is_file(), "missing {}", src.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, _ldflags)) = cpy_compile_args() else {
        return; // python3.14-config absent — clean skip (suite convention).
    };
    let dir = scratch_dir("d1");
    let dir_str = dir.to_string_lossy().to_string();

    // Antipythony arm: the build-ext verb (module name htmod).
    let ht_c = dir.join("htmod.c");
    std::fs::copy(&src, &ht_c).expect("copy heaptype.c -> htmod.c");
    let ap_so = dir.join("libhtmod.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&ht_c)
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
    let cpy_so = dir.join("htmod.so");
    let ce_examples = root.join("tests").join("ce-examples");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&ce_examples)
        .arg("-O2")
        .arg(&ht_c)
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
        .join("heaptype_probe.py");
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
    // RED-first wording: the int-not-instance stop must be GONE.
    assert!(
        !ap_stdout.contains("isinstance False"),
        "gh #82 heaptype stop still present (tp_new result not an instance of \
         the FromSpec type):\n{ap_stdout}"
    );
    assert_eq!(
        ap_out.stdout, cpy_out.stdout,
        "heaptype stdout diverges (antipythony vs CPython 3.14)\n--- antipythony ---\n{ap_stdout}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&cpy_out.stdout)
    );
    assert_eq!(
        ap_out.stderr,
        cpy_out.stderr,
        "heaptype stderr diverges\n--- antipythony ---\n{}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&ap_out.stderr),
        String::from_utf8_lossy(&cpy_out.stderr)
    );
    assert_eq!(
        ap_out.status.code(),
        cpy_out.status.code(),
        "heaptype exit code diverges"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
