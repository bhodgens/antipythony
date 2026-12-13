//! gh382_residual_faces_differential — the 4 gh #382 residual faces, A/B vs
//! the CPython 3.14.7 reference interpreter (same harness shape as
//! gh327_class2_dunders_differential).
//!
//! Faces gated:
//! 1. json decoder/encoder type names: type(json._default_decoder).__name__
//!    == "JSONDecoder" (encoder == "JSONEncoder") — the object.rs Opaque
//!    name-route arm.
//! 2. Native loader face table + __builtins__ dict: _io/errno/time/atexit/
//!    gc/marshal/_weakref/sys.__loader__ is the BuiltinImporter CLASS object
//!    (type(x).__name__ == "type"); io.__builtins__ is dict; io.__loader__
//!    is FrozenImporter (class object).
//! 3. importlib-family __doc__: importlib + importlib.util answer real
//!    strings (None on main before).
//! 4. __slots__ dict: class A with __slots__={'x': 'doc'} constructs and the
//!    slot works (TypeError on main before).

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
        "ap_gh382_case_{}_{}.py",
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

/// Residual 1: json decoder/encoder type names.
#[test]
fn gh382_json_type_names() {
    common::interpreter_gate();
    assert_differential(
        r#"
import json
print(type(json._default_decoder).__name__)
print(type(json._default_encoder).__name__)
print(type(json.JSONDecoder()).__name__)
print(type(json.JSONEncoder()).__name__)
"#,
    );
}

/// Residual 2a: the builtin-face loader table.
#[test]
fn gh382_native_loader_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import sys, _io, errno, time, atexit, gc, marshal, _weakref, io
for name, m in [("sys", sys), ("_io", _io), ("errno", errno), ("time", time),
                ("atexit", atexit), ("gc", gc), ("marshal", marshal),
                ("_weakref", _weakref), ("io", io)]:
    print(name, type(m.__loader__).__name__)
"#,
    );
}

/// Residual 2b: the __builtins__ dict face.
#[test]
fn gh382_builtins_dict_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import io, json, os
print(type(io.__builtins__).__name__)
print(type(json.__builtins__).__name__)
print(type(os.__builtins__).__name__)
import _io, errno
print(hasattr(_io, "__builtins__"), hasattr(errno, "__builtins__"))
"#,
    );
}

/// Residual 3: importlib-family __doc__ strings.
#[test]
fn gh382_importlib_doc() {
    common::interpreter_gate();
    assert_differential(
        r#"
import importlib, importlib.util
print(type(importlib.__doc__).__name__, importlib.__doc__)
print(type(importlib.util.__doc__).__name__, importlib.util.__doc__)
"#,
    );
}

/// Residual 4: dict __slots__ (user class reachability).
#[test]
fn gh382_slots_dict() {
    common::interpreter_gate();
    assert_differential(
        r#"
class A:
    __slots__ = {'x': 'doc'}
a = A()
a.x = 1
print(a.x)
try:
    a.y = 2
    print("no-attrerror")
except AttributeError:
    print("AttributeError")
class B:
    __slots__ = ('p', 'q')
b = B(); b.p = 5; print(b.p)
class C:
    __slots__ = "single"
c = C(); c.single = 7; print(c.single)
"#,
    );
}
