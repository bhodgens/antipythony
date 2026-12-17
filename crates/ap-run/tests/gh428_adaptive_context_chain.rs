//! gh #428 — the adaptive (tier-1 JIT) route must chain the implicit
//! `__context__` on a raise inside a `finally` body, byte-exact vs CPython
//! 3.14 on EVERY route.
//!
//! Root cause: the tree Raise arm (interp.rs fp-exceptions block) and the
//! bytecode raise_op chain the interpreter's in-flight exception
//! (`current_exception` latch) at raise time; the tier-1 boundary
//! (jit_call_body converting the JIT'd body's parked instance through
//! `exception_value_of_instance`) read only the RAISED instance's own attrs,
//! so every JIT-routed raise carried `__context__ = None` while an exception
//! was in flight. The tree/bytecode tiers printed `TypeError inner`; the
//! adaptive route printed `TypeError None`.
//!
//! Fix: ap-codegen-native exposes `raise_with_context` (the same ABI as
//! `apjit_h_raise`); ap-run installs a converter (jit_hook::
//! install_inflight_chain, called from init_tier) that chains the latch
//! under the tree arm's exact self-chain guard and materializes the chain
//! dunders on the instance. The clif Raise-terminator emitters (baseline +
//! typed prefix) emit the converter when installed.
//!
//! Repro (the issue body): a finally-raise over an in-flight exception must
//! show the inner exception as `__context__`. Plus the guard shapes: plain
//! raise (no in-flight = None), re-raise (no self-chain), `raise X from Y`
//! (cause wins, suppress flag set), nested JIT frames, and the non-finally
//! raise-over-handler shape — all byte-exact on every route.
//!
//! Runs the shipped `antipythony` release binary (AP_GH428_BIN overrides)
//! so the whole pipeline (tier dispatch, JIT compile, boundary conversion)
//! is under test, not just codegen. Skipped (not failed) when the binary is
//! absent — the gate builds it explicitly (`cargo build --release -p
//! ap-cli --bin antipythony`).
use std::process::Command;

fn reference_py() -> String {
    if let Ok(p) = std::env::var("AP_CONFORM_REFERENCE_PYTHON") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    for cand in ["python3.14", "/opt/homebrew/bin/python3.14"] {
        if Command::new(cand)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return cand.to_string();
        }
    }
    panic!(
        "no reference python3.14 resolved (tried AP_CONFORM_REFERENCE_PYTHON, \
         PATH python3.14, /opt/homebrew/bin/python3.14)"
    );
}

