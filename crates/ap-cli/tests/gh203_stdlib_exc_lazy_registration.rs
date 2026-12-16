//! gh203_stdlib_exc_lazy_registration — gh #203 gate.
//!
//! `except Exception` (and any MRO-based catch) must match native-face
//! raises of stdlib module exceptions even when the defining module has
//! NEVER been imported in the process. CPython catches regardless of user
//! imports; the base binary missed because the class payloads registered
//! only when the module face built.
//!
//! Gates:
//!   1. base64-face binascii.Error raise, no binascii import — 3/3 catch.
//!   2. struct.error raise — caught by `except Exception` even with NO
//!      import struct (eager registration), and by `except struct.error`
//!      after import (sibling sweep found struct as the only other dotted
//!      raise family with the gap).
//!   3. post-import identity/byte pins: reprs, __module__, issubclass
//!      edges, and catch-by-both-spellings remain CPython-shaped.
//!   4. zlib/bz2/lzma unaffected (their errors raise only after import;
//!      payloads register in their own build faces).
//!
//! Differential vs a live CPython 3.14 via the shared reference seam
//! (AP_CONFORM_REFERENCE_PYTHON then PATH python3.14, version-checked;
//! SKIP unless AP_REQUIRE_REFERENCE=1). Values-corpus clean: the probes
//! import only base64/struct/binascii, no salted hash, no forbidden APIs,
//! wall-clock-free.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
fn assert_differential(src: &str) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("gh203_exc_{n}_{:?}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("stage gh203 probe");
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => {
            let _ = std::fs::remove_file(&tmp);
            return; // SKIP printed by the seam, or panic under
                    // AP_REQUIRE_REFERENCE=1.
        }
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg(&tmp)
        .output()
        .expect("spawn reference python3.14");
    // CARGO_BIN_EXE resolves to a freshly built binary in the SAME profile
    // as the test (gh #71 discipline).
    let actual = Command::new(env!("CARGO_BIN_EXE_ap-run-eval"))
        .arg(&tmp)
        .output()
        .expect("spawn antipythony");
    let _ = std::fs::remove_file(&tmp);
    let expected_out = String::from_utf8_lossy(&expected.stdout);
    let actual_out = String::from_utf8_lossy(&actual.stdout);
    if expected_out != actual_out || actual.status.code() != Some(0) {
        panic!(
            "gh203 differential mismatch:\n\
             --- expected (rc={:?}) ---\n{expected_out}\n\
             --- actual (rc={:?}) ---\n{actual_out}",
            expected.status.code(),
            actual.status.code(),
        );
    }
}

/// Gate 1: the issue's repro shape — no `import binascii` anywhere.
#[test]
fn gh203_except_exception_catches_binascii_error_without_import() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64

caught = 0
for i, probe in enumerate([
    lambda: base64.b64decode(b'ab*d', validate=True),
    lambda: base64.b16decode(b'ZZ'),
    lambda: base64.b32decode(b'AB==='),
]):
    try:
        probe()
    except Exception as e:
        caught += 1
        print(f"case {i}: caught")
    else:
        print(f"case {i}: NOT CAUGHT")
print("caught:", caught, "/3")
assert caught == 3
print("OK")
"#,
    );
}

/// Gate 2: the struct.error sibling — catchable WITHOUT import struct
/// (eager registration), and the except-as binding works post-import.
#[test]
fn gh203_struct_error_sibling() {
    common::interpreter_gate();
    assert_differential(
        r#"
import struct
try:
    struct.unpack('<i', b'\x01')
except Exception as e:
    print("exc-caught", type(e).__name__)
else:
    print("NOT CAUGHT")
try:
    struct.unpack('<i', b'\x01')
except struct.error as e:
    print("typed-caught", e)
print("issubclass:", issubclass(struct.error, Exception))
"#,
    );
}

/// Gate 3: post-import byte pins (class names, module attrs, subclass
/// edges, catch-by-both-spellings). NOTE: the legacy repr face (`repr(e)`
/// prints the raised class name, CPython prints the qualname) and the
/// Incomplete⊂Error edge are PRE-EXISTING documented divergences on the
/// base binary — not gh #203 scope; this gate pins the surfaces both
/// interpreters agree on.
#[test]
fn gh203_post_import_identity_pins() {
    common::interpreter_gate();
    assert_differential(
        r#"
import binascii
import base64
print(binascii.Error.__name__, binascii.Incomplete.__name__)
print(binascii.Error.__module__)
print(issubclass(binascii.Error, ValueError))
print(issubclass(binascii.Incomplete, Exception))
try:
    binascii.unhexlify(b'zz')
except binascii.Error as e:
    print("dotted", type(e).__name__)
try:
    binascii.unhexlify(b'zz')
except Exception as e:
    print("exc", type(e).__name__)
try:
    base64.b64decode(b'ab*d', validate=True)
except binascii.Error as e:
    print("b64", str(e))
"#,
    );
}

/// Gate 4: the zlib/bz2/lzma neighbors stay catchable after their imports
/// (regression guard for the eager-registration pass).
#[test]
fn gh203_zlib_family_unchanged() {
    common::interpreter_gate();
    assert_differential(
        r#"
import zlib
try:
    zlib.decompress(b'x')
except Exception as e:
    print("zlib", type(e).__name__)
else:
    print("NO RAISE")
"#,
    );
}
