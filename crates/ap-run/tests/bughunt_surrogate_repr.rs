//! bughunt_surrogate_repr — B2/F1 lone-surrogate byte-carrier pins (leaf A).
//!
//! Design: `.hermes/audits/2026-11-29-surrogate-repr-design.md` §4.4, pins
//! 5, 6, 7, 13, 14, 15, 16, 18, 19 (+ a non-surrogate byte-identity batch).
//!
//! A lone surrogate (U+D800..U+DFFF) is not a Unicode scalar value, so it
//! can never live in a Rust `str`; the runtime carries it as WTF-8 bytes in
//! `PyString::StrRepr::Wtf8`. These probes only exercise the leaf-A
//! surfaces (encode/decode, len/ord/chr, repr/ascii, hash/sort/dict,
//! literals) — the `chars()`-based consumers (json/format/print/str
//! methods) are leaf B and deliberately NOT pinned here.
//!
//! Differential probes vs live `python3.14` (reference resolved by
//! tests/common: env AP_CONFORM_REFERENCE_PYTHON -> PATH python3.14; skips
//! locally when absent, hard-fails under AP_REQUIRE_REFERENCE=1).
//! Both interpreters run the SAME source; stdout bytes + exit code must match.

mod common;

fn ap_run_eval() -> &'static str {
    ap_run_eval_dyn().leak()
}

fn ap_run_eval_dyn() -> String {
    match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("debug/ap-run-probe"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-0304c/debug/ap-run-probe"),
    }
    .to_string_lossy()
    .into_owned()
}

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
        "ap_surrogate_repr_{}_{}.py",
        std::process::id(),
        stamp
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual =
        common::fenced_output(common::diagnostic_env::clean_command(ap_run_eval()).arg(&tmp));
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

/// Pin 5: `'\ud800'.encode('utf-8','surrogatepass')` -> b'\xed\xa0\x80'.
/// RED pre-fix: `encode_bytes` took a `&str`, so the surrogate had to be a
/// `str` (UB / debug-build abort).
#[test]
fn pin5_encode_utf8_surrogatepass() {
    common::interpreter_gate();
    check(
        "pin5-utf8-surrogatepass",
        r#"
s = '\ud800'
print(s.encode('utf-8', 'surrogatepass'))
print('a\ud800b'.encode('utf-8', 'surrogatepass'))
try:
    s.encode('utf-8')
    print("NO-RAISE")
except UnicodeEncodeError as e:
    print("UnicodeEncodeError", e)
"#,
    );
}

/// Pin 6: `b'\xed\xa0\x80'.decode('utf-8','surrogatepass')` -> '\ud800'.
#[test]
fn pin6_decode_utf8_surrogatepass() {
    common::interpreter_gate();
    check(
        "pin6-decode-surrogatepass",
        r#"
x = b'\xed\xa0\x80'.decode('utf-8', 'surrogatepass')
print(repr(x), len(x), ord(x))
y = b'a\xed\xa0\x80b'.decode('utf-8', 'surrogatepass')
print(repr(y), len(y))
"#,
    );
}

/// Pin 7: `b'\xed\xa0\x80'.decode('utf-8','surrogateescape')` ->
/// one U+DCxx per BYTE.
#[test]
fn pin7_decode_utf8_surrogateescape() {
    common::interpreter_gate();
    check(
        "pin7-decode-surrogateescape",
        r#"
x = b'\xed\xa0\x80'.decode('utf-8', 'surrogateescape')
print(repr(x), len(x))
print(b'\xff'.decode('utf-8', 'surrogateescape') == '\udcff')
"#,
    );
}

/// Pin 13: `len(rf"\ud800")` is 6 (raw string keeps the 6 literal chars).
#[test]
fn pin13_raw_string_length() {
    common::interpreter_gate();
    check(
        "pin13-raw-len",
        r#"
print(len(rf"\ud800"), len(r"\ud800"))
print(repr(rf"\ud800"[:2]))
"#,
    );
}

