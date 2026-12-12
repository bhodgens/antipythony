//! gh #236: codeop module surface — Compile / CommandCompiler / __future__
//! full CPython-3.14 parity, differential vs /opt/homebrew/bin/python3.14.
//!
//! Pins the compile_command tri-state (complete -> code object, incomplete
//! -> None, hard syntax error -> SyntaxError), the Compile/CommandCompiler
//! class surfaces, the PyCF constants, __future__ _Feature objects, and the
//! Compile.__call__ co_flags contract (gh #236 root cause: the stub compile
//! face lacked co_flags and codeop.Compile died on NoneType & int).
//!
//! One DOCUMENTED divergence is pinned as such (not asserted equal): the
//! Compile future-memory counter stays 0x4200 here vs CPython's 0x1004200 —
//! the stub compile face carries co_flags=0, so no future bit is ever
//! observable by Compile.__call__. Every other probe asserts byte-equality
//! of stdout vs the oracle.
//!
//! Skips when python3.14 is unavailable. stdout bytes must match exactly.

use std::process::Command;

mod common;

fn ap_run_eval() -> String {
    // Same ladder as the other differential suites: tests/common::ap_run_eval_bin
    // (CARGO_BIN_EXE_ / CARGO_TARGET_DIR / the .cargo/config.toml redirect).
    common::ap_run_eval_bin().to_string_lossy().into_owned()
}

/// Run `src` under both interpreters; assert identical stdout + exit 0.
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh236_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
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

// 1. module surface: dir(codeop) minus dunder/module-machine noise matches
//    the oracle's public names (plus our _ap_vendored_augmented marker).
#[test]
fn t1_module_surface() {
    assert_differential(
        r#"import codeop
names = sorted(n for n in dir(codeop) if not n.startswith("_"))
print(names)
print(codeop.__all__)
"#,
        "t1_surface",
    );
}

// 2. tri-state complete: valid one-liners compile to code objects in all
//    three modes.
#[test]
fn t2_complete_sources() {
    assert_differential(
        r#"import codeop
print(codeop.compile_command("1+1") is not None)
print(codeop.compile_command("x=1", symbol="exec") is not None)
print(codeop.compile_command("1+1", symbol="eval") is not None)
"#,
        "t2_complete",
    );
}

// 3. tri-state incomplete -> None (None reads as "keep reading" to a REPL).
#[test]
fn t3_incomplete_none() {
    assert_differential(
        r#"import codeop
print(codeop.compile_command("def f():") is None)
print(codeop.compile_command("x = (1,") is None)
print(codeop.compile_command("if True:") is None)
"#,
        "t3_incomplete",
    );
}

// 4. tri-state hard error -> SyntaxError (dangling operator, bad token).
#[test]
fn t4_hard_syntax_error() {
    assert_differential(
        r#"import codeop
for src in ("1 +", "x === 1"):
    try:
        codeop.compile_command(src)
        print("FAIL-no-raise")
    except SyntaxError:
        print("SyntaxError")
"#,
        "t4_hard",
    );
}

// 5. PyCF constants byte-exact (Include/cpython/compile.h values).
#[test]
fn t5_pycf_constants() {
    assert_differential(
        r#"import codeop
print(codeop.PyCF_DONT_IMPLY_DEDENT)
print(codeop.PyCF_ONLY_AST)
print(codeop.PyCF_ALLOW_INCOMPLETE_INPUT)
"#,
        "t5_pycf",
    );
}

// 6. Compile / CommandCompiler class surface + initial flags.
#[test]
fn t6_class_surface() {
    assert_differential(
        r#"import codeop
c = codeop.Compile()
print(type(c).__name__)
print(hex(c.flags))
cc = codeop.CommandCompiler()
print(type(cc).__name__)
print(callable(c), callable(cc))
"#,
        "t6_classes",
    );
}

// 7. Compile() and CommandCompiler() drive the same tri-state.
#[test]
fn t7_compile_instance_tristate() {
    assert_differential(
        r#"import codeop
c = codeop.Compile()
print(c("1+1", "<i>", "exec") is not None)
try:
    c("1 +", "<i>", "exec")
    print("FAIL")
except SyntaxError:
    print("SyntaxError")
cc = codeop.CommandCompiler()
print(cc("def f():") is None)
print(cc("x = (1,") is None)
print(cc("y = 2") is not None)
"#,
        "t7_instance",
    );
}

// 8. __future__ _Feature objects: names, flags, reprs.
#[test]
fn t8_future_features() {
    assert_differential(
        r#"import __future__
print(sorted(__future__.all_feature_names))
print(__future__.annotations.compiler_flag)
print(__future__.barry_as_FLUFL.compiler_flag)
print(__future__.print_function.getMandatoryRelease() is None)
"#,
        "t8_future",
    );
}

// 9. compile() builtin accepts kwargs + positional flags (codeop._compile
//    calls compile(src, filename, symbol, flags) positionally).
#[test]
fn t9_compile_flags_forms() {
    assert_differential(
        r#"print(compile("x=1", "<s>", "exec", 0) is not None)
print(compile("x=1", "<s>", "exec", flags=0) is not None)
try:
    compile("def f():", "<s>", "single", 0x4200)
    print("FAIL")
except SyntaxError:
    print("SyntaxError")
"#,
        "t9_forms",
    );
}

// 10. co_flags contract: compile()'s code face exposes an int co_flags
//     (Compile.__call__ does codeob.co_flags & feature.compiler_flag).
#[test]
fn t10_co_flags_int() {
    assert_differential(
        r#"c = compile("x=1", "<s>", "exec")
print(isinstance(c.co_flags, int))
"#,
        "t10_coflags",
    );
}

// 11. DOCUMENTED divergence: Compile future-memory. CPython accumulates
//     0x1000000 (annotations) after a future-statement compile; ours stays
//     0x4200 (stub face co_flags=0). Assert BOTH sides run; pin OUR value
//     so a future real-compile face flips this test consciously.
#[test]
fn t11_future_memory_documented_divergence() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let src = "import codeop\nc = codeop.Compile()\nbefore = hex(c.flags)\nc('from __future__ import annotations\\nx=1', '<i>', 'exec')\nafter = hex(c.flags)\nprint(before, after)\n";
    let tmp = std::env::temp_dir().join("ap_gh236_t11_futuremem.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    let mine = String::from_utf8_lossy(&actual.stdout).into_owned();
    let oracle = String::from_utf8_lossy(&expected.stdout).into_owned();
    assert!(
        actual.status.success(),
        "ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(mine.trim(), "0x4200 0x4200", "our future-memory face");
    assert_eq!(
        oracle.trim(),
        "0x4200 0x1004200",
        "oracle future-memory face"
    );
}

// 12. vendored file identity: the served codeop module's __file__ resolves
//     to a codeop.py (path shape differs from CPython's lib dir — we pin
//     the suffix + existence, not the tree).
#[test]
fn t12_vendored_posture() {
    assert_differential(
        r#"import codeop, os
f = getattr(codeop, "__file__", "")
print(f.endswith("codeop.py"))
print(os.path.exists(f) if f else False)
"#,
        "t12_posture",
    );
}
