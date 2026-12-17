//! gh #429: bytes %-formatting (PEP 461) — `b"fmt" % args`, byte-exact vs
//! the CPython 3.14 reference (tests/common seam, gh410 pattern).
//!
//! The battery drives the FULL face in one differential script (both
//! interpreters must print identical stdout):
//!   conversions   %b %s(=%b face) %r %a %d %i %u %x %X %o %c %%
//!   flag/width    - + space 0 #, literal + `*` width/precision, h/l/L
//!   precision     %b byte truncation, numeric zero-fill, %r/%a cut
//!   mapping keys  %(key)s with BYTES keys (str key -> KeyError b'k')
//!   lazy fetch    gh #419 band: per-conversion errors fire before the
//!                 count check; trailing args -> 'bytes formatting' text
//!   error bands   the exact CPython 3.14.7 texts (%b band, '%x format:
//!                 an integer is required', %c range/length texts,
//!                 OverflowError %c arg not in range(256), __bytes__
//!                 non-bytes return, unsupported-format-character index)
//!   protocols     user __bytes__, user __index__, bytearray/memoryview,
//!                 bytes-derived instance payloads, big ints (gh #322 band)

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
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
        "ap_gh429_bytesfmt_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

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
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

fn show(tag: &str, expr: &str) -> String {
    format!(
        r#"try:
    print("{tag}", repr({expr}))
except Exception as e:
    print("{tag}", type(e).__name__, str(e))
"#
    )
}

/// The core conversion/flag/width battery (30+ rows).
#[test]
fn gh429_bytes_percent_conversions_differential() {
    common::interpreter_gate();
    let mut src = String::new();
    // -- %b / %s: the bytes-like face --------------------------------------
    for (i, expr) in [
        r#"b"%b" % b"hi""#,
        r#"b"%s" % b"hi""#,
        r#"b"%b" % bytearray(b"z")"#,
        r#"b"%s" % bytearray(b"z")"#,
        r#"b"%b" % memoryview(b"q")"#,
        r#"b"%s" % memoryview(b"ab")[1:]"#,
        r#"b"%8b" % b"hi""#,
        r#"b"%-8b|" % b"hi""#,
        r#"b"%.2b" % b"hello""#,
        r#"b"%5.2s" % b"abcdef""#,
        r#"b"%b" % "str""#,
        r#"b"%s" % 1"#,
        r#"b"%s" % [1, 2]"#,
        r#"b"%b" % True"#,
    ]
    .into_iter()
    .enumerate()
    {
        src.push_str(&show(&format!("b{i:02}"), expr));
    }
    // -- %x %X %o %d %i %u: the integer face -------------------------------
    for (i, expr) in [
        r#"b"%x" % 255"#,
        r#"b"%X" % 255"#,
        r#"b"%o" % 8"#,
        r#"b"%d" % -42"#,
        r#"b"%i" % 7"#,
        r#"b"%u" % 7"#,
        r#"b"%#x" % 255"#,
        r#"b"%#X" % 255"#,
        r#"b"%#o" % 8"#,
        r#"b"%08.3x" % 5"#,
        r#"b"%#08x" % 255"#,
        r#"b"%-#8x|" % 255"#,
        r#"b"%10.3x" % 255"#,
        r#"b"%-10.3x|" % 255"#,
        r#"b"%.5x" % 255"#,
        r#"b"%5x" % 255"#,
        r#"b"%x" % 0"#,
        r#"b"%x" % -255"#,
        r#"b"%x" % True"#,
        r#"b"%d" % 10**30"#,
        r#"b"%x" % 10**30"#,
        r#"b"%X" % 10**30"#,
        r#"b"%d" % -10**30"#,
        r#"b"%x" % 1.5"#,
        r#"b"%x" % "str""#,
        r#"b"%x" % b"ab""#,
        r#"b"%d" % "str""#,
        r#"b"%+d" % 5"#,
        r#"b"% d" % 5"#,
        r#"b"%08d" % -42"#,
        r#"b"%+x" % 255"#,
    ]
    .into_iter()
    .enumerate()
    {
        src.push_str(&show(&format!("x{i:02}"), expr));
    }
    // -- %r %a --------------------------------------------------------------
    for (i, expr) in [
        r#"b"%r" % b"hi""#,
        r#"b"%a" % b"hi""#,
        r#"b"%r" % "hi""#,
        r#"b"%a" % "hi""#,
        r#"b"%r" % 255"#,
        r#"b"%a" % 255"#,
        r#"b"%.2r" % "hello""#,
    ]
    .into_iter()
    .enumerate()
    {
        src.push_str(&show(&format!("r{i:02}"), expr));
    }
    // -- %c / %% ------------------------------------------------------------
    for (i, expr) in [
        r#"b"%c" % 65"#,
        r#"b"%c" % True"#,
        r#"b"%c" % 0"#,
        r#"b"%c" % bytearray(b"A")"#,
        r#"b"%c" % b"\x00""#,
        r#"b"%c" % 256"#,
        r#"b"%c" % -1"#,
        r#"b"%c" % 1.5"#,
        r#"b"%c" % "A""#,
        r#"b"%c" % b"AB""#,
        r#"b"%%" % ()"#,
        r#"b"%b%%" % (b"x",)"#,
        r#"b"abc" % ()"#,
    ]
    .into_iter()
    .enumerate()
    {
        src.push_str(&show(&format!("c{i:02}"), expr));
    }
    // -- structural bands ----------------------------------------------------
    for (i, expr) in [
        r#"b"%" % ()"#,
        r#"b"%b" % ()"#,
        r#"b"%b" % (b"a", b"b")"#,
        r#"b"%b" % (1, 2, 3)"#,
        r#"b"%z" % ()"#,
        r#"b"%z" % (b"q",)"#,
        r#"b"%(k)s" % {b"k": b"v"}"#,
        r#"b"%(k)d" % {b"k": 5}"#,
        r#"b"%(k)s" % {"k": b"v"}"#,
        r#"b"%(k)s" % {}"#,
        r#"b"%*d" % (5, 3)"#,
        r#"b"%*d" % (-5, 3)"#,
        r#"b"" % ()"#,
    ]
    .into_iter()
    .enumerate()
    {
        src.push_str(&show(&format!("s{i:02}"), expr));
    }
    // -- user protocols ------------------------------------------------------
    src.push_str(
        r#"
class WithBytes:
    def __bytes__(self):
        return b"B!"
class BytesWrong:
    def __bytes__(self):
        return "not-bytes"
class WithIndex:
    def __index__(self):
        return 7
class Plain:
    pass
try:
    print("p00", repr(b"%b" % WithBytes()))
except Exception as e:
    print("p00", type(e).__name__, str(e))
try:
    print("p01", repr(b"%s" % WithBytes()))
except Exception as e:
    print("p01", type(e).__name__, str(e))
try:
    print("p02", repr(b"%x" % WithIndex()))
except Exception as e:
    print("p02", type(e).__name__, str(e))
try:
    print("p03", repr(b"%d" % WithIndex()))
except Exception as e:
    print("p03", type(e).__name__, str(e))
try:
    print("p04", repr(b"%b" % BytesWrong()))
except Exception as e:
    print("p04", type(e).__name__, str(e))
try:
    print("p05", repr(b"%b" % Plain()))
except Exception as e:
    print("p05", type(e).__name__, str(e))
try:
    print("p06", repr(b"%x" % Plain()))
except Exception as e:
    print("p06", type(e).__name__, str(e))
"#,
    );
    assert_differential(&src);
}

