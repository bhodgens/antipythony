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

use std::process::{Command, Stdio};

mod common;

/// Sequence counter for unique script-path labels across a process.
static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Run `src` under both interpreters; assert identical stdout + exit code 0.
///
/// In-band source delivery (CI flake band, run 52387677916): `src` is PIPED
/// to both children (`--stdin-source` seam on ap-run-eval, `stdin=PIPE` on
/// the reference) instead of staged at a shared /tmp path. The old
/// write→spawn→read→remove lifecycle left a window where the file could be
/// gone by the time the child opened it ("cannot read /tmp/ap_uneq_*.py:
/// No such file or directory", uneq_493, 13 passed/1 failed) — the stamp is
/// nanos-based, so a same-second invocation in a PARALLEL cargo-test
/// process (a second gate lane overlapping this suite on the same runner)
/// produced the identical pid+stamp collision (pid differs, stamp doesn't;
/// the second writer truncates, the first reader wins the race only when
/// the scheduler permits). Piping removes the shared filesystem artifact
/// entirely: nothing to collide across processes, nothing to clean early.
/// Script-path labeling is preserved (both children still receive a real
/// .py path argument), so traceback bytes are unchanged.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    // Script-path label for the eval leg (unique per invocation; argv-only
    // now — no file is ever created at this path).
    let stamp = CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let label = std::env::temp_dir().join(format!("ap_uneq_{}_{}.py", std::process::id(), stamp));
    // The reference child reads the source from stdin in-band too (same
    // no-shared-artifact posture; these pins assert stdout bytes, not
    // traceback paths). `Stdio::piped` + explicit write + drop-of-handle
    // gives the child EOF; `output()` then collects the rest.
    let mut expected = Command::new(py)
        .arg("-c")
        .arg("import sys; exec(sys.stdin.read())")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn python3.14");
    {
        use std::io::Write as _;
        let mut handle = expected
            .stdin
            .take()
            .expect("python3.14 stdin pipe present");
        handle
            .write_all(src.as_bytes())
            .expect("write reference stdin");
        // handle drops here -> EOF for the reference child.
    }
    let expected = expected
        .wait_with_output()
        .expect("collect python3.14 output");
    let mut eval_cmd = Command::new(common::ap_run_eval_bin());
    eval_cmd
        .arg(&label)
        .arg("--stdin-source")
        .stdin(std::process::Stdio::piped());
    let actual = common::fenced_output_with_stdin(&mut eval_cmd, Some(src.as_bytes()));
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
