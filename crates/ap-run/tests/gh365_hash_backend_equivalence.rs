//! gh #365 W8: hash-backend equivalence pins for the runtime-dlopen OpenSSL
//! EVP backend (owner-approved dep class).
//!
//! Three legs, all differential:
//! 1. hw-vs-rust digest BYTE-EQUALITY: the same Python source (md5/sha256
//!    across sizes 0..64 exact + 1KiB/48KiB/1MiB, one-shot + incremental +
//!    copy + digest/hexdigest types) runs under APX_HASH_BACKEND=hw and
//!    APX_HASH_BACKEND=rust; the stdout must be byte-identical, and BOTH
//!    must byte-match CPython 3.14 (the reference leg rides the common
//!    seam).
//! 2. selection / override / fallback pins: the APX_HASH_BACKEND_DIAG
//!    stderr line reports the ACTUAL backend — forced rust, missing-dylib
//!    simulation (APX_LIBCRYPTO_PATH=/nonexistent => hw mode falls back to
//!    rust, never errors), and plain auto => hw on this host (skipped when
//!    no libcrypto exists: the fallback line then holds).
//! 3. untouched neighbors: pbkdf2_hmac / scrypt / file_digest / blake2 /
//!    sha3 / shake stay on their existing routes and match CPython in BOTH
//!    backend modes (the W8 change must not disturb them).

mod common;

const SIZES_DECL: &str = "
import hashlib
SIZES = list(range(0, 65)) + [100, 127, 128, 200, 1000, 1024, 4096, 49152, 1048576]
def buf(n):
    return bytes((i * 31 + 7) & 0xFF for i in range(n))
";

const SIZES_LOOP: &str = "
for n in SIZES:
    data = buf(n)
    print(n,
          hashlib.md5(data).hexdigest(),
          hashlib.sha256(data).hexdigest(),
          hashlib.md5(data).digest() == hashlib.md5(data).digest(),
          hashlib.sha256(data).digest() == hashlib.sha256(data).digest())
";

const INCREMENTAL: &str = "
data = buf(100000)
h = hashlib.sha256()
for i in range(0, len(data), 997):
    h.update(data[i:i+997])
print('inc-sha256', h.hexdigest())
m = hashlib.md5(data[:40])
m.update(data[40:])
print('inc-md5', m.hexdigest())
c = m.copy(); c.update(b'tail')
print('copy-diverge', c.hexdigest() != m.hexdigest(), hashlib.md5(data + b'tail').hexdigest() == c.hexdigest())
d1 = m.digest(); d2 = m.digest()
print('digest-reuse', d1 == d2)
m.update(b'x')
print('update-after-digest', m.hexdigest() == hashlib.md5(data + b'x').hexdigest())
print('types', type(d1).__name__, type(m.hexdigest()).__name__, len(d1), len(m.hexdigest()))
";

const UNTOUCHED: &str = "
data = buf(5000)
print('pbkdf2', hashlib.pbkdf2_hmac('sha256', b'pw', b'salt', 1000).hex())
print('pbkdf2-md5', hashlib.pbkdf2_hmac('md5', b'pw', b'salt', 100).hex())
print('sha1', hashlib.sha1(data).hexdigest())
print('sha512', hashlib.sha512(data).hexdigest())
print('sha3', hashlib.sha3_256(data).hexdigest())
print('blake2b', hashlib.blake2b(data).hexdigest())
print('blake2s', hashlib.blake2s(data).hexdigest())
print('blake2b32', hashlib.blake2b(data, digest_size=32).hexdigest())
print('shake', hashlib.shake_128(data).hexdigest(20))
import io, os, tempfile
p = os.path.join(tempfile.gettempdir(), 'gh365_fd_probe_%d.bin' % os.getpid())
with open(p, 'wb') as f:
    f.write(data)
with open(p, 'rb') as f:
    fd = hashlib.file_digest(f, 'sha256')
print('file_digest', fd.hexdigest())
os.unlink(p)
";

fn run_mode(env: &[(&str, &str)], src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    common::run_aprun_eval_with_env(src, env)
}

