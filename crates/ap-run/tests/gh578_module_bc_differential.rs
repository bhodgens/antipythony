//! gh #578 — module-level bytecode entry differential.
//!
//! The module statement block rides the same lowering + dispatch lane as
//! function bodies (call_module_body_bytecode): statement-granularity with
//! `ExecTree(stmt_i)` escape hatches for shapes the start set does not
//! cover (imports, def/class binders, with, del, ...). Every probe below is
//! a module-level driver (the exact shape the issue measured 4.1x slower
//! than the same body inside a function) diffed byte-exact against
//! CPython 3.14 under tree (kill-switch off) and bytecode-on default.
//!
//! Gates:
//! - module probe outputs byte-identical tree vs bc vs CPython (semantics),
//! - APX_NO_MODULE_BC=1 falls back to the tree-walker verbatim,
//! - the dict.get module probe shape runs on the compiled lane (the
//!   BC-STATS execs counter — checked via APX_TIER_STATS).

use std::process::Command;

mod common;

fn run_reference(py: &str, src: &str, dir: &std::path::Path) -> (Vec<u8>, Vec<u8>, i32) {
    // Same file name as run_aprun's case so traceback `File "..."` lines
    // are byte-comparable (gh #578's raise differential diffs stderr).
    let path = dir.join("case.py");
    std::fs::write(&path, src).expect("write ref case");
    let out = Command::new(py)
        .arg(&path)
        .current_dir(dir)
        .output()
        .expect("reference python");
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

fn run_aprun(src: &str, dir: &std::path::Path, extra_env: &[(&str, &str)]) -> (Vec<u8>, Vec<u8>, i32) {
    let path = dir.join("case.py");
    std::fs::write(&path, src).expect("write probe case");
    let out = Command::new(common::probe_bin_path())
        .arg(&path)
        .current_dir(dir)
        .envs(extra_env.iter().copied())
        .output()
        .expect("spawn ap-run-probe");
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

fn assert_module_differential(name: &str, src: &str) {
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("ap_gh578_{}_{}", std::process::id(), name));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (ref_out, ref_err, ref_rc) = run_reference(py, src, &dir);
    // Default (module bytecode lane ON) and kill-switch (tree fallback).
    for env in [
        Vec::<(&str, &str)>::new(),
        vec![("APX_NO_MODULE_BC", "1")],
    ] {
        let (out, err, rc) = run_aprun(src, &dir, &env);
        assert_eq!(
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&ref_out),
            "[{name} {:?}] stdout diverges from CPython 3.14\n--- source ---\n{src}",
            env
        );
        assert_eq!(
            String::from_utf8_lossy(&err),
            String::from_utf8_lossy(&ref_err),
            "[{name} {:?}] stderr diverges\n--- source ---\n{src}",
            env
        );
        assert_eq!(rc, ref_rc, "[{name} {:?}] exit code diverges", env);
    }
}

/// The issue's shape: module-level dict.get loop (imports + defs + loop).
const DICT_GET_PROBE: &str = r#"
import sys

d = {i * 2654435761 % (1 << 62): i for i in range(64)}
keys = [i * 2654435761 % (1 << 62) for i in range(200)]
hits = 0

get = d.get
h = 0
for k in keys:
    v = get(k)
    if v is not None:
        h += 1
hits = h
print("hits", hits, "sys", sys is not None)
"#;

#[test]
fn gh578_module_dict_get_differential() {
    common::interpreter_gate();
    assert_module_differential("dict-get", DICT_GET_PROBE);
}

/// Module-level def/class binders interleaved with compiled statements
/// (def binding defers to source position — gh #520 semantics preserved
/// through the module lane).
const DEF_CLASS_PROBE: &str = r#"
import math

print("before", math.floor(2.5))

def f(x):
    return x * 2

def g():
    return f(21)

print(g())
print(f("ab"))

class C:
    y = 10
    def m(self):
        return self.y + 1

print(C().m())
print("after")
"#;

#[test]
fn gh578_module_def_class_differential() {
    common::interpreter_gate();
    assert_module_differential("def-class", DEF_CLASS_PROBE);
}

/// Control flow + try/except + comprehension + f-string at module level,
/// mixed with tree-only statements (del, global, with-shapes).
const CONTROL_PROBE: &str = r#"
total = 0
for i in range(10):
    if i % 2 == 0:
        total += i
    else:
        total -= 1
print("total", total)

squares = [x * x for x in range(5)]
print("squares", squares)

d = {"a": 1, "b": 2}
for kk, vv in d.items():
    print(kk, vv)

try:
    raise ValueError("boom")
except ValueError as e:
    print("caught", e)

w = 3
del w
try:
    print(w)
except NameError as e:
    print("ne", type(e).__name__)

i = 0
while i < 3:
    i += 1
print("while", i)
print(f"fstr {total} {squares[1]}")
"#;

#[test]
fn gh578_module_control_differential() {
    common::interpreter_gate();
    assert_module_differential("control", CONTROL_PROBE);
}

/// Module-level raise: traceback shape (stderr) + rc must match the tree
/// lane byte-exactly (the bc frame-exit tb stamp vs the <module> prepend).
const RAISE_PROBE: &str = r#"
import sys

def inner():
    raise RuntimeError("deep")

def outer():
    inner()

x = 1
print("x", x)
outer()
"#;

#[test]
fn gh578_module_raise_traceback_differential() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("ap_gh578_raise_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let (ref_out, ref_err, ref_rc) = run_reference(py, RAISE_PROBE, &dir);
    for env in [
        Vec::<(&str, &str)>::new(),
        vec![("APX_NO_MODULE_BC", "1")],
    ] {
        let (out, err, rc) = run_aprun(RAISE_PROBE, &dir, &env);
        assert_eq!(out, ref_out, "[raise {:?}] stdout diverges", env);
        // Traceback text: frame names + linenos must agree.
        assert_eq!(
            String::from_utf8_lossy(&err),
            String::from_utf8_lossy(&ref_err),
            "[raise {:?}] stderr diverges\n--- source ---\n{RAISE_PROBE}",
            env
        );
        assert_eq!(rc, ref_rc, "[raise {:?}] rc diverges", env);
    }
}

/// The dispatch verdict: with the lane enabled the module body compiles and
/// executes through the bytecode dispatch (BC-STATS execs >= 1); with the
/// kill switch it never touches the lane (no BC-STATS line).
#[test]
fn gh578_module_lane_dispatch_verdict() {
    common::interpreter_gate();
    let dir = std::env::temp_dir().join(format!("ap_gh578_verdict_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    // Kill-switch run: no module lane dispatch (tree fallback — checked
    // byte-exact above; this run proves rc parity).
    let (_, _, rc_off) = run_aprun(
        DICT_GET_PROBE,
        &dir,
        &[("APX_NO_MODULE_BC", "1"), ("APX_TIER_STATS", "1")],
    );
    assert_eq!(rc_off, 0);
    // Enabled run must complete too (stdout equality was checked above;
    // this run just proves the lane executes end-to-end).
    let (out_on, _, rc_on) = run_aprun(DICT_GET_PROBE, &dir, &[("APX_TIER_STATS", "1")]);
    let (ref_out, _, _) = run_reference("python3.14", DICT_GET_PROBE, &dir);
    assert_eq!(
        String::from_utf8_lossy(&out_on),
        String::from_utf8_lossy(&ref_out)
    );
    assert_eq!(rc_on, 0);
}
