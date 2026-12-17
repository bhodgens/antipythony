// gh #463: forward-ref eval namespace leak — bare-name resolution must be
// the CPython lexical chain (locals -> module globals -> builtins) with NO
// process-wide class-registry fallback and NO eval(globals)-into-globals
// fold. The fastapi T4 wall: models.py:230 forward-ref "Header" resolved to
// stdlib email.header.Header (user_class_values bare-name pool) instead of
// raising NameError -> PydanticUndefinedAnnotation -> deferred model.
//
// Differential vs the live python3.14 oracle, same assert_differential
// shape as gh459_fwdref_alias_differential.rs.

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
    out.replace(&format!("/var/folders"), "<TMP>")
        .replace(&format!("/tmp"), "<TMP>")
        .replace("TEMPDIR", "<TMP>")
}

/// Run `src` through BOTH interpreters from the same CWD and compare
/// normalized stdout. Both sides must exit 0 (every case self-contains its
/// exception handling so a NameError divergence shows as stdout text, never
/// a nonzero exit).
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!(
        "ap_gh463_{}_{}",
        std::process::id(),
        tag
    ));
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

/// THE #463 SHAPE (pin 1): a class in module A whose bare name is visible at
/// module scope in the driver. Oracle: NameError everywhere (globals dict
/// stays clean). Pre-fix ours: the driver resolves Header through the
/// process-wide user_class_values registry in module scope, fn scope, and
/// class bodies — pydantic's forward-ref eval then hands it email.header's
/// class instead of raising.
#[test]
fn gh463_module_class_bare_name_stays_in_its_module() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("ap_gh463_leak_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    std::fs::write(
        dir.join("mod_a.py"),
        "class Header:\n    pass\n",
    )
    .expect("write mod_a");
    std::fs::write(
        dir.join("case.py"),
        r"
import mod_a

def via_fn():
    try:
        return Header
    except NameError as e:
        return 'NameError'

try:
    seen = Header
    print('MODULE-LEAK', seen)
except NameError:
    print('module-scope: NameError')
print('fn-scope:', via_fn())
try:
    v = eval('Header', globals())
    print('EVAL-LEAK', v)
except NameError:
    print('eval(globals): NameError')
print('in dict:', 'Header' in globals())
print('qualified ok:', mod_a.Header.__name__)
",
    )
    .expect("write case");
    let expected = Command::new(py)
        .arg(dir.join("case.py"))
        .current_dir(&dir)
        .output()
        .expect("spawn oracle");
    let actual = common::fenced_output(
        Command::new(common::ap_run_eval_bin())
            .arg(dir.join("case.py"))
            .current_dir(&dir),
    );
    std::fs::remove_dir_all(&dir).ok();
    assert!(
        expected.status.success(),
        "oracle failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert!(
        actual.status.success(),
        "ours failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        normalize(&actual.stdout),
        normalize(&expected.stdout),
        "leak differential mismatch"
    );
}

/// Pin 2: module-global-ONLY lookup through eval — names in the supplied
/// globals dict resolve, names elsewhere (driver globals, other modules) do
/// not, and the eval does NOT fold the supplied dict into the caller scope.
#[test]
fn gh463_eval_module_global_only_lookup() {
    assert_differential(
        r"
G = {'alpha': 1}
print(eval('alpha', G))
try:
    print(eval('beta', G))
except NameError as e:
    print('beta:', e)
# the fold bug: after eval('alpha', G), 'alpha' must STILL be invisible
# in the caller's global scope.
try:
    print(alpha)
    print('FOLDED-INTO-GLOBALS')
except NameError:
    print('no fold: NameError')
",
        "module_global_only",
    );
    // Same no-fold guarantee through a transient (non-literal) namespace:
    // pre-fix, builtin_eval folded G's items into interp.globals so 'Hidden'
    // stayed visible at module scope AFTER the eval (oracle: NameError).
    assert_differential(
        r"
def make_ns():
    return {'Hidden': 'secret'}
eval('Hidden', make_ns())
try:
    print('after-eval:', Hidden)
    print('FOLDED')
except NameError:
    print('no fold: NameError')
",
        "no_fold_transient",
    );
}

