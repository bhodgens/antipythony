//! bughunt_builtinsfix — pin tests for the 10 verified builtins defects
//! (B1, B3, B4, B5, B6, B7, B9, B10, B12, I5, I7).
//!
//! Differential probes vs live `python3.14` (reference resolved by
//! tests/common: env AP_CONFORM_REFERENCE_PYTHON -> PATH python3.14; skips
//! locally when absent, hard-fails under AP_REQUIRE_REFERENCE=1).
//! Both interpreters run the SAME source; stdout bytes + exit code must match.

mod common;

fn ap_run_eval() -> &'static str {
    ap_run_eval_dyn().leak()
}

fn ap_run_eval_dyn() -> String {
    match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("debug/ap-run-probe"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-0304c/debug/ap-run-probe"),
    }
    .to_string_lossy()
    .into_owned()
}

fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "ap_builtinsfix_{}_{}.py",
        std::process::id(),
        stamp
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual =
        common::fenced_output(common::diagnostic_env::clean_command(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "probe {name}: exit code mismatch\n-- ref stdout --\n{expected_out}\n-- our stdout --\n{actual_out}\n-- our stderr --\n{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(expected_out, actual_out, "probe {name}: stdout mismatch");
}

#[test]
fn b1_putenv_illegal_name() {
    common::interpreter_gate();
    check(
        "b1-putenv",
        r#"
import os
try:
    os.putenv('A=B', 'q')
    print("NO-RAISE")
except ValueError as e:
    print("ValueError", e)
except Exception as e:
    print(type(e).__name__, e)
"#,
    );
}

#[test]
fn b3_listdir_int_ebadf() {
    common::interpreter_gate();
    check(
        "b3-listdir",
        r#"
import os
try:
    os.listdir(5)
    print("NO-RAISE")
except OSError as e:
    print("OSError", e.errno)
except Exception as e:
    print(type(e).__name__, e)
"#,
    );
}

#[test]
fn b4_open_encoding_and_close() {
    common::interpreter_gate();
    check(
        "b4-open",
        r#"
import os, tempfile
d = tempfile.mkdtemp()
p = os.path.join(d, "f.txt")
f = open(p, "w", encoding="latin-1")
f.write("\xe9")
f.close()
print(open(p, "rb").read())
try:
    open(p, "w", encoding="bogus-enc")
    print("NO-RAISE")
except LookupError as e:
    print("LookupError", e)
try:
    open(p, "wb").write("str")
    print("NO-RAISE")
except TypeError as e:
    print("TypeError", "a bytes-like object is required, not 'str'")
"#,
    );
}

#[test]
fn b5_random_seeds_and_getrandbits() {
    common::interpreter_gate();
    check(
        "b5-random",
        r#"
import random
r = random.Random("a")
print(type(r.random()).__name__)
r2 = random.Random()
r3 = random.Random()
print(r2.random() != r3.random())
r4 = random.Random(1)
print(r4.getrandbits(65) >= 0)
r5 = random.Random(1)
print(r5.getrandbits(72) >= 0)
try:
    random.Random(1).getrandbits(63)
    print("NO-RAISE")
except OverflowError as e:
    print("OverflowError")
except Exception as e:
    print(type(e).__name__)
"#,
    );
}

#[test]
fn b6_json_nan_and_bad_escape() {
    common::interpreter_gate();
    check(
        "b6-json",
        r#"
import json, math
v = json.loads("NaN")
print(math.isnan(v))
try:
    json.loads('"\\z"')
    print("NO-RAISE")
except json.JSONDecodeError as e:
    print("JSONDecodeError")
except Exception as e:
    print(type(e).__name__)
"#,
    );
}

#[test]
fn b7_unicode_decode_error_attrs() {
    common::interpreter_gate();
    check(
        "b7-unicode",
        r#"
try:
    b"\xff".decode("utf-8")
except UnicodeDecodeError as e:
    print(e.encoding, e.reason, e.start, e.end)
try:
    b"\xc3".decode("utf-8")
except UnicodeDecodeError as e:
    print(e.start, e.end, e.reason)
"#,
    );
}

#[test]
fn b9_base64_type_and_altchars() {
    common::interpreter_gate();
    check(
        "b9-base64",
        r#"
import base64
try:
    base64.b64encode("abc")
    print("NO-RAISE")
except TypeError as e:
    print("TypeError")
print(base64.b64encode(b"abc", b"xy"))
try:
    base64.b64decode(bytearray(b"!!!"))
    print("NO-RAISE")
except Exception as e:
    print(type(e).__name__)
except binascii.Error as e:
    print("binascii.Error")
"#,
    );
}

#[test]
fn b10_re_sub_escapes_and_bytes() {
    common::interpreter_gate();
    check(
        "b10-re",
        r#"
import re
print(re.sub(r"a", "\\\n", "a") == "\\\n")
print(re.sub(r"(a)", r"\01", "a") == "\x01")
print(re.sub(rb"a", rb"\n", b"a"))
"#,
    );
}

#[test]
fn b12_json_dumps_sort_keys_and_indent() {
    common::interpreter_gate();
    check(
        "b12-json",
        r#"
import json
try:
    json.dumps({1: "a", "b": 2}, sort_keys=True)
    print("NO-RAISE")
except TypeError as e:
    print("TypeError")
try:
    json.dumps([1], indent="  ")
    print("NO-RAISE")
except TypeError as e:
    print("TypeError")
"#,
    );
}

/// I5: dotted submodule of a NATIVE top-level module — `import json.decoder`.
/// `json` is built natively (builtins_modules::build_json) and has no
/// vendored package dir, so the child exists only as a parent-module
/// attribute; importer.rs adopts it, registers `json.decoder` in
/// sys.modules, and `__import__` returns the TOP package (level-0 default).
///
/// Reference transcript (live CPython 3.14.7, this host — do NOT paraphrase
/// the error text, the "is not a package" suffix is NOT on this case):
///   __import__('json.decoder') is json            -> True
///   'json.decoder' in sys.modules                 -> True
///   json.decoder is sys.modules['json.decoder']   -> True
///   json.decoder.__name__                         -> json.decoder
///   hasattr(json.decoder, 'JSONDecoder')          -> True
///   import json.bogus -> ModuleNotFoundError: No module named 'json.bogus'
///     (CPython's json IS a package, so NO "; 'json' is not a package"
///      suffix. The suffix form belongs to PLAIN-module parents: probe
///      `import math.bogus` -> "No module named 'math.bogus'; 'math' is not
///      a package" — that family is a documented pre-existing divergence,
///      crates/ap-run/tests/import_guard_differential.rs:42.)
#[test]
fn i5_import_dotted_returns_top() {
    common::interpreter_gate();
    check(
        "i5-import",
        r#"
import sys
import json
m = __import__("json.decoder")
print(m is json)
print("json.decoder" in sys.modules)
import json.decoder
print(json.decoder is sys.modules["json.decoder"])
print(json.decoder.__name__)
print(hasattr(json.decoder, "JSONDecoder"))
try:
    import json.bogus
    print("NO-RAISE")
except ImportError as e:
    print(type(e).__name__, e)
"#,
    );
}

#[test]
fn i7_importlib_reload() {
    common::interpreter_gate();
    check(
        "i7-reload",
        r#"
import importlib, json
m = importlib.reload(json)
print(m is json)
try:
    importlib.reload(42)
    print("NO-RAISE")
except TypeError as e:
    print("TypeError")
"#,
    );
}
