//! gh #186 — codec error-handler residual pins (errors= type validation,
//! positional arity texts, decode/encode backslashreplace widths).
//!
//! CPython 3.14.7 oracle probed live (2026-12-03, /opt/homebrew/bin/python3.14):
//!   1. errors=/encoding= accept ONLY str: "decode() argument 'errors' must
//!      be str, not <type>" (None prints as "None" — the arg-clinic special
//!      case, not the type name "NoneType").
//!   2. Arity: bytes.decode/str.encode "decode() takes at most 2 arguments
//!      (N given)"; codecs.decode/encode "takes at most 3 arguments (N
//!      given)" / "missing required argument 'obj' (pos 1)".
//!   3. backslashreplace widths: DECODE emits \xNN PER BYTE of the error
//!      span (never \uNNNN/\UNNNNNNNN — those are encode-only widths);
//!      ENCODE emits \xNN <0x100, \uNNNN <0x10000, \UNNNNNNNN astral.
//!      mbc (gbk/euc_jp/big5/gb18030/hz/iso2022) decode backslashreplace
//!      consumes the error span and resumes.
//!
//! Differential probes vs live python3.14 (tests/common:
//! AP_CONFORM_REFERENCE_PYTHON -> PATH python3.14; skips locally when
//! absent, hard-fails under AP_REQUIRE_REFERENCE=1). Both interpreters run
//! the SAME source; stdout bytes + exit code must match.

mod common;

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh186_codec_{}_{}.py",
        std::process::id(),
        stamp
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(
        common::diagnostic_env::clean_command(common::ap_run_eval_bin()).arg(&tmp),
    );
    std::fs::remove_file(&tmp).ok();

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "probe {name}: exit code mismatch\n-- ref stdout --\n{expected_out}\n-- our stdout --\n{actual_out}\n-- our stderr --\n{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(expected_out, actual_out, "probe {name}: stdout mismatch");
}

// ---------------------------------------------------------------------------
// Shape 1: errors= / encoding= TYPE validation
// ---------------------------------------------------------------------------

/// bytes.decode / str.encode / codecs.decode / codecs.encode with a non-str
/// errors argument: CPython's arg-clinic text, None printed as "None".
#[test]
fn pin_errors_type_validation() {
    common::interpreter_gate();
    check(
        "errors-type-validation",
        r#"
import codecs
cases = [
    (123, "int"),
    (None, "None"),
    (1.5, "float"),
    (b"x", "bytes"),
    (["x"], "list"),
    (True, "bool"),
]
for val, tname in cases:
    for call, label in [
        (lambda v=val: b'ab'.decode('utf-8', v), 'bytes.decode'),
        (lambda v=val: 'ab'.encode('utf-8', v), 'str.encode'),
        (lambda v=val: codecs.decode(b'ab', 'utf-8', v), 'codecs.decode'),
        (lambda v=val: codecs.encode('ab', 'utf-8', v), 'codecs.encode'),
    ]:
        try:
            call()
            print(label, tname, "NO-RAISE")
        except TypeError as e:
            print(label, tname, e)
# encoding= type validation
for val, tname in [(123, "int"), (None, "None"), (b"utf-8", "bytes")]:
    for call, label in [
        (lambda v=val: b'ab'.decode(v), 'bytes.decode'),
        (lambda v=val: 'ab'.encode(v), 'str.encode'),
        (lambda v=val: codecs.decode(b'ab', v), 'codecs.decode'),
        (lambda v=val: codecs.encode('ab', v), 'codecs.encode'),
    ]:
        try:
            call()
            print(label, 'enc', tname, "NO-RAISE")
        except TypeError as e:
            print(label, 'enc', tname, e)
# kwarg forms
try:
    b'ab'.decode('utf-8', errors=123)
    print('kw errors NO-RAISE')
except TypeError as e:
    print('kw errors', e)
try:
    b'ab'.decode(encoding=123)
    print('kw encoding NO-RAISE')
except TypeError as e:
    print('kw encoding', e)
try:
    'ab'.encode('utf-8', errors=None)
    print('kw enc-err NO-RAISE')
except TypeError as e:
    print('kw enc-err', e)
try:
    b'ab'.decode(bogus=1)
    print('kw bogus NO-RAISE')
except TypeError as e:
    print('kw bogus', e)
# valid kwargs still work
print(repr(b'ab'.decode(encoding='utf-8', errors='replace')))
print(repr('ab'.encode(encoding='utf-8')))
"#,
    );
}

// ---------------------------------------------------------------------------
// Shape 2: positional arity texts
// ---------------------------------------------------------------------------

