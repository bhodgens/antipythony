//! gh #491/#493/#484/#485 — Union equality family differential pins.
//!
//! Shared root: union construction canonicalization (interp.rs
//! `canonicalize_union_parts` / `make_union_pub`) + the eq/hash faces:
//! - #491: union equality is ORDER-INSENSITIVE set semantics over member
//!   types — Optional[int] == Union[int, None] == int | None, all order
//!   permutations True, nested unions flatten.
//! - #493: hash agrees across construction faces and arm orders (CPython:
//!   hash(frozenset(__args__))).
//! - #484: Union[None] collapses to NoneType (gh #467 contract restored);
//!   Optional[None] too.
//! - #485: construction dedup preserves FIRST occurrence and a member
//!   __eq__ that raises PROPAGATES (CPython dict.fromkeys semantics).
//! Sibling rows oracle-checked: nested unions, subclass dedup
//! (bool stays in Union[int, bool]), cross-face dict/set membership.
//!
//! Reference: /opt/homebrew/bin/python3.14 (see common::reference_or_skip).
//! stdout bytes must match the reference.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code 0.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("union_equality_differential.rs:37")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("ap_uneq_{}_{}.py", std::process::id(), stamp));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "stdout mismatch"
    );
}

#[test]
fn uneq_491_order_insensitive_equality_matrix() {
    common::interpreter_gate();
    // #491: every cross-form pair (typing.Union / Optional / PEP604 `|`)
    // and every arm order answers the SAME set semantics.
    assert_differential(
        r#"import typing
U = typing.Union[int, str]
O = typing.Optional[int]
P = typing.Union[str, int]
NE = typing.Union[int, str, None]
print(U == P, O == typing.Union[int, None], O == int | None)
print(U == int | str, NE == typing.Union[None, str, int])
print(NE == typing.Optional[int] | str)
print(typing.Union[str, float, int] == int | str | float)
print(typing.Union[int, str] != typing.Union[str, int])
print(typing.Union[int, str] == typing.Union[float, int, str])
print(typing.Union[int, str] == typing.Union[int, str, int])
print((int | str) | float == float | (int | str))
"#,
    );
}

#[test]
fn uneq_493_hash_agreement_pairs() {
    common::interpreter_gate();
    // #493: equal unions hash EQUAL across faces and orders (the exact
    // values are seed/identity-dependent — pin AGREEMENT, not literals).
    assert_differential(
        r#"import typing
U = typing.Union[int, str]
O = typing.Optional[int]
NE = typing.Union[int, str, None]
print(hash(O) == hash(typing.Union[int, None]))
print(hash(U) == hash(typing.Union[str, int]))
print(hash(U) == hash(int | str))
print(hash(NE) == hash(typing.Union[None, str, int]))
print(hash(typing.Union[str, float, int]) == hash(int | str | float))
print(hash((int | str) | float) == hash(float | (int | str)))
print(len({typing.Union[int, str], typing.Union[str, int], int | str}))
print(len({typing.Optional[int], typing.Union[int, None], int | None}))
print(len({typing.Union[int, str], typing.Union[float, int, str]}))
"#,
    );
}

#[test]
fn uneq_484_union_none_nonetype_normalization() {
    common::interpreter_gate();
    // #484 (gh #467 regression): Union[None] collapses to the NoneType
    // type VALUE; Optional[None] too; the None arm never leaks into
    // __args__ as None alongside a normalized NoneType.
    assert_differential(
        r#"import typing, types
print(typing.Union[None] is type(None))
print(typing.Union[None, None] is type(None))
print(typing.Optional[None] is type(None))
print(typing.Union[int, None].__args__)
print(typing.Union[None, typing.Union[int, None]].__args__)
print(repr(typing.Union[None, int]), repr(typing.Union[int, None, None]))
print(typing.Union[int, None, None] == typing.Optional[int])
print(typing.Union[None, typing.Union[int, None]] == typing.Optional[int])
print(typing.get_args(typing.Union[None, typing.Union[int, None]]))
"#,
    );
}

#[test]
fn uneq_485_dedup_eq_exception_propagation() {
    common::interpreter_gate();
    // #485: construction dedup dispatches member __eq__ and a RAISE
    // propagates (CPython dict.fromkeys semantics — never swallowed).
    // NOTE: `typing.Union[a]` with an instance member raises in CPython's
    // _type_check (`arg in (Any, ...)` tuple membership dispatches __eq__),
    // so the two-member ctor form is the pinned face.
    assert_differential(
        r#"import typing
class EqBad:
    def __hash__(self): return 1
    def __eq__(self, o): raise RuntimeError("boom-eq")
a = EqBad(); b = EqBad()
try:
    typing.Union[a, b]
    print("ctor: no-raise")
except RuntimeError as e:
    print("ctor:", e)
try:
    typing.Union[int, a] == typing.Union[a, int]
    print("eq: no-raise")
except RuntimeError as e:
    print("eq:", e)
"#,
    );
}

#[test]
fn uneq_single_arm_collapse_and_dedup_order() {
    common::interpreter_gate();
    // Single-member unions collapse to the bare member; multi-member dedup
    // keeps FIRST occurrence order (CPython _deduplicate).
    assert_differential(
        r#"import typing
print(typing.Union[int] is int)
print(typing.Union[int, str, int].__args__)
print(typing.Union[str, int, str].__args__)
print(typing.Union[int, bool].__args__)
print(typing.Union[bool, int].__args__)
print(repr(typing.Union[int, bool]))
"#,
    );
}

#[test]
fn uneq_sibling_nested_unions_and_crossface_membership() {
    common::interpreter_gate();
    // Sibling rows (oracle-checked): nested-union flattening, cross-form
    // dict membership, isinstance over the normalized NoneType arms.
    assert_differential(
        r#"import typing
print(typing.Union[typing.Union[int, str], float].__args__)
print(typing.Union[typing.Union[int, str], None].__args__)
print(repr(typing.Union[typing.Union[int, str], None]))
print(typing.get_origin(typing.Union[int, str]), typing.get_origin(int | str))
d = {typing.Union[int, str]: "u"}
print(d.get(typing.Union[str, int]))
d2 = {typing.Optional[int]: "o"}
print(d2.get(int | None))
print(isinstance(None, typing.Optional[int]), isinstance(5, typing.Optional[int]))
print(isinstance(None, typing.Union[int, str, None]))
print(isinstance("x", int | None))
print(isinstance(None, None | int))
"#,
    );
}
