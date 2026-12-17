//! gh #458 — NameError `.name` attribute face, byte-exact differential vs
//! the live CPython 3.14 oracle.
//!
//! The wall (T4 leading stop): pydantic's
//! `PydanticUndefinedAnnotation.from_name_error` reads `name_error.name`;
//! our NameError instances carried no `.name`, so the forward-ref resolution
//! (`dict[str, 'SchemaOrBool']` on fastapi/openapi/models.py:123) died with
//! `AttributeError: 'NameError' object has no attribute 'name'`.
//!
//! Oracle truth table (3.14.7, pinned below):
//! - eval/exec/del/function-lookup miss -> e.name == the failing id,
//!   args == ("name 'X' is not defined",), str(e) == that message
//! - bare `raise NameError('x')`        -> e.name is None (args ('x',))
//! - `NameError('m', name='n')`         -> e.name == 'n', args == ('m',)
//!   (the kwarg does NOT join args), str(e) == 'm', repr == NameError('m')
//! - `NameError(name='n')`              -> e.name == 'n', args == ()
//! - `NameError('m', 'n')` (positional) -> e.name is None, args ('m', 'n')
//! - `name=` non-str (5)                -> e.name == 5 (CPython stores as-is)
//! - `.msg` does NOT exist on NameError (hasattr False) — the issue text
//!   paraphrased "exc.msg"; the 3.14.7 oracle shows no such getset on
//!   NameError (only ImportError does). Pinned so we do NOT fabricate one.
//! - UnboundLocalError (NameError subclass): real unbound-local misses keep
//!   e.name None; the name= kwarg still lands.
//!
//! GATE: >=8 differential cases, stdout byte-exact vs the oracle.

use std::process::Command;

mod common;

fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_nameerr_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
}

#[test]
fn nameerr_exec_miss() {
    assert_differential(
        "
try:
    exec('FooBar')
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)))
try:
    eval('MissingName')
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)))
",
        "exec_miss",
    );
}

#[test]
fn nameerr_bare_raise_is_none() {
    assert_differential(
        "
try:
    raise NameError('x')
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)), repr(e))
try:
    raise NameError
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)))
",
        "bare_raise",
    );
}

#[test]
fn nameerr_kwarg_name_forms() {
    assert_differential(
        "
try:
    raise NameError('m', name='n')
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)), repr(e))
try:
    raise NameError(name='only')
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)), repr(e))
try:
    raise NameError('m', name=None)
except NameError as e:
    print(repr(e.name), repr(e.args))
",
        "kwarg_name",
    );
}

#[test]
fn nameerr_positional_not_name() {
    // Positional args NEVER set .name (CPython: only the keyword does) —
    // even an args[0] shaped EXACTLY like a lookup message stays None when
    // the raise was explicit (the kwarg is what CPython stores).
    assert_differential(
        "
try:
    raise NameError('m', 'n')
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)))
try:
    raise NameError('a', 'b', 'c')
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)))
",
        "positional",
    );
}

#[test]
fn nameerr_msg_attr_absent() {
    // Oracle: NameError has NO .msg/.message face (ImportError does).
    // (dir(exc-class) surface is a separate pre-existing wall, not pinned.)
    assert_differential(
        "
try:
    exec('FooBar')
except NameError as e:
    print(hasattr(e, 'msg'), hasattr(e, 'message'), hasattr(e, 'name'))
try:
    raise NameError('x')
except NameError as e:
    print(hasattr(e, 'msg'), hasattr(e, 'name'))
",
        "msg_absent",
    );
}

#[test]
fn nameerr_del_and_expr_forms() {
    assert_differential(
        "
try:
    del never_bound_xyz
except NameError as e:
    print(repr(e.name), repr(str(e)))
try:
    eval('undefined_name + 1')
except NameError as e:
    print(repr(e.name), repr(str(e)))
",
        "del_expr",
    );
}

#[test]
fn nameerr_function_lookup_miss() {
    // A name never bound anywhere, read inside a function: NameError with
    // .name == the id. (Locals-slot pre-declaration for the
    // UnboundLocalError split is a separate pre-existing tier gap.)
    assert_differential(
        "
def f():
    return zzz_never_anywhere
try:
    f()
except NameError as e:
    print(type(e).__name__, repr(e.name), isinstance(e, NameError), repr(str(e)))
def m():
    return eval('Zork')
try:
    m()
except NameError as e:
    print(repr(e.name), repr(str(e)))
",
        "func_miss",
    );
}

#[test]
fn nameerr_unbound_local_face() {
    // UnboundLocalError is a NameError subclass; explicit construction with
    // the name= kwarg lands (args stay ('m',) — kwarg never joins args,
    // oracle-pinned). A real unbound-local .name stays None per the oracle.
    assert_differential(
        "
print(issubclass(UnboundLocalError, NameError))
try:
    raise UnboundLocalError('m', name='n')
except UnboundLocalError as e:
    print(repr(e.name), repr(e.args), repr(str(e)), isinstance(e, NameError))
try:
    raise UnboundLocalError('plain')
except NameError as e:
    print(repr(e.name), type(e).__name__)
",
        "unbound_local",
    );
}

#[test]
fn nameerr_forward_ref_shape() {
    // The pydantic from_name_error shape: eval of an unresolved
    // forward-ref arg -> e.name is the id, str(e) rides into the message.
    // (del-then-eval resurrection is a separate pre-existing registry gap.)
    assert_differential(
        "
from typing import ForwardRef
fr = ForwardRef('SchemaOrBool')
try:
    eval(fr.__forward_arg__)
except NameError as e:
    print(repr(e.name), repr(str(e)))
    print('name=' + repr(e.name), 'message=' + repr(str(e)))
",
        "fwd_ref",
    );
}

#[test]
fn nameerr_repr_and_type_faces() {
    assert_differential(
        "
try:
    exec('Zed')
except NameError as e:
    print(repr(e), type(e).__name__, isinstance(e, LookupError), isinstance(e, Exception))
try:
    raise NameError('m', name=5)
except NameError as e:
    print(repr(e.name), repr(e.args))
",
        "repr_faces",
    );
}

#[test]
fn nameerr_str_and_args_parity_after_handler() {
    // Exception survives the handler; re-raising keeps .name (instance
    // identity + attr ride through the re-raise rebuild).
    assert_differential(
        "
try:
    exec('Later')
except NameError as caught:
    pass
try:
    raise caught
except NameError as e:
    print(repr(e.name), repr(e.args), repr(str(e)))
",
        "reraise",
    );
}

#[test]
fn nameerr_user_subclass_name_face() {
    // User subclass of NameError carries the getset through the MRO; a
    // class-level `name` attribute wins over the derived face (CPython MRO).
    assert_differential(
        "
class MyNameError(NameError):
    pass
try:
    raise MyNameError('m', name='n')
except MyNameError as e:
    print(repr(e.name), repr(e.args), isinstance(e, NameError))
class HasAttr(NameError):
    name = 'clsattr'
try:
    raise HasAttr('m')
except NameError as e:
    print(repr(e.name))
",
        "user_subclass",
    );
}
