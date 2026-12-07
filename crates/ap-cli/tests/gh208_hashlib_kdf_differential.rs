//! gh #208: hashlib pbkdf2_hmac / scrypt / file_digest + the sha1() no-arg
//! crash fix — differential vs CPython 3.14 (byte-exact stdout + exit code),
//! resolved through the shared reference seam in tests/common/mod.rs.
//!
//! Covers:
//! - pbkdf2_hmac RFC 6070/NIST vectors (sha1/sha256/sha512, dklen kwarg)
//! - scrypt RFC 7914-shape vector + parameter validation taxonomy
//! - file_digest on BytesIO (name str + constructor callable) + error faces
//! - the no-arg constructor fix (hashlib.sha1() — hmac.py digest_cons blocker)
//!   incl. update/copy live-state behavior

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
    let tmp = std::env::temp_dir().join(format!("ap_gh208_case_{}_{}.py", std::process::id(), n));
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
fn gh208_pbkdf2_hmac_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
# RFC 6070 vectors (PBKDF2-HMAC-SHA1) + NIST (SHA-256/512)
print(hashlib.pbkdf2_hmac("sha1", b"password", b"salt", 1).hex())
print(hashlib.pbkdf2_hmac("sha1", b"password", b"salt", 2).hex())
print(hashlib.pbkdf2_hmac("sha1", b"password", b"salt", 4096)[:16].hex())
print(hashlib.pbkdf2_hmac("sha256", b"password", b"salt", 1).hex())
print(hashlib.pbkdf2_hmac("sha512", b"password", b"salt", 2).hex())
# dklen kwarg + default
print(hashlib.pbkdf2_hmac("sha256", b"p", b"s", 2, dklen=5).hex())
print(len(hashlib.pbkdf2_hmac("sha256", b"p", b"s", 2)))
# md5 + sha3 families ride the same construction
print(hashlib.pbkdf2_hmac("md5", b"p", b"s", 1).hex())
print(hashlib.pbkdf2_hmac("sha3_256", b"p", b"s", 1).hex())
def exc(fn, *a, **k):
    try:
        return "value " + repr(fn(*a, **k))
    except Exception as e:
        return type(e).__name__ + ": " + str(e)
print(exc(hashlib.pbkdf2_hmac, "nope", b"p", b"s", 2))
print(exc(hashlib.pbkdf2_hmac, "sha256", "p", b"s", 2))
print(exc(hashlib.pbkdf2_hmac, "sha256", b"p", "s", 2))
print(exc(hashlib.pbkdf2_hmac, "sha256", b"p", b"s", 0))
print(exc(hashlib.pbkdf2_hmac, "sha256", b"p", b"s", 2, dklen=-1))
print(exc(hashlib.pbkdf2_hmac, 123, b"p", b"s", 2))
print(exc(hashlib.pbkdf2_hmac, "sha256", b"p", b"s", 2.5))
"#,
    );
}

#[test]
fn gh208_scrypt_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
print(hashlib.scrypt(b"p", salt=b"s", n=2, r=8, p=1).hex())
print(hashlib.scrypt(b"password", salt=b"NaCl", n=1024, r=8, p=16, dklen=32, maxmem=0).hex())
print(len(hashlib.scrypt(b"x", salt=b"y", n=4, r=8, p=2, dklen=10)))
def exc(fn, *a, **k):
    try:
        return "value " + repr(fn(*a, **k))
    except Exception as e:
        return type(e).__name__ + ": " + str(e)
print(exc(hashlib.scrypt, b"p", salt=b"s", n=3, r=8, p=1))
print(exc(hashlib.scrypt, b"p", salt=b"s", n=2, r=0, p=1))
print(exc(hashlib.scrypt, b"p", salt=b"s", n=2, r=8, p=0))
print(exc(hashlib.scrypt, "p", salt=b"s", n=2, r=8, p=1))
"#,
    );
}

#[test]
fn gh208_file_digest_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib, io
# name-string form
print(hashlib.file_digest(io.BytesIO(b"abc"), "sha256").hexdigest())
# constructor-callable form
print(hashlib.file_digest(io.BytesIO(b"abc"), hashlib.sha256).hexdigest())
# larger payload crossing chunk boundaries
data = bytes(range(256)) * 2048
print(hashlib.file_digest(io.BytesIO(data), "sha1").hexdigest())
# the returned object is a LIVE hasher (name + update work)
d = hashlib.file_digest(io.BytesIO(b"abc"), "sha256")
print(d.name)
d.update(b"def")
print(d.hexdigest())
def exc(fn, *a, **k):
    try:
        return "value " + repr(fn(*a, **k))
    except Exception as e:
        return type(e).__name__ + ": " + str(e)
print(exc(hashlib.file_digest, "/dev/null", "sha256"))
print(exc(hashlib.file_digest, io.BytesIO(b"abc"), "nope"))
"#,
    );
}

#[test]
fn gh208_sha1_noarg_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import hashlib
# the gh #208 crash: no-arg constructors (hmac.py digest_cons blocker)
for name in ("md5", "sha1", "sha224", "sha256", "sha384", "sha512",
             "sha3_224", "sha3_256", "sha3_384", "sha3_512"):
    h = getattr(hashlib, name)()
    print(name, h.hexdigest())
# live update/copy state on a no-arg hasher
h = hashlib.sha1()
print(h.hexdigest())
h.update(b"a")
print(h.hexdigest())
h2 = h.copy()
h2.update(b"b")
print(h2.hexdigest(), h.hexdigest())
# shake + blake2 no-arg too
s = hashlib.shake_128()
print(s.hexdigest(8))
b = hashlib.blake2b()
print(b.hexdigest()[:16])
"#,
    );
}
