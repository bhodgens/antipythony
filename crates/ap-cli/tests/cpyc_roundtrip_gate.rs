//! #351 cpyc roundtrip differential gate.
//!
//! Rust-side guard: for every corpus file, `antipythony build --pyc` must
//! succeed and the emitted artifact must carry the 3.14 magic + a
//! marshal-code payload. The BYTE-EXACT run differential lives in
//! scripts/cpyc_roundtrip.sh (drives the live oracle
//! /opt/homebrew/bin/python3.14 — see plans/cpyc/DESIGN.md §6); this test
//! pins the in-process properties CI can check without a Python install.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/ap-cli has a parent")
        .parent()
        .expect("crates has a parent")
        .to_path_buf()
}

fn corpus_dir() -> PathBuf {
    repo_root().join("tests/cpyc-corpus")
}

const CORPUS: &[&str] = &[
    "arith.py",
    "class.py",
    "closure.py",
    "comprehension.py",
    "controlflow.py",
    "dict.py",
    "function.py",
    "generators.py",
    "imports.py",
    "list.py",
    "recursion.py",
    "strings.py",
];

/// 3.14 magic `2b 0e 0d 0a` must head every artifact.
#[test]
fn cpyc_corpus_builds_with_magic_header() {
    let corpus = corpus_dir();
    assert!(corpus.is_dir(), "corpus dir missing: {}", corpus.display());
    let out_dir = std::env::temp_dir().join(format!("apcpyc-test-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir).expect("temp out dir");
    for name in CORPUS {
        let src = corpus.join(name);
        let pyc = out_dir.join(format!("{name}.pyc"));
        let out = Command::new(env!("CARGO_BIN_EXE_antipythony"))
            .args([
                "build",
                "--pyc",
                src.to_str().expect("utf8 corpus path"),
                "-o",
                pyc.to_str().expect("utf8 pyc path"),
            ])
            .output()
            .expect("spawn antipythony");
        assert!(
            out.status.success(),
            "{name}: build failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let bytes = std::fs::read(&pyc).expect("pyc written");
        assert!(bytes.len() > 16, "{name}: pyc too small");
        assert_eq!(
            &bytes[..4],
            &[0x2b, 0x0e, 0x0d, 0x0a],
            "{name}: magic mismatch"
        );
        // zero flags/mtime/size: byte-stable no-timestamp header
        assert!(
            bytes[4..16].iter().all(|&b| b == 0),
            "{name}: header must be zeroed (byte-stable output)"
        );
        // payload starts with TYPE_CODE 'c' (0x63) | FLAG_REF (0x80) = 0xe3
        assert_eq!(
            bytes[16], 0xe3,
            "{name}: payload must marshal a code object"
        );
    }
    let _ = std::fs::remove_dir_all(&out_dir);
}

/// Determinism: identical input → identical bytes (wasm-backend contract).
#[test]
fn cpyc_output_is_byte_stable() {
    let src = corpus_dir().join("arith.py");
    let a = std::env::temp_dir().join(format!("apcpyc-a-{}.pyc", std::process::id()));
    let b = std::env::temp_dir().join(format!("apcpyc-b-{}.pyc", std::process::id()));
    for out in [&a, &b] {
        let st = Command::new(env!("CARGO_BIN_EXE_antipythony"))
            .args([
                "build",
                "--pyc",
                src.to_str().expect("utf8"),
                "-o",
                out.to_str().expect("utf8"),
            ])
            .output()
            .expect("spawn");
        assert!(
            st.status.success(),
            "build failed: {}",
            String::from_utf8_lossy(&st.stderr)
        );
    }
    let da = std::fs::read(&a).expect("a");
    let db = std::fs::read(&b).expect("b");
    assert_eq!(da, db, "byte-stable output");
    let _ = std::fs::remove_file(&a);
    let _ = std::fs::remove_file(&b);
}

/// Unsupported constructs refuse loudly, never emit.
#[test]
fn cpyc_fails_closed_on_unsupported() {
    let out_dir = std::env::temp_dir().join(format!("apcpyc-neg-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir).expect("tmp");
    let src = out_dir.join("neg.py");
    std::fs::write(&src, "try:\n    pass\nexcept Exception:\n    pass\n").expect("write");
    let pyc = out_dir.join("neg.pyc");
    let out = Command::new(env!("CARGO_BIN_EXE_antipythony"))
        .args([
            "build",
            "--pyc",
            src.to_str().expect("utf8"),
            "-o",
            pyc.to_str().expect("utf8"),
        ])
        .output()
        .expect("spawn");
    assert!(!out.status.success(), "try/except must be refused in v1");
    assert!(
        !pyc.exists(),
        "no artifact may be written for a refused module"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}
