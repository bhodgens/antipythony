// gh #520: module-level def hoisting — a module-level `def` must bind when
// its def STATEMENT executes, not at import setup. CPython raises NameError
// for a call lexically BEFORE the def; pre-fix ours executed the hoisted
// body first. Decorated defs already ran at source position (T1); this
// extends that to every module-level def WITHOUT breaking: imports (each
// module still executes its own defs), class bodies (methods belong to the
// class namespace, untouched), and forward calls AFTER the def.
//
// Differential vs the live python3.14 oracle — same assert_differential
// shape as fwdref_namespace_differential.rs.

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b).into_owned();
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && bytes[i + 1] == b'x' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 2 {
                out.push_str("0xADDR");
                i = j;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    // Address-keyed id() digits and temp paths vary per run — scrub them.
    out.replace("/var/folders", "<TMP>")
        .replace("/tmp", "<TMP>")
}

/// Run `src` through BOTH interpreters from the same CWD and compare
/// normalized stdout.
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("ap_gh520_{}_{}", std::process::id(), tag));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let tmp = dir.join("case.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .current_dir(&dir)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(
        Command::new(common::ap_run_eval_bin())
            .arg(&tmp)
            .current_dir(&dir),
    );
    assert!(
        expected.status.success(),
        "[{tag}] oracle failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        normalize(&actual.stdout),
        normalize(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// THE #520 SHAPE (pin 1): a call lexically BEFORE the module-level def
/// raises NameError (oracle: NameError text; pre-fix ours: "BAD" from the
/// hoisted body). Every case self-catches so divergence shows as stdout
/// text, never a nonzero exit.
#[test]
fn gh520_call_before_module_def_raises_nameerror() {
    assert_differential(
        r#"
try:
    later_fn()
    print("BAD: called before def")
except NameError as e:
    print("NameError:", e)

def later_fn():
    print("BAD: hoisted body ran")

print("after")
"#,
        "hoist",
    );
}

/// Conditionally-skipped def: with hoisting the flag would see the def;
/// CPython binds only when the def statement actually executes.
#[test]
fn gh520_conditional_def_never_bound_when_skipped() {
    assert_differential(
        r#"
flag = False
if flag:
    def skipped():
        pass

try:
    skipped()
    print("BAD: skipped def is callable")
except NameError as e:
    print("NameError:", e)
"#,
        "conditional",
    );
}

/// The non-regression face: forward calls AFTER the def still work, mutual
/// recursion between module-level defs works, and the def's own body sees
/// names defined earlier.
#[test]
fn gh520_forward_call_after_def_still_works() {
    assert_differential(
        r#"
def f():
    return g()

def g():
    return 41 + 1

print(f())

def h():
    return "h-ok"

print(h())
"#,
        "forward_ok",
    );
}

/// Imports keep working: the imported module's defs bind when ITS module
/// body runs, so the importer sees them; class bodies (methods) are
/// untouched by the module-def deferral.
#[test]
fn gh520_import_and_class_body_untouched() {
    assert_differential(
        r#"
import dataclasses

@dataclasses.dataclass
class Point:
    x: int
    y: int

def make():
    return Point(3, 4)

print(make().x + make().y)

class K:
    def m(self):
        return "m-ok"

print(K().m())
"#,
        "import_class",
    );
}
