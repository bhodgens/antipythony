//! gh #422-#426 stdlib-face divergences (idle-capacity probe wave), byte-exact
//! vs the CPython 3.14 reference (tests/common seam, gh410 pattern).
//!
//! Every case prints a face/behavior snippet and BOTH interpreters must agree
//! on the stdout bytes. Per-root test fns:
//!   gh #422  the class/instance repr module-qualifier band: type reprs
//!            qualify EVERY non-builtins class (__main__ included), instance
//!            default reprs qualify with the DEFINING module, and str(cls)
//!            answers the same qualified form (collections.Counter band).
//!   gh #423+#424-1  correctly-rounded int/int true division: float(Fraction)
//!            rides numbers.Real.__float__ = num/den; wide big-int ratios
//!            and exact f64-midpoint ties round half-to-even.
//!   gh #424-2  round() dispatches the __round__ dunder (vendored Fraction);
//!            the TypeError names the RECEIVER's class.
//!   gh #424-3  bound-method repr carries the class-qualified qualname
//!            (`<bound method Fraction.from_decimal of <class
//!            'fractions.Fraction'>>`).
//!   gh #425  itertools.chain composes LAZILY (an infinite repeat argument
//!            must not materialize — format(Decimal(...), '.2f') rides
//!            _pydecimal._group_lengths → chain(list, repeat(n))) and the
//!            decimal signal exceptions carry args == [signal class].
//!   gh #426  generator repr carries the creating function's __qualname__
//!            (`<generator object g at 0x...>`; difflib.restore row).
//!
//! Address digits in object reprs are UNSPECIFIED (V066/C-24): the pins mask
//! `0x...` tails before comparing.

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
        "ap_gh422_faces_case_{}_{}.py",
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
        String::from_utf8_lossy(&actual.stderr),
    );
    // V066/C-24: live object addresses are UNSPECIFIED — mask the tail.
    let mask = |s: &str| {
        let mut out = String::new();
        for line in s.lines() {
            match line.find(" at 0x") {
                Some(i) => out.push_str(&line[..i]),
                None => out.push_str(line),
            }
            out.push('\n');
        }
        out
    };
    assert_eq!(
        mask(&expected_out),
        mask(&actual_out),
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

// ---------------------------------------------------------------- gh #422 --

#[test]
fn gh422_class_repr_module_qualifier_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
class C: pass
print(repr(C), str(C))
print(repr(C()))
import textwrap
print(repr(textwrap.TextWrapper()))
print(repr(textwrap.TextWrapper))
import collections
print(str(collections.Counter), repr(collections.Counter))
print(str(collections.OrderedDict))
import re
print(repr(re.RegexFlag))
"#,
    );
}

// ------------------------------------------------------- gh #423 / #424-1 --

#[test]
fn gh423_fraction_float_true_division_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
from fractions import Fraction
print(repr(float(Fraction(576460752303423488, 12009599006321323))))
print(repr(float(Fraction(-576460752303423488, 12009599006321323))))
print(repr(float(Fraction(3**40, 2**66))))
print(repr(float(Fraction(1, 3))))
print(repr(float(Fraction(2**60 + 1, 2**60))))
print(repr(12009599006321323 / 576460752303423488))
print(repr(3**40 / 2**66))
print(repr(10**30 / 3))
print(repr(1 / 10**400))
print(repr(9007199254740993 / 2))
print(repr(-(2**70) / 3))
import statistics
print(repr(statistics.harmonic_mean([40, 60])))
"#,
    );
}

// ------------------------------------------------------------- gh #424 --

#[test]
fn gh424_fraction_round_and_bound_method_repr_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
from fractions import Fraction
print(round(Fraction(7, 2)), round(Fraction(5, 2)), round(Fraction(7, 2), 2))
print(round(Fraction(7, 3), 0))
print(repr(Fraction.from_decimal))
try:
    round(object())
except TypeError as e:
    print(e)
try:
    class Plain: pass
    round(Plain())
except TypeError as e:
    print(e)
"#,
    );
}

// ------------------------------------------------------------- gh #425 --

#[test]
fn gh425_decimal_format_and_signal_args_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import decimal
d = decimal.Decimal('1234.5678')
print(format(d, '.2f'))
print(format(d, ','))
print(format(d, 'e'))
print(format(decimal.Decimal('1e2'), '.0f'))
try:
    decimal.Decimal(1) / decimal.Decimal(0)
except decimal.DivisionByZero as e:
    print(type(e).__name__, e.args, str(e))
try:
    decimal.Decimal('abc')
except decimal.InvalidOperation as e:
    print(type(e).__name__, e.args, str(e))
"#,
    );
}

// ------------------------------------------------------------- gh #426 --

#[test]
fn gh426_generator_repr_qualname_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
def g():
    yield 1
print(repr(g()))
print(repr((x for x in range(3))))
import difflib
print(repr(difflib.restore([(1, 'a')], 1)))
"#,
    );
}
