//! gh #432 — the adaptive (tier-1) route must propagate an IMPLICIT
//! helper error (subscript/attr/div/name failures — a parked
//! `PyException` with NO instance Value) out of a `try`/`finally` whose
//! finally body does NOT re-raise, byte-exact vs CPython 3.14 on every
//! route.
//!
//! Root cause (two edges, both adaptive-only; tree/bytecode were exact):
//!
//! 1. `apjit_raise_with_context` (the gh #428 finally-raise converter)
//!    took the pending helper-failure record, chained it, and CLEARED
//!    it — then returned `raw` as the raised value. On the
//!    finally-COMPLETES edge the terminator raise carries the dispatch's
//!    staged slot, which is None for a helper-parked record (a
//!    PyException has no Value form in codegen). raw=None + cleared
//!    pending = the boundary's fail-closed Malformed SystemError
//!    ("JIT helper failed without parking an exception") replacing the
//!    real IndexError/KeyError/... — the issue body's uncaught
//!    wrong-exception-type shape. Fix: raw None + a converted in-flight
//!    record = CPython's implicit RERAISE — the in-flight exception IS
//!    the exception that leaves the body.
//!
//! 2. `tierup::call_fast` collapsed the twin continuation's Raised
//!    outcome (status-2 hand-off ran the h_raise terminator; ret carries
//!    the raised instance, pending empty) into plain `Ok(())`, so
//!    jit_call_body's Completed arm returned the INSTANCE as the
//!    function's VALUE once the tier-1 install had landed (`out += f(k)`
//!    → `int += IndexError`; `r = f(5)` bound the instance). Fix:
//!    `call_fast_outcome` preserves Completed vs Raised and jit_call_body
//!    converts ret through the exception-instance surface.
//!
//! Shapes pinned (all byte-exact per route): the issue's finally-raise
//! chained-context form (regression guard), finally-completes propagation
//! (fresh + post-tier-1-install warm), every implicit-error class
//! (IndexError/KeyError/AttributeError/ZeroDivisionError/NameError),
//! finally-side helper failure, two-frame propagation, and the
//! value-vs-raise discrimination after install.
//!
//! Runs the shipped `antipythony` release binary (AP_GH428_BIN-style
//! override via AP_GH432_BIN) — the whole pipeline (tier dispatch, JIT
//! compile, fast-path hand-off, boundary conversion) is under test.
//! Skipped (not failed) when the binary is absent.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::path::PathBuf;
use std::process::Command;

fn bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AP_GH432_BIN") {
        let pb = PathBuf::from(p);
        return pb.exists().then_some(pb);
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let mut candidates = vec![];
    if let Ok(d) = std::env::var("CARGO_TARGET_DIR") {
        candidates.push(PathBuf::from(&d).join("release").join("antipythony"));
    } else {
        let cfg = root.join(".cargo").join("config.toml");
        if let Ok(text) = std::fs::read_to_string(&cfg) {
            for line in text.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("target-dir") {
                    if let Some(v) = rest.trim_start().strip_prefix('=') {
                        let v = v.trim().trim_matches('"').trim_matches('\'');
                        candidates.push(PathBuf::from(v).join("release").join("antipythony"));
                    }
                }
            }
        }
    }
    candidates.push(root.join("target").join("release").join("antipythony"));
    candidates.into_iter().find(|p| p.exists())
}

