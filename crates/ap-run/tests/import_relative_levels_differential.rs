//! gh #447 (leaf sl-w7 / T4 wall W7) — `importlib.import_module` relative
//! resolution levels matrix, byte-exact differential vs the CPython 3.14
//! oracle (live-spawned per the platform rule in tests/README).
//!
//! Trunk bug: `builtins_modules.rs::call_importlib` computed the base with
//! `pkg_str.rsplit('.').take(level)` and joined ALL kept components — that
//! keeps the LAST `level` package components, while CPython
//! `_bootstrap._resolve_name` treats level 1 as "the package verbatim" and
//! drops (level - 1) TRAILING components. Direct evidence (t4-prepwalls.md):
//!   import_module('._streams', 'anyio.abc') -> tried `abc._streams`
//!   import_module('.._core',  'anyio.abc') -> tried `anyio.abc._core`
//!
//! GATE: levels 1-4 x package depths 1-3 x {leaf, bare-package} +
//! keyword-package form + missing-package TypeError text + beyond-top-level
//! ImportError text — stdout byte-exact vs `python3.14`.

use std::process::Command;

mod common;

fn ap_run_eval() -> std::path::PathBuf {
    common::ap_run_eval_bin()
}

/// Stage a three-deep package tree (every leaf + subpackage `__init__`
/// carries a VALUE marker) under a unique temp root.
fn stage_levels_fixture() -> std::path::PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "ap_imp_levels_{}_{}/",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let pk = root.join("pk");
    for dir in [pk.clone(), pk.join("a"), pk.join("a").join("b")] {
        std::fs::create_dir_all(&dir).expect("stage pkg dirs");
    }
    std::fs::write(pk.join("__init__.py"), "VALUE = 'pk'\n").expect("pk/__init__");
    std::fs::write(pk.join("a").join("__init__.py"), "VALUE = 'pk.a'\n").expect("pk/a/__init__");
    std::fs::write(
        pk.join("a").join("b").join("__init__.py"),
        "VALUE = 'pk.a.b'\n",
    )
    .expect("pk/a/b/__init__");
    std::fs::write(pk.join("leaf.py"), "VALUE = 'pk.leaf'\n").expect("pk/leaf");
    std::fs::write(pk.join("a").join("leaf.py"), "VALUE = 'pk.a.leaf'\n").expect("pk/a/leaf");
    std::fs::write(
        pk.join("a").join("b").join("leaf.py"),
        "VALUE = 'pk.a.b.leaf'\n",
    )
    .expect("pk/a/b/leaf");
    // Statement-form relative imports (gh #447 acceptance names `from ..`
    // / `from .` explicitly): depth-3 module exercising level 1-3 parents
    // plus a beyond-top-level level-4 row, compared byte-exact too.
    std::fs::write(
        pk.join("a").join("b").join("stmt3.py"),
        concat!(
            "from .. import b as b_mod\n",
            "from . import leaf as l1\n",
            "from ... import pk as pk_mod\n",
            "print('stmt', b_mod.__name__, l1.VALUE, pk_mod.__name__)\n",
            "try:\n",
            "    from .... import beyond\n",
            "except ImportError as e:\n",
            "    print('beyond ->', type(e).__name__ + ': ' + str(e))\n",
        ),
    )
    .expect("pk/a/b/stmt3");
    root
}

const PROBE: &str = r#"
from importlib import import_module
for pkg in ['pk', 'pk.a', 'pk.a.b']:
    for lvl in range(1, 5):
        for tail in ['leaf', '']:
            name = '.' * lvl + tail
            try:
                m = import_module(name, pkg)
                print(lvl, pkg, repr(tail), '->', m.__name__, m.VALUE)
            except Exception as e:
                print(lvl, pkg, repr(tail), '->', type(e).__name__ + ': ' + str(e))
try:
    print('kw ->', import_module('.leaf', package='pk.a').__name__)
except Exception as e:
    print('kw ->', type(e).__name__ + ': ' + str(e))
try:
    import_module('.leaf')
except Exception as e:
    print('nopkg ->', type(e).__name__ + ': ' + str(e))
"#;

#[test]
fn import_module_relative_levels_matrix() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let root = stage_levels_fixture();
    let probe = root.join("probe.py");
    std::fs::write(&probe, PROBE).expect("write probe");
    // gh #447 statement-form cells: `import pk.a.b.stmt3` runs `from .` /
    // `from ..` / `from ...` inside the depth-3 module plus a level-4
    // beyond-top-level row — captured as a second differential cell.
    let stmt_probe = root.join("stmt_probe.py");
    std::fs::write(&stmt_probe, "import pk.a.b.stmt3\n").expect("write stmt probe");

    let expected = common::diagnostic_env::clean_command(py)
        .arg(&probe)
        .env("PYTHONPATH", &root)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(
        common::diagnostic_env::clean_command(ap_run_eval())
            .arg(&probe)
            .env("ANTIPTYHONY_PATH", &root),
    );
    let stmt_expected = common::diagnostic_env::clean_command(py)
        .arg(&stmt_probe)
        .env("PYTHONPATH", &root)
        .output()
        .expect("spawn python3.14 (stmt)");
    let stmt_actual = common::fenced_output(
        common::diagnostic_env::clean_command(ap_run_eval())
            .arg(&stmt_probe)
            .env("ANTIPTYHONY_PATH", &root),
    );

    let exp_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let act_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch:\n-- expected stdout --\n{exp_out}\n-- actual stdout --\n{act_out}\n-- actual stderr --\n{}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(exp_out, act_out, "levels-matrix stdout mismatch");
    let stmt_exp_out = String::from_utf8_lossy(&stmt_expected.stdout).to_string();
    let stmt_act_out = String::from_utf8_lossy(&stmt_actual.stdout).to_string();
    assert_eq!(
        stmt_expected.status.code(),
        stmt_actual.status.code(),
        "stmt-form exit code mismatch:\n-- expected stdout --\n{stmt_exp_out}\n-- actual stdout --\n{stmt_act_out}\n-- actual stderr --\n{}",
        String::from_utf8_lossy(&stmt_actual.stderr)
    );
    assert_eq!(
        stmt_exp_out, stmt_act_out,
        "stmt-form (from ./.. /...) stdout mismatch"
    );
    std::fs::remove_dir_all(&root).ok();
}
