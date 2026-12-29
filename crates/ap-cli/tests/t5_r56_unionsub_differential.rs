//! t5_r56_unionsub_differential — the TypeAlias union-subscription face
//! (gh #600 R56, the _array_like.py:80 successor stop).
//!
//! FIRST-HAND localization (live trace on the R55 tip, this round): the
//! failing expression is numpy/_typing/_array_like.py:80
//!
//!     ArrayLike: TypeAlias = _Buffer | _DualArrayLike[dtype[Any], complex | bytes | str]
//!
//! `_DualArrayLike` is itself a PEP 604 union (`_SupportsArray[_DTypeT] |
//! _NestedSequence[_SupportsArray[_DTypeT]] | _T | _NestedSequence[_T]`),
//! i.e. on our engine an Opaque `__union__` marker whose slice_parts are
//! the arm types (two of which carry `__ap_typevar__` arms inside their
//! alias __args__). Subscripting that marker with the 2-arg parameter
//! list dispatches into the structseq catch-all (Opaque + non-empty
//! slice_parts -> subscript the parts TUPLE as a sequence) — the key is
//! a 2-tuple (Key::Other), the tuple arm has no Other arm, and the fall
//! through raises `TypeError: 'tuple' object is not subscriptable`.
//! CPython 3.14: types.UnionType.__getitem__ maps the parameter list over
//! the arms, substituting TypeVar positions positionally and returning a
//! NEW union (`_SupportsArray[dtype[Any]] | _NestedSequence[...] | ...`);
//! with no free TypeVars it raises `'{union} is not a generic class'.
//!
//! Pins:
//! 1. THE MINIMAL SUBSCRIPTION PIN: `D = list[T] | int; D[int]` must
//!    substitute the TypeVar arm (oracle: `list[int] | int`, a
//!    typing.Union) — NOT raise tuple-not-subscriptable.
//! 2. THE NON-GENERIC REJECTION PIN: `U = int | str; U[None]` must raise
//!    CPython's `int | str is not a generic class` TypeError (byte face).
//! 3. THE NUMPY ROW PIN: the `_array_like.py` row shape (`Union[...]` with
//!    TypeVar-bearing alias arms, 2-arg subscription) must produce a
//!    union whose repr carries the substituted arms.
//! 4. THE ADVANCE GATE: `import numpy` must get past the _array_like.py:80
//!    stop — either NUMPY-OK or a LATER named stop.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

use std::path::Path;
use std::process::Command;

fn antipythony() -> String {
    std::env::var("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| probe_bin::target_root())
        .join("release")
        .join("antipythony")
        .to_string_lossy()
        .into_owned()
}

#[path = "common/probe_bin.rs"]
mod probe_bin;

fn numpy_so() -> Option<&'static str> {
    for p in [
        "/Users/caimlas/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
        "/opt/homebrew/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
    ] {
        if Path::new(p).exists() {
            return Some(p);
        }
    }
    None
}

fn site_packages() -> &'static str {
    "/Users/caimlas/.venv/lib/python3.14/site-packages"
}

// ---------------------------------------------------------------------------
// Pin 1: the minimal TypeVar-union subscription face.
// ---------------------------------------------------------------------------

const SUB_PROBE: &str = r#"
import typing
T = typing.TypeVar("T")
D = list[T] | int
print("D-REPR", repr(D))
try:
    S = D[int]
    print("PIN1-OK", repr(S))
except Exception as e:
    print("PIN1-FAIL", type(e).__name__, e)
print("PIN1-DONE")
"#;

