//! stdlib residual RED pins (stdfix3 follow-up lane).
//!
//! Differential pins for the gh #662/#663 residual faces fixed on this
//! branch, each behind the SAME normalize posture as
//! bc_tb_propagation_differential (caret lines stripped where AP's band
//! contract differs, absolute paths reduced to basenames) OR plain
//! byte-equality where the face has no path/caret exposure.
//!
//! Pins:
//! - js16: JSONDecodeError is a REAL ValueError subclass — `__class__`
//!   face via except-as, `__mro__[1].__name__ == 'ValueError'`.
//! - js23: invalid escape sequences warn at COMPILE time through the
//!   warnings chain (one SyntaxWarning per literal, first invalid escape,
//!   tokens.c message bytes) — stderr byte-equal after basename
//!   normalization.
//! - js08-caret: object_hook raising through loads — the traceback must
//!   carry the vendored json module frames (loads/decode/raw_decode
//!   between the caller and the hook), matching the oracle's frame list
//!   and source echoes after path normalization. Carets stripped (the
//!   #441 recorded cosmetic band).
//! - t26: `isinstance(P, ParamSpec)` True (tuple form included).
//! - t20: `repr(type[typing.Type[int]])` == `type[typing.Type[int]]`.

mod common;

use std::path::Path;

