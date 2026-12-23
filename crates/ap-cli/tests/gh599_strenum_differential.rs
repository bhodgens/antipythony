//! gh599_strenum_differential — RED-first regression pin for the shared
//! str/Enum engine wall (gh #598 T3 + gh #599 T4).
//!
//! Root cause (fixed in base_type_ref + attr_get_opt interned-Type arms,
//! crates/ap-run/src/classes.rs, and the `str.__new__`-family dispatch arm
//! in interp.rs): the synthesized-builtin-base route MINTED a fresh
//! object-derived Type payload whose class value was a NEW UserClass, so
//! `B.__bases__[0] is str` was False (CPython: True) and enum._find_new_
//! resolved `_new_member_` to the CALLABLE `builtins.str`; member creation
//! then ran str(cls, 'a') — the 2-arg decode face — and died with
//! `TypeError: decoding to str: need a bytes-like object, type found`.
//!
//! The pin runs BOTH arms differentially (byte-identical stdout vs
//! CPython 3.14):
//!   * RED arm — `class B(str, Enum): A = "a"` (the gh #599 repro shape;
//!     at the pre-fix tip this dies at enum.py __set_name__ with the
//!     decode TypeError, so the whole suite reads RED),
//!   * GREEN control — `class C(Enum): N = 1` plus an IntEnum row (must
//!     keep passing; the int-Enum W110 band was already green and the
//!     __new__-marker arm must not regress it).
//!
//! Sibling builtin bases (int/bytes/dict/tuple) ride the same
//! synthesized-base identity route; each is pinned with an
//! `X.__bases__[0] is X` identity row.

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
    let bin = common::antipythony_bin();
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh599_strenum_case_{}_{}.py",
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
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// THE RED ARM (pre-fix): str-mixin Enum creation + member faces.
#[test]
fn strenum_str_mixin_creation_and_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import Enum
class B(str, Enum):
    A = "a"
print("ok", B.A, str(B.A), repr(B.A), B.A.value)
print(B("a") is B.A, issubclass(B, str), isinstance(B.A, str))
print(B.__bases__[0] is str, B._member_type_ is str)
"#,
    );
}

/// GREEN control: plain Enum must stay byte-identical (int-based row too).
#[test]
fn plain_enum_int_control() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import Enum, IntEnum
class C(Enum):
    N = 1
class I(IntEnum):
    X = 7
print(C.N, C.N.value, repr(C.N))
print(I.X, int(I.X), I.X.value)
"#,
    );
}

/// Sibling-builtin-base sweep: the same synthesized-base identity route
/// serves every W110 builtin base — each must answer the INTERNED type as
/// `__bases__[0]` (pre-fix: a fresh `<class '__main__.int'>` clone).
#[test]
fn sibling_builtin_base_identity_sweep() {
    common::interpreter_gate();
    assert_differential(
        r#"
class D(int): pass
class E(bytes): pass
class F(dict): pass
class G(tuple): pass
print("int", D.__bases__[0] is int)
print("bytes", E.__bases__[0] is bytes)
print("dict", F.__bases__[0] is dict)
print("tuple", G.__bases__[0] is tuple)
print(D(5), E(b"z"), len(G((1, 2))))
"#,
    );
}

/// str.__new__ resolution face: enum._find_new_'s first probe. Pre-fix this
/// answered the object.__new__ virtual marker and derailed _find_new_ into
/// the builtins.str callable substitution.
#[test]
fn builtin_new_resolution_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
new_face = str.__new__
print(callable(new_face))
class S(str): pass
s = S.__new__(S, "hi")
print(type(s).__name__, s == "hi")
"#,
    );
}

/// gh #611 RED arm: the CI shape that filed the issue (`import enum; class
/// NS(str, enum.Enum): X = 'hi'` at vendored enum.py:576 super().__new__,
/// dying with "decoding to str: need a bytes-like object, type found").
/// The failing CI tip (PR #563 @ 89c45050) carried the gh #583 defaults-once
/// band (c4b43512) WITHOUT main's gh #598/#599 synthesized-base identity fix
/// (50aee682): classdict members parked on class-body functions presented a
/// FRESH class value for the `str` base, enum._find_new_ resolved
/// _new_member_ to the CALLABLE builtins.str, and member creation ran
/// str(cls, 'hi') — the 2-arg decode face. Pinned AFTER 50aee682: must stay
/// byte-identical; also pins a TYPE OBJECT def-default inside a class body
/// (the gh #583 interaction the issue suspected — parked type-object
/// defaults must never reach a str-decode path; verified green at both the
/// pre-fix and post-fix tips, so the defaults-once engine is exonerated).
#[test]
fn gh611_strenum_defaults_once_interaction() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum

class NS(str, enum.Enum):
    X = "hi"

print(NS.X, str(NS.X), NS.X.value)
print(NS.__bases__[0] is str, NS._member_type_ is str)

class C:
    def f(self, x=str):
        return (x is str, x.__name__)

c = C()
print(c.f())
print(C.f.__defaults__[0].__name__)
"#,
    );
}
