//! gh #617 RED-first differential pin: tuple-subclass (incl. NamedTuple)
//! instance unpack must read the instance's tuple payload, not yield an
//! empty sequence. Byte-exact vs CPython 3.14 (the reference seam).
//!
//! Repro family (issue body + /Volumes/tmp/t7rich/repro24.py):
//! - class T(tuple) with a user __new__ chain through super().__new__(cls,
//!   (a,b,c)) then `a, b, c = t` / `for x, y, z in ts` / comp-target unpack.
//! - plain `class T(tuple): pass` ctor shape (payload parked by the W110
//!   synthesized-base ctor) unpacks — pinned to stay green.
//! - NamedTuple unpack stays green.

use std::process::Command;

mod common;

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
    let tmp = std::env::temp_dir().join(format!("ap_gh617_case_{}_{}.py", std::process::id(), n));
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
        "stdout byte mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
}

/// gh #617 headline: user __new__ through super().__new__(cls, tuple)
/// parks the payload; unpack/iter/comp-target read it.
#[test]
fn gh617_tuple_subclass_user_new_unpack() {
    assert_differential(
        r#"
class T(tuple):
    def __new__(cls, a, b, c):
        return super().__new__(cls, (a, b, c))

ts = [T(1, 2, "a")]
print("genexpr:", list(((x, y, z) for x, y, z in ts)))
print("listcomp:", [(x, y, z) for x, y, z in ts])
for x, y, z in ts:
    print("for:", x, y, z)
t = ts[0]
p, q, r = t
print("unpack:", p, q, r)
print("len:", len(t))
print("repr:", repr(t))
"#,
    );
}

/// The plain-ctor shape (no user __new__) must stay green — the W110
/// synthesized-base ctor already parks the backing tuple.
#[test]
fn gh617_tuple_subclass_plain_ctor_unpack() {
    assert_differential(
        r#"
class T(tuple):
    pass

t = T((1, 2, 3))
a, b, c = t
print(a, b, c)
print(list(t))
print(len(t))
print([(i, j) for i, j in [(t, 1)]][0][0][0])
"#,
    );
}

/// NamedTuple instances unpack their field values in declared order.
#[test]
fn gh617_namedtuple_unpack() {
    assert_differential(
        r#"
from collections import namedtuple
NT = namedtuple('NT', ['x', 'y'])
t = NT(1, 2)
a, b = t
print(a, b)
print(list(t))
print(repr(t))
"#,
    );
}

/// gh #617 second face: comp-target unpack of a NON-iterable names the
/// type (CPython wording), and a list of pairs unpacks through the
/// generic iterable path.
#[test]
fn gh617_comp_target_unpack_message() {
    assert_differential(
        r#"
try:
    [(x, y) for x, y in 5]
except TypeError as e:
    print("TypeError:", e)
pairs = [(1, 2), (3, 4)]
print([(x, y) for x, y in pairs])
"#,
    );
}

/// Sibling-base payload sweep (W110 family): dict/set/bytearray subclass
/// instances keep their payload faces (len/iter/repr/subscript).
#[test]
fn gh617_sibling_base_payloads() {
    assert_differential(
        r#"
class D(dict):
    pass

d = D({'a': 1})
print(len(d), list(d.items()), repr(d))

class S(set):
    pass

s = S([1, 2])
print(len(s), 1 in s, repr(s))

class BA(bytearray):
    pass

b = BA(b'abc')
print(len(b), b[0], repr(b))
"#,
    );
}
