//! gh504_ast_faces_differential — gh #504: the 9-row ast face divergence band
//! (probe-sweep2, 62-row battery 9 DIVERGE), byte-exact vs the CPython 3.14
//! reference interpreter.
//!
//! Rows gated (all oracle-worded):
//!   1. SyntaxError wording: hard parse errors word as
//!      `invalid syntax (<unknown>, line 1)` — `ast.parse("def f(:")` and
//!      bare walrus `ast.parse("a := 1", mode="eval")` (the ruff-backed
//!      wording families normalized at the compile() boundary).
//!   2. iter_fields ctx: `ast.iter_fields(Name(id=...))` carries the
//!      ('ctx', Load()) row (ctor ctx auto-default, row 3's flip side).
//!   3. ctor missing-required face: `ast.Name()` warns-and-allows but USE
//!      raises AttributeError "'Name' object has no attribute 'id'"; repr
//!      propagates it; list-typed fields default to [] (Assign().targets).
//!   4. increment_lineno: TypeIgnore reachable from the ast face (the
//!      isinstance probe NameError'd before the bind-list fix).
//!   5. unparse(JoinedStr): f'x={x}' unparses (the _ast_unparse star-import
//!      class-clone broke every isinstance against tree nodes).
//!   6. dump include_attributes: position attrs append per CPython's
//!      per-FAMILY _attributes (mod nodes carry none; stmt/expr do), and
//!      ctor-built nodes show ctx=Load().
//!   7. Assign() missing-required face mirrors row 3.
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
    let tmp = std::env::temp_dir().join(format!("ap_gh504_case_{}_{}.py", std::process::id(), n));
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

/// Row 1: SyntaxError wording (both issue probes).
#[test]
fn gh504_syntax_error_wording() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ast
try:
    ast.parse("def f(:")
except SyntaxError as e:
    print(type(e).__name__, e)
try:
    ast.parse("a := 1", mode="eval")
except SyntaxError as e:
    print(type(e).__name__, e)
"#,
    );
}

/// Row 2 + 6: iter_fields ctx row and the dump include_attributes face.
#[test]
fn gh504_iter_fields_and_include_attributes() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ast
print(list(ast.iter_fields(ast.Name(id="q"))))
print(ast.dump(ast.parse("x = 1"), include_attributes=True))
print(ast.dump(ast.Name(id="x"), include_attributes=True))
# per-family _attributes: mod nodes carry none, stmt/expr do
print(ast.Module._attributes)
print(ast.Assign._attributes)
print(ast.Name._attributes)
"#,
    );
}

/// Rows 3 + 7: the constructor missing-required face (Name/Assign) —
/// DeprecationWarning'd construction, AttributeError at use/repr, list
/// fields default [], ctx auto-defaults to Load().
#[test]
fn gh504_ctor_missing_required_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ast
n = ast.Name()
try:
    print(n.id)
except AttributeError as e:
    print("AE:", e)
try:
    print(repr(n))
except AttributeError as e:
    print("repr AE:", e)
print(n.ctx)
a = ast.Assign()
print(a.targets)
try:
    print(a.value)
except AttributeError as e:
    print("AE:", e)
try:
    print(repr(a))
except AttributeError as e:
    print("repr AE:", e)
# positioned ctor rows still construct + repr fine
print(ast.Name(id="x"))
print(ast.Constant(value=1))
"#,
    );
}

/// Row 4: increment_lineno (TypeIgnore reachable from the ast face).
#[test]
fn gh504_increment_lineno() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ast
print(hasattr(ast, "TypeIgnore"))
node = ast.parse("x\ny").body[0]
ast.increment_lineno(node, 5)
print(node.lineno)
"#,
    );
}

/// Row 5: unparse of JoinedStr (f-strings) — the _ast_unparse identity fix.
#[test]
fn gh504_unparse_joinedstr() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ast
print(ast.unparse(ast.parse("f'x={x}'")))
print(ast.unparse(ast.parse("f'{a!r:>10}{b}'")))
print(ast.unparse(ast.parse("f'plain'")))
"#,
    );
}
