//! gh #441 (frame band) — traceback FRAME-ATTRIBUTION differential pins vs
//! the live CPython 3.14 oracle (subprocess-per-probe, tests/README platform
//! rule; basename-tuple frame comparison — AP vendors its own stdlib so only
//! the frame FILE BASENAME is comparable, never the absolute path; caret
//! anchor lines (`~~~^^`) stripped — AP never emits them, the #441 landing
//! recorded them as cosmetic out-of-scope).
//!
//! The frame-band residuals this suite pins (all RED pre-fix on the named
//! legs, byte-exact post-fix):
//!  (A) bare re-raise SAME-FRAME dedupe: `except E: raise` inside the frame
//!      that raised-and-caught — the tb shows this frame's entry ONCE (the
//!      catch stamp), never a second entry at the re-raise line (probes
//!      rr5/rr8: trunk duplicated the lvl1/relay frame ×2; the bc leg showed
//!      the whole caught chain under a bogus "During handling" section).
//!  (B) finally-raise replacement context: `try: raise E1 finally: raise E2`
//!      — E2's "During handling" section renders the REPLACED exception's
//!      full arrival chain (probe fr/fr2: trunk showed the section with NO
//!      header or a stale pre-finally line on the bc leg).
//!  (C) for-loop unwind attribution: an exception propagating out of a `for`
//!      body stamps the loop HEADER line for the enclosing frame (`for x in
//!      gen():`), never the last body line (`pass`) — tree AND bc legs.
//!  (D) bc propagate-out attribution: a frame that handled an inner catch
//!      then propagates an outer raise stamps its UNWIND-SITE line (`b()`),
//!      not the handled-body tail (`pass`) — the bc mirror of exec_try's
//!      unwind-line restore (probe fc).
//!
//! Out of scope (recorded, NOT pinned): CPython 3.14 caret anchors.

mod common;

use std::path::Path;

