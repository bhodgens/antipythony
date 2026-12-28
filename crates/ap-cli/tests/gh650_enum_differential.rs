//! gh650_enum_differential — RED-first regression pins for gh #650 (the 4
//! verified enum REDs behind 3 cause sites, .scratch/stdlib-enum-findings.md
//! probe 24/4 -> 28/28 GREEN).
//!
//! Sites fixed:
//!   (1) builtins.rs py_str_of/print path — the class-defined StrEnum member
//!       print face (RED-1 c03: print(E.A) rendered the wrapper repr; CPython
//!       answers the VALUE through str.__str__ via the str base).
//!   (2) interp.rs eval_binop primitive-side unwrap (~8803) — the
//!       IntEnum-vs-IntEnum payload-delegation arm (RED-2 c04: `E.A + E.B`
//!       raised the user-slot TypeError; CPython answers plain int 3), the
//!       Flag member|primitive slot face (RED-3 c19: `P.R | 0` degraded to a
//!       raw int and the TypeError named the payload type; CPython re-wraps
//!       members and names the ENUM class), and the IntFlag-vs-IntFlag
//!       arithmetic delegation (`Q.R + 1` == 5, `Q.R - Q.W` == 2).
//!   (3) vendored_stdlib/types.py mappingproxy shim — the CPython
//!       mappingproxy_str face (RED-4 c22: str(mp) rendered the repr form;
//!       CPython answers str(self._mapping)) + the `builtins` __module__.
//!
//! Byte-exact differential vs CPython 3.14 (the t5_* suite pattern: run the
//! same source under both interpreters, compare stdout + exit code).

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
    let bin = common::antipythony_bin();
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh650_enum_case_{}_{}.py",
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

/// RED-1 (c03): print(StrEnum member) answers the VALUE.
#[test]
fn strenum_print_member_value() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import StrEnum
class E(StrEnum):
    A = 'apple'
    B = 'banana'
print(E.A, E.B.value, f"{E.A}/{E.B}")
print(E.A, 'tail')
"#,
    );
}

/// RED-2 (c04): IntEnum member-vs-member delegates both payloads (plain int).
#[test]
fn intenum_member_vs_member_arithmetic() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import IntEnum
class E(IntEnum):
    A = 1
    B = 2
print(E.A + E.B, E.A * E.B, E.A - E.B, E.A < E.B, int(E.B))
print(E.A | E.B, E.A & E.B, type(E.A + E.B).__name__)
"#,
    );
}

/// RED-3 (c19) arm 1: plain Flag member | primitive keeps the enum-named
/// TypeError (the payload type name must NOT leak).
#[test]
fn plain_flag_member_primitive_refusal() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import Flag, auto
class P(Flag):
    NONE = 0
    R = auto()
for expr in ("P.R | 0", "P.R | 2", "P.R | 'x'"):
    try:
        eval(expr)
    except TypeError as e:
        print(type(e).__name__, str(e))
"#,
    );
}

/// RED-3 (c19) arm 2: IntFlag member | primitive re-wraps through the class
/// call face (in-range -> canonical member, out-of-range composite minted).
#[test]
fn intflag_member_primitive_rewrap() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import IntFlag
class Q(IntFlag):
    R = 4
    W = 2
for expr in ("Q.R | 0", "Q.R | 2", "Q.R | 6", "Q.R & 5", "Q.R ^ 6"):
    r = eval(expr)
    print(repr(r), type(r).__name__)
"#,
    );
}

/// En-route face: IntFlag member-vs-member ARITHMETIC delegates (plain int).
#[test]
fn intflag_member_arithmetic_delegates() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import IntFlag
class Q(IntFlag):
    R = 4
    W = 2
print(Q.R + 1, Q.R - Q.W, Q.R + Q.W, type(Q.R + 1).__name__)
print(Q.R == 4, int(Q.R), bool(Q.R))
"#,
    );
}

/// GREEN sibling control: member-vs-member BITWISE composites keep the
/// instance dispatch (the s024 pin shape — must not regress).
#[test]
fn flag_composite_member_vs_member_keeps_dispatch() {
    common::interpreter_gate();
    assert_differential(
        r#"
from enum import Flag, IntFlag, auto
class P(Flag):
    R = auto()
    W = auto()
    X = auto()
class Q(IntFlag):
    R = 4
    W = 2
combo = P.R | P.W
print(combo, combo.name, P.X in combo)
combo2 = Q.R | Q.W
print(combo2, combo2.name, int(combo2), combo2 & Q.W)
"#,
    );
}

/// RED-4 (c22): str(mappingproxy) is the dict spelling; repr keeps the
/// mappingproxy form; __module__ is 'builtins'.
#[test]
fn mappingproxy_str_face_and_module() {
    common::interpreter_gate();
    assert_differential(
        r#"
from types import MappingProxyType
from enum import Enum
class Base(Enum):
    pass
class E(Base):
    A = 1
print(E.A, issubclass(E, Base), isinstance(E.A, Base), Base.__members__)
mp = MappingProxyType({})
print(str(mp), repr(mp), type(mp).__name__, type(mp).__module__)
"#,
    );
}