fn bin() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("AP_GH428_BIN") {
        return Some(p.into());
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let mut candidates = vec![];
    if let Ok(d) = std::env::var("CARGO_TARGET_DIR") {
        candidates.push(std::path::PathBuf::from(&d));
    } else {
        let cfg = root.join(".cargo").join("config.toml");
        if let Ok(text) = std::fs::read_to_string(&cfg) {
            for line in text.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("target-dir") {
                    let rest = rest.trim_start();
                    if let Some(v) = rest.strip_prefix('=') {
                        let v = v.trim().trim_matches('"').trim_matches('\'');
                        if !v.is_empty() {
                            candidates.push(root.join(v));
                        }
                    }
                }
            }
        }
    }
    for name in ["target-r20", "target-0304c", "target"] {
        candidates.push(root.join(name));
    }
    for dir in candidates {
        let p = dir.join("release").join("antipythony");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn reference(work: &std::path::Path, script: &str) -> String {
    let out = Command::new(reference_py())
        .arg("-S")
        .arg(work.join(script))
        .output()
        .expect("spawn reference python3.14");
    assert!(
        out.status.success(),
        "reference run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("reference stdout utf8")
}

fn ours(
    bin: &std::path::Path,
    work: &std::path::Path,
    script: &str,
    envs: &[(&str, &str)],
) -> String {
    let mut cmd = Command::new(bin);
    cmd.arg("run").arg(work.join(script));
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("spawn antipythony");
    assert!(
        out.status.success(),
        "antipythony run failed ({:?}): {}",
        envs,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("stdout utf8")
}

fn write_script(work: &std::path::Path, name: &str, src: &str) {
    std::fs::write(work.join(name), src).expect("write script");
}

const ROUTES: &[(&str, &[(&str, &str)])] = &[
    ("tree", &[("APX_TIER", "tree")]),
    ("bytecode", &[("APX_TIER", "bytecode")]),
    ("adaptive-strict", &[("APX_TIER", "adaptive")]),
    (
        "adaptive-perf",
        &[("APX_TIER", "adaptive"), ("APX_PERF_MODE", "1")],
    ),
    (
        "adaptive-osr-off",
        &[("APX_TIER", "adaptive"), ("APX_OSR_OFF", "1")],
    ),
];

/// One differential shape: byte-exact stdout vs CPython 3.14 on every route.
fn check_shape(work: &std::path::Path, name: &str, src: &str) {
    let Some(bin) = bin() else {
        eprintln!("gh428: no antipythony binary found; SKIP");
        return;
    };
    let script = format!("{}.py", name);
    write_script(work, &script, src);
    let want = reference(work, &script);
    assert!(!want.is_empty(), "{}: reference printed nothing", name);
    for (route, envs) in ROUTES {
        let got = ours(&bin, work, &script, envs);
        assert_eq!(
            got, want,
            "{}: route {} diverged (want {:?}, got {:?})",
            name, route, want, got
        );
    }
}

fn workdir() -> std::path::PathBuf {
    let work = std::env::temp_dir().join("gh428_context_chain");
    let _ = std::fs::create_dir_all(&work);
    work
}

/// The issue #428 repro: finally-raise over an in-flight exception.
#[test]
fn gh428_finally_raise_context_on_every_route() {
    let work = workdir();
    check_shape(
        &work,
        "finally_raise",
        r#"def f():
    try:
        raise ValueError('inner')
    finally:
        raise TypeError('outer')

try:
    f()
except TypeError as e:
    print(type(e).__name__, getattr(e, '__context__', None))
"#,
    );
}

/// Warm-loop variant: the same shape with the raising fn called repeatedly
/// so the tier-1 fast path (not just the boxed baseline) is exercised.
#[test]
fn gh428_finally_raise_context_tier1_fast() {
    let work = workdir();
    check_shape(
        &work,
        "finally_raise_warm",
        r#"
def f(n):
    total = 0
    for i in range(n):
        total += i
    try:
        if total >= 0:
            raise ValueError('inner')
    finally:
        if total % 2 == 0 or total % 2 == 1:
            raise TypeError('outer')
    return 0

for k in range(200):
    try:
        f(10)
    except TypeError as e:
        ctx = getattr(e, '__context__', None)
        print(type(e).__name__, type(ctx).__name__ if ctx is not None else None)
"#,
    );
}

/// Guard: a plain raise with nothing in flight keeps __context__ = None.
#[test]
fn gh428_plain_raise_no_context() {
    let work = workdir();
    check_shape(
        &work,
        "plain_raise",
        r#"def f():
    raise ValueError('boom')

try:
    f()
except ValueError as e:
    print(repr(getattr(e, '__context__', 'MISSING')))
"#,
    );
}

/// Guard: a bare/named re-raise of the in-flight exception must NOT chain
/// itself (CPython keeps the chain empty; infinite render recursion
/// otherwise).
#[test]
fn gh428_reraise_no_self_chain() {
    let work = workdir();
    check_shape(
        &work,
        "reraise",
        r#"def f():
    try:
        raise ValueError('v')
    except ValueError as e:
        raise e

try:
    f()
except ValueError as e:
    print(repr(getattr(e, '__context__', 'MISSING')))
"#,
    );
}

/// Guard: `raise X from Y` sets __cause__ and keeps the implicit context on
/// the instance with __suppress_context__ = True.
#[test]
fn gh428_raise_from_in_flight() {
    let work = workdir();
    check_shape(
        &work,
        "raise_from",
        r#"
def f():
    try:
        raise ValueError('inner')
    except ValueError:
        raise TypeError('outer') from KeyError('k')

try:
    f()
except TypeError as e:
    cause = e.__cause__
    ctx = e.__context__
    print(type(cause).__name__, type(ctx).__name__, e.__suppress_context__)
"#,
    );
}

/// The finally-raise shape raised through a second JIT'd frame: the chain
/// must survive the extra boundary hop.
#[test]
fn gh428_finally_raise_nested_frames() {
    let work = workdir();
    check_shape(
        &work,
        "nested_frames",
        r#"def inner():
    try:
        raise ValueError('inner')
    finally:
        raise TypeError('outer')

def outer():
    return inner()

def spin(n):
    s = 0
    for i in range(n):
        s += i * 2
    return s

for k in range(150):
    spin(20)
    try:
        outer()
    except TypeError as e:
        ctx = e.__context__
        print(type(e).__name__, type(ctx).__name__ if ctx is not None else None)
"#,
    );
}

/// Raise-over-handler (no finally): a raise inside an except body chains
/// the handled exception — the adaptive route must match too.
#[test]
fn gh428_handler_raise_context() {
    let work = workdir();
    check_shape(
        &work,
        "handler_raise",
        r#"def f():
    try:
        raise ValueError('handled')
    except ValueError:
        raise TypeError('new')

for k in range(100):
    try:
        f()
    except TypeError as e:
        ctx = e.__context__
        print(type(e).__name__, type(ctx).__name__ if ctx is not None else None)
"#,
    );
}

/// gh #432: an IMPLICIT helper error (IndexError from `[][5]` — the JIT
/// h_subscript seam, not a user raise) inside a try body must chain as
/// `__context__` under a finally-raise. CPython: `TypeError IndexError`.
/// Pre-fix the adaptive route escaped the finally-raise uncaught (the
/// helper failure never staged an exception instance, so StageExc staged
/// None and the finally's raise had nothing in flight to replace).
#[test]
fn gh428_helper_failure_finally_raise_context() {
    let work = workdir();
    check_shape(
        &work,
        "helper_failure_finally_raise",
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

/// gh #432 warm variant: the same implicit-helper-error shape driven
/// through the tier-1 fast path (warm loop), so the JIT'd body's dispatch
/// + finally chain is exercised at steady state, not just the boxed
/// baseline twin.
#[test]
fn gh428_helper_failure_finally_raise_warm() {
    let work = workdir();
    check_shape(
        &work,
        "helper_failure_finally_raise_warm",
        r#"
def f(n):
    total = 0
    for i in range(n):
        total += i
    try:
        x = [][5] if total >= 0 else total
    finally:
        if total % 2 == 0 or total % 2 == 1:
            raise TypeError('outer')
    return 0

for k in range(200):
    try:
        f(10)
    except TypeError as e:
        ctx = e.__context__
        print(type(e).__name__, type(ctx).__name__ if ctx is not None else None)
"#,
    );
}
