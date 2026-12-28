//! gh #638 RED-first differential pin: dict membership/lookup must dispatch
//! the USER `__eq__` (and honor the user `__hash__`) on dict keys — CPython's
//! lookdict calls PyObject_RichCompare(startkey, key, Py_EQ) on every
//! pointer-miss; the pre-#638 engine answered Obj-key probes with the
//! values_eq IDENTITY terminal (or the raw py_hash slot), so two distinct
//! equal instances of a user key class missed on every face:
//! `d[c2]` KeyError / `c2 in d` False / `d.get(c2)` default / `d.pop(c2)`
//! KeyError / `d[c2] = v` appended a duplicate (len 2).
//!
//! Repro family (.scratch/gh638_repro.py, darwin 3.14.7 oracle): class C
//! with __hash__ == hash(self.k) and __eq__ over self.k — distinct instances
//! wrapping the same key must collide on every dict face.
//!
//! The gh #646 guard-release discipline holds: the user __eq__ dispatch runs
//! ONLY from the guard-released probe/replay paths (probe_safe ABSTAINS on
//! any UserInstance pair; the snapshot replay runs the slot), and the
//! user-hash consult (gh #569 face) rides the same product-hash route.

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
    let tmp = std::env::temp_dir().join(format!("ap_gh638_case_{}_{}.py", std::process::id(), n));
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

/// gh #638 headline: user `__eq__` + `__hash__` — every dict face (getitem,
/// contains, get, pop) must find the entry stored under a DISTINCT equal
/// instance; a store under the second instance must COLLIDE (len 1).
#[test]
fn gh638_dict_user_eq_key_all_faces() {
    assert_differential(
        r#"
class C:
    def __init__(self, k):
        self.k = k

    def __hash__(self):
        return hash(self.k)

    def __eq__(self, other):
        return isinstance(other, C) and self.k == other.k


d = {}
c1 = C("x")
c2 = C("x")
d[c1] = 42
print("getitem:", d[c2])
print("contains:", c2 in d)
print("get:", d.get(c2))
print("pop:", d.pop(c2))
print("len after pop:", len(d))
d[c2] = 7
print("setitem-distinct-equal len:", len(d))
print("after-set getitem:", d[c1])
"#,
    );
}

/// The eq-call-count face: lookdict dispatches the user slot exactly ONCE
/// for a one-entry miss chain (CPython: one richcompare per probed live
/// entry before the EMPTY terminal).
#[test]
fn gh638_eq_dispatch_call_count() {
    assert_differential(
        r#"
CALLS = []


class C:
    def __init__(self, k):
        self.k = k

    def __hash__(self):
        return hash(self.k)

    def __eq__(self, other):
        CALLS.append(1)
        return isinstance(other, C) and self.k == other.k


d = {}
d[C("x")] = 42
CALLS.clear()
print("getitem:", d[C("x")])
print("eq calls during getitem:", len(CALLS))
CALLS.clear()
print("contains:", C("x") in d)
print("eq calls during contains:", len(CALLS))
"#,
    );
}

/// CPython lookdict's IDENTITY terminal: the SAME object answers WITHOUT
/// running __eq__ (the pointer hit comes before richcompare).
#[test]
fn gh638_identity_hit_no_eq_dispatch() {
    assert_differential(
        r#"
CALLS = []


class C:
    def __eq__(self, other):
        CALLS.append(1)
        return True


c = C()
d = {c: 1}
CALLS.clear()
print("same-obj getitem:", d[c])
print("eq calls:", len(CALLS))
"#,
    );
}

/// A raise inside the user slot PROPAGATES (CPython lookdict bubbles the
/// richcompare error out of the lookup).
#[test]
fn gh638_eq_raise_propagates() {
    assert_differential(
        r#"
class Bad:
    def __hash__(self):
        return 1

    def __eq__(self, other):
        raise ValueError("boom")


d = {}
d[Bad()] = 1
try:
    d[Bad()]
    print("no raise")
except ValueError as e:
    print("ValueError:", e)
"#,
    );
}

/// Re-entrancy: __eq__ mutating the dict mid-lookup must not crash or
/// corrupt — the pop target decision comes from the post-mutation table.
#[test]
fn gh638_eq_mutating_reentrancy_no_hang() {
    assert_differential(
        r#"
d = {}


class C:
    def __init__(self, k):
        self.k = k

    def __hash__(self):
        return hash(self.k)

    def __eq__(self, other):
        if isinstance(other, C) and other.k == "pop":
            d.pop(C("zap"), None)
        return isinstance(other, C) and self.k == other.k


d[C("pop")] = 1
d[C("zap")] = 2
print("pre len:", len(d))
print("pop:", d.pop(C("pop")))
print("post len:", len(d))
"#,
    );
}

/// The plain-builtin faces stay byte-identical (no user slot — values_eq
/// answers; the identity/default semantics of int/str/None keys).
#[test]
fn gh638_builtin_keys_stay_exact() {
    assert_differential(
        r#"
d = {"a": 1, 2: "b", None: 3, (4, 5): "t"}
print(d["a"], d[2], d[None], d[(4, 5)])
print("a" in d, "z" in d)
print(d.get("missing", "dflt"))
print(d.pop((4, 5)), len(d))
nan = float("nan")
d2 = {nan: "n"}
print(d2[nan])
print(1 in {True: 0}, 1.0 in {1: 0})
"#,
    );
}