/// Strip CPython 3.14 caret-anchor lines (`    ~~~^^`) — AP never emits
/// them, the #441 landing recorded them as cosmetic out-of-scope.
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
/// paths reduced to basenames (AP vendors its own stdlib; only the frame
/// FILE BASENAME is comparable — the #441 landing's framing rule).
fn normalize(stderr: &str) -> Vec<String> {
    strip_carets(stderr)
        .lines()
        .map(|l| {
            if let Some(pos) = l.find("File \"") {
                let rest = &l[pos + 6..];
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
    // frame-file basename matches the AP side exactly.
    let dir = std::env::temp_dir().join(format!("gh441_band_{name}_{}", std::process::id()));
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

// ------------------------------------------------ (A) bare re-raise dedupe

/// Same-frame raise-and-catch then bare re-raise: the frame appears ONCE.
/// Trunk duplicated the relay/lvl1 frame (catch stamp + re-raise unwind
/// stamp); the bc leg showed the whole caught chain under a bogus second
/// section (gh #441 band A).
#[test]
fn same_frame_bare_reraise_single_entry() {
    check_tb_case(
        "rr5",
        r#"
def inner():
    raise ValueError("v")
def relay():
    try:
        inner()
    except ValueError:
        raise
relay()
"#,
    );
}

/// Same-frame raise-and-catch with body statements AFTER the try, then a
/// bare re-raise: the re-raise line differs from the catch stamp — still
/// ONE entry (the catch-time stamp wins; gh #441 band A rr8 shape).
#[test]
fn same_frame_reraise_after_body_statements() {
    check_tb_case(
        "rr8",
        r#"
def inner():
    raise ValueError("v")
def relay():
    ok = False
    try:
        inner()
    except ValueError:
        ok = True
        raise
    assert ok
relay()
"#,
    );
}

/// Recursive catch-rethrow ladder: the re-raising frames stack ONCE PER
/// LADDER LEVEL (rec_catch_reraise oracle: TWO f@5 entries for f(2) — one
/// per recursion level's re-raise, plus the raisee's f@3), each at the
/// `f(n - 1)` call line. Trunk's per-level dedupe collapsed the stack.
/// (gh #441 band A: the same-frame dedupe must be per-FRAME-INSTANCE,
/// never per-qualname.)
#[test]
fn recursive_catch_reraise_ladder() {
    check_tb_case(
        "rec",
        r#"
def f(n):
    if n == 0:
        raise ValueError("deep")
    try:
        f(n - 1)
    except ValueError:
        raise
f(2)
"#,
    );
}

/// The pre-fix regression guard for the caught-chain render (gh #441 fix 1):
/// a plain uncaught raise stays a single section. Pinned on the band so the
/// dedupe arms cannot regress it.
#[test]
fn plain_raise_single_section() {
    check_tb_case(
        "plain",
        r#"
def a():
    raise KeyError("k")
def b():
    a()
b()
"#,
    );
}

// --------------------------------------- (B) finally-raise context section

/// finally-raise REPLACING the in-flight exception: the "During handling"
/// section renders the replaced exception's arrival chain with its header,
/// and the final section shows the finally-raise line (probe fr: trunk
/// dropped the section header + frames entirely on the tree leg).
#[test]
fn finally_raise_replacement_context() {
    check_tb_case(
        "fr",
        r#"
try:
    raise ValueError("v1")
finally:
    raise RuntimeError("v2")
"#,
    );
}

/// Same shape inside a def with a cross-frame raise in the body: the
/// context section carries BOTH the catching frame (at its call site) and
/// the raisee frame (probe fr2).
#[test]
fn finally_raise_cross_frame_context() {
    check_tb_case(
        "fr2",
        r#"
def d():
    raise ValueError("v1")
def f():
    try:
        d()
    finally:
        raise RuntimeError("v2")
f()
"#,
    );
}

/// finally-raise with `from None` on the replacing raise: the context
/// section is SUPPRESSED (the oracle renders a single section; gh #441
/// band B guard — the replacement must not resurrect the context).
#[test]
fn finally_raise_from_none_suppresses() {
    check_tb_case(
        "fr-none",
        r#"
def d():
    raise ValueError("v1")
def f():
    try:
        d()
    finally:
        raise RuntimeError("v2") from None
f()
"#,
    );
}

/// Handler-body raise (implicit chain, no finally): the "During handling"
/// section carries the ORIGINAL exception's frames (the gh #441 fix-1
/// regression guard, re-pinned on the band for the bc dedupe arms).
#[test]
fn handler_raise_implicit_chain() {
    check_tb_case(
        "relay",
        r#"
def inner():
    raise ValueError("v")
def relay():
    try:
        inner()
    except ValueError:
        raise RuntimeError("wrapped")
relay()
"#,
    );
}

// -------------------------------------------------- (C) for-loop unwind

/// A generator dying mid-iteration: the consumer frame's entry rides the
/// `for` HEADER line (`for x in gen():`), never the loop body's last line
/// (`pass`) — tree leg (gh #441 band C; trunk showed `pass`).
#[test]
fn for_loop_unwind_header_line_tree() {
    check_tb_case(
        "gen",
        r#"
def gen():
    yield 1
    raise TypeError("gen died")
def consumer():
    for x in gen():
        pass
consumer()
"#,
    );
}

// ------------------------------------- (D) bc propagate-out attribution

/// A frame that HANDLED an inner catch (try/finally with a caught KeyError
/// in the finally) then propagates an outer raise: the frame's tb entry
/// shows the UNWIND-SITE line (`b()`), not the handled-body tail (`pass`)
/// — the bc mirror of the tree tier's exec_try unwind-line restore (gh
/// #441 band D; trunk bc showed `pass`).
#[test]
fn bc_handled_inner_catch_unwind_site_line() {
    check_tb_case(
        "fc",
        r#"
def a():
    try:
        b()
    finally:
        try:
            c()
        except KeyError:
            pass
def b():
    d()
def d():
    raise RuntimeError("E1")
def c():
    raise KeyError("k")
a()
"#,
    );
}

/// The tree leg of the SAME shape (the tree tier already restored the
/// unwind line via exec_try — pinned so the bc fix cannot desync the
/// tiers).
#[test]
fn tree_handled_inner_catch_unwind_site_line() {
    check_tb_case(
        "fc-tree",
        r#"
def a():
    try:
        b()
    finally:
        try:
            c()
        except KeyError:
            pass
def b():
    d()
def d():
    raise RuntimeError("E1")
def c():
    raise KeyError("k")
a()
"#,
    );
}
