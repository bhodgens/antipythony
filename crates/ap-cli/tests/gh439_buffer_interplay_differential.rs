//! gh439_buffer_interplay_differential — gh #439 (bf_getbuffer band):
//! the memoryview/buffer interplay the issue repro names.
//!
//! RED (pre-fix, antipythony arm): every writable-view assignment row —
//! mv[0] = 72, mv[a:b] = bytes-like — raised the v0 reject
//! "BufferError: memoryview: invalid assignments on casted/1-d views";
//! bytearray live-visibility (ba[0] = 'J' through the view) showed the
//! stale snapshot; array.array views were read-only with byte-faced-only
//! slicing. GREEN: byte-exact vs expected/gh439_cpython314_stdout.txt,
//! both arms.
//!
//! The driver (tests/ce-s1/gh439_driver.py) runs byte-identical under
//! the shipped antipythony release binary and CPython 3.14 (the live
//! oracle leg). Skipped (not failed) when the binary is absent.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::path::{Path, PathBuf};
use std::process::Command;

fn antipythony() -> String {
    if let Ok(p) = std::env::var("AP_GH439_BIN") {
        return p;
    }
    let p = std::env::var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."))
                .join("target")
        })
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

#[test]
fn gh439_buffer_interplay_matches_expected() {
    let root = repo_root();
    let driver = root.join("tests/ce-s1/gh439_driver.py");
    let expected =
        std::fs::read_to_string(root.join("tests/ce-s1/expected/gh439_cpython314_stdout.txt"))
            .expect("expected pin");
    assert!(driver.is_file(), "driver missing");

    // The CPython live arm (the oracle leg — must match its own pin).
    let oracle = "/opt/homebrew/bin/python3.14";
    let oracle_py = if Path::new(oracle).exists() {
        oracle.to_string()
    } else {
        "python3.14".to_string()
    };
    let cpy = Command::new(&oracle_py)
        .arg(&driver)
        .output()
        .expect("spawn reference python3.14");
    assert!(
        cpy.status.success(),
        "cpython arm failed: {}",
        String::from_utf8_lossy(&cpy.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&cpy.stdout).to_string(),
        expected,
        "live CPython arm diverged from its own pin"
    );

    // The antipythony arm.
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let ap = Command::new(&bin)
        .arg("run")
        .arg(&driver)
        .output()
        .expect("spawn antipythony");
    assert!(
        ap.status.success(),
        "antipythony arm failed: {}",
        String::from_utf8_lossy(&ap.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&ap.stdout).to_string(),
        expected,
        "antipythony arm diverged from the CPython 3.14 pin"
    );
}
