//! gh202_base64_b32_differential — gh #202 gate.
//!
//! Completes the base64 module surface: b32/b32hex/a85/b85/z85 families +
//! standard_b64 aliases + MAXLINESIZE/MAXBINSIZE constants, byte-exact vs a
//! live CPython 3.14 resolved through the shared reference seam (same
//! discipline as stdlib_modules_differential.rs: AP_CONFORM_REFERENCE_PYTHON
//! then PATH python3.14, --version-checked; SKIP unless
//! AP_REQUIRE_REFERENCE=1).
//!
//! The probe drives >= 40 observable cases across the new families:
//! encodes (incl. empty/5-byte-aligned tails), decode casefold/map01 arms,
//! adobe/foldspaces/wrapcol/pad flags, ignorechars, and byte-exact error
//! messages (Incorrect padding / Non-base32 digit found / Ascii85 framing
//! + overflow / bad base85 character at position N / memoryview TypeErrors
//! / unexpected-kw + too-many-positional TypeErrors).
//!
//! Values corpus: the probe imports only base64 (S-05-20 documented-
//! divergence row, same posture as base64_binascii_differential); no salted
//! hash, no forbidden APIs, wall-clock-free.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
/// ap-run-eval takes a FILE (no -c / -S), so the source is staged into a
/// unique temp file per call (same shape as stdlib_modules_differential).
fn assert_differential(src: &str) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("gh202_b64_{n}_{:?}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("stage gh202 probe");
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
    // as the test (gh #71 discipline: never a hardcoded target/ path that
    // can silently diff against a stale release binary).
    let actual = Command::new(env!("CARGO_BIN_EXE_ap-run-eval"))
        .arg(&tmp)
        .output()
        .expect("spawn antipythony");
    let _ = std::fs::remove_file(&tmp);
    let expected_out = String::from_utf8_lossy(&expected.stdout);
    let actual_out = String::from_utf8_lossy(&actual.stdout);
    let case = |tag: &str, text: &str| {
        for (i, line) in text.lines().enumerate() {
            println!("  {tag}{i:03}: {line}");
        }
    };
    if expected_out != actual_out || expected.status.code() != actual.status.code() {
        case("REF", &expected_out);
        case("GOT", &actual_out);
        panic!(
            "gh202 base64 differential diverged: rc ref={:?} got={:?}",
            expected.status.code(),
            actual.status.code()
        );
    }
}

// ---------------------------------------------------------------------------
// b32 family: encodes, casefold/map01 decode arms, exact binascii.Error
// messages, positional/keyword arity guards.
// ---------------------------------------------------------------------------

#[test]
fn gh202_b32_family_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64, binascii
def t(label, fn):
    try:
        print(label, '->', repr(fn()))
    except Exception as e:
        print(label, '!!', type(e).__name__, '|', e)
print('consts:', base64.MAXLINESIZE, base64.MAXBINSIZE)
t('enc abc', lambda: base64.b32encode(b'abc'))
t('enc 5b', lambda: base64.b32encode(b'hello'))
t('enc tail1', lambda: base64.b32encode(b'ab'))
t('enc tail2', lambda: base64.b32encode(b'abcde'))
t('enc tail3', lambda: base64.b32encode(b'abcdef'))
t('enc tail4', lambda: base64.b32encode(b'abcdefg'))
t('enc empty', lambda: base64.b32encode(b''))
t('enc str', lambda: base64.b32encode('abc'))
t('enc bytearray', lambda: base64.b32encode(bytearray(b'abc')))
t('enc extra', lambda: base64.b32encode(b'abc', None))
t('dec', lambda: base64.b32decode('MFRGG==='))
t('dec cf', lambda: base64.b32decode('mfrgg===', casefold=True))
t('dec cf pos', lambda: base64.b32decode('MFRGG===', True))
t('dec map01 L', lambda: base64.b32decode('MFRGG01=', map01=b'L'))
t('dec map01 I pos', lambda: base64.b32decode('MFRGG01=', True, b'I'))
t('dec badpad', lambda: base64.b32decode('MFRGG=='))
t('dec badpad9', lambda: base64.b32decode('AAAAAAAAA'))
t('dec pad2', lambda: base64.b32decode('MFRGG2=='))
t('dec extrapad', lambda: base64.b32decode('MFRGG===='))
t('dec baddigit', lambda: base64.b32decode('MFRG1==='))
t('dec 01 nomap', lambda: base64.b32decode('MFRGG01='))
t('dec map01 len2', lambda: base64.b32decode('MFRGG===', map01=b'AB'))
t('dec map01 int', lambda: base64.b32decode('MFRGG===', map01=1))
t('dec pad8', lambda: base64.b32decode('AAAAAAAA'))
t('dec int', lambda: base64.b32decode(3))
t('dec badkw', lambda: base64.b32decode('MFRGG===', bogus=1))
t('hexenc', lambda: base64.b32hexencode(b'abc'))
t('hexenc 5b', lambda: base64.b32hexencode(b'hello'))
t('hexround', lambda: base64.b32hexdecode(base64.b32hexencode(b'abc')))
t('hexdec cf', lambda: base64.b32hexdecode(base64.b32hexencode(b'abc').lower(), casefold=True))
t('hexdec badpad', lambda: base64.b32hexdecode('MFRGG=='))
t('hexdec baddigit', lambda: base64.b32hexdecode('AFBUY9=='))
t('hexenc extra', lambda: base64.b32hexencode(b'abc', None))
t('hexenc str', lambda: base64.b32hexencode('abc'))
print('B32-DONE')
"#,
    );
}

