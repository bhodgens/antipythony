//! gh668_gh669_str_ospath_differential — RED-first regression pins for gh #668
//! + gh #669 (the verified stdlib differential REDs behind the st15/op06 probe
//! cases, .scratch/stdfix6/ probes + findings).
//!
//! Sites fixed:
//!   (1) gh #668 — str is* band unicode digit classes
//!       (builtins_modules.rs pystr band): str.isdigit routed through the UCD
//!       DIGIT table via py_str_digitlike (Nd + ² ³ ¹ + circled/subscript
//!       digit faces, Cn-table-exclusion) instead of ASCII 0x30..=0x39;
//!       str.isdecimal through the DECIMAL table (Nd exactly) instead of the
//!       is_ascii_digit conjunct. isnumeric stays the Rust is_numeric face.
//!   (2) gh #669 — posixpath face: expandvars + defpath join the
//!       VENDORED_WINS band (importer.rs) so the pristine vendored bodies win
//!       (expandvars was the native IDENTITY arm; defpath was ':'); the
//!       vendored os.py _Environ.__getitem__ gains the live-process-env
//!       fallback so every os face reads the same environment (the engine's
//!       multi-os-face snapshots go stale on writes made through another
//!       face), and augment_with_vendored rebinds the posixpath exec ns' os
//!       to the module-cache face.
//!
//! Byte-exact differential vs CPython 3.14 (the gh655 suite pattern: run
//! the same source under both interpreters, compare stdout + exit code).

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
        "ap_gh668_gh669_case_{}_{}.py",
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
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// gh #668 RED-1 (st15): str.isdigit accepts the non-ASCII Nd digits and the
/// <no-break> exponent digits.
#[test]
fn isdigit_unicode_digit_classes() {
    common::interpreter_gate();
    assert_differential(
        r#"
print('²'.isdigit(), '³'.isdigit(), '¹'.isdigit())
print('①'.isdigit(), '⑨'.isdigit(), '⓪'.isdigit())
print('٣'.isdigit(), '०'.isdigit(), '𝟏'.isdigit(), '৫'.isdigit())
print('3'.isdigit(), '12.3'.isdigit(), ''.isdigit())
print('٣²'.isdigit(), '½'.isdigit(), '一'.isdigit())
"#,
    );
}

/// gh #668 RED-2: str.isdecimal stays STRICT — Nd exactly; superscripts and
/// circled digits are NOT decimal.
#[test]
fn isdecimal_strict_nd() {
    common::interpreter_gate();
    assert_differential(
        r#"
print('٣'.isdecimal(), '०'.isdecimal(), '𝟏'.isdecimal(), '৫'.isdecimal())
print('²'.isdecimal(), '①'.isdecimal(), '½'.isdecimal())
print('5'.isdecimal(), ''.isdecimal(), '٣²'.isdecimal())
"#,
    );
}

/// gh #668 guard: isnumeric keeps its (already oracle-exact) wider face.
#[test]
fn isnumeric_face_unchanged() {
    common::interpreter_gate();
    assert_differential(
        r#"
print('٣'.isnumeric(), '²'.isnumeric(), 'Ⅷ'.isnumeric(), '½'.isnumeric())
print('a'.isnumeric(), ''.isnumeric(), '٣²'.isnumeric())
"#,
    );
}

/// gh #668 guard: the sibling is* faces keep their semantics.
#[test]
fn sibling_is_faces_unchanged() {
    common::interpreter_gate();
    assert_differential(
        r#"
print('٣'.isalpha(), '٣'.isspace(), '٣'.isupper(), '٣'.islower())
print('٣'.isalnum(), 'a٣'.isalnum(), '٣²'.isalnum())
print('abc٣'.isdigit(), '٣abc'.isdigit())
"#,
    );
}

/// gh #669 RED-1 (op06): os.path.expandvars expands $VAR and ${VAR} forms;
/// unknown variables stay unchanged; a bare $ stays.
#[test]
fn expandvars_forms() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
os.environ['PXV'] = '/tmp'
import os.path as p
print(p.expandvars('/a$PXV/b'))
print(p.expandvars('${PXV}/x'))
print(p.expandvars('$HOME/x') == p.expanduser('~') + '/x')
print(p.expandvars('$UNSET_VAR_XYZ/x'))
print(p.expandvars('plain$'))
"#,
    );
}

/// gh #669 RED-2: os.defpath (and posixpath.defpath) == '/bin:/usr/bin'.
#[test]
fn defpath_colon_separated() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
import os.path as p
import posixpath
print(os.defpath, p.defpath, posixpath.defpath, os.defpath == p.defpath)
"#,
    );
}

/// gh #669 guard: the OTHER posixpath namesakes keep the native callables
/// (the VENDORED_WINS band is scoped to expandvars + defpath only).
#[test]
fn posixpath_rest_of_face_unchanged() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os.path as p
print(p.join('a', 'b', 'c'), p.join('/a', 'b'), p.join('a', '/b'))
print(p.split('/a/b/c.txt'), p.splitext('a/b/c.tar.gz'))
print(p.normpath('a//b/../c'), p.basename('/a/b/c.txt'), p.dirname('/a/b/c.txt'))
print(p.expanduser('~/sub').endswith('/sub'))
print(p.sep, p.pathsep, p.curdir, p.pardir)
"#,
    );
}

/// gh #669 guard: posixpath IS os.path (same face, CPython identity).
#[test]
fn posixpath_ospath_identity() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os.path as p
import posixpath
print(p is posixpath, p.join is posixpath.join)
print(p.expandvars.__module__)
"#,
    );
}
