//! Issue #187 differential pins: TREE-tier raising-finally anchors g1-g4/g7/g8
//! from the #178 probe matrix, plus the #180 triple-tier surrogate-iteration
//! pins. Every shape asserts stdout / last-stderr-line / rc byte-exact against
//! CPython 3.14 on BOTH tiers (tree `APX_TIER=0` and bytecode `APX_TIER=bytecode`).
//!
//! #187 root cause (tree tier): interp.rs exec_try's `Err(other)` arm (the
//! S-02-33 return/break/continue-through-try path) listed only
//! Return/Break/Continue in its finally-override set. A finally RAISE over a
//! pending non-local exit fell to the `_ =>` arm and was replaced by the
//! pending exit — the exception silently vanished (g1/g4 printed 'f\nafter'
//! instead of 'f\ncaught v\nafter'; g3 returned 1 instead of raising; g7
//! exited 0 instead of propagating; g8 skipped the outer handler).
//! Fix: Flow::Raise joined the override set (a finally raise REPLACES the
//! in-flight exit; a finally return/break/continue still wins over a pending
//! raise — ov1-ov6 keep those opposite-direction pins green).
//!
//! #180 root cause (bytecode tier, fixed upstream in 39b9e224, now merged):
//! the bytecode ForNext StrChars fast pulls called st.as_str() (panics on
//! WTF-8 lone surrogates) instead of the tree tier's as_bytes() +
//! wtf8::decode_at() code-point walk. Pins here keep both tiers identical.
//!
//! Skips when python3.14 is unavailable (AP_REQUIRE_REFERENCE=1 flips the
//! skip to a hard failure). Probes run under the common fenced executor.
//!
//! Tail-comparison note: the ov1/ov2/ov3/ov5-family shapes trigger CPython's
//! 3.14 `SyntaxWarning: 'return'/'break' in a 'finally' block` on the
//! REFERENCE's stderr (a `-c` source-path artifact; project-wide the
//! SyntaxWarning emitter is not implemented, so the tail comparison would
//! false-RED on shapes whose ONLY stderr line is that warning). Those
//! controls therefore compare stdout + rc + the last NON-SyntaxWarning
//! stderr line; the g-anchors have no warnings and compare the plain tail.

mod common;

fn last_line(s: &str) -> String {
    s.lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .to_string()
}

/// Last stderr line that is not a CPython-only SyntaxWarning emitter line.
fn last_semantic_line(s: &str) -> String {
    s.lines()
        .rev()
        .find(|l| {
            !l.trim().is_empty()
                && !l.contains("SyntaxWarning:")
                && !l.trim_start().starts_with('^')
                && !l.contains("SyntaxWarning: invalid")
        })
        .unwrap_or("")
        .to_string()
}

/// Byte-exact dual-tier differential on one shape. `warn_ok` selects the
/// SyntaxWarning-tolerant tail comparator (see module docs).
fn check_both_tiers(name: &str, src: &str) {
    check_both_tiers_tail(name, src, last_line);
}

fn check_both_tiers_tail(name: &str, src: &str, tail_fn: fn(&str) -> String) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python3.14");
    let r_out = String::from_utf8_lossy(&out.stdout).into_owned();
    let r_tail = tail_fn(&String::from_utf8_lossy(&out.stderr));
    let r_rc = out.status.code().unwrap_or(-1);
    for (tier, label) in [("0", "tree"), ("bytecode", "bytecode")] {
        let (o, e, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
        let out_s = String::from_utf8_lossy(&o).into_owned();
        let tail = tail_fn(&String::from_utf8_lossy(&e));
        assert_eq!(
            (r_rc, r_out.as_str(), r_tail.as_str()),
            (rc, out_s.as_str(), tail.as_str()),
            "issue187 {name} {label} tier: observable mismatch\n  ref rc={r_rc} stdout={r_out:?} tail={r_tail:?}\n  ours rc={rc} stdout={out_s:?} tail={tail:?}",
        );
    }
}

// ---- #187 g-anchors (raise inside finally x break/continue/return) --------

const G1: &str = r#"
def g():
    try:
        for i in [0]:
            try:
                break
            finally:
                print('f')
                raise ValueError('v')
    except ValueError as e:
        print('caught', e)
    print('after')
g()
"#;

const G2: &str = r#"
def g():
    try:
        raise KeyError('k')
    finally:
        print('f')
        raise ValueError('v')
g()
"#;

const G3: &str = r#"
def g():
    try:
        return 1
    finally:
        print('f')
        raise ValueError('v')
g()
"#;

const G4: &str = r#"
def g():
    try:
        for i in [0, 1]:
            try:
                continue
            finally:
                print('f')
                raise ValueError('v')
    except ValueError as e:
        print('caught', e)
    print('after')
g()
"#;

const G7: &str = r#"
def g():
    for i in [0]:
        try:
            continue
        finally:
            print('F')
            raise ValueError('v')
g()
"#;

const G8: &str = r#"
def g():
    try:
        for i in [0]:
            try:
                break
            except ValueError:
                print('self')
            finally:
                print('f')
                raise ValueError('v')
    except ValueError:
        print('outer')
g()
"#;

// ---- #187 override-direction controls (the finally's OWN exit still wins) --

const OV1_FINALLY_RETURN_OVER_RAISE: &str = r#"
def g():
    try:
        raise KeyError('k')
    finally:
        return 42
