//! gh260_format_obj_differential — gh #260 format(spec) strictness gate.
//!
//! Byte-exact differential vs a live CPython 3.14 (shared seam
//! `tests/common/mod.rs`: AP_CONFORM_REFERENCE_PYTHON, then PATH python3.14)
//! for the format(spec) contract gh #260 lands:
//!
//! 1. PLAIN-OBJECT STRICTNESS: format(obj, non-empty-spec) raises CPython's
//!    exact `TypeError: unsupported format string passed to T.__format__`
//!    (T = the receiver's class name) — the pre-fix runtime leniently
//!    consumed any spec.
//! 2. ENUM-MIXIN DISPATCH KEPT: enum members (int/str mixin) still format
//!    through Enum.__format__ — `format(D.B, '>10')` pads "D.B"; the
//!    empty-spec face `format(M.A)` == str(M.A) == "M.A".
//! 3. STR/INT/FLOAT UNCHANGED: the numeric and str format surfaces keep
//!    their existing byte-exact behavior (padding, precision, zero-fill).
//! 4. USER __format__: a class-level def dispatches (CPython data model).
//! 5. DOTTED str.__format__: str.__format__(s, spec) == format(s, spec)
//!    byte-exactly (the Enum.__format__ body's exact call shape).
//!
//! Every test runs BOTH interpreters on the same source, comparing stdout
//! bytes + exit code (the assert_differential contract).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
/// The implementation side takes a FILE (ap-run-eval consumes a .py path,
/// not -c), written to a unique temp probe per call.
fn assert_differential(src: &str) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CASE_SEQ: AtomicU64 = AtomicU64::new(0);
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
    let bin = common::ap_run_eval_bin();
    let tmp = std::env::temp_dir().join(format!(
        "gh260_probe_{}_{}.py",
        std::process::id(),
        CASE_SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::write(&tmp, src).expect("write temp probe");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));
    let _ = std::fs::remove_file(&tmp);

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

// ---------------------------------------------------------------------------
// 1. PLAIN-OBJECT STRICTNESS (the gh #260 core)
// ---------------------------------------------------------------------------

#[test]
fn plain_object_nonempty_spec_typeerrors() {
    common::interpreter_gate();
    assert_differential(
        r#"
class Plain: pass
def t(f):
    try:
        print(type(f()).__name__ + ':' + repr(str(f())))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(Plain(), '>5'))
t(lambda: format(Plain(), 'd'))
t(lambda: format(Plain(), 'x'))
t(lambda: format(Plain(), '.2f'))
t(lambda: format(Plain(), '05'))
"#,
    );
}

#[test]
fn none_and_builtin_obj_typeerrors() {
    common::interpreter_gate();
    assert_differential(
        r#"
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(None, '>5'))
t(lambda: format(object(), '>5'))
t(lambda: format([1, 2], '>10'))
t(lambda: format({'a': 1}, 'x'))
t(lambda: format((1,), '>5'))
"#,
    );
}

#[test]
fn plain_object_empty_spec_is_str() {
    common::interpreter_gate();
    // The empty-spec face is str(x) — no TypeError, default reprs.
    // Object addresses differ between the runs: render through a
    // normalization (strip the 0x...) so only the shape is compared.
    assert_differential(
        r#"
import re
class Plain: pass
def t(f):
    try:
        print(repr(re.sub(r'0x[0-9a-fA-F]+', '0xADDR', str(f()))))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(Plain(), ''))
t(lambda: format(None))
t(lambda: format(Plain()))
t(lambda: format([1, 2], ''))
t(lambda: Plain().__format__(''))
"#,
    );
}

#[test]
fn direct_dunder_call_strict() {
    common::interpreter_gate();
    assert_differential(
        r#"
class Plain: pass
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: Plain().__format__('>5'))
t(lambda: object.__format__(Plain(), '>5'))
"#,
    );
}

// ---------------------------------------------------------------------------
// 2. ENUM-MIXIN DISPATCH (the fall-through that must keep working)
// ---------------------------------------------------------------------------

