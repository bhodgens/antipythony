//! bughunt_strpad_memory — pins for the 2026-11-27 bughunt finding A2:
//! `'a'.rjust(2**62)` (and ljust/center/zfill, plus the bytes arms) ABORTED
//! the process (allocation failure -> SIGABRT, rc -6) where CPython raises
//! `MemoryError`.
//!
//! Every pin is differential vs live CPython 3.14 (stdout bytes + exit code,
//! via the shared `common` harness, `-S` reference). CPython's truth table
//! probed on /opt/homebrew/bin/python3.14 (3.14.7):
//!   'a'.rjust/ljust/center/zfill(2**62)  -> MemoryError, str(e) == ''
//!   b'a'.center/zfill(2**62)             -> MemoryError, str(e) == ''
//!   'a'.rjust/ljust/center/zfill(2**63)  -> OverflowError
//!       'Python int too large to convert to C ssize_t'
//!   any pad width <= len (incl. negative) -> the receiver, unchanged
//! Widths in the 2**40 range are deliberately NOT pinned: both interpreters
//! spend an unbounded time attempting that allocation.
//!
//! Non-vacuity: the 2**62 cases were RED pre-fix (the process aborted, so the
//! expected `MemoryError` line never printed and the exit codes differed);
//! the normal/negative-width pin and the 2**63 OverflowError pin are the
//! guards that the new width plumbing did not change the accepted paths.

mod common;

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let src_file = std::env::temp_dir().join(format!("strpad_memory_{name}.py"));
    std::fs::write(&src_file, src).expect("write probe");
    let reference = std::process::Command::new(py)
        .arg("-S")
        .arg(&src_file)
        .output()
        .expect("reference python");
    let (out, err, code) = common::run_aprun_eval(src);
    assert_eq!(
        reference.status.code(),
        Some(code),
        "probe {name}: exit code mismatch (a huge pad width must raise, never abort)\n ref: {:?}\n ours: {}\n stderr: {}",
        reference.status.code(),
        code,
        String::from_utf8_lossy(&err)
    );
    assert_eq!(
        reference.stdout,
        out,
        "probe {name}: stdout mismatch\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&reference.stdout),
        String::from_utf8_lossy(&out)
    );
}

// A2: the four str pad methods at a width CPython cannot allocate. Each arm
// guards the width BEFORE String::with_capacity, which would otherwise abort
// the whole process. Empty message: `str(MemoryError())` == ''.
#[test]
fn a2_str_pad_huge_width_raises_memoryerror() {
    common::interpreter_gate();
    check(
        "a2_str_pad_huge",
        r#"
try:
    "a".rjust(2**62)
    print("rjust NO-RAISE")
except MemoryError as e:
    print("rjust MemoryError", repr(str(e)))
try:
    "a".ljust(2**62)
    print("ljust NO-RAISE")
except MemoryError as e:
    print("ljust MemoryError", repr(str(e)))
try:
    "a".center(2**62)
    print("center NO-RAISE")
except MemoryError as e:
    print("center MemoryError", repr(str(e)))
try:
    "a".zfill(2**62)
    print("zfill NO-RAISE")
except MemoryError as e:
    print("zfill MemoryError", repr(str(e)))
# explicit fill character and an empty receiver take the same guard
try:
    "a".center(2**62, "x")
    print("center-fill NO-RAISE")
except MemoryError as e:
    print("center-fill MemoryError", repr(str(e)))
try:
    "".rjust(2**62)
    print("empty NO-RAISE")
except MemoryError as e:
    print("empty MemoryError", repr(str(e)))
"#,
    );
}

// A2: the bytes center/zfill arms carried the same unguarded
// `Vec::with_capacity(width)`.
#[test]
fn a2_bytes_pad_huge_width_raises_memoryerror() {
    common::interpreter_gate();
    check(
        "a2_bytes_pad_huge",
        r#"
try:
    b"a".center(2**62)
    print("bytes-center NO-RAISE")
except MemoryError as e:
    print("bytes-center MemoryError", repr(str(e)))
try:
    b"a".zfill(2**62)
    print("bytes-zfill NO-RAISE")
except MemoryError as e:
    print("bytes-zfill MemoryError", repr(str(e)))
"#,
    );
}

// A2 boundary: 2**63 does not fit a C ssize_t, so CPython raises
// OverflowError before any allocation is attempted (as_int_i64 already
// produced this message; pinned so the width plumbing keeps it).
#[test]
fn a2_width_beyond_ssize_t_is_overflowerror() {
    common::interpreter_gate();
    check(
        "a2_width_overflow",
        r#"
try:
    "a".rjust(2**63)
except OverflowError as e:
    print("rjust OverflowError", repr(str(e)))
try:
    "a".ljust(2**63)
except OverflowError as e:
    print("ljust OverflowError", repr(str(e)))
try:
    "a".center(2**63)
except OverflowError as e:
    print("center OverflowError", repr(str(e)))
try:
    "a".zfill(2**63)
except OverflowError as e:
    print("zfill OverflowError", repr(str(e)))
"#,
    );
}

// A2 regression fence for the width plumbing: every width that fits (<= len,
// including negatives too small for us to have allocated anyway) must return
// the receiver unchanged, and normal widths must stay byte-identical,
// including multibyte fill characters.
#[test]
fn a2_normal_and_negative_widths_unchanged() {
    common::interpreter_gate();
    check(
        "a2_widths_normal",
        r#"
print("a".rjust(5), "a".ljust(5, "."), "a".center(6, "*"), "a".zfill(5), "-5".zfill(4), "+5".zfill(4))
print("a".rjust(-2**62), "a".ljust(-1), "a".center(-5), "a".zfill(-5))
print("".rjust(3), "abc".rjust(2), "abc".center(3), "abc".ljust(3), "".center(2))
print("\u00e9".center(4, "."), "\u00e9".rjust(3, "\u00e9"), len("\u00e9".center(4, ".")))
print(b"a".center(5), b"a".zfill(5), b"-5".zfill(4), b"ab".center(6, b"*"))
"#,
    );
}