#[test]
fn union_typevar_subscription_substitutes() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let tmp = std::env::temp_dir().join("ap_t5r56_union_sub_probe.py");
    std::fs::write(&tmp, SUB_PROBE).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(stdout.contains("PIN1-DONE"), "probe incomplete:\n{stdout}");
    // POST-FIX contract: the subscription substitutes and renders like the
    // oracle byte (`list[int] | int`).
    assert!(
        stdout.contains("PIN1-OK list[int] | int"),
        "the TypeVar-bearing union must substitute positionally (oracle: \
         `list[int] | int`); got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 2: the non-generic rejection face (oracle bytes).
// ---------------------------------------------------------------------------

#[test]
fn union_nongeneric_rejection_face() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = r#"
import typing
U = int | str
try:
    U[None]
    print("PIN2-NORaise")
except TypeError as e:
    print("PIN2-ERR", e)
print("PIN2-DONE")
"#;
    let tmp = std::env::temp_dir().join("ap_t5r56_union_rej_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(stdout.contains("PIN2-DONE"), "probe incomplete:\n{stdout}");
    assert!(
        stdout.contains("PIN2-ERR int | str is not a generic class"),
        "the non-generic union rejection must carry the CPython 3.14 bytes \
         ('int | str is not a generic class'); got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 3: the numpy row shape — Union with TypeVar-bearing alias arms,
// 2-arg subscription.
// ---------------------------------------------------------------------------

#[test]
fn union_dual_array_like_row_shape() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = r#"
import typing
T1 = typing.TypeVar("T1")
T2 = typing.TypeVar("T2")
class SupportsArray:
    def __class_getitem__(cls, item):
        return ("SA", item)
class NestedSequence:
    def __class_getitem__(cls, item):
        return ("NS", item)
_Dual = SupportsArray[T1] | NestedSequence[SupportsArray[T1]] | T2 | NestedSequence[T2]
try:
    S = _Dual[int, str]
    print("PIN3-OK", repr(S)[:100])
except Exception as e:
    print("PIN3-FAIL", type(e).__name__, e)
print("PIN3-DONE")
"#;
    let tmp = std::env::temp_dir().join("ap_t5r56_union_row_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    // gh #600 R104 PIN AMENDMENT — ORACLE-EXACT BEHAVIOR (the pin's
    // original PIN3-OK assertion pinned the PRE-R104 inert-placeholder
    // semantics, which the oracle does NOT share). ORACLE GROUND TRUTH
    // (probed 3.14.7, /tmp/t5r104_pin3.py + the granular
    // t5r104_pin3b.py, first-hand): a class-body
    // `__class_getitem__ = def returning a tuple` SUBSCRIBES to the
    // REAL PEP 560 hook -> `('SA', ~T1)` (a tuple), and
    // `SupportsArray[T1] | NestedSequence[...]` raises
    // `TypeError: unsupported operand type(s) for |: 'tuple' and
    // 'tuple'` AT LINE 11 — the oracle NEVER prints PIN3-OK or
    // PIN3-DONE. Post-R104 the runtime answers the REAL
    // __class_getitem__ (the descriptor-binding face) and reproduces
    // the oracle-exact TypeError; the OLD runtime's inert
    // _GenericAlias placeholder (classlike, unioned silently) was the
    // divergence. The negative assertion (no tuple-not-subscriptable
    // face) is KEPT — it still guards the numpy row shape.
    assert!(
        !stdout.contains("PIN3-FAIL TypeError 'tuple' object is not subscriptable"),
        "the numpy row shape must NOT hit the tuple-not-subscriptable face; \
         got:\n{stdout}"
    );
    assert!(
        stderr.contains("TypeError: unsupported operand type(s) for |: 'tuple' and 'tuple'"),
        "oracle-exact (3.14.7 probed): the tuple-returning __class_getitem__ \
         makes the union raise TypeError tuple|tuple; got:\nstdout={stdout}\nstderr={stderr}"
    );
    assert!(
        !stdout.contains("PIN3-OK"),
        "the oracle never prints PIN3-OK for this shape (it raises at the \
         union line); printing it is the pre-R104 inert-placeholder \
         divergence; got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 4: the advance gate (import numpy past _array_like.py:80).
// ---------------------------------------------------------------------------

#[test]
fn numpy_import_gets_past_arraylike_stop() {
    common::interpreter_gate();
    let Some(_) = numpy_so() else {
        eprintln!("SKIP: numpy 3.14 wheel not staged");
        return;
    };
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = format!(
        r#"
import sys
sys.path.insert(0, "{sp}")
try:
    import numpy
    print("NUMPY-OK", numpy.__version__)
except TypeError as e:
    print("NUMPY-STOP-TYPEERROR", str(e)[:80])
    import traceback
    tb = traceback.format_exc()
    for line in tb.splitlines():
        if "_array_like" in line and "line 80" in line:
            print("NUMPY-STOP-AT-ARRAYLIKE-80")
            break
except Exception as e:
    print("NUMPY-STOP-OTHER", type(e).__name__, str(e)[:60])
"#,
        sp = site_packages()
    );
    let tmp = std::env::temp_dir().join("ap_t5r56_numpy_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        !stdout.contains("NUMPY-STOP-AT-ARRAYLIKE-80"),
        "import numpy must NOT stop at the _array_like.py:80 tuple-not-\
         subscriptable face; got:\n{stdout}"
    );
    assert!(
        stdout.contains("NUMPY-OK")
            || stdout.contains("NUMPY-STOP-OTHER")
            || stdout.contains("NUMPY-STOP-TYPEERROR"),
        "the import must advance past the _array_like.py:80 stop to a later \
         named stop or NUMPY-OK; got:\n{stdout}"
    );
}
