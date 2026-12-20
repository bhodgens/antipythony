// gh #521: <locals> qualname mint inside function scopes — class/function
// defined INSIDE a function answers the CPython dotted-<locals> chain
// (mk.<locals>.Local), never the bare name. Defs inside METHODS join the
// method's own dotted chain (C.m.<locals>.f); lambdas mint
// lam.<locals>.<lambda>. Qualname WRITES ride the live face.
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
/// normalized stdout. Both sides must exit 0.
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("ap_gh521_{}_{}", std::process::id(), tag));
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

/// THE #521 SHAPE (pin 1): a def and a class inside a FUNCTION body answer
/// the dotted-<locals> chain (mk.<locals>.inner / mk.<locals>.Local); the
/// bare __name__ faces stay exact.
#[test]
fn gh521_local_class_and_def_join_locals_chain() {
    assert_differential(
        r#"
def mk():
    def inner():
        pass
    class Local:
        pass
    return inner, Local

inner, Local = mk()
print(inner.__qualname__)
print(Local.__qualname__)
print(inner.__name__)
print(Local.__name__)
"#,
        "locals_chain",
    );
}

/// Nested class inside a class (Outer.Nested) keeps the dotted chain with
/// NO <locals>; the outer class answers bare Outer.
#[test]
fn gh521_nested_class_dotted_chain_no_locals() {
    assert_differential(
        r#"
class Outer:
    class Nested:
        pass

print(Outer.Nested.__qualname__)
print(Outer.__qualname__)
"#,
        "nested_class",
    );
}

/// gh #521 method-child face: a def inside a METHOD joins the method's
/// dotted chain (C.m.<locals>.f) — never C.<locals>.m.<locals>.f (that
/// <locals>-between-classes shape is scope_path-only, for the lowerer).
#[test]
fn gh521_def_in_method_joins_class_chain() {
    assert_differential(
        r#"
class C:
    def m(self):
        def f():
            pass
        return f

print(C.m.__qualname__)
print(C().m.__qualname__)
print(C().m().__qualname__)

def mkc():
    class Local2:
        def m(self):
            def deep():
                pass
            return deep
    return Local2

L2 = mkc()
print(L2.__qualname__)
print(L2.m.__qualname__)
print(L2().m().__qualname__)
"#,
        "method_child",
    );
}

/// gh #521 lambda face: a lambda inside a function mints
/// lam.<locals>.<lambda>; module-level lambdas stay bare <lambda>.
#[test]
fn gh521_lambda_joins_locals_chain() {
    assert_differential(
        r#"
def lam():
    g = lambda: 0
    return g

print(lam().__qualname__)

class CM:
    def m(self):
        return lambda: 0

print(CM().m().__qualname__)

mod_lam = lambda: 0
print(mod_lam.__qualname__)
"#,
        "lambda",
    );
}

/// Deeper nesting + async def inside a function carry the same chain.
#[test]
fn gh521_deep_nesting_and_async() {
    assert_differential(
        r#"
def outer():
    def mid():
        def deep():
            pass
        return deep
    return mid

print(outer().__qualname__)
print(outer()().__qualname__)

def mka():
    async def ainner():
        pass
    return ainner

print(mka().__qualname__)
"#,
        "deep_async",
    );
}

/// gh #470 composition: a qualname WRITE inside a function scope rides the
/// live face — the read answers the write, not the mint-time chain.
#[test]
fn gh521_qualname_write_inside_function_scope() {
    assert_differential(
        r#"
def renamer():
    class Local3:
        pass
    Local3.__qualname__ = "renamed.local3"
    return Local3

print(renamer().__qualname__)

def rename_fn():
    def target():
        pass
    target.__qualname__ = "outer.<locals>.target2"
    return target

print(rename_fn().__qualname__)
"#,
        "qual_write",
    );
}