print(g())
"#;

const OV2_FINALLY_BREAK_OVER_RAISE: &str = r#"
def g():
    try:
        for i in [0]:
            try:
                raise KeyError('k')
            finally:
                break
        return 'loop-done'
    except KeyError:
        return 'caught'
print(g())
"#;

const OV3_FINALLY_RETURN_OVER_RETURN: &str = r#"
def g():
    try:
        return 1
    finally:
        return 7
print(g())
"#;

const OV4_HANDLER_RAISE_REPLACED_BY_FINALLY_RAISE: &str = r#"
def g():
    try:
        try:
            raise KeyError('k')
        except KeyError:
            raise ValueError('v1')
        finally:
            raise ValueError('v2')
    except ValueError as e:
        print('caught', e)
g()
"#;

const OV6_PLAIN_FINALLY_KEEPS_PENDING_RETURN: &str = r#"
def g():
    try:
        return 5
    finally:
        print('f')
print(g())
"#;

// ---- gh #99 pins (the issue's own repro shapes) ----------------------------

/// gh #99 shape 1: a raise inside a finally on the BREAK path replaces the
/// pending exit (the old tier-0 printed `4`, rc=0 — the ValueError vanished).
const P99_BREAK_LOOP: &str = r#"
def f():
    while True:
        try:
            break
        finally:
            raise ValueError("boom")
    return 4
print(f())
"#;

/// gh #99 shape 1 variant: same over a `for` loop.
const P99_FOR_BREAK: &str = r#"
def f():
    for i in [1]:
        try:
            break
        finally:
            raise ValueError("boom")
    return 41
print(f())
"#;

/// gh #99 shape 2: finally-raise over an in-flight raise REPLACES it
/// (semantics pin; the full-traceback chain-frame attribution has a known
/// Class-X residual shared with the bytecode tier — see the commit message).
const P99_RAISE_OVER_RAISE: &str = r#"
def f():
    try:
        raise ValueError('inner')
    finally:
        raise KeyError('from finally')
f()
"#;

/// CPython holds the in-flight exception as current while the finally runs:
/// sys.exc_info() inside the finally sees it (both tiers).
const P99_EXCINFO_IN_FINALLY: &str = r#"
import sys
def g():
    try:
        raise KeyError('k')
    finally:
        print('exc_info:', sys.exc_info()[0].__name__)
g()
"#;

// ---- #180 surrogate-iteration triple-tier pins ----------------------------

const SUR_LONE: &str = r#"
for c in '\ud800':
    print(repr(c))
print('after')
"#;

const SUR_MIXED_COUNT: &str = r#"
total = 0
for c in '\ud800abc\udfff':
    total += 1
print(total)
print(len('\ud800x' * 2))
"#;

#[test]
fn issue187_g1_break_raising_finally() {
    check_both_tiers("g1_break", G1);
}

#[test]
fn issue187_g2_raise_over_unwind() {
    check_both_tiers("g2_raise_over", G2);
}

#[test]
fn issue187_g3_return_raising_finally() {
    check_both_tiers("g3_return", G3);
}

#[test]
fn issue187_g4_continue_raising_finally() {
    check_both_tiers("g4_continue", G4);
}

#[test]
fn issue187_g7_continue_unhandled() {
    check_both_tiers("g7_continue_unhandled", G7);
}

#[test]
fn issue187_g8_no_self_catch() {
    check_both_tiers("g8_selfcatch", G8);
}

#[test]
fn issue187_ov1_finally_return_over_raise() {
    check_both_tiers_tail("ov1", OV1_FINALLY_RETURN_OVER_RAISE, last_semantic_line);
}

#[test]
fn issue187_ov2_finally_break_over_raise() {
    check_both_tiers_tail("ov2", OV2_FINALLY_BREAK_OVER_RAISE, last_semantic_line);
}

#[test]
fn issue187_ov3_finally_return_over_return() {
    check_both_tiers_tail("ov3", OV3_FINALLY_RETURN_OVER_RETURN, last_semantic_line);
}

#[test]
fn issue187_ov4_finally_raise_replaces_handler_raise() {
    check_both_tiers("ov4", OV4_HANDLER_RAISE_REPLACED_BY_FINALLY_RAISE);
}

#[test]
fn issue187_ov6_plain_finally_keeps_return() {
    check_both_tiers("ov6", OV6_PLAIN_FINALLY_KEEPS_PENDING_RETURN);
}

#[test]
fn issue99_break_finally_raise_replaces_exit() {
    check_both_tiers("p99_break_loop", P99_BREAK_LOOP);
}

#[test]
fn issue99_for_break_finally_raise_replaces_exit() {
    check_both_tiers("p99_for_break", P99_FOR_BREAK);
}

#[test]
fn issue99_finally_raise_replaces_inflight() {
    check_both_tiers("p99_raise_over_raise", P99_RAISE_OVER_RAISE);
}

#[test]
fn issue99_exc_info_visible_in_finally() {
    check_both_tiers("p99_excinfo", P99_EXCINFO_IN_FINALLY);
}

#[test]
fn issue180_surrogate_lone_str_iteration() {
    check_both_tiers("sur_lone", SUR_LONE);
}

#[test]
fn issue180_surrogate_mixed_count() {
    check_both_tiers("sur_mixed", SUR_MIXED_COUNT);
}