#[test]
fn pin_arity_messages() {
    common::interpreter_gate();
    check(
        "arity-messages",
        r#"
import codecs
cases = [
    (lambda: b'ab'.decode('utf-8', 'strict', 'x'), 'bytes.decode'),
    (lambda: 'ab'.encode('utf-8', 'strict', 'x'), 'str.encode'),
    (lambda: codecs.decode(b'ab', 'utf-8', 'strict', 'x'), 'codecs.decode'),
    (lambda: codecs.encode('ab', 'utf-8', 'strict', 'x'), 'codecs.encode'),
    (lambda: codecs.decode(), 'codecs.decode-0'),
    (lambda: codecs.encode(), 'codecs.encode-0'),
    (lambda: codecs.decode(b'ab', 'utf-8', 'strict', 'x', 'y'), 'codecs.decode-4'),
]
for call, label in cases:
    try:
        call()
        print(label, "NO-RAISE")
    except TypeError as e:
        print(label, e)
# kwarg collision (positional + kwarg for the same parameter)
try:
    codecs.decode(b'ab', 'utf-8', encoding='utf-8')
    print('dup NO-RAISE')
except TypeError as e:
    print('dup', e)
"#,
    );
}

// ---------------------------------------------------------------------------
// Shape 3: backslashreplace WIDTHS
// ---------------------------------------------------------------------------

/// DECODE backslashreplace: \xNN per BYTE on every codec family; the mbc
/// engines consume the error span and resume.
#[test]
fn pin_decode_backslashreplace_widths() {
    common::interpreter_gate();
    check(
        "decode-bs-widths",
        r#"
data = bytes([0x81, 0x41, 0xA1, 0x42, 0x8F, 0xA2, 0xEB])
print(repr(data.decode('gbk', 'backslashreplace')))
print(repr(bytes([0xA1, 0x40, 0x88, 0x0d, 0xFC, 0xFE]).decode('big5', 'backslashreplace')))
print(repr(bytes([0x8F, 0xA2]).decode('euc_jp', 'backslashreplace')))
print(repr(bytes([0x81, 0x30, 0x81]).decode('gb18030', 'backslashreplace')))
print(repr(bytes([0x81, 0x30, 0x81, 0x30, 0x81, 0x30, 0x81]).decode('gb18030', 'backslashreplace')))
print(repr(bytes([0x81]).decode('gbk', 'backslashreplace')))
print(repr(bytes([0xfc, 0xfe, 0x41]).decode('shift_jis', 'backslashreplace')))
print(repr(bytes([0xfd, 0xfe]).decode('cp949', 'backslashreplace')))
print(repr(bytes([0x81, 0x41]).decode('johab', 'backslashreplace')))
print(repr(bytes([0x7e, 0x41]).decode('hz', 'backslashreplace')))
print(repr(bytes([0x7e, 0x7b, 0x21, 0x41, 0x7d, 0x7e, 0x7d]).decode('hz', 'backslashreplace')))
print(repr(bytes([0x1b, 0x24, 0x41, 0x41]).decode('iso2022_kr', 'backslashreplace')))
print(repr(bytes([0x80, 0xff]).decode('ascii', 'backslashreplace')))
print(repr(b'\x80\xff\xf0\x90\x80'.decode('utf-8', 'backslashreplace')))
print(repr(b'\x00\xd8\x41\x00'.decode('utf-16-le', 'backslashreplace')))
print(repr(b'\x00\xd8\x00\x00'.decode('utf-32-le', 'backslashreplace')))
"#,
    );
}

/// ENCODE backslashreplace widths: \xNN <0x100, \uNNNN <0x10000,
/// \UNNNNNNNN astral (lowercase hex).
#[test]
fn pin_encode_backslashreplace_widths() {
    common::interpreter_gate();
    check(
        "encode-bs-widths",
        r#"
print(repr('a\u0101b'.encode('ascii', 'backslashreplace')))
print(repr('a\u0800b'.encode('ascii', 'backslashreplace')))
print(repr('a\u8000b'.encode('ascii', 'backslashreplace')))
print(repr('a\U00010000b'.encode('ascii', 'backslashreplace')))
print(repr('a\U0010ffffb'.encode('ascii', 'backslashreplace')))
print(repr('a\u0101\u0800\U0002F800\ud800'.encode('gbk', 'backslashreplace')))
print(repr('\u4e02'.encode('gbk', 'surrogateescape')))
"#,
    );
}

/// Unknown-handler and encode-only-handler-on-decode semantics that the
/// type-validation wave touches (unchanged shapes, pinned as guards).
#[test]
fn pin_handler_guards() {
    common::interpreter_gate();
    check(
        "handler-guards",
        r#"
try:
    b'\xff'.decode('ascii', 'xyz')
    print('NO-RAISE')
except LookupError as e:
    print('LookupError', e)
print(repr(b'ab'.decode('ascii', 'xyz')))
try:
    b'\x81'.decode('gbk', 'xyz')
    print('mbc NO-RAISE')
except LookupError as e:
    print('mbc LookupError', e)
try:
    b'\x80'.decode('utf-8', 'xmlcharrefreplace')
    print('xml NO-RAISE')
except TypeError as e:
    print('xml TypeError', e)
"#,
    );
}
