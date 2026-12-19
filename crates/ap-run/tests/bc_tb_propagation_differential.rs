//! gh #451 (F1/F2) — bytecode-tier `exc.tb` propagation + traceback-render
//! differential pins vs the live CPython 3.14 oracle.
//!
//! Same subprocess-per-probe discipline as `traceback_lifecycle_differential`
//! (tests/README platform rule): each snippet runs through CPython 3.14 and
//! through the fresh `ap-run-probe` in THREE legs —
//!   * default (no APX_TIER — the tree-mode process default),
//!   * APX_TIER=tree,
//!   * APX_TIER=bytecode (the promoted/dispatched leg this issue is about),
//! and the ORACLE stderr frame tuples must match byte-exactly (basename-only
//! paths — AP vendors its own stdlib — caret-anchor lines stripped, per the
//! #441 out-of-scope note).
//!
//! Pinned defect classes (all RED pre-fix on the bytecode leg):
//!  (F1-a) catch-seam STALE LINE: bc `hop!`/`raise_or_propagate!` routed a
//!      raise into the handler WITHOUT syncing frame.last_line, so the
//!      catching-frame traceback entry recorded the def line (line 1) with
//!      the source-echo of the `def` stmt instead of the raise site.
//!      (probe: p_ctx shape)
//!  (F1-b) __traceback__ DEQUE TRUNCATION: classes.rs answered every
//!      exception __traceback__ read from the interpreter-wide tb_frames
//!      deque; bc exc_enter drains that deque back to the frame-entry base
//!      at catch time, so a mid-frame walk of a caught exception stopped
//!      after the head (tb is not None, tb_next is None, N=1).
//!      (probe: tb-walk count shape)
//!  (F1-c) stale park across a propagated handler raise: the bc frame-exit
//!      discarded the park but never restored the pre-try
//!      current_exception (the walker's exec_try does), so the
//!      frame-exit hook re-chained the new exception to the replaced
//!      in-flight EV. (probe: p_relay shape — fixed alongside by the
//!      same restoration; tree leg was already oracle-exact there.)
//!  (F2) fresh-cause header: `raise X from Y` with Y NEVER raised has
//!      Y.__traceback__ is None — CPython renders NO header for that
//!      section. The empty __ap_tb__ link fell through to the deque
//!      fabricating frames + a bogus header (both tiers). Engine-side
//!      fix (the read arms), NOT a vendored_stdlib/traceback.py edit:
//!      the module header gate at traceback.py:1543 is correct given
//!      tb=None. Proven by the f2 shapes passing with an UNTOUCHED
//!      vendored file.
//!  (F2-b) handler-body sys.exception(): the exc_info sibling arm used to
//!      fabricate a bare Exception-kind instance with no __ap_tb__, so a
//!      print_exc() inside the handler rendered the deque tail of the
//!      PREVIOUS caught exception into the final section.

mod common;

use std::path::Path;

/// Strip CPython 3.14 caret-anchor lines (`    ~~~^^`) — AP never emits
/// them, the #441 audit recorded them as cosmetic out-of-scope.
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

/// Normalize a stderr report for comparison: caret lines out, absolute
/// paths reduced to basenames (probe files live in the probe dir; vendor
/// frames differ by install root).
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
            l.to_string()
        })
        .collect()
}

