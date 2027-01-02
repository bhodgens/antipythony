//! gh675_dt14_ospath_differential — RED-first regression pins for gh #675
//! rows 4+5 (the dt14 strptime traceback artifact pair + the os.path
//! caret-band faces behind the ledger's op01/op03/op05 pricing):
//!
//!   row 4a — the vendored datetime.strptime wrapper frame
//!     (`_pydatetime.py:2252`) is dropped from the traceback (engine-side tb
//!     stamp skip, interp.rs) so the frames start at `_strptime.py:815`
//!     exactly like CPython's C fast-path face.
//!   row 4b — `source_line_for` echoes the RAISE STATEMENT's continuation
//!     lines (lexical statement extent, interp.rs source_statement_lines):
//!     `raise ValueError("unconverted data remains: %s" %\n
//!      data_string[found.end():])` shows BOTH lines, oracle-dedented.
//!   row 5a — zero-arg `os.path.join()` raises
//!     `TypeError: join() missing 1 required positional argument: 'a'`
//!     (builtins_modules.rs call_posixpath join guard; the native face used
//!     to answer b''), and the caret band anchors the FAILING inner call
//!     (`p.join()` under `print(repr(...))`, tb_caret msg-fname anchor).
//!   row 5b — module-qualified AttributeError (`module 'posixpath' has no
//!     attribute 'getcwd'`) gets its caret band (tb_caret
//!     module_attr_error_name; the band used to be silently dropped).
//!
//! Byte-exact differential vs CPython 3.14 (gh668 suite pattern; stderr is
//! compared with the vendored/oracle lib paths normalized).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code,
/// and stderr identical up to the two lib-root path prefixes.
fn assert_differential_tb(src: &str) {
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
        "ap_gh675_dt14_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let lib_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendored_stdlib/")
        .canonicalize()
        .map(|p| format!("{}/", p.display()))
        .unwrap_or_else(|_| format!("{}/../../vendored_stdlib/", env!("CARGO_MANIFEST_DIR")));
    let norm = |s: String| {
        s.replace(&lib_root, "LIB/")
            .replace(
                "/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/lib/python3.14/",
                "LIB/",
            )
            .replace(tmp.to_string_lossy().as_ref(), "SCRIPT")
            .replace("<string>", "SCRIPT")
    };
    let eo = norm(String::from_utf8_lossy(&expected.stdout).into_owned());
    let ao = norm(String::from_utf8_lossy(&actual.stdout).into_owned());
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(eo, ao, "stdout mismatch for:\n{src}");
    let ee = norm(String::from_utf8_lossy(&expected.stderr).into_owned());
    let ae = norm(String::from_utf8_lossy(&actual.stderr).into_owned());
    assert_eq!(
        ee, ae,
        "stderr mismatch for:\n{src}\n-- expected --\n{ee}-- actual --\n{ae}"
    );
}

/// row 4a+4b: the full dt14 unconverted-data traceback — no wrapper frame,
/// both raise lines echoed, band anchors byte-exact.
#[test]
fn dt14_unconverted_traceback_byte_exact() {
    common::interpreter_gate();
    assert_differential_tb(
        "import datetime as dt\ndt.datetime.strptime('2023-Jan-05 12:00', '%Y-%b-%d')\n",
    );
}

/// row 4b on the OTHER two-line raise (bad directive, `from None` tail).
#[test]
fn dt14_bad_directive_two_line_echo() {
    common::interpreter_gate();
    assert_differential_tb("import datetime as dt\ndt.datetime.strptime('2023', '%Q-%b')\n");
}

/// Guard: single-line raises stay byte-exact (stray %, no match).
#[test]
fn dt14_single_line_raises() {
    common::interpreter_gate();
    assert_differential_tb("import datetime as dt\ndt.datetime.strptime('2023', '%')\n");
    assert_differential_tb("import datetime as dt\ndt.datetime.strptime('abc', '%Y')\n");
}

/// Guard: a successful strptime (value face) stays byte-exact.
#[test]
fn dt14_ok_parse_unchanged() {
    common::interpreter_gate();
    assert_differential_tb(
        "import datetime as dt\nprint(dt.datetime.strptime('2023-Jan-05', '%Y-%b-%d'))\n",
    );
}

/// row 4a: the tb carries NO _pydatetime.py frame — the deeper frame after
/// the user frame is `_strptime_datetime_datetime` at _strptime.py:815.
#[test]
fn dt14_no_wrapper_frame() {
    common::interpreter_gate();
    let src = "import datetime as dt\ndt.datetime.strptime('2023-Jan-05 12:00', '%Y-%b-%d')\n";
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let bin = common::antipythony_bin();
    let tmp = std::env::temp_dir().join(format!("ap_gh675_no_wrapper_{}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));
    let stderr = String::from_utf8_lossy(&actual.stderr).into_owned();
    assert!(
        !stderr.contains("_pydatetime.py"),
        "wrapper frame leaked into the tb:\n{stderr}"
    );
    assert!(
        stderr.contains("_strptime_datetime_datetime"),
        "delegate frame missing:\n{stderr}"
    );
}

/// row 5a: zero-arg join raises CPython's arity TypeError with the inner
/// call caret band under `p.join()` (not the outer print/repr call).
#[test]
fn row5a_join_zero_arg_typeerror() {
    common::interpreter_gate();
    assert_differential_tb("import os.path as p\nprint(repr(p.join()))\n");
}

/// row 5a adjacent: zero-arg split wording (whole-line call band + text).
#[test]
fn row5a_split_zero_arg_wording() {
    common::interpreter_gate();
    assert_differential_tb("import os.path as p\np.split()\n");
}

/// Guard: non-empty join/split faces unchanged (bytes + str mixed).
#[test]
fn row5a_join_split_ok_unchanged() {
    common::interpreter_gate();
    assert_differential_tb(
        "import os.path as p\nprint(p.join('a','b'), p.join('/a','b'), p.join('a','/b'), repr(p.join('a','','c')), repr(p.join(b'x', b'y')))\nprint(p.split('/a/b/c.txt'), p.splitext('a/b/c.tar.gz'))\n",
    );
}

/// row 5b: module-attr miss bands the dotted access.
#[test]
fn row5b_module_attr_caret_band() {
    common::interpreter_gate();
    assert_differential_tb("import posixpath as p\nx = p.getcwd + 1\n");
}

/// row 5b on the op03 shape (comparison RHS miss inside an == expression).
#[test]
fn row5b_abspath_getcwd_band() {
    common::interpreter_gate();
    assert_differential_tb("import os.path as p\nx = p.abspath('') == p.getcwd()\n");
}

/// Guard: OBJECT-attr misses keep their band (no over-broad extractor).
#[test]
fn row5b_object_attr_band_unchanged() {
    common::interpreter_gate();
    assert_differential_tb("class C:\n    pass\nc = C()\nc.nope + 1\n");
}

/// Guard: the plain-call band face (g()/top()) keeps its geometry.
#[test]
fn plain_call_band_guard() {
    common::interpreter_gate();
    assert_differential_tb("def g():\n    raise ValueError('boom')\ndef top():\n    g()\ntop()\n");
}
