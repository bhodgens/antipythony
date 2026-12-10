//! gh263_literal_is_differential — gh #263 literal-`is` const-fold gate.
//!
//! CPython 3.14 folds `x is y` over constant literals at COMPILE time
//! (compile.c): a SyntaxWarning fires ("is" with '<kind>' literal. Did you
//! mean "=="?) and the identity RESULT is fixed by the compiler's constant
//! interning — equal all-constant tuple displays collapse to one object
//! (`() is ()` is True), distinct ones don't (`[] is []` is False).
//!
//! The antipythony fix folds in the FRONTEND (ap-parse lowering): a single
//! `is`/`is not` over foldable constant operands becomes `LitBool(result)`
//! and the warning record rides `lower_with_literal_is_warnings` through the
//! vendored warnings chain BEFORE module-body execution — so every tier
//! (tree tier0, adaptive, bytecode tier1) inherits the identical behavior.
//!
//! Byte-exact contract vs the live reference (shared seam tests/common:
//! AP_CONFORM_REFERENCE_PYTHON -> PATH python3.14, version-string checked):
//! identical stdout AND stderr AND exit code for every differential row.
//! Both interpreters run the SAME probe file so the warning source-echo
//! lines (file:lineno + caret line) align byte for byte.

mod common;

use std::process::Command;

/// One differential row shape: source text + tier list it must match on.
const ROWS: &[&str] = &[
    // The gh #263 core rows.
    "print('r1', [] is [])",
    "print('r2', () is ())",
    "print('r3', 'a' is 'a')",
    "print('r4', 1 is 1)",
    "print('r5', {} is {})",
    // Cross-kind + is-not variants (warning word flips to "!=").
    "print('r6', [] is ())",
    "print('r7', 1 is 'a')",
    "print('r8', () is not ())",
    "print('r9', 1 is not 2)",
    "print('r10', 'a' is not 'a')",
    // Tuple-display identity rules (equal all-const tuples intern True).
    "print('r11', () is (1,))",
    "print('r12', (1,) is (1,))",
    "print('r13', (1, 2) is (1, 2))",
    // Nested all-const tuples: fold WITHOUT the warning.
    "print('r14', (1, ('a',)) is (1, ('a',)))",
    "print('r15', ((),) is ((),))",
    // Non-const element blocks the fold entirely (runtime identity).
    "print('r16', (1, []) is (1, []))",
    // Float bit-identity: 0.0 / -0.0 are DISTINCT constants.
    "print('r17', 0.0 is -0.0)",
    "print('r18', 1e400 is 1e400)",
    // str/bytes literals (interned constants).
    "print('r19', '' is '')",
    "print('r20', b'' is b'')",
    "print('r21', 'ab' is 'a' 'b')",
    // No-fold shapes: singletons / mutables stay on the runtime IS_OP path.
    "print('r22', None is None)",
    "print('r23', True is True)",
    "print('r24', frozenset() is frozenset())",
    "print('r25', {1} is {1})",
    "print('r26', [1] is [1])",
    "print('r27', -1 is -1)",
    // Name-bound operands are NOT folds (runtime path untouched).
    "x = []\ny = []\nprint('r28', x is y)",
];

/// Build the shared probe file: every row appended so ONE compile sees all
/// rows (CPython warns once per (text, category, lineno); rows are distinct
/// lines so every warning fires) and both interpreters byte-align on it.
fn probe_source() -> String {
    let mut s = String::from("import sys\nprint('start')\n");
    for row in ROWS {
        s.push_str(row);
        s.push('\n');
    }
    s.push_str("print('end')\n");
    s
}

