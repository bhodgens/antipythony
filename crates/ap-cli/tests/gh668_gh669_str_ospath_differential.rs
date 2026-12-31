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

/// gh #669 green-pin (leaf 669osp): pathlib stays FULLY GREEN while the
/// posixpath VENDORED_WINS band flips expandvars/defpath. Mirrors probe
/// cases op07-op12 (.scratch/stdfix6/): construction, name/suffix/stem/
/// parents, fs checks, glob over a real tree, read/write/resolve, and
/// exception texts — byte-exact vs the oracle. (The pathlib probe cases
/// were GREEN on the pre-fix binary too; this pin freezes that so a later
/// importer seam change cannot regress the sibling face unnoticed — the
/// gh #655 sibling-pin discipline.)
#[test]
fn pathlib_face_stays_green() {
    common::interpreter_gate();
    // op07 + op08: pure-string faces (no filesystem).
    assert_differential(
        r#"
from pathlib import Path
p = Path('a') / 'b' / 'c.txt'
print(p)
print(Path('/abs') / 'x')
print(Path('a', 'b'))
print(str(Path('.')), repr(Path('.')))
print(Path('/a/b/c.txt').name, Path('/a/b/c.txt').suffix)
q = Path('/a/b/c.tar.gz')
print(q.stem, q.suffix, q.suffixes)
print(q.parent, list(q.parents))
print(Path('noext').stem, Path('.hidden').stem, Path('.hidden').suffix)
print(Path('/').parent)
"#,
    );
    // op09 + op11 + op12: filesystem faces under an isolated temp cwd.
    // op10 (glob) rides inside op09's tree.
    let tmp = std::env::temp_dir().join(format!("ap_gh669_pathlib_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("mkdir pathlib pin tree");
    let tree = format!(
        r#"
import os
from pathlib import Path
base = {tmp:?}
os.chdir(base)
d = Path('pglob')
(d / 'sub').mkdir(parents=True, exist_ok=True)
(d / 'a.txt').write_text('A')
(d / 'b.txt').write_text('BB')
(d / 'sub' / 'c.txt').write_text('C')
print(sorted(x.name for x in d.glob('*.txt')))
print(sorted(x.name for x in d.glob('**/*.txt')))
print(sorted(x.name for x in d.iterdir()))
print((d / 'a.txt').read_text())
print((d / 'nope.txt').exists())
f = Path('pfile')
f.write_text('héllo')
print(f.read_text())
print(f.read_bytes())
print(f.resolve().name)
print(Path('rel/../x').resolve().name)
f.unlink()
print(Path('/etc').is_dir(), Path('/etc/hosts').is_file())
print(Path('/nope/xyz').exists(), Path('/etc/hosts').exists())
print(Path('/etc/hosts').is_dir())
try:
    Path('/nope/x/y').read_text()
except FileNotFoundError as e:
    print('FileNotFoundError:', e)
try:
    (Path('/etc') / 'hosts').mkdir()
except FileExistsError as e:
    print('FileExistsError:', e)
"#,
        tmp = tmp,
    );
    assert_differential(&tree);
    let _ = std::fs::remove_dir_all(&tmp);
}
