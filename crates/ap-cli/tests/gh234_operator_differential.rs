//! gh #234 — operator module faces + itemgetter str-keys, byte-exact vs
//! CPython 3.14.
//!
//! Covers the LANDABLE stdlib-surface sweep findings (2026-12-06):
//!   1. Missing callable faces: `call`, `ifloordiv`, `indexOf`, `is_none`,
//!      `is_not_none` (they were in __all__ but raised AttributeError).
//!   2. REAL BUG: `operator.itemgetter("a")({"a": 5})` treated ANY arg as an
//!      int index — CPython supports str keys (dict lookup) and tuples of
//!      keys (mixed str/int too).
//!
//! Every case runs BOTH interpreters on the same source; stdout bytes +
//! exit code must match exactly (S-05-5 observable-behavior gate).
//! Reference resolution + skip policy live in tests/common/mod.rs
//! (`AP_CONFORM_REFERENCE_PYTHON`, then PATH `python3.14`;
//! `AP_REQUIRE_REFERENCE=1` turns a missing reference into a hard failure).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
/// Mirrors stdlib_modules_differential::assert_differential (same fence,
/// same ap-run-eval bin, same temp-case shape).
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
    let tmp = std::env::temp_dir().join(format!("ap_gh234_case_{}_{}.py", std::process::id(), n));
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
        expected_out,
        actual_out,
        "stdout mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    let _ = std::fs::remove_file(&tmp);
}

// ---------------------------------------------------------------------------
// 1. The five faces exist and compute (call / ifloordiv / indexOf / is_none /
//    is_not_none) — plus __all__ membership (byte-exact CPython 3.14 list).
// ---------------------------------------------------------------------------

#[test]
fn gh234_operator_faces_values() {
    common::interpreter_gate();
    assert_differential(
        r#"
import operator
print(operator.call(len, ("ab",)), operator.call(max, 1, 2, 3))
print(operator.call(sorted, [3, 1, 2]))
print(operator.ifloordiv(7, 2), operator.ifloordiv(-7, 2), operator.ifloordiv(0, 5))
print(operator.indexOf([5, 6, 7], 6), operator.indexOf("abc", "c"),
      operator.indexOf((1, 2, 1), 1))
print(operator.is_none(None), operator.is_none(0), operator.is_none([]))
print(operator.is_not_none(None), operator.is_not_none(0), operator.is_not_none(""))
missing = [n for n in ("call", "ifloordiv", "indexOf", "is_none", "is_not_none")
           if not hasattr(operator, n)]
print("missing:", missing)
print("in_all:", all(n in operator.__all__ for n in
      ("call", "ifloordiv", "indexOf", "is_none", "is_not_none")))
print(repr(operator.call), repr(operator.indexOf))
"#,
    );
}

// ---------------------------------------------------------------------------
// 2. THE BUG: itemgetter with str keys — single, tuple, mixed, sort-key use,
//    slices still working, reprs.
// ---------------------------------------------------------------------------

#[test]
fn gh234_itemgetter_str_keys() {
    common::interpreter_gate();
    assert_differential(
        r#"
import operator
print(operator.itemgetter("a")({"a": 5}))
print(operator.itemgetter("b", "a")({"a": 1, "b": 2}))
rows = [{"n": 3, "s": "c"}, {"n": 1, "s": "a"}, {"n": 2, "s": "b"}]
print(sorted(rows, key=operator.itemgetter("n")))
print(sorted(rows, key=operator.itemgetter("s")))
print(operator.itemgetter("n")({"n": 42}))
print(operator.itemgetter("x", 0)({"x": [9, 8], 0: "z"}))
print(operator.itemgetter(1, 0)([10, 20]))
print(operator.itemgetter(slice(1, None))([1, 2, 3]))
print(operator.itemgetter("k")({"k": "v"}), operator.itemgetter(0)("abc"))
print(repr(operator.itemgetter("a")))
print(repr(operator.itemgetter(1)))
print(repr(operator.itemgetter(slice(1, None))))
print(repr(operator.itemgetter("b", "a")))
print(type(operator.itemgetter("a")).__name__)
"#,
    );
}

// ---------------------------------------------------------------------------
// 3. Error paths byte-exact (Class X surface under A-3, still asserted here
//    because both sides are compared live — any drift shows up as a diff).
// ---------------------------------------------------------------------------

#[test]
fn gh234_operator_faces_errors() {
    common::interpreter_gate();
    assert_differential(
        r#"
import operator
try:
    operator.call()
except TypeError as e:
    print("E1", e)
try:
    operator.indexOf([1], 2)
except ValueError as e:
    print("E2", e)
try:
    operator.itemgetter("a")([1, 2])
except TypeError as e:
    print("E3", e)
try:
    operator.itemgetter("z")({"a": 1})
except KeyError as e:
    print("E4", e)
try:
    operator.itemgetter(3)([1])
except IndexError as e:
    print("E5", e)
try:
    operator.ifloordiv(7)
except TypeError as e:
    print("E6", e)
try:
    operator.is_none(1, 2)
except TypeError as e:
    print("E7", e)
try:
    operator.is_not_none()
except TypeError as e:
    print("E8", e)
try:
    operator.itemgetter()
except TypeError as e:
    print("E9", e)
try:
    operator.indexOf([1, 2], 2, 3)
except TypeError as e:
    print("E10", e)
"#,
    );
}
