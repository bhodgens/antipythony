//! gh #451 (bc-tier band) — bytecode-tier tb propagation + chained-render
//! differential pins vs the live CPython 3.14 oracle.
//!
//! Same subprocess-per-probe discipline as `bc_tb_propagation_differential`
//! (tests/README platform rule): each snippet runs through CPython 3.14 and
//! through the fresh probe executor in THREE legs — default, APX_TIER=tree,
//! APX_TIER=bytecode — and the ORACLE stderr must match byte-exactly
//! (basename-only paths, caret-anchor lines stripped — see the #441
//! frame-band suite header for the framing rationale).
//!
//! Band residuals this suite pins (all RED pre-fix on the bytecode leg):
//!  (F3) bc catch-entry STAMP SHAPE: the catching frame's arrival entry
//!      rides the CATCH-time tb (try line for the catching frame, RAISE
//!      line for the raisee) — same as the tree tier (the F1-a catch-seam
//!      sync fix landed the sync; this pins the full byte shape incl. the
//!      `zzz` source echo).
//!  (F4) bc catch→re-raise RENDER: a same-frame catch + bare re-raise under
//!      the bytecode tier renders the caught chain ONCE — no bogus second
//!      "During handling" section, no duplicate frame (the #451 F1-b
//!      deque-truncation fix's render half; trunk bc showed the chain twice
//!      with a fabricated header).
//!  (F5) bc finally-raise replacement: the replaced exception's context
//!      section carries the catching frame at its call site + the raisee
//!      frame (the bc mirror of the #441 band B tree fix).
//!  (F6) bc __traceback__ walk through a SECOND catch: walking
//!      `e.__traceback__` inside a nested handler sees the arrival chain
//!      (frame count + linenos), never the live unwind tail (the F1-b
//!      instance-attr fix's depth guard).

mod common;

use std::path::Path;

/// Strip CPython 3.14 caret-anchor lines (`    ~~~^^`) — AP never emits
/// them (cosmetic out-of-scope, recorded at the #441 landing).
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

/// Normalize: carets out, absolute paths to basenames (vendored-stdlib
/// framing rule).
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

fn check_tb_case(name: &str, src: &str) {
    common::interpreter_gate();
    let py = common::reference_or_skip().expect("reference_or_skip");

    let dir = std::env::temp_dir().join(format!("gh451_band_{name}_{}", std::process::id()));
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

/// F3: same-frame catch-seam full byte shape (source echo `zzz` on the
/// catch stamp, re-raise section exact on the bc leg).
#[test]
fn bc_catch_seam_full_shape() {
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

/// F4: catch + bare re-raise under the bytecode tier — single chain, single
/// section set, each frame exactly once (trunk bc rendered the caught chain
/// under a fabricated second header).
#[test]
fn bc_catch_reraise_single_chain() {
    check_tb_case(
        "bc-rr",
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

/// F5: finally-raise replacement on the bc leg — context section carries
/// the catching frame's call site + the raisee frame (bc mirror of the
/// #441 band B).
#[test]
fn bc_finally_raise_context() {
    check_tb_case(
        "bc-fr2",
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

/// F6: the tb walk inside a NESTED handler sees the arrival chain on the
/// bc leg (frame count + linenos; the F1-b fix's depth guard — trunk bc
/// answered the live unwind tail and inflated the walk).
#[test]
fn bc_nested_tb_walk_arrival_chain() {
    check_tb_case(
        "bc-tbwalk",
        r#"
def lvl1():
    try:
        lvl2()
    except KeyError as e:
        tb = e.__traceback__
        names = []
        while tb is not None:
            names.append((tb.tb_frame.f_code.co_name, tb.tb_lineno))
            tb = tb.tb_next
        print("WALK:", names)
        raise
def lvl2():
    raise KeyError("deep")
lvl1()
"#,
    );
}

/// F4 guard: the handled path's deque truncation must not leak the caught
/// frames into a LATER uncaught traceback (probe_j mirror on the bc leg —
/// the #441 fix-3 inversion's bc arm).
#[test]
fn bc_caught_frames_die_with_exception() {
    check_tb_case(
        "bc-fc",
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