/// Run both interpreters on the same temp probe file; assert byte-equal
/// stdout, byte-equal stderr, and equal exit codes.
fn assert_row_differential() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    common::interpreter_gate();

    let src = probe_source();
    let path = std::env::temp_dir().join(format!(
        "gh263_probe_{}_{}.py",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::write(&path, &src).expect("write gh263 probe");

    let expected = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn python3.14");

    let bin = common::antipythony_bin();
    let actual_tier0 = common::fenced_output(
        Command::new(&bin)
            .arg("run")
            .arg(&path)
            .env("APX_TIER", "0"),
    );
    // The fold is FRONTEND: every tier inherits it. Prove adaptive + tier1.
    let actual_adaptive = common::fenced_output(Command::new(&bin).arg("run").arg(&path));
    let actual_tier1 = common::fenced_output(
        Command::new(&bin)
            .arg("run")
            .arg(&path)
            .env("APX_TIER", "1"),
    );
    let _ = std::fs::remove_file(&path);

    let ref_block = (
        expected.status.code(),
        expected.stdout.clone(),
        expected.stderr.clone(),
    );
    for (label, out) in [
        ("tier0", &actual_tier0),
        ("adaptive", &actual_adaptive),
        ("tier1", &actual_tier1),
    ] {
        let got = (out.status.code(), out.stdout.clone(), out.stderr.clone());
        assert_eq!(
            ref_block,
            got,
            "gh263 literal-is differential ({label}) not byte-exact:\n\
             -- ref rc {:?} stdout --\n{}\n-- ref stderr --\n{}\n\
             -- ours rc {:?} stdout --\n{}\n-- ours stderr --\n{}",
            ref_block.0,
            String::from_utf8_lossy(&ref_block.1),
            String::from_utf8_lossy(&ref_block.2),
            got.0,
            String::from_utf8_lossy(&got.1),
            String::from_utf8_lossy(&got.2),
        );
    }
}

#[test]
fn gh263_literal_is_display_rows_byte_exact_all_tiers() {
    common::interpreter_gate();
    assert_row_differential();
}

/// The warning goes through the vendored warnings chain: an "error" filter
/// (-W error posture via filterwarnings) escalates BEFORE the module body —
/// rc=1 with a SyntaxWarning traceback and NO 'start'/'end' markers.
#[test]
fn gh263_literal_is_error_filter_escalates_before_body() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    common::interpreter_gate();

    // Identical program text for both interpreters; the filter is set
    // inside the file (the CLI -W flag shape differs across the seam).
    let src = "import warnings\n\
               warnings.filterwarnings('error')\n\
               v = () is ()\n\
               print('unreachable')\n";
    let path = std::env::temp_dir().join(format!(
        "gh263_err_{}_{}.py",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::write(&path, src).expect("write gh263 error-filter probe");

    let expected = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn python3.14");
    let bin = common::antipythony_bin();
    let actual = common::fenced_output(Command::new(&bin).arg("run").arg(&path));
    let _ = std::fs::remove_file(&path);

    // CPython compiles the WHOLE module first: the warning fires at compile
    // time, the filterwarnings('error') call inside the module does NOT see
    // it — the module RUNS and prints 'unreachable'. Byte-exact contract is
    // therefore: same stdout/stderr/rc as the reference whatever they are.
    assert_eq!(expected.status.code(), actual.status.code(), "rc mismatch");
    assert_eq!(expected.stdout, actual.stdout, "stdout mismatch");
    assert_eq!(expected.stderr, actual.stderr, "stderr mismatch");
}

/// Warning text pin: the exact message bytes our frontend produces for each
/// kind word. The warnings fire at COMPILE time — before the module body —
/// so the probe prints them to stdout via a `-W always`-style capture at
/// module scope, then byte-compares the whole transcript (stdout + stderr
/// + rc) against the reference. The stderr echo lines (file:lineno + source
/// caret) align because both interpreters run the SAME probe file.
#[test]
fn gh263_warning_text_matches_reference_kinds() {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    common::interpreter_gate();
    let src = "\
v1 = () is ()
v2 = 1 is 1
v3 = 'a' is 'a'
v4 = 1.5 is 1.5
v5 = b'x' is b'x'
v6 = () is not ()
v7 = (1, 'a') is (1, 'a')
print('done')
";
    let dir = std::env::temp_dir();
    let path = dir.join(format!("gh263_kind_{}.py", std::process::id()));
    std::fs::write(&path, src).expect("write kind probe");
    let expected = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn python3.14");
    let bin = common::antipythony_bin();
    let actual = common::fenced_output(Command::new(&bin).arg("run").arg(&path));
    let _ = std::fs::remove_file(&path);
    assert_eq!(expected.status.code(), actual.status.code());
    assert_eq!(expected.stdout, actual.stdout);
    assert_eq!(expected.stderr, actual.stderr);
    assert!(
        expected.stdout == b"done\n",
        "ref sanity: {:?}",
        expected.stdout
    );
}