#[test]
fn enum_plain_member_format() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum
class CE(enum.Enum):
    A = 1
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(CE.A))
t(lambda: format(CE.A, ''))
t(lambda: format(CE.A, '>10'))
t(lambda: CE.A.__format__('>10'))
"#,
    );
}

#[test]
fn enum_int_mixin_format() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum
class D(int, enum.Enum):
    B = 2
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(D.B))
t(lambda: format(D.B, ''))
t(lambda: format(D.B, '>10'))
t(lambda: D.B.__format__('>10'))
t(lambda: str(D.B))
t(lambda: repr(D.B))
t(lambda: D.B == 2)
"#,
    );
}

#[test]
fn enum_str_mixin_format() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum
class NS(str, enum.Enum):
    X = 'hi'
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(NS.X))
t(lambda: format(NS.X, ''))
t(lambda: format(NS.X, '>10'))
t(lambda: NS.X.__format__('>10'))
t(lambda: str(NS.X))
t(lambda: repr(NS.X))
t(lambda: NS.X.upper())
"#,
    );
}

#[test]
fn enum_flag_and_spec_rejects() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum
class Color(enum.Flag):
    R = 1
    G = 2
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(Color.R))
t(lambda: format(Color.R | Color.G))
t(lambda: format(Color(0)))
t(lambda: format(Color.R, '>15'))
t(lambda: format(CE := Color.R, 'd'))
"#,
    );
}

// ---------------------------------------------------------------------------
// 3. STR/INT/FLOAT SURFACES UNCHANGED
// ---------------------------------------------------------------------------

#[test]
fn numeric_surfaces_unchanged() {
    common::interpreter_gate();
    assert_differential(
        r#"
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(3, 'd'))
t(lambda: format(3, '>5'))
t(lambda: format(3, '05d'))
t(lambda: format(3, '+08.3f'))
t(lambda: format(255, '#x'))
t(lambda: format(1000000, ',d'))
t(lambda: format(1.25, '.1f'))
t(lambda: format(1.5, '>10.3e'))
t(lambda: format(True, '>5'))
t(lambda: format(-42, '=+8d'))
"#,
    );
}

#[test]
fn str_surfaces_unchanged() {
    common::interpreter_gate();
    assert_differential(
        r#"
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format('q', '>5'))
t(lambda: format('abc', '^7'))
t(lambda: format('abc', '<10.2'))
t(lambda: format('abc', '*^7s'))
t(lambda: format('abc', 's'))
"#,
    );
}

// ---------------------------------------------------------------------------
// 4. USER __format__ DISPATCH
// ---------------------------------------------------------------------------

#[test]
fn user_format_dispatch() {
    common::interpreter_gate();
    assert_differential(
        r#"
class UserFmt:
    def __format__(self, spec):
        return 'U:' + spec
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: format(UserFmt(), 'z'))
t(lambda: format(UserFmt(), ''))
t(lambda: format(UserFmt(), '>10'))
t(lambda: UserFmt().__format__('q'))
"#,
    );
}

// ---------------------------------------------------------------------------
// 5. DOTTED str.__format__ (the Enum body's exact call shape)
// ---------------------------------------------------------------------------

#[test]
fn dotted_str_format() {
    common::interpreter_gate();
    assert_differential(
        r#"
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
t(lambda: str.__format__('abc', '>40'))
t(lambda: str.__format__('abc', ''))
t(lambda: str.__format__('CE.A', '>40'))
"#,
    );
}

// ---------------------------------------------------------------------------
// 6. F-STRING SPEC ADJACENCY (render_interp_value -> format_value)
// ---------------------------------------------------------------------------

#[test]
fn fstring_spec_adjacency() {
    common::interpreter_gate();
    assert_differential(
        r#"
import enum
class D(int, enum.Enum):
    B = 2
def t(f):
    try:
        print(repr(f()))
    except Exception as e:
        print('EXC', type(e).__name__, repr(str(e)))
v = 42
t(lambda: f'{v:>6}')
t(lambda: f'{v:06d}')
t(lambda: f'{D.B}')
t(lambda: f'{D.B:>8}')
s = 'hi'
t(lambda: f'{s:>5}')
t(lambda: f'{s!r:>8}')
"#,
    );
}
