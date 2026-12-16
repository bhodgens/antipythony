//! t5_genalloc_differential — T5 genalloc leaf (gh #182).
//!
//! RED-first differential pin: a module registers a STATIC CPython-layout
//! type object with a ZEROED allocation family through PyModule_AddType —
//! the libtorch __DATA dialect (THPGeneratorClass et al are compiled-in
//! statics whose slots torch expects Ready to fill). CPython's contract
//! (Modules/moduleobject.c): AddType runs PyType_Ready FIRST, and Ready's
//! slot inheritance fills tp_alloc/tp_new/tp_init/tp_free from tp_base.
//! The probe reads the family back and allocates THROUGH the +0x130 slot —
//! the THPGenerator_initDefaultGenerator+40 `ldr x8,[x0,#0x130]; blr x8`
//! call shape whose NULL slot SIGSEGV'd the torch chain (rc=-11 silent).
//!
//! Byte-exact vs CPython 3.14.7: stdout/stderr/rc triple.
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
        "apcli-t5genalloc-{tag}-{}-{nanos}",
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
fn t5_genalloc_static_type_addtype_ready_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join("genalloc.c");
    assert!(src.is_file(), "missing {}", src.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, _ldflags)) = cpy_compile_args() else {
        return; // python3.14-config absent — clean skip (suite convention).
    };
    let dir = scratch_dir("d1");
    let dir_str = dir.to_string_lossy().to_string();

    // Antipythony arm: the build-ext verb (module name genalloc).
    let ga_c = dir.join("genalloc.c");
    std::fs::copy(&src, &ga_c).expect("copy genalloc.c");
    let ap_so = dir.join("libgenalloc.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&ga_c)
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
    let cpy_so = dir.join("genalloc.so");
    let ce_examples = root.join("tests").join("ce-examples");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&ce_examples)
        .arg("-O2")
        .arg(&ga_c)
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
        .join("genalloc_probe.py");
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
    // RED-first wording: the NULL-slot stop must be GONE.
    assert!(
        !ap_stdout.contains("TP_ALLOC_NULL"),
        "gh #182 genalloc stop still present (static type tp_alloc zero after \
         PyModule_AddType):\n{ap_stdout}"
    );
    assert!(
        !ap_stdout.contains("TP_ALLOC_FAILED"),
        "genalloc tp_alloc call failed:\n{ap_stdout}"
    );
    assert_eq!(
        ap_out.stdout, cpy_out.stdout,
        "genalloc stdout diverges (antipythony vs CPython 3.14)\n--- antipythony ---\n{ap_stdout}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&cpy_out.stdout)
    );
    assert_eq!(
        ap_out.stderr,
        cpy_out.stderr,
        "genalloc stderr diverges\n--- antipythony ---\n{}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&ap_out.stderr),
        String::from_utf8_lossy(&cpy_out.stderr)
    );
    assert_eq!(
        ap_out.status.code(),
        cpy_out.status.code(),
        "genalloc exit code diverges"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
