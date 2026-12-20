//! gh449_inspect_getargs_differential — gh #449: numpy's overrides.py
//! `array_function_dispatch` introspection chain died
//! `TypeError: arg is not a code object` on OUR function objects (pure-Python
//! early stop, before any numpy C band).
//!
//! Root faces (probed standalone, no numpy needed): inspect.iscode answered
//! False on our Namespace('<code') code markers (type_matches missed the
//! interned 'code' face) and the `__code__` mint carried co_varnames in
//! declaration order where getargs slices by CPython's
//! positional/kwonly/varargs/varkw layout.
//!
//! The pin exercises the exact inspect chain numpy's decorator walks:
//! getargs(code), getfullargspec(func) across positional/default/kwonly/
//! varargs/varkw/posonly/wraps shapes, byte-exact vs CPython 3.14.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_gh449_case_{}_{}.py", std::process::id(), n));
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
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// The iscode + getargs + getfullargspec chain (the overrides.py walk).
#[test]
fn gh449_getargs_chain() {
    common::interpreter_gate();
    assert_differential(
        r#"
import inspect

def f(a, b=1, *args, c, d=2, **kw):
    pass

print(inspect.iscode(f.__code__))
spec = inspect.getfullargspec(f)
print(spec.args, spec.varargs, spec.varkw)
print(spec.defaults, spec.kwonlyargs, spec.kwonlydefaults)
ga = inspect.getargs(f.__code__)
print(ga.args, ga.varargs, ga.varkw)

def g(x, y, z):
    pass

print(inspect.getargs(g.__code__).args)
print(inspect.getfullargspec(g).args)

def h():
    pass

print(inspect.getfullargspec(h))
"#,
    );
}

/// The posonly + functools.wraps shapes (the landed fix's extra pins).
#[test]
fn gh449_posonly_and_wraps() {
    common::interpreter_gate();
    assert_differential(
        r#"
import inspect
import functools

def pos(a, b, /, c, d=1):
    pass

spec = inspect.getfullargspec(pos)
print(spec.args, spec.defaults, spec.kwonlyargs)
ga = inspect.getargs(pos.__code__)
print(ga.args)

def wrapped(a, b, *args, **kwargs):
    pass

@functools.wraps(wrapped)
def wrapper(*args, **kwargs):
    return wrapped(*args, **kwargs)

print(inspect.getfullargspec(wrapper).args)
print(inspect.signature(wrapper))
# the error face: getargs on a NON-code object
try:
    inspect.getargs(42)
except TypeError as e:
    print("TE:", "not a code object" in str(e))
"#,
    );
}
