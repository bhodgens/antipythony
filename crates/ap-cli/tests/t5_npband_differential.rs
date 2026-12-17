//! t5_npband_differential — gh #448 (the numpy legacy-wrap descr/ufunc band
//! crash classes: A = seed_cast_info_loop_slot blr through the immortal TAG,
//! B = discover_descriptor_from_pylong mid-label SIGBUS).
//!
//! Signal-exit rule (campaign ledger): a crash is a FAILURE even when the
//! band "advances" — these pins assert the numpy import leg ENDS CLEANLY
//! (rc == 0 with a named stop, never SIGSEGV/SIGBUS) on EVERY locally
//! available numpy `_multiarray_umath` image, and that the gh #448
//! per-image offset derivation (crates/ap-ce/src/numpy_image.rs) FIRES for
//! each image (the [npband] trace line with complete=true).
//!
//! Skip-guard: each image arm is skipped when its site-packages does not
//! exist (the site_packages derivation rule — the suite must not red on a
//! host without both numpies installed).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::io::Write;
use std::path::Path;
use std::process::Command;

fn antipythony() -> String {
    // same ladder as the numpy189/numpyexec suites: CARGO_TARGET_DIR first.
    let p = std::env::var("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| probe_bin::target_root())
        .join("release")
        .join("antipythony");
    p.to_string_lossy().into_owned()
}

/// (label, site-packages dir, .so path) per locally installed numpy image.
fn numpy_images() -> Vec<(&'static str, &'static str, &'static str)> {
    [
        (
            "homebrew-246",
            "/opt/homebrew/lib/python3.14/site-packages",
            "/opt/homebrew/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
        ),
        (
            "venv-243",
            "/Users/caimlas/.venv/lib/python3.14/site-packages",
            "/Users/caimlas/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
        ),
    ]
    .into_iter()
    .filter(|(_, site, so)| Path::new(site).exists() && Path::new(so).exists())
    .collect()
}

/// The driver: exclude every site-packages from sys.path, insert ONLY the
/// requested image's site, and import numpy. A clean end prints DONE.
const DRIVER: &str = r#"
import sys, os
site = os.environ["NPBAND_SITE"]
sys.path = [p for p in sys.path if 'site-packages' not in p]
sys.path.insert(0, site)
sys.path.append("/opt/homebrew/lib/python3.14")
try:
    import numpy as np
    print("NUMPY", np.__version__)
    print("ARR", int(np.arange(4).sum()))
except Exception as e:
    print("NAMED-STOP", type(e).__name__, str(e)[:160])
print("NPBAND-DONE")
"#;

#[test]
fn npband_numpy_import_leg_never_signal_exits() {
    let images = numpy_images();
    if images.is_empty() {
        eprintln!("SKIP: no local numpy _multiarray_umath images");
        return;
    }
    let bin = antipythony();
    let mut dir = std::env::temp_dir();
    dir.push(format!("ap_npband_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let driver = dir.join("npband_driver.py");
    let mut f = std::fs::File::create(&driver).unwrap();
    f.write_all(DRIVER.as_bytes()).unwrap();
    drop(f);

    let mut ran = 0;
    for (label, site, _so) in &images {
        let out = common::fenced_output(Command::new(&bin).arg(&driver).env("NPBAND_SITE", site));
        let rc = out.status.code().unwrap_or(-1);
        let stdout = String::from_utf8_lossy(&out.stdout);
        // THE PIN: no signal exit (the campaign rule — a crash is a failure
        // even if the band advanced), and the leg terminates with the DONE
        // marker (either NUMPY-OK or a NAMED-STOP exception class).
        assert_eq!(
            rc, 0,
            "{label}: numpy import leg signal-exited (rc={rc}); \
             legacy-wrap band crash class NOT killed; stdout={stdout}"
        );
        assert!(
            stdout.contains("NPBAND-DONE"),
            "{label}: import leg did not reach a clean end: {stdout}"
        );
        ran += 1;
    }
    assert!(ran > 0, "no image arm ran");
}

#[test]
fn npband_per_image_offsets_derived_complete() {
    let images = numpy_images();
    if images.is_empty() {
        eprintln!("SKIP: no local numpy _multiarray_umath images");
        return;
    }
    let bin = antipythony();
    let mut dir = std::env::temp_dir();
    dir.push(format!("ap_npband_trace_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let driver = dir.join("npband_driver.py");
    let mut f = std::fs::File::create(&driver).unwrap();
    f.write_all(DRIVER.as_bytes()).unwrap();
    drop(f);

    for (label, site, _so) in &images {
        let out = common::fenced_output(
            Command::new(&bin)
                .arg(&driver)
                .env("NPBAND_SITE", site)
                .env("APX_CE_TRACE", "1"),
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        // The gh #448 derivation must FIRE on every image and resolve every
        // required symbol (a parse failure silently falls back to the 2.4.3
        // constants — exactly the class-A crash shape on a shifted image).
        assert!(
            stderr.contains("[npband] offsets derived"),
            "{label}: per-image offset derivation did not run; stderr head:\n{}",
            stderr.lines().take(20).collect::<Vec<_>>().join("\n")
        );
        assert!(
            stderr.contains("complete=true"),
            "{label}: symtab derivation incomplete (fallback constants in use)"
        );
    }
}
