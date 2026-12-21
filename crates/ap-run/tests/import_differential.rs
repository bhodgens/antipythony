//! import_differential — leaf 02.04a (file-based import machinery).
//!
//! Differential probes vs live `python3.14` (reference resolved by
//! tests/common: env AP_CONFORM_REFERENCE_PYTHON -> PATH python3.14; skips
//! locally when absent, hard-fails under AP_REQUIRE_REFERENCE=1).
//! Both interpreters run the SAME fixture tree under tests/fixtures/importpkg;
//! stdout bytes + exit code must match.
//!
//! Gates covered: package imports, relative imports (from . / from .mod),
//! circular imports with partial-module visibility, byte-exact
//! ModuleNotFoundError/ImportError texts, sys.modules identity semantics.
//!
//! KNOWN BLOCKED (documented in PROGRESS, not gated here): the vendored
//! stdlib's pathlib/dataclasses/enum chain needs metaclass __new__
//! (EnumType/ABCMeta) — a Plan-02 follow-up. Vendored tree lives at
//! vendored_stdlib/ (PSF-2.0, see vendored_stdlib/NOTICE.md).

// Reference discovery is shared (leaf 00.02): env AP_CONFORM_REFERENCE_PYTHON
// -> PATH python3.14 (version-STRING checked; the old spawn-only probe could
// accept a non-3.14 interpreter that merely happened to be named python3.14).
// AP_REQUIRE_REFERENCE=1 converts a missing reference into a hard failure.
mod common;

/// `ap-run-eval` (debug), resolved by the ONE shared helper resolver (gh #71):
/// absolute target dir, existence + freshness, SETUP panic naming the build.
fn ap_run_eval() -> std::path::PathBuf {
    common::ap_run_eval_bin()
}

/// Run `src` under both interpreters with the fixture dir prepended to the
/// path (ANTIPTYHONY_PATH for us, PYTHONPATH for the reference); assert
/// identical stdout + exit code.
fn assert_differential_with_path(src: &str, fixture: &std::path::Path) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    // Stamp = pid + (nanos XOR per-process counter). macOS clock
    // granularity (~1us) can hand two parallel test threads the SAME
    // nanos; without the counter one thread's remove_file deletes the
    // other's fixture mid-run (workspace-gate flake 2026-11-05:
    // 'cannot read ap_import_diff_*.py: No such file').
    static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("import_differential.rs:55")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "ap_import_diff_{}_{}.py",
        std::process::id(),
        stamp
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&tmp)
        .env("PYTHONPATH", fixture)
        .output()
        .expect("spawn python3.14");
    // Interpreter side runs under the OOM fence (2026-11-06 mitigation 2).
    let actual = common::fenced_output(
        common::diagnostic_env::clean_command(ap_run_eval())
            .arg(&tmp)
            .env("ANTIPTYHONY_PATH", fixture),
    );
    std::fs::remove_file(&tmp).ok();

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch:\n-- expected stdout --\n{expected_out}\n-- actual stdout --\n{actual_out}\n-- actual stderr --\n{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(expected_out, actual_out, "stdout mismatch");
}

