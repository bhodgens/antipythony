//! gh663_typing_differential — RED-first regression pins for gh #663 (the
//! verified stdlib differential typing REDs, .scratch/probe-typing.py +
//! .scratch/stdlib-typing-findings.md; lane report
//! .scratch/663typing/REPORT.md).
//!
//! Sites fixed (the branch fix/663-typing port of the 502564399 faces onto
//! current main):
//!   (1) t06/t07 — TypeVar __bound__/__constraints__ ctor face
//!       (builtins.rs marker mint: the bound kwarg and the positional
//!       constraint tail park on the instance attrs).
//!   (2) t08 — instance __orig_class__ (the vendored typing.py:1257
//!       setattr path resolves; _collections_abc._is_param_expr's
//!       isinstance(P, ParamSpec) gate answers True via the
//!       interp.rs/classes.rs marker-instance arms).
//!   (3) t12 — NamedTuple AttributeError message: the class-receiver miss
//!       dialect `type object 'P' has no attribute '__defaults__'` PLUS the
//!       CPython _PyErr_Display dir(type) suggestion suffix
//!       (`. Did you mean: '__delattr__'?`) at every attr-miss emitter
//!       (classes.rs attr_miss_raise + class_attr_get tail, ce_objproto
//!       attr_miss_text), AND the tb_caret caret band anchored on the
//!       attribute occurrence inside the `type object '...'` message shape
//!       (tb_caret.rs type_object_attr_error_name).
//!   (4) t20 — type[<typing alias>] repr: arg_type_repr renders vendored
//!       _GenericAlias args as `typing.{_name}[args]`
//!       (type[Type[int]] -> type[typing.Type[int]]).
//!   (5) t26 — Callable[ParamSpec, int] repr: park_generic_alias_repr
//!       flattens a param-expr first arg (CPython
//!       _CallableGenericAlias.__repr__ flat rule); type(P).__module__
//!       answers 'typing' (the _is_param_expr gate key).
//!
//! Byte-exact differential vs CPython 3.14 (the gh655/gh668 suite pattern:
//! run the same source under both interpreters, compare stdout + exit code).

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
        "ap_gh663_typing_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout);
    let actual_out = String::from_utf8_lossy(&actual.stdout);
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    // The gh663 RED band's observable bytes live in the TRACEBACK FOOTER
    // (stderr: the class-attr-miss message + its did-you-mean suffix + the
    // caret band). Compare the LAST line of each stderr stream (the
    // `ExcType: msg` footer) so file-path/line artifacts of the temp-case
    // harness don't gate the pin, and assert the message core on top.
    let expected_err = String::from_utf8_lossy(&expected.stderr);
    let actual_err = String::from_utf8_lossy(&actual.stderr);
    let last_line = |s: &str| -> String {
        s.lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .to_string()
    };
    let strip_paths = |l: &str| -> String {
        // The oracle's footer can carry `File "<string>"`-free lines only
        // after the footer; normalize nothing else.
        l.to_string()
    };
    assert_eq!(
        strip_paths(&last_line(&expected_err)),
        strip_paths(&last_line(&actual_err)),
        "stderr footer mismatch for:\n{src}\n-- expected --\n{expected_err}-- actual --\n{actual_err}"
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// gh #663 t06 (RED): TypeVar('T', bound=int) — __bound__ parked, repr ~T.
#[test]
fn typevar_bound_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from typing import TypeVar
T = TypeVar('T', bound=int)
print(T, T.__bound__, T.__constraints__)
"#,
    );
}

/// gh #663 t07 (RED): TypeVar('T', int, str) — __constraints__ parked.
#[test]
fn typevar_constraints_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from typing import TypeVar
T = TypeVar('T', int, str)
print(T, T.__bound__, T.__constraints__, str(T))
"#,
    );
}

/// gh #663 t08 (RED): Box[int](3) instance __orig_class__ (the vendored
/// typing.py:1257 setattr inside try/except must RESOLVE).
#[test]
fn generic_instance_orig_class_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from typing import Generic, TypeVar
T = TypeVar('T')
class Box(Generic[T]):
    def __init__(self, v):
        self.v = v
b = Box[int](3)
print(b.v, Box[int], b.__orig_class__)
"#,
    );
}

/// gh #663 t12 (RED): NamedTuple class attr-miss message dialect + the
/// dir(type) did-you-mean suffix + the caret band under the attr occurrence.
/// (The oracle path prints `type object 'P' has no attribute '__defaults__'.
/// Did you mean: '__delattr__'?` with the caret band under `P.__defaults__`;
/// both rc=1 — the differential compares stdout + rc + the stderr FOOTER.)
#[test]
fn namedtuple_attr_miss_message_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from typing import NamedTuple
class P(NamedTuple):
    x: int
    y: str = 'd'
print(P.__annotations__, P.__defaults__, P._fields)
"#,
    );
}

/// gh #663 t12b (the plain-class face the same emitter pair serves): the
/// suggestion suffix must ALSO ride a plain `class P` miss (the oracle
/// suggests '__delattr__' for '__defaults__' there too).
#[test]
fn plain_class_attr_miss_message_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
class P:
    pass
print(P.__defaults__)
"#,
    );
}

/// gh #663 t20 (RED): type[X] where X is a typing alias — the nested alias
/// arg renders `typing.Type[int]`, not an object-at-0x address.
#[test]
fn type_class_getitem_alias_repr_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from typing import Type
print(Type[int], type[Type[int]])
"#,
    );
}

/// gh #663 t26 (RED): Callable[P, int] (ParamSpec) repr — the param-expr
/// first arg renders FLAT (`typing.Callable[~P, int]`), not `[[~P], int]`.
#[test]
fn callable_paramspec_repr_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from typing import Callable, ParamSpec
P = ParamSpec('P')
print(P, Callable[..., int], Callable[P, int])
"#,
    );
}