fn reference(work: &std::path::Path, script: &str) -> String {
    let out = Command::new("python3.14")
        .arg(work.join(script))
        .output()
        .or_else(|_| {
            Command::new("/opt/homebrew/bin/python3.14")
                .arg(work.join(script))
                .output()
        })
        .expect("spawn reference python3.14");
    assert!(
        out.status.success(),
        "reference run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("reference stdout utf8")
}

fn ours(bin: &std::path::Path, work: &std::path::Path, script: &str, tier: &str) -> String {
    let out = Command::new(bin)
        .arg("run")
        .arg(work.join(script))
        .env("APX_TIER", tier)
        .output()
        .expect("spawn antipythony");
    assert!(
        out.status.success(),
        "antipythony run failed (tier {tier}): {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("stdout utf8")
}

const ROUTES: &[&str] = &["tree", "bytecode", "adaptive"];

/// One differential shape: byte-exact stdout vs CPython 3.14 on every route.
fn check_shape(work: &std::path::Path, name: &str, src: &str) {
    let Some(bin) = bin() else {
        eprintln!("gh432: no antipythony binary found; SKIP");
        return;
    };
    let script = format!("{name}.py");
    std::fs::write(work.join(&script), src).expect("write script");
    let want = reference(work, &script);
    assert!(!want.is_empty(), "{name}: reference printed nothing");
    for route in ROUTES {
        let got = ours(&bin, work, &script, route);
        assert_eq!(
            got, want,
            "{name}: route {route} diverged (want {want:?}, got {got:?})"
        );
    }
}

fn workdir() -> std::path::PathBuf {
    let work = std::env::temp_dir().join("gh432_finally_unwind");
    let _ = std::fs::create_dir_all(&work);
    work
}

/// The issue body's repro: a finally-RAISE over an implicit helper error
/// chains the in-flight exception as __context__ (the gh #432 sibling of
/// the gh #428 pins; regression guard for the converter's cleared-pending
/// posture).
#[test]
fn gh432_helper_failure_finally_raise_context() {
    let work = workdir();
    check_shape(
        &work,
        "finally_raise_context",
        r#"def f():
    try:
        x = [][5]
    finally:
        raise TypeError('outer')

try:
    f()
except TypeError as e:
    ctx = e.__context__
    print(type(e).__name__, type(ctx).__name__ if ctx is not None else None)
"#,
    );
}

/// The residual this issue names: the finally body completes NORMALLY and
/// the implicit helper error must keep propagating (pre-fix the adaptive
/// route died with an uncaught `SystemError: JIT helper failed without
/// parking an exception` pointing at the finally line).
#[test]
fn gh432_finally_completes_propagates() {
    let work = workdir();
    check_shape(
        &work,
        "finally_completes",
        r#"def f():
    try:
        x = [][5]
    finally:
        pass

try:
    f()
except IndexError as e:
    print("caught", type(e).__name__, str(e))
"#,
    );
}

/// The same shape AFTER the tier-1 install (the call_fast Raised-collapse
/// leak): a warm loop installs the fast path, then a trigger call must
/// still raise — never return the exception instance as f()'s value.
#[test]
fn gh432_finally_completes_after_tier1_install() {
    let work = workdir();
    check_shape(
        &work,
        "finally_completes_warm",
        r#"def f(k):
    total = 0
    for i in range(2):
        total += i
    if k > 100000:
        try:
            x = [][5]
        finally:
            pass
    return total

out = 0
for k in range(300):
    try:
        out += f(k)
    except IndexError:
        out += 1
print("warm", out)
try:
    out += f(999999)
except IndexError:
    out += 1
print("done", out)
"#,
    );
}

/// Every implicit-error CLASS through the finally-completes unwind.
#[test]
fn gh432_all_implicit_error_classes() {
    let work = workdir();
    check_shape(
        &work,
        "implicit_classes",
        r#"def sub():
    try:
        [][1]
    finally:
        pass
def key():
    try:
        {}['k']
    finally:
        pass
def attr():
    try:
        (1).nope
    finally:
        pass
def div():
    try:
        1 // 0
    finally:
        pass
def nm():
    try:
        undefined_name
    finally:
        pass
for fn in (sub, key, attr, div, nm):
    try:
        fn()
        print(fn.__name__, "no raise")
    except Exception as e:
        print(fn.__name__, type(e).__name__)
"#,
    );
}

/// A helper failure inside the FINALLY body itself (the in-flight edge
/// replaces, exactly CPython's semantics) + two-frame propagation.
#[test]
fn gh432_finally_side_and_two_frames() {
    let work = workdir();
    check_shape(
        &work,
        "finally_side_two_frames",
        r#"def inner():
    try:
        [][1]
    finally:
        print("fin-inner")
def outer():
    inner()
try:
    outer()
except IndexError:
    print("two-frame caught")

def h():
    try:
        print("body")
    finally:
        x = [][5]
try:
    h()
except IndexError:
    print("finally-side caught")
"#,
    );
}

/// Value-vs-raise discrimination after install: a normal return must stay
/// a value; only the raise propagates.
#[test]
fn gh432_value_vs_raise_after_install() {
    let work = workdir();
    check_shape(
        &work,
        "value_vs_raise",
        r#"def f(k):
    total = 0
    for i in range(2):
        total += i
    if k > 2:
        try:
            x = [][5]
        finally:
            pass
    return total
seen = []
for k in range(300):
    try:
        r = f(k)
        seen.append(("noraise", k))
    except IndexError:
        pass
print("noraise count:", len(seen), seen[:5])
"#,
    );
}