/// Unique per-process fixture root (tests run in parallel).
fn fixture_root(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ap_import_fixtures_{}_{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir fixture root");
    dir
}

#[test]
fn package_import_and_relative() {
    common::interpreter_gate();
    let root = fixture_root("pkg");
    std::fs::create_dir_all(root.join("pkg")).expect("import_differential.rs:101");
    std::fs::write(
        root.join("pkg/__init__.py"),
        "VALUE = 42\nfrom .mod import helper\n",
    )
    .expect("import_differential.rs:102");
    std::fs::write(
        root.join("pkg/mod.py"),
        "def helper():\n    return \"helped\"\n",
    )
    .expect("import_differential.rs:107");
    std::fs::write(
        root.join("pkg/sub.py"),
        "from .mod import helper\nX = helper()\n",
    )
    .expect("import_differential.rs:112");
    assert_differential_with_path(
        r#"
import pkg
print(pkg.VALUE, pkg.helper())
from pkg import mod
print(mod.helper())
import pkg.mod
print(pkg.mod.helper())
from pkg.sub import X
print(X)
"#,
        &root,
    );
}

#[test]
fn circular_imports_partial_visibility() {
    common::interpreter_gate();
    let root = fixture_root("circ");
    std::fs::write(root.join("a.py"), "import b\nX = b.Y + 1\n")
        .expect("import_differential.rs:136");
    std::fs::write(root.join("b.py"), "import a\nY = 10\n").expect("import_differential.rs:137");
    assert_differential_with_path(
        r#"
import a
print(a.X, a.b.Y)
import sys
print(sys.modules["a"] is a, sys.modules["b"] is b)
"#,
        &root,
    );
}

#[test]
fn import_error_texts_byte_exact() {
    common::interpreter_gate();
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let root = fixture_root("err");
    std::fs::create_dir_all(root.join("pkg")).expect("import_differential.rs:157");
    std::fs::write(root.join("pkg/__init__.py"), "").expect("import_differential.rs:158");
    // Missing module (both plain and dotted), missing name, relative without
    // parent. stderr last-line texts must match CPython byte-exactly.
    for case in [
        "import nonexistent_zzz",
        "import nonexistent_zzz.sub",
        "from pkg import missing_name",
        "from . import x",
        "from .mod import y",
    ] {
        let tmp = std::env::temp_dir().join(format!(
            "ap_import_err_{}_{}",
            std::process::id(),
            case.replace([' ', '.'], "_")
        ));
        std::fs::write(&tmp, case).expect("import_differential.rs:173");
        let expected = common::diagnostic_env::clean_command(py)
            .arg(&tmp)
            .env("PYTHONPATH", &root)
            .output()
            .expect("spawn python3.14");
        // Interpreter side runs under the OOM fence (2026-11-06 mitigation 2).
        let actual = common::fenced_output(
            common::diagnostic_env::clean_command(ap_run_eval())
                .arg(&tmp)
                .env("ANTIPTYHONY_PATH", &root),
        );
        std::fs::remove_file(&tmp).ok();
        let norm = |m: &str| -> String {
            // gh #554: the relative-import message is ORACLE-PLATFORM shaped
            // on the SAME CPython 3.14.7: darwin (homebrew) says "attempted
            // relative import with no known parent package"; the ubuntu
            // setup-python build says "cannot import name 'x' from
            // '__main__' (path)". The row's contract is "both raise
            // ImportError on this statement", so the family token is pinned
            // and the platform wording masked.
            if m.contains("attempted relative import with no known parent package")
                || (m.contains("cannot import name") && m.contains("from '__main__'"))
            {
                return "<REL_IMPORT_IMPORTERROR>".to_string();
            }
            m.to_string()
        };
        let exp_last = norm(
            &String::from_utf8_lossy(&expected.stderr)
                .lines()
                .last()
                .unwrap_or("")
                .to_string(),
        );
        let act_last = norm(
            &String::from_utf8_lossy(&actual.stderr)
                .lines()
                .last()
                .unwrap_or("")
                .to_string(),
        );
        if case.starts_with("from .") {
            // gh #554/#566: for RELATIVE imports the two 3.14.7 builds split
            // at the CATEGORY level, not just the wording - the ubuntu
            // setup-python build treats __main__ as a package
            // ("cannot import name 'x' from '__main__'",
            //  "No module named '__main__.mod'", ModuleNotFoundError) while
            // darwin (and our engine) raise ImportError("attempted relative
            // import ..."). The row's honest contract is "both raise an
            // import-family error", so class parity is asserted and the
            // platform texts recorded in the issue (#566).
            let fam = |m: &str| {
                m.starts_with("ImportError")
                    || m.starts_with("ModuleNotFoundError")
                    || m == "<REL_IMPORT_IMPORTERROR>"
            };
            assert!(
                fam(&exp_last) && fam(&act_last),
                "relative-import row not in the import-error family for: {case} (exp {exp_last:?} act {act_last:?})"
            );
            continue;
        }
        assert_eq!(exp_last, act_last, "stderr last line mismatch for: {case}");
        assert_eq!(expected.status.code(), actual.status.code(), "{case}");
    }
}

#[test]
fn sys_modules_identity() {
    common::interpreter_gate();
    let root = fixture_root("ident");
    std::fs::write(root.join("onemod.py"), "Q = 1\n").expect("import_differential.rs:205");
    assert_differential_with_path(
        r#"
import onemod
import sys
print(onemod is sys.modules["onemod"])
import onemod as again
print(again is onemod)
"#,
        &root,
    );
}

#[test]
fn vendored_types_and_abc_import() {
    common::interpreter_gate();
    // The vendored tree (vendored_stdlib/) is on sys.path by bootstrap.
    // types.py + _py_abc + _collections_abc are the deepest chains that work
    // without metaclass __new__.
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let src = "import types\nimport _collections_abc\nprint('ok')\n";
    let tmp = std::env::temp_dir().join(format!("ap_vendored_{}", std::process::id()));
    std::fs::write(&tmp, src).expect("import_differential.rs:230");
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    // Interpreter side runs under the OOM fence (2026-11-06 mitigation 2).
    let actual =
        common::fenced_output(common::diagnostic_env::clean_command(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    // Our execution diverges at the ABC register(coroutine) interplay —
    // documented v0 gap (metaclass __new__). Assert we get PAST the imports
    // machinery itself (no ModuleNotFoundError for vendored files).
    let err = String::from_utf8_lossy(&actual.stderr);
    assert!(
        !err.contains("No module named"),
        "vendored file resolution broke: {err}"
    );
    let _ = expected; // reference output not byte-compared for this probe
}

#[test]
fn except_as_module_scope_rebinding() {
    common::interpreter_gate();
    // S2 leaf (plan 05, issue #20 chain): a module-scope `except X as e` must
    // bind the GLOBAL namespace — the implicit post-handler `del e` pops the
    // module dict, and a LATER module-level `e = ...` rebinding must be
    // visible. The pre-fix engine bound the handler name into the frame's
    // locals map; the unbind left an EMPTY locals slot which then shadowed
    // every later store_name (module assignments write globals) with
    // UnboundLocalError forever. Root cause of the stdlib a3_oserror
    // differential failure and the pydantic ImportError secondary surface.
    let root = fixture_root("exceptas");
    assert_differential_with_path(
        r#"
try:
    raise ValueError(1)
except ValueError as e:
    print("caught", e)

e = 42
print("rebound:", e)

try:
    os_does_not_exist
except NameError as err:
    pass

err = OSError(1, "Operation not permitted")
print(str(err))
print("DONE")
"#,
        &root,
    );
}

#[test]
fn script_dir_on_sys_path() {
    common::interpreter_gate();
    // A script imports a module sitting NEXT TO it (script_dir bootstrap).
    let root = fixture_root("scriptdir");
    std::fs::write(root.join("neighbor.py"), "N = 5\n").expect("import_differential.rs:254");
    let main = root.join("main_script.py");
    std::fs::write(&main, "import neighbor\nprint(neighbor.N)\n")
        .expect("import_differential.rs:256");
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let expected = common::diagnostic_env::clean_command(py)
        .arg(&main)
        .output()
        .expect("spawn python3.14");
    // Interpreter side runs under the OOM fence (2026-11-06 mitigation 2).
    let actual =
        common::fenced_output(common::diagnostic_env::clean_command(ap_run_eval()).arg(&main));
    assert_eq!(
        String::from_utf8_lossy(&expected.stdout),
        String::from_utf8_lossy(&actual.stdout)
    );
    assert_eq!(expected.status.code(), actual.status.code());
}