/// Pin 14: len/ord/chr on lone surrogates.
#[test]
fn pin14_len_ord_chr() {
    common::interpreter_gate();
    check(
        "pin14-len-ord-chr",
        r#"
s = '\ud800'
print(len(s), ord(s), repr(chr(0xd800)), len('a\ud800b'))
print(repr(chr(0xdc00)), ord(chr(0xdc00)))
try:
    chr(0x110000)
except ValueError as e:
    print("ValueError", e)
"#,
    );
}

/// Pin 15: repr/ascii escape the surrogate as \udXXX.
#[test]
fn pin15_repr_ascii() {
    common::interpreter_gate();
    check(
        "pin15-repr-ascii",
        r#"
s = '\ud800'
print(repr(s))
print(ascii(s))
print(repr('a\ud800b'))
print(repr(['\ud800']))
"#,
    );
}

/// Pin 16: code-point ordering, hash equality, dict-key lookup.
#[test]
fn pin16_sort_hash_dict() {
    common::interpreter_gate();
    check(
        "pin16-sort-hash-dict",
        r#"
xs = ['\ud800', 'a', '\U0001f600']
print(repr(sorted(xs)))
print(repr(sorted(xs, reverse=True)))
d = {'\ud800': 1, 'a': 2}
print(d['\ud800'], len(d))
print(hash('\ud800') == hash(chr(0xd800)))
print('\ud800' in d, 'b' in d)
"#,
    );
}

/// Pin 18: utf-16/utf-32 `surrogatepass` encode + decode byte-exactness.
#[test]
fn pin18_utf16_utf32_surrogatepass() {
    common::interpreter_gate();
    check(
        "pin18-utf16-utf32",
        r#"
s = '\ud800'
print(s.encode('utf-16', 'surrogatepass'))
print(s.encode('utf-32', 'surrogatepass'))
print(b'\xff\xfe\x00\xd8'.decode('utf-16', 'surrogatepass') == s)
print(b'\xff\xfe\x00\x00\x00\xd8\x00\x00'.decode('utf-32', 'surrogatepass') == s)
try:
    s.encode('utf-16')
except UnicodeEncodeError as e:
    print("UnicodeEncodeError", e)
"#,
    );
}

/// Pin 19: a `"\ud800"` literal inside a hot function materializes with
/// len 1 instead of parking `SystemError: non-UTF8 string constant`
/// (ap-codegen-native `runtime.rs` pre-fix behaviour).
#[test]
fn pin19_literal_in_hot_function() {
    common::interpreter_gate();
    check(
        "pin19-hot-literal",
        r#"
def hot(n):
    t = 0
    for _ in range(n):
        x = "\ud800"
        t += len(x)
    return t
print(hot(500))
print(len("\ud800"), repr("\ud800"))
print(len("a\ud800" "b"))
"#,
    );
}

/// Non-surrogate byte-identity: ordinary strings must be untouched by the
/// byte-carrier migration (same bytes, same hash paths, same repr).
///
/// `ascii()` is asserted for BMP text only: `builtin_ascii` emits a UTF-16
/// surrogate pair (`\ud83d\ude00`) where CPython emits `\U0001f600` for
/// astral characters — a PRE-EXISTING divergence unrelated to B2/F1
/// (builtins.rs `builtin_ascii`, untouched by this leaf).
#[test]
fn nonsurrogate_text_unchanged() {
    common::interpreter_gate();
    check(
        "nonsurrogate-identity",
        r#"
for s in ['', 'abc', 'cafe\u0301', '\u00e9', '\u20ac', 'a\tb\nc', "it's", 'say "hi"']:
    print(len(s), repr(s), ascii(s), s.encode('utf-8'))
print(len('\U0001f600'), repr('\U0001f600'), '\U0001f600'.encode('utf-8'))
print(repr(sorted(['b', '\u00e9', 'a', '\U0001f600'])))
print(hash('') == hash(''), {'k': 1}['k'])
"#,
    );
}
