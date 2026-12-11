//! gh #288: hashlib face gaps vs CPython 3.14 — the post-gh#208 remainder:
//! blake2b/blake2s TYPE faces (`<class '_blake2.blake2b'>`), new/file_digest
//! `function` kind, the hashlib.py-private faces (__all__ tuple,
//! __block_openssl_constructor set, __builtin_constructor_cache dict,
//! __get_builtin_constructor function, _hashlib module attr), and the
//! blake2 ctor behavior riding the Type face.
//!
//! Differential vs CPython 3.14 (byte-exact stdout + exit code), resolved
//! through the shared reference seam in tests/common/mod.rs.

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return, // SKIP printed by the seam, or panic under
                        // AP_REQUIRE_REFERENCE=1.
    };
    let expected = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh288_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out,
        actual_out,
        "stdout mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn gh288_hashlib_face_kinds_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
print(type(hashlib.blake2b).__name__, type(hashlib.blake2s).__name__)
print(hashlib.blake2b, hashlib.blake2s)
print(type(hashlib.md5).__name__, type(hashlib.sha256).__name__)
print(type(hashlib.pbkdf2_hmac).__name__, type(hashlib.scrypt).__name__)
print(type(hashlib.new).__name__, type(hashlib.file_digest).__name__)
print(type(hashlib.__get_builtin_constructor).__name__)
print(type(hashlib.__block_openssl_constructor).__name__,
      sorted(hashlib.__block_openssl_constructor))
print(type(hashlib.__builtin_constructor_cache).__name__,
      sorted(hashlib.__builtin_constructor_cache))
print(type(hashlib._hashlib).__name__)
print(tuple(sorted(hashlib.__all__)))
"#,
    );
}

#[test]
fn gh288_hashlib_blake_ctor_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
h = hashlib.blake2b(b"abc")
print(h.hexdigest())
print(hashlib.blake2s(b"abc").hexdigest())
print(hashlib.blake2b(b"abc", digest_size=8).hexdigest())
print(hashlib.blake2s(b"abc", digest_size=4).hexdigest())
print(hashlib.blake2b(b"abc").name, hashlib.blake2b(b"abc").digest_size)
"#,
    );
}