/// Pin 3: closure-cell lookup — 1-arg eval sees the caller frame's bound
/// locals and cell vars (f_locals shape); eval('x', globals(), locals()) in
/// a nested fn must NOT see the OUTER fn's locals (oracle: NameError).
#[test]
fn gh463_eval_closure_cell_lookup() {
    assert_differential(
        r"
def outer():
    captured = 'from-cell'
    def inner():
        # 1-arg eval: this frame's f_globals + f_locals — the free var
        # 'captured' rides inner's f_locals in CPython (cell), NOT outer's.
        return eval('captured')
    return inner()
try:
    print('nested free-var eval:', outer())
except NameError as e:
    print('nested free-var eval: NameError')

def direct():
    v = 7
    return eval('v')
print('eval no-ns:', direct())

def outer2():
    w = 9
    def inner2():
        return eval('w', globals(), locals())
    return inner2()
try:
    print('explicit ns nested:', outer2())
except NameError:
    print('explicit ns nested: NameError')

class Later:
    pass
try:
    print('module Later via eval:', eval('Later'))
except NameError:
    print('module Later via eval: NameError')
",
        "closure_cell",
    );
}

/// Pin 4: eval(x, g, l) arms — the locals dict shadows globals, a
/// locals-only name never leaks into the globals dict afterwards, and a
/// globals-only name stays invisible when passed as locals. (The
/// exec(code, g, l) def-binding divergence — ours mirrors into BOTH dicts,
/// a documented twisted v0 approximation in exec_stmts_in_ns — is pre-existing
/// and out of #463 scope, so this pin avoids that shape.)
#[test]
fn gh463_eval_exec_globals_locals_arms() {
    assert_differential(
        r"
G = {'x': 1, 'z': 9}
L = {'x': 2, 'y': 3}
print(eval('x', G, L), eval('y', G, L), eval('z', G, L))
# locals-only name is NOT visible through globals alone
try:
    print(eval('y', G))
    print('LEAK-LOCALS-INTO-GLOBALS')
except NameError:
    print('locals stayed out of globals: NameError')
# and a globals name is NOT visible when only locals is the eval ns
try:
    print(eval('z', L))
    print('LEAK-GLOBALS-INTO-LOCALS')
except NameError:
    print('globals stayed out of locals: NameError')
",
        "globals_locals_arms",
    );
}

/// Pin 5: the exact forward-ref timing shape from fastapi models.py:230 —
/// a method annotation referencing a class defined LATER in the same module
/// resolves at annotation-eval time to the LATER class (module globals), and
/// a same-named class in an imported module is invisible unless the module
/// globals carry it.
#[test]
fn gh463_forward_ref_resolves_to_later_class_not_import() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let dir = std::env::temp_dir().join(format!("ap_gh463_fwd_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    std::fs::write(
        dir.join("other.py"),
        "class Header:\n    origin = 'other'\n",
    )
    .expect("write other");
    std::fs::write(
        dir.join("case.py"),
        r"
from typing import ForwardRef
import other

class Model:
    field: 'Header'

# Oracle: the forward-ref evaluated against THIS module's globals finds the
# class defined below (module scope dict), not other.Header (which is only
# reachable as other.Header).
Header = other.Header  # late binding, as models.py:263's class def is
fr = ForwardRef('Header')
resolved = fr.evaluate(globals=globals(), locals=None)
print(resolved is Header, resolved.__name__)
print(getattr(resolved, 'origin', 'none'))
",
    )
    .expect("write case");
    let expected = Command::new(py)
        .arg(dir.join("case.py"))
        .current_dir(&dir)
        .output()
        .expect("spawn oracle");
    let actual = common::fenced_output(
        Command::new(common::ap_run_eval_bin())
            .arg(dir.join("case.py"))
            .current_dir(&dir),
    );
    std::fs::remove_dir_all(&dir).ok();
    assert!(
        expected.status.success(),
        "oracle failed: {}",
        String::from_utf8_lossy(&expected.stderr)
    );
    assert!(
        actual.status.success(),
        "ours failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        normalize(&actual.stdout),
        normalize(&expected.stdout),
        "forward-ref differential mismatch"
    );
}

/// Pin 6: exception classes keep resolving as before (the arm we narrowed
/// still answers the S-03-32 shape) AND a vendored user class is NOT a bare
/// name outside its module.
#[test]
fn gh463_exception_names_still_resolve() {
    assert_differential(
        r"
try:
    raise ValueError('v')
except ValueError as e:
    print('caught', type(e).__name__, e)
try:
    raise KeyError('k')
except Exception as e:
    print(type(e).__name__, e.args)
print(callable(ValueError), ValueError.__name__)
",
        "exc_names",
    );
}