// ---------------------------------------------------------------------------
// a85 family: encode flags (foldspaces/wrapcol/pad/adobe, keyword-only),
// decode arms (foldspaces/adobe/ignorechars), exact ValueError texts.
// ---------------------------------------------------------------------------

#[test]
fn gh202_a85_family_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64, binascii
def t(label, fn):
    try:
        print(label, '->', repr(fn()))
    except Exception as e:
        print(label, '!!', type(e).__name__, '|', e)
t('enc', lambda: base64.a85encode(b'abc'))
t('round', lambda: base64.a85decode(base64.a85encode(b'hello world')))
t('enc adobe', lambda: base64.a85encode(b'abc', adobe=True))
t('enc foldspaces', lambda: base64.a85encode(b'    ', foldspaces=True))
t('enc pad', lambda: base64.a85encode(b'ab', pad=True))
t('enc wrapcol', lambda: base64.a85encode(b'hello world hello world', wrapcol=8))
t('enc wrapcol adobe', lambda: base64.a85encode(b'hello world hello world', wrapcol=8, adobe=True))
t('enc big', lambda: base64.a85encode(b'\xff' * 40, wrapcol=13, adobe=True))
t('enc empty', lambda: base64.a85encode(b''))
t('enc str', lambda: base64.a85encode('abcd'))
t('enc kwonly', lambda: base64.a85encode(b'ab', False))
t('enc badkw', lambda: base64.a85encode(b'ab', bogus=True))
t('enc int', lambda: base64.a85encode(3))
t('dec adobe', lambda: base64.a85decode(base64.a85encode(b'abc', adobe=True), adobe=True))
t('dec adobe noend', lambda: base64.a85decode('<~@:E^', adobe=True))
t('dec foldspaces', lambda: base64.a85decode('y87cUR', foldspaces=True))
t('dec y nofold', lambda: base64.a85decode('y'))
t('dec z tuple', lambda: base64.a85decode('87zUR'))
t('dec z alone', lambda: base64.a85decode('z'))
t('dec baddigit', lambda: base64.a85decode('8|cURu'))
t('dec ignorechars', lambda: base64.a85decode('87 cUR'))
t('dec ignore custom', lambda: base64.a85decode('87#cUR', ignorechars=b'#'))
t('dec empty', lambda: base64.a85decode(''))
t('dec overflow', lambda: base64.a85decode('s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!s8W-!'))
print('A85-DONE')
"#,
    );
}

// ---------------------------------------------------------------------------
// b85 + z85 families + standard_b64 aliases.
// ---------------------------------------------------------------------------

#[test]
fn gh202_b85_z85_std_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64, binascii
def t(label, fn):
    try:
        print(label, '->', repr(fn()))
    except Exception as e:
        print(label, '!!', type(e).__name__, '|', e)
t('b85enc', lambda: base64.b85encode(b'abc'))
t('b85round', lambda: base64.b85decode(base64.b85encode(b'hello world')))
t('b85enc pad', lambda: base64.b85encode(b'ab', pad=True))
t('b85enc padkw', lambda: base64.b85encode(b'ab', pad=False))
t('b85enc empty', lambda: base64.b85encode(b''))
t('b85enc str', lambda: base64.b85encode('abcd'))
t('b85enc badkw', lambda: base64.b85encode(b'ab', bogus=True))
t('b85dec empty', lambda: base64.b85decode(''))
t('b85dec baddigit', lambda: base64.b85decode(b'ab@de'))
t('b85dec overflow', lambda: base64.b85decode(b's8W-!'))
t('z85enc', lambda: base64.z85encode(b'abc'))
t('z85round', lambda: base64.z85decode(base64.z85encode(b'hello world')))
t('z85enc pad', lambda: base64.z85encode(b'ab'))
t('z85enc str', lambda: base64.z85encode('ab'))
t('z85dec baddigit', lambda: base64.z85decode(b'@@@@@'))
t('stdenc', lambda: base64.standard_b64encode(b'abc'))
t('stddec', lambda: base64.standard_b64decode('YWJj'))
t('stddec bad', lambda: base64.standard_b64decode('YWJ'))
print('B85-Z85-STD-DONE')
"#,
    );
}
