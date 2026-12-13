//! gh #215 differential — bool/int/float numbers-ABC members + bool
//! receiver dispatch vs the CPython 3.14 oracle (tests/common seam).
//!
//! CPython's PyBool_Type inherits PyLong's numeric slot surface wholesale:
//! every int member (numerator/denominator/real/imag getsets,
//! conjugate/as_integer_ratio/is_integer/__floor__/__ceil__/__trunc__/
//! __round__/__index__/__int__/__float__/bit_length/to_bytes/__sizeof__/
//! __getnewargs__) answers on a bool receiver with an INT-typed result,
//! and bool<op>bool bitwise ops stay bool. float carries the parallel
//! math-slot band. The numbers ABC registration chain (Integral.register
//! (int) + bool→int subclassing) requires weakref.ref(int) to STAY alive —
//! the interned builtin type faces died at the first weakref prune, so
//! isinstance(1, numbers.Integral) answered False.
//!
//! Gates: the 184-case member x receiver matrix byte-exact (stdout+rc),
//! the dir(True)/dir(1)/dir(2.5) instance faces byte-exact, bool arithmetic
//! dispatch (bool-preserving bitwise, int-widening arithmetic), and the
//! numbers ABC isinstance chain. Cites gh #215. Dup: none recorded (the
//! pyint/pyfloat value-method tables carried to_bytes/bit_length only).
//!
//! No unsafe code in this suite — differential probes only.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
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
    let tmp = std::env::temp_dir().join(format!("ap_gh215_case_{}_{}.py", std::process::id(), n));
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
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

// The shared probe harness text: every numbers-tower member x every
// receiver class, values printed via repr so a wrong type (bool 1 vs int
// 1, float 2 vs int 2) diffs visibly.
const MEMBER_MATRIX: &str = r#"
import numbers
cases = []
def t(label, fn):
    try:
        cases.append((label, repr(fn())))
    except Exception as e:
        cases.append((label, "ERR "+type(e).__name__))
for recv in (True, False, 1, 0, 7, -3, 2.5, -0.0):
    p = repr(recv)
    t(p+".numerator", lambda r=recv: r.numerator)
    t(p+".denominator", lambda r=recv: r.denominator)
    t(p+".real", lambda r=recv: r.real)
    t(p+".imag", lambda r=recv: r.imag)
    t(p+".conjugate()", lambda r=recv: r.conjugate())
    t(p+".bit_length()", lambda r=recv: r.bit_length() if hasattr(r,'bit_length') else 0)
    t(p+".to_bytes(2,little)", lambda r=recv: r.to_bytes(2,"little") if hasattr(r,'to_bytes') else 0)
    t(p+".as_integer_ratio()", lambda r=recv: r.as_integer_ratio())
    t(p+".is_integer()", lambda r=recv: r.is_integer())
    t(p+".__floor__()", lambda r=recv: r.__floor__())
    t(p+".__ceil__()", lambda r=recv: r.__ceil__())
    t(p+".__trunc__()", lambda r=recv: r.__trunc__())
    t(p+".__round__()", lambda r=recv: r.__round__())
    t(p+".__round__(2)", lambda r=recv: r.__round__(2))
    t(p+".__index__()", lambda r=recv: r.__index__() if hasattr(r,'__index__') else 0)
    t(p+".__int__()", lambda r=recv: r.__int__())
    t(p+".__float__()", lambda r=recv: r.__float__())
    t(p+".__getnewargs__()", lambda r=recv: r.__getnewargs__())
    t(p+".__bool__()", lambda r=recv: r.__bool__())
    t(p+".__sizeof__()", lambda r=recv: r.__sizeof__())
    t("isinstance-integral "+p, lambda r=recv: isinstance(r, numbers.Integral))
    t("isinstance-number "+p, lambda r=recv: isinstance(r, numbers.Number))
    t("isinstance-real "+p, lambda r=recv: isinstance(r, numbers.Real))
for label, v in cases:
    print(label, "=", v)
"#;

// ------------------------------------------------------- member matrix ----

#[test]
fn gh215_numbers_member_matrix_byte_exact() {
    common::interpreter_gate();
    assert_differential(MEMBER_MATRIX);
}

// ------------------------------------------------------------ dir() ----

#[test]
fn gh215_dir_instance_faces_byte_exact() {
    common::interpreter_gate();
    // The full CPython instance-dir faces: bool's == int's (PyBool_Type
    // inherits PyLong's slots), float carries its own math-slot band.
    assert_differential(
        r#"
print(dir(True) == dir(1) == dir(False))
print("\n".join(dir(True)))
print("\n".join(dir(2.5)))
"#,
    );
}

// ------------------------------------------- bool arithmetic dispatch ----

#[test]
fn gh215_bool_arithmetic_dispatch() {
    common::interpreter_gate();
    // bool<op>bool bitwise stays bool (True & True is True, not 1); any
    // int operand widens; the arithmetic band stays int/float.
    assert_differential(
        r#"
print(True + 1, True * 3, True / 1, True // 1, True % 2, -True, abs(False), True & True, True | False, True ^ True, True << 2)
print(False & True, False | False, True ^ False, True & 1, 1 | True, 0 ^ True)
print(True == 1, True < 2, hash(True), int(True), float(True))
print(divmod(True, 2), complex(True), round(True), round(True, 1))
print(True.as_integer_ratio(), (True).__class__.__name__)
print(isinstance(True, int), issubclass(bool, int))
"#,
    );
}

// ---------------------------------------------- numbers ABC liveness ----

#[test]
fn gh215_numbers_abc_registration_alive() {
    common::interpreter_gate();
    // The registration chain needs weakref.ref(<builtin type face>) to
    // stay alive (the _py_abc registry is a WeakSet of classes).
    assert_differential(
        r#"
import weakref
import numbers
print(weakref.ref(int)() is int, weakref.ref(bool)() is bool)
print(weakref.ref(float)() is float, weakref.ref(str)() is str)
print(isinstance(True, numbers.Integral), isinstance(1, numbers.Integral))
print(isinstance(2.5, numbers.Real), isinstance(True, numbers.Number))
print(issubclass(bool, numbers.Integral), issubclass(int, numbers.Integral))
"#,
    );
}
