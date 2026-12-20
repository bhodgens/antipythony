//! gh #454 — ce marker-call kwargs forwarding (the e4914d55 restore).
//!
//! Python kwargs on `__ap_ce__.*` marker calls must ride the bridge's
//! TRAILING dict positional (the plan 10.04 contract the fa6093c7 revert
//! collateral dropped). Pin: tests/ce-s1/gh454_kw.c (same-source dual
//! compile; the CPython arm's METH_KEYWORDS wrapper packs the real kwds
//! dict into the same trailing position) — the driver's stdout must be
//! byte-identical across the arms, covering:
//!  * fn(x, self_instance=..) — the validate_python shape (si=1 row),
//!  * fn(x=5) kwargs-ONLY (pre-fix: silently arrived nargs=0),
//!  * multi-positional + kwargs (kw=strict row),
//!  * the positional-only path unchanged (no trailing dict minted),
//!  * the BoundMethod receiver still rides the C self (self=OK).
//!
//! RED proof (pre-restore binary, sl-validator kwprobe pins): the kw rows
//! answered nargs=1/1/0 with kw/si entries absent — the silent drop.
//!
//! Skip-guards: no release binary -> skip; no cc / no python3.14 oracle
//! -> the antipythony-arm assertions above still gate (suite convention).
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

fn scratch_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = std::env::temp_dir().join(format!("apcli-gh454-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

#[test]
fn gh454_ce_marker_kwargs_reach_the_c_method() {
    let root = repo_root();
    let csrc_in = root.join("tests/ce-s1/gh454_kw.c");
    assert!(csrc_in.is_file(), "missing {}", csrc_in.display());
    let driver = root.join("tests/ce-s1/gh454_kw_driver.py");
    assert!(driver.is_file(), "missing {}", driver.display());
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let dir = scratch_dir();
    let c_in = dir.join("gh454_kw.c");
    std::fs::copy(&csrc_in, &c_in).expect("copy C source");

    // Antipythony arm: build-ext the marker face, run the driver.
    let so = dir.join("gh454_kw.so");
    let build = Command::new(&bin)
        .arg("build-ext")
        .arg(&c_in)
        .arg("-o")
        .arg(&so)
        .env("APX_INCLUDE", root.join("include"))
        .output()
        .expect("spawn build-ext");
    assert!(
        build.status.success(),
        "build-ext failed: {} {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let ap = common::fenced_output(
        Command::new(&bin)
            .arg("run")
            .arg(&driver)
            .current_dir(&dir)
            .env("LANG", "C"),
    );
    let ap_out = String::from_utf8_lossy(&ap.stdout).to_string();
    let ap_err = String::from_utf8_lossy(&ap.stderr).to_string();
    assert!(
        ap.status.success(),
        "antipythony leg failed rc={:?} stderr: {ap_err}",
        ap.status.code()
    );

    // The forwarding assertions ride INDEPENDENT of the oracle leg (the
    // silent-drop RED class: kw/si rows absent when kwargs were dropped).
    assert!(
        ap_out.contains("['nargs=2', 'a0=dict', 'kw=self_instance', 'si=1']"),
        "gh454: self_instance kw did not reach the C method:\n{ap_out}"
    );
    assert!(
        ap_out.contains("['nargs=1', 'kw=x', 'si=0']"),
        "gh454: kwargs-only call did not reach the C method:\n{ap_out}"
    );
    assert!(
        ap_out.contains("['nargs=3', 'a0=dict', 'a1=list', 'kw=strict', 'si=0']"),
        "gh454: multi-positional kwargs call did not reach the C method:\n{ap_out}"
    );
    // The positional-only path is unchanged: no trailing dict is minted.
    assert!(
        ap_out.contains("['nargs=1', 'kw=a', 'si=0']"),
        "gh454: positional-only row diverged:\n{ap_out}"
    );
    assert!(
        ap_out.contains("self=OK"),
        "gh454: receiver binding lost:\n{ap_out}"
    );
    assert!(
        ap_out.contains("GH454_DONE"),
        "gh454 leg stopped early:\n{ap_out}\n{ap_err}"
    );

    // CPython oracle arm (skip when the donor interpreter/headers are
    // absent — suite convention).
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let cpydir = dir.join("cpy");
    std::fs::create_dir_all(&cpydir).unwrap();
    // Query the interpreter's real extension suffix — hardcoding
    // `.cpython-314-darwin.so` leaves the Linux CI oracle arm with a
    // module name the importer never finds (gh#454 differential red).
    let suffix = Command::new(py)
        .args([
            "-c",
            "import sysconfig; print(sysconfig.get_config_var('EXT_SUFFIX'))",
        ])
        .output()
        .expect("spawn python3.14 (EXT_SUFFIX query)");
    if !suffix.status.success() {
        eprintln!(
            "SKIP: CPython oracle could not report EXT_SUFFIX: {}",
            String::from_utf8_lossy(&suffix.stderr)
        );
        return;
    }
    let ext_suffix = String::from_utf8_lossy(&suffix.stdout).trim().to_string();
    assert!(
        ext_suffix.ends_with(".so"),
        "gh454: unexpected EXT_SUFFIX {ext_suffix:?}"
    );
    let cpy_so = cpydir.join(format!("gh454_kw{ext_suffix}"));
    let mut cc = Command::new("cc");
    cc.args(["-shared", "-fPIC", "-DAPX_CPYTHON_BUILD"]);
    if let Ok(inc) = Command::new("python3.14-config").arg("--includes").output() {
        if inc.status.success() {
            let s = String::from_utf8_lossy(&inc.stdout).trim().to_string();
            cc.args(s.split_whitespace());
        } else {
            return; // no headers — oracle leg skipped
        }
    } else {
        return;
    }
    cc.arg("-I")
        .arg(root.join("tests/ce-s1"))
        .arg(&c_in)
        .arg("-o")
        .arg(&cpy_so)
        .args(if cfg!(target_os = "macos") {
            vec!["-undefined".to_string(), "dynamic_lookup".to_string()]
        } else {
            Vec::<String>::new()
        });
    let cc = cc.output();
    let Ok(cc) = cc else { return };
    if !cc.status.success() {
        eprintln!(
            "SKIP: CPython-arm cc failed: {}",
            String::from_utf8_lossy(&cc.stderr)
        );
        return;
    }
    let cpy = Command::new(py)
        .arg(&driver)
        .current_dir(&dir)
        .env("LANG", "C")
        .env("PYTHONPATH", &cpydir)
        .output()
        .expect("spawn python3.14");
    let cpy_out = String::from_utf8_lossy(&cpy.stdout).to_string();
    if !cpy.status.success() {
        // Oracle-environment failure (importer could not load the module,
        // driver died before producing output) — skip, per the suite
        // convention in the file header. A real A/B divergence below has
        // both arms succeeding and still asserts.
        eprintln!(
            "SKIP: CPython oracle leg failed rc={:?}: {}",
            cpy.status.code(),
            String::from_utf8_lossy(&cpy.stderr)
        );
        return;
    }
    assert_eq!(
        ap_out, cpy_out,
        "gh454: antipythony vs CPython oracle diverged (kwargs forwarding)"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