/// Run the same source through the oracle and ALL THREE AP legs; assert
/// normalized stderr byte-equality everywhere and equal exit codes.
fn check_tb_case(name: &str, src: &str) {
    common::interpreter_gate();
    let py = common::reference_or_skip().expect("reference_or_skip");

    // Oracle leg (live spawn, platform rule). Named probe.py so the
    // frame-file basename matches the ap-run-probe side exactly.
    let dir = std::env::temp_dir().join(format!("gh451_tb_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("oracle probe dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("write oracle probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let oracle_err = normalize(&String::from_utf8_lossy(&out.stderr));
    let oracle_rc = out.status.code().unwrap_or(-1);
    let _ = std::fs::remove_dir_all(&dir);

    let legs: [(&str, &[(&str, &str)]); 3] = [
        ("default", &[]),
        ("tree", &[("APX_TIER", "tree")]),
        ("bytecode", &[("APX_TIER", "bytecode")]),
    ];
    for (leg, env) in legs {
        let (_o, err, rc) = common::run_aprun_eval_with_env(src, env);
        let ours = normalize(&String::from_utf8_lossy(&err));
        assert_eq!(
            oracle_rc, rc,
            "{name} [{leg}]: exit code mismatch (oracle {oracle_rc} vs ours {rc})"
        );
        assert_eq!(
            oracle_err,
            ours,
            "{name} [{leg}]: traceback stderr mismatch\n--- oracle ---\n{}\n--- ours ---\n{}",
            oracle_err.join("\n"),
            ours.join("\n")
        );
    }
}

// ---------------------------------------------------------------- F1-a/F1-b

/// Raise through a frame, CAUGHT mid-stack (same-frame handler) then
/// re-raised NEW class: the catching-frame entry must carry the RAISE line
/// with the raising source echo, in both tiers (bc catch-seam sync fix).
#[test]
fn bc_catch_seam_records_raise_line() {
    check_tb_case(
        "catch-seam",
        r#"
def g():
    try:
        zzz
    except NameError:
        raise RuntimeError("outer")
g()
"#,
    );
}

/// Chained `raise from` through nested calls: per-section frames exact,
/// both tiers (the tree tier already rendered byte-exact after #441; this
/// pins bc parity on the SAME driver).
#[test]
fn bc_chained_cause_sections() {
    check_tb_case(
        "chain",
        r#"
def inner():
    raise ValueError("boom")

def middle():
    inner()

def outer():
    try:
        middle()
    except ValueError as e:
        raise RuntimeError("wrapped") from e

outer()
"#,
    );
}

/// Plain deep unwind: frame-exit appends (qualname, line, file) per
/// frame in both tiers (regression guard — the shape worked before;
/// pinning so the new syncs cannot double-count).
#[test]
fn bc_plain_unwind_frames() {
    check_tb_case(
        "plain",
        r#"
def a():
    x = 1
    raise KeyError("k")

def b():
    a()

b()
"#,
    );
}

// --------------------------------------------------------------------- F1-b

/// Per-exception __traceback__ walk inside the handler: the FULL chain
/// (frame count + every lineno) must agree with the oracle in BOTH tiers.
/// Pre-fix bc answered the truncated global deque: N=1, tb_next None.
#[test]
fn bc_traceback_attr_walk_full_chain() {
    check_tb_case(
        "tbwalk",
        r#"
def u():
    try:
        v()
    except ValueError as e:
        tb = e.__traceback__
        n = 0
        while tb is not None:
            print("frame line", tb.tb_lineno)
            tb = tb.tb_next
            n += 1
        print("count", n)
def v():
    raise ValueError("deep")
u()
print("done")
"#,
    );
}

// --------------------------------------------------------------------- F1-c

/// Handler-body NEW raise propagating out of the frame (bare re-raise
/// through an outer handler): the chain renders each link's OWN frames;
/// no self-context re-attachment from the stale park (bc restore fix).
#[test]
fn bc_handler_raise_propagates_clean_chain() {
    check_tb_case(
        "relay",
        r#"
def relay():
    try:
        inner()
    except ValueError:
        raise RuntimeError("wrapped")
def inner():
    raise ValueError("v")
relay()
"#,
    );
}

// ----------------------------------------------------------------------- F2

/// FRESH `raise X from Y` link (Y constructed, never raised): Y carries
/// NO traceback — CPython omits the "Traceback (most recent call last)"
/// header for that section (footer only). Engine-side: the __traceback__
/// read arms must answer None for a present-but-empty __ap_tb__ link
/// instead of fabricating the deque.
#[test]
fn fresh_cause_omits_header() {
    check_tb_case(
        "fresh-cause",
        r#"
try:
    raise RuntimeError("wrap") from ValueError("y")
except RuntimeError:
    pass
raise RuntimeError("wrap2") from ValueError("z")
"#,
    );
}

/// Same fresh-cause shape through traceback.print_exc(): the module
/// renderer (vendored traceback.py, UNTOUCHED) must emit no header for
/// the tb-less link — the divergence was engine-side, proven by all
/// three legs matching the oracle with the frozen vendored file.
#[test]
fn print_exc_fresh_cause_header() {
    check_tb_case(
        "printexc-fresh",
        r#"
import traceback
def f():
    try:
        raise RuntimeError("wrap") from ValueError("y")
    except RuntimeError:
        traceback.print_exc()
f()
"#,
    );
}

/// print_exc inside a handler body (sys.exception() route): the FINAL
/// section must list only the NEW exception's raise frames — the
/// previously-caught exception's frames must NOT leak into it (the
/// exc_info/exception() arms now record the in-flight EV's own tb).
#[test]
fn print_exc_handler_body_no_stale_frames() {
    check_tb_case(
        "printexc-body",
        r#"
import traceback
def m():
    try:
        raise ZeroDivisionError("div")
    except ZeroDivisionError:
        try:
            raise RuntimeError("wrapped")
        except RuntimeError:
            traceback.print_exc()
m()
"#,
    );
}

// ---------------------------------------------------------------- gh #489

/// gh #489: `__suppress_context__` is a BOOL whose unchained default is
/// False — the #451 arm answered None. Compare STDOUT (the dunder reads)
/// across the oracle and all three AP legs, plus the print_exc chain
/// shape on stderr that the flag gates.
fn check_suppress_case(name: &str, src: &str) {
    common::interpreter_gate();
    let py = common::reference_or_skip().expect("reference_or_skip");
    let dir = std::env::temp_dir().join(format!("gh489_tb_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("oracle probe dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("write oracle probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let oracle_out = String::from_utf8_lossy(&out.stdout).into_owned();
    let oracle_err = normalize(&String::from_utf8_lossy(&out.stderr));
    let oracle_rc = out.status.code().unwrap_or(-1);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(oracle_rc == 0, "{name}: oracle rc {oracle_rc}");

    let legs: [(&str, &[(&str, &str)]); 3] = [
        ("default", &[]),
        ("tree", &[("APX_TIER", "tree")]),
        ("bytecode", &[("APX_TIER", "bytecode")]),
    ];
    for (leg, env) in legs {
        let (o, err, rc) = common::run_aprun_eval_with_env(src, env);
        let ours_out = String::from_utf8_lossy(&o).into_owned();
        let ours_err = normalize(&String::from_utf8_lossy(&err));
        assert_eq!(oracle_rc, rc, "{name} [{leg}]: exit code mismatch");
        assert_eq!(
            oracle_out, ours_out,
            "{name} [{leg}]: stdout mismatch\n--- oracle ---\n{oracle_out}\n--- ours ---\n{ours_out}"
        );
        assert_eq!(
            oracle_err,
            ours_err,
            "{name} [{leg}]: stderr mismatch\n--- oracle ---\n{}\n--- ours ---\n{}",
            oracle_err.join("\n"),
            ours_err.join("\n")
        );
    }
}

/// Default face: an unchained exception (fresh instance, bare raise caught,
/// and sys.exception() inside a handler) answers False, NOT None. The
/// `is False` row is the type-face the old arm broke (truthiness-only
/// consumers masked it).
#[test]
fn suppress_context_default_is_false() {
    check_suppress_case(
        "default-false",
        r#"
import sys
e = ValueError('x')
print('bare:', e.__suppress_context__, e.__suppress_context__ is False)
try:
    1 / 0
except ZeroDivisionError as ex:
    print('caught:', ex.__suppress_context__, ex.__suppress_context__ is False)
    print('exc_info:', sys.exc_info()[1].__suppress_context__)
print('cause-none:', e.__cause__ is None, 'context-none:', e.__context__ is None)
"#,
    );
}

/// Parity rows for the flag's live transitions: implicit chaining leaves
/// it False (context set, section renders), `raise X from None` sets True
/// (context hidden from the render), `raise X from Y` sets True with a
/// cause. None of these ride the default arm, but they pin the read arms
/// against a stored value alongside the new default.
#[test]
fn suppress_context_transitions() {
    check_suppress_case(
        "transitions",
        r#"
try:
    try:
        1 / 0
    except ZeroDivisionError:
        raise ValueError('v') from None
except ValueError as e:
    print('from-none:', e.__suppress_context__, e.__cause__ is None,
          e.__context__ is not None)
try:
    try:
        1 / 0
    except ZeroDivisionError:
        raise ValueError('w')
except ValueError as e:
    print('implicit:', e.__suppress_context__, e.__context__ is not None)
try:
    raise KeyError('k') from IndexError('i')
except KeyError as e:
    print('from-exc:', e.__suppress_context__, type(e.__cause__).__name__)
"#,
    );
}
