//! gh327_class2_dunders_differential — FACE-NOISE-CLASSES Class 2 gate.
//!
//! The 6 sample modules' module-dunder face (from the gh #327 audit doc)
//! diffed against live CPython 3.14 via the shared reference seam: for each
//! of `__doc__/__loader__/__file__/__builtins__/__cached__/__all__/__spec__/
//! __package__` the probe prints name=TYPE (and presence), and both
//! interpreters must agree byte-for-byte.
//!
//! Dunder rows fixed by the Class-2 `finalize_module_face()` pass:
//! `__doc__` NoneType→str, `__loader__` absent/NoneType→loader instance,
//! `__file__` NoneType→str on native faces, `__builtins__` absent→dict on
//! exec'd faces, `__cached__` absent→str on file-backed faces, `__all__`
//! static lists for os/json.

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
        "ap_gh327_c2_case_{}_{}.py",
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

/// The dunder probe: presence + type name per dunder per module.
const DUNDER_PROBE: &str = r#"
MISSING = object()
for name in ["os", "math", "json", "re", "typing", "uuid"]:
    m = __import__(name)
    for d in ["__doc__", "__loader__", "__file__", "__builtins__", "__cached__", "__all__", "__spec__", "__package__"]:
        v = getattr(m, d, MISSING)
        if v is MISSING:
            print(name, d, "ABSENT")
        else:
            print(name, d, type(v).__name__)
"#;

#[test]
fn class2_dunder_types_sample6() {
    common::interpreter_gate();
    assert_differential(DUNDER_PROBE);
}

#[test]
fn class2_doc_strings_are_str() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os, math, json
for name in ["os", "math", "json"]:
    m = __import__(name)
    print(name, type(m.__doc__).__name__, m.__doc__.splitlines()[0][:40])
"#,
    );
}

#[test]
fn class2_all_lists_sample() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os, json, re
print("os", "dump" in os.__all__, "getenv" in os.__all__)
print("json", json.__all__)
print("re", re.__all__[:6])
"#,
    );
}

#[test]
fn class2_cached_and_builtins_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import json, math
# json: file-backed -> __cached__ str + __builtins__ dict
print("json", type(json.__cached__).__name__, json.__cached__.endswith(".pyc"))
print("json", type(json.__builtins__).__name__)
# math: C-accel -> no __cached__; __builtins__ presence must MATCH oracle
print("math", hasattr(math, "__cached__"), hasattr(math, "__builtins__"))
print("math", type(math.__loader__).__name__)
"#,
    );
}

#[test]
fn class3b_no_marker_in_dir() {
    common::interpreter_gate();
    // gh #327 3b: `_ap_vendored_augmented` and `__ap_*` internals are gone
    // from every visible face (marker moved to PyObject attrs).
    assert_differential(
        r#"
import functools, shutil, random, stat, platform, textwrap, heapq, collections
for name in ["functools", "shutil", "random", "stat", "platform", "textwrap", "heapq", "collections"]:
    m = __import__(name)
    bad = [n for n in dir(m) if n == "_ap_vendored_augmented" or n.startswith("__ap_")]
    print(name, bad)
"#,
    );
}