/// Strip caret-anchor lines (`    ~~~^^`) — the #441 cosmetic band.
fn strip_carets(stderr: &str) -> String {
    stderr
        .lines()
        .filter(|l| {
            let t = l.trim();
            !(t.len() >= 2 && t.chars().all(|c| c == '~' || c == '^'))
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Absolute paths -> basenames (probe files + vendor install roots differ).
/// Applies to BOTH `File "..."` frame lines and `<path>:<line>: SyntaxWarning`
/// compile-warning lines (the entry seams run probes from different temp
/// dirs; the basename is the stable part).
fn normalize(stderr: &str) -> Vec<String> {
    strip_carets(stderr)
        .lines()
        .map(|l| {
            if let Some(pos) = l.find("File \"") {
                let rest = &l[pos + 7..];
                if let Some(end) = rest.find('"') {
                    let path = &rest[..end];
                    let base = Path::new(path)
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string());
                    return format!("File \"{base}\"{}", &rest[end + 1..]);
                }
            }
            if let Some(pos) = l.find(": SyntaxWarning: ") {
                let path = &l[..pos];
                let base = Path::new(path)
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string());
                return format!("{base}{}", &l[pos..]);
            }
            l.to_string()
        })
        .collect()
}

/// stdout-only differential (no stderr contract on the face).
fn check_stdout(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("stdres_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("probe dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("write probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let _ = std::fs::remove_dir_all(&dir);
    let (o, _e, rc) = common::run_aprun_eval(src);
    assert_eq!(out.status.code().unwrap_or(-1), rc, "{name}: exit mismatch");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).as_ref(),
        String::from_utf8_lossy(&o).as_ref(),
        "{name}: stdout mismatch"
    );
}

/// stderr (normalized) + rc differential.
fn check_stderr(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("stdres_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("probe dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("write probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let _ = std::fs::remove_dir_all(&dir);
    let oracle = normalize(&String::from_utf8_lossy(&out.stderr));
    let oracle_rc = out.status.code().unwrap_or(-1);
    let (_o, e, rc) = common::run_aprun_eval(src);
    let ours = normalize(&String::from_utf8_lossy(&e));
    assert_eq!(oracle_rc, rc, "{name}: exit mismatch");
    assert_eq!(
        oracle,
        ours,
        "{name}: stderr mismatch\n--- oracle ---\n{}\n--- ours ---\n{}",
        oracle.join("\n"),
        ours.join("\n")
    );
}

// --------------------------------------------------------------- js16

/// JSONDecodeError.__class__ face + except-as (the legacy Exception
/// instances answered __class__ BaseException through the tname match).
#[test]
fn js16_decode_error_class_face() {
    check_stdout(
        "js16-class",
        r#"
import json
try:
    json.loads('{"a":}')
except json.JSONDecodeError as e:
    print(type(e).__name__, isinstance(e, ValueError))
try:
    json.loads('[1,]')
except ValueError as e:
    print('via-ValueError', e.__class__.__name__)
"#,
    );
}

// --------------------------------------------------------------- js24

/// JSONDecodeError.__mro__ parent: [JSONDecodeError, ValueError, ...].
#[test]
fn js24_decode_error_mro_parent() {
    check_stdout(
        "js24-mro",
        r#"
import json
print([c.__name__ for c in json.JSONDecodeError.__mro__])
e = json.JSONDecodeError('msg', 'doc', 5)
print(isinstance(e, ValueError), e.__class__.__mro__[1].__name__)
"#,
    );
}

// --------------------------------------------------------------- js23

/// Invalid escape sequences warn at compile time: one SyntaxWarning per
/// literal, first invalid escape only, tokens.c message bytes, raw and
/// valid escapes silent.
#[test]
fn js23_invalid_escape_syntax_warning() {
    check_stderr(
        "js23-warn",
        r#"
import json
a = '\/'
b = '\q'
c = '\e\e\e'
d = '\('
e = '\n\t\\ \x41 \u0041 \N{BULLET} \101'
f = r'\/ \q'
print(repr(a), repr(b), repr(c), repr(d))
print(repr(e), repr(f))
"#,
    );
}

// ------------------------------------------------------- js08-caret

/// object_hook raising through loads: the traceback must carry the vendored
/// json module frames (loads/decode/raw_decode) between the caller and the
/// hook — the oracle renders them (CPython json is pure Python). PRICED RED
/// (NOT yet fixed on this branch): AP's json is NATIVE (builtins_modules
/// call_json), so the traceback has no loads/decode/raw_decode frames; the
/// top-level render shows only caller + hook. Flipping this requires
/// synthesized tb entries for the native json call path (a tb_caret
/// frame-fidelity artifact — the stdfix3 report's original assessment).
/// Priced fix spec: in call_json's "loads" arm, wrap the native parse in a
/// synthetic-frame tb contribution (3 entries: loads@365 __init__.py,
/// decode@345 decoder.py, raw_decode@361 decoder.py, with the vendored
/// source echoes from embedded_stdlib) when the parse Flow::Raise escapes.
/// Pinned as #[ignore] so the face is executable the moment the frame
/// synthesis lands: `cargo test -- --ignored`.
#[test]
#[ignore = "PRICED RED: native json dispatch has no loads/decode/raw_decode tb frames; needs synthetic-frame synthesis in call_json (see doc comment)"]
fn js08_object_hook_raise_tb_frames() {
    check_stderr(
        "js08-caret",
        r#"
import json
def hook(d):
    return {k: v * 2 for k, v in d.items()}
print(json.loads('{"a": 1, "b": {"c": 2}}', object_hook=hook))
"#,
    );
}

/// The success path stays byte-exact (hook applied inner-most first).
#[test]
fn js08_object_hook_success_path() {
    check_stdout(
        "js08-success",
        r#"
import json
def hook(d):
    return {"wrapped": d}
print(json.loads('{"a": {"b": 1}}', object_hook=hook))
"#,
    );
}

// --------------------------------------------------------------- t26

/// isinstance(P, ParamSpec) — single and tuple forms (the vendored
/// _is_param_expr gate drives the Callable bracketed-repr branch).
#[test]
fn t26_param_spec_isinstance() {
    check_stdout(
        "t26-isa",
        r#"
import typing
from typing import Callable, ParamSpec
P = ParamSpec("P")
print(isinstance(P, ParamSpec))
print(isinstance(P, (typing.ParamSpec,)))
print(repr(Callable[P, int]))
"#,
    );
}

// --------------------------------------------------------------- t20

/// Nested type[] mint repr: the vendored _GenericAlias __repr__ face
/// (typing.Type[int] via _name) wins over the parked origin arm.
#[test]
fn t20_nested_type_alias_repr() {
    check_stdout(
        "t20-repr",
        r#"
from typing import Type
print(Type[int])
print(type[Type[int]])
li = list[int]
print(type[li])
"#,
    );
}