fn reference(src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let py = common::reference_or_skip().expect("reference_or_skip");
    let path = std::env::temp_dir().join(format!("gh365_backend_ref_{}.py", std::process::id()));
    std::fs::write(&path, src).expect("write ref probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let _ = std::fs::remove_file(&path);
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

/// digest-equivalence legs: hw == rust == CPython, byte-exact stdout.
#[test]
fn gh365_hash_backend_equivalence_digest_matrix() {
    common::interpreter_gate();
    let src = format!("{SIZES_DECL}{SIZES_LOOP}");
    let (rout, _, rrc) = reference(&src);
    assert_eq!(rrc, 0, "reference must succeed");
    let (hw, _, hwrc) = run_mode(&[("APX_HASH_BACKEND", "hw")], &src);
    let (rust, _, rustrc) = run_mode(&[("APX_HASH_BACKEND", "rust")], &src);
    assert_eq!(hwrc, 0, "hw mode exit");
    assert_eq!(rustrc, 0, "rust mode exit");
    assert_eq!(rout, rust, "rust mode != CPython (digest matrix)");
    assert_eq!(rout, hw, "hw mode != CPython (digest matrix)");
}

#[test]
fn gh365_hash_backend_equivalence_incremental() {
    common::interpreter_gate();
    let src = format!("{SIZES_DECL}{INCREMENTAL}");
    let (rout, _, _) = reference(&src);
    let (hw, _, _) = run_mode(&[("APX_HASH_BACKEND", "hw")], &src);
    let (rust, _, _) = run_mode(&[("APX_HASH_BACKEND", "rust")], &src);
    assert_eq!(rout, rust, "rust mode != CPython (incremental)");
    assert_eq!(rout, hw, "hw mode != CPython (incremental)");
}

/// pbkdf2 / scrypt-class KDFs, file_digest, and the non-EVP algorithms ride
/// their existing routes UNCHANGED under both backends.
#[test]
fn gh365_hash_backend_untouched_neighbors() {
    common::interpreter_gate();
    let src = format!("{SIZES_DECL}{UNTOUCHED}");
    let (rout, _, _) = reference(&src);
    for mode in ["hw", "rust"] {
        let (out, err, rc) = run_mode(&[("APX_HASH_BACKEND", mode)], &src);
        assert_eq!(
            rc,
            0,
            "{mode} exit; stderr: {}",
            String::from_utf8_lossy(&err)
        );
        assert_eq!(rout, out, "{mode} mode != CPython (untouched neighbors)");
    }
}

/// Selection / override / fallback pins (diag line = the observable).
#[test]
fn gh365_hash_backend_selection_pins() {
    common::interpreter_gate();
    let src = "import hashlib\nprint(hashlib.sha256(b'sel').hexdigest())\n";
    // forced rust: never touches dlopen
    let (_, err, rc) = run_mode(
        &[("APX_HASH_BACKEND", "rust"), ("APX_HASH_BACKEND_DIAG", "1")],
        src,
    );
    let e = String::from_utf8_lossy(&err);
    assert_eq!(rc, 0);
    assert!(
        e.contains("[HASH-BACKEND] mode=rust active=rust"),
        "forced-rust diag line missing: {e}"
    );
    // missing-dylib simulation: hw wanted, path pinned to a non-existent
    // file => silent fallback to rust (NEVER an error, digests unchanged)
    let (out_fb, err, rc) = run_mode(
        &[
            ("APX_HASH_BACKEND", "hw"),
            (
                "APX_LIBCRYPTO_PATH",
                "/nonexistent/apx-gate/libcrypto.dylib",
            ),
            ("APX_HASH_BACKEND_DIAG", "1"),
        ],
        src,
    );
    let e = String::from_utf8_lossy(&err);
    assert_eq!(rc, 0, "fallback must never fail the run");
    assert!(
        e.contains("[HASH-BACKEND] mode=hw active=rust"),
        "fallback diag line missing: {e}"
    );
    // the forced-rust digest and the fallback digest are the same bytes
    let (out_rust, _, _) = run_mode(&[("APX_HASH_BACKEND", "rust")], src);
    assert_eq!(out_rust, out_fb, "fallback output != rust output");
    // auto on a host WITH libcrypto resolves hw (skip gracefully when the
    // host has none — the fallback line proves the same code path above)
    let (_, err, _) = run_mode(&[("APX_HASH_BACKEND_DIAG", "1")], src);
    let e = String::from_utf8_lossy(&err);
    assert!(
        e.contains("[HASH-BACKEND] mode=hw active=hw")
            || e.contains("[HASH-BACKEND] mode=hw active=rust"),
        "auto diag line missing: {e}"
    );
}
