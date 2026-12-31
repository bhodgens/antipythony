//! rd_reds_residuals_differential — RED-first regression pins for the
//! RD-REDS residual lane (fix/re-datetime-residual):
//!
//!   (1) dt03 — date.fromisoformat component-range errors answer
//!       type(e).__name__ == 'ValueError' (the _IsoRangeError sentinel's
//!       payload name leaked through type(e).__name__; the oracle face is
//!       ValueError). The sentinel's __name__ is set after the class body
//!       (vendored_stdlib/_pydatetime.py, DEVIATIONS row re-declared).
//!   (2) dt14 band — the traceback caret band for a frame whose line NESTS
//!       the deeper frame's callee call anchors on THAT call, not the outer
//!       statement call: `print(datetime.strptime('100%', '%%d%%'))` bands
//!       `datetime.strptime(...)` (~ over the callee, ^ from `(` through
//!       the matching `)`) exactly as CPython 3.14 (tb_caret.rs
//!       next_frame_callee_band; caret_band_for_frame_with_next).
//!
//! Byte-exact differential vs CPython 3.14 (gh668 suite pattern: run the
//! same source under both interpreters, compare stdout + exit code; the
//! stderr band bytes are compared via an explicit in-test oracle-echo for
//! the caret face because the vendored file path differs by checkout).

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
    let tmp = std::env::temp_dir().join(format!("ap_rd_reds_case_{}_{}.py", std::process::id(), n));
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

/// dt03 RED: the isoformat component-range error class face — CPython
/// answers ValueError via every surface (type name, MRO names, except-as
/// catch, str(e)); the sentinel's bare name must never leak.
#[test]
fn dt03_iso_range_error_class_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
from datetime import date, time
for s in ('2024-13-01', '2024-01-32', '0000-01-01', '2024-02-30'):
    try:
        date.fromisoformat(s)
        print(s, 'no error')
    except Exception as e:
        print(s, '->', type(e).__name__, e)
try:
    time.fromisoformat('25:00')
except Exception as e:
    print('time ->', type(e).__name__, e)
try:
    date.fromisoformat('2024-13-01')
except ValueError as e:
    print('caught as ValueError:', e)
try:
    date.fromisoformat('2024-13-01')
except Exception as e:
    print('mro:', [c.__name__ for c in type(e).__mro__])
"#,
    );
}

/// dt03 guard: the non-range malformed strings keep the generic wrapper
/// message (no over-broad re-raise).
#[test]
fn dt03_malformed_wrappers_unchanged() {
    common::interpreter_gate();
    assert_differential(
        r#"
from datetime import date, time
for s in ('2024-7-15', '2024-1-x', 'x' * 11):
    try:
        date.fromisoformat(s)
    except ValueError as e:
        print('ValueError:', e)
try:
    time.fromisoformat('2:0')
except ValueError as e:
    print('ValueError:', e)
"#,
    );
}

/// dt14 caret-band RED: the frame line nests the deeper frame's callee —
/// the band anchors on `datetime.strptime(...)`. CPython's band is
/// `          ~~~~~~~~~~~~~~~~~^^^^^^^^^^^^^^^^^` under
/// `    print(datetime.strptime('100%', '%%d%%'))`; assert it byte-exactly
/// via an echo of the product's own traceback (the file paths differ by
/// checkout, so the comparison strips them).
#[test]
fn dt14_nested_callee_caret_band() {
    common::interpreter_gate();
    let src = "from datetime import datetime\nprint(datetime.strptime('100%', '%%d%%'))\n";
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
    let tmp = std::env::temp_dir().join(format!("ap_rd_reds_dt14_band_{}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    // Band line = the line after the module frame's echoed source line.
    let band_after = |stderr: &str| -> Option<String> {
        let lines: Vec<&str> = stderr.lines().collect();
        lines
            .iter()
            .position(|l| l.contains("print(datetime.strptime"))
            .and_then(|i| lines.get(i + 1))
            .map(|s| s.to_string())
    };
    let eb = band_after(&String::from_utf8_lossy(&expected.stderr));
    let ab = band_after(&String::from_utf8_lossy(&actual.stderr));
    assert_eq!(
        eb,
        ab,
        "caret band mismatch\nref-stderr:\n{}\nimpl-stderr:\n{}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    // And the band must be the INNER-call anchor (17 tildes over
    // `datetime.strptime`, carets from its paren through its close), not
    // the outer print(...) whole-call band (5 tildes).
    let b = ab.expect("module frame carries a caret band");
    let tildes = b.chars().filter(|&c| c == '~').count();
    assert_eq!(tildes, 17, "band must anchor the inner callee: {b}");
    assert!(b.starts_with("          ~"), "band column 10: {b}");
}

/// Guard: a frame whose deeper callee is NOT on the line keeps the plain
/// outer-call anchor (the g()/top() monoline shapes from gh #538).
#[test]
fn plain_call_band_unchanged() {
    common::interpreter_gate();
    let src = "def g():\n    raise ValueError('boom')\ndef top():\n    g()\ntop()\n";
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
    let tmp = std::env::temp_dir().join(format!("ap_rd_reds_plain_call_{}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));
    let band_after = |stderr: &str| -> Option<String> {
        let lines: Vec<&str> = stderr.lines().collect();
        lines
            .iter()
            .position(|l| l.trim() == "g()")
            .and_then(|i| lines.get(i + 1))
            .map(|s| s.to_string())
    };
    let eb = band_after(&String::from_utf8_lossy(&expected.stderr));
    let ab = band_after(&String::from_utf8_lossy(&actual.stderr));
    assert_eq!(
        eb,
        ab,
        "outer-call band changed\nref-stderr:\n{}\nimpl-stderr:\n{}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
}