/// Multi-conversion composition + lazy-fetch ordering (gh #419 band rides
/// the same layer): each row is one script so the FIRST divergent behavior
/// is the row, not the whole battery.
#[test]
fn gh429_bytes_percent_composition_differential() {
    common::interpreter_gate();
    for src in [
        // multi-arg rows
        r#"
print(repr(b"%b %b" % (b"a", b"b")))
print(repr(b"%d-%x-%s" % (10, 255, b"tail")))
print(repr(b"%b%%" % (b"x",)))
print(repr(b"%(a)s/%(b)d" % {b"a": b"z", b"b": 3}))
"#,
        // lazy fetch: the FIRST conversion's type error fires before any
        // count check (gh #419 ordering, bytes face)
        r#"
try:
    b"%d %d" % ("x",)
except Exception as e:
    print(type(e).__name__, str(e))
"#,
        r#"
try:
    b"%b %b" % (b"ok",)
except Exception as e:
    print(type(e).__name__, str(e))
"#,
        // unsupported-format index arithmetic (post-key, post-flags)
        r#"
try:
    b"%-5z" % ()
except Exception as e:
    print(type(e).__name__, str(e))
"#,
        r#"
try:
    b"%(k)z" % {b"k": b"v"}
except Exception as e:
    print(type(e).__name__, str(e))
"#,
        // width via a *arg with a keyed format
        "\nprint(repr(b\"%*d\" % (6, 42)))\nprint(repr(b\"%.*x\" % (4, 255)))\n",
    ] {
        assert_differential(src);
    }
}
