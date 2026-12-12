//! gh #200 — dict-cursor sticky RuntimeError must survive a mid-iteration
//! mutation on EVERY route that can observe the parked rejection, in BOTH
//! tree tier and adaptive/bytecode tiers (CPython 3.14.7 truth).
//!
//! The issue's symptom ("next() raises StopIteration instead of the sticky
//! RuntimeError under APX_TIER=tree") reproduces through the battery's
//! interleaved shape: the tree-walker's Stmt::For early-exit prune
//! (090ad433, G1) removed the registered iterator on `break`, so a user
//! still holding the iterator object resumed a FRESH EMPTY iterator (raw
//! StopIteration) instead of the poisoned cursor (sticky RuntimeError).
//! The bytecode tier never removes on break (PopTop only) — exact.
//!
//! Pins (each RED on tree before the fix, GREEN after; CPython-probed
//! bytes recorded first):
//!   1. break_then_next         — break a for over `it`, next(it) continues
//!                                (no mutation; the resume-exactness base)
//!   2. break_then_sticky       — break, mutate, next(it) -> RuntimeError
//!   3. break_sticky_repull     — re-pull raises AGAIN (sticky, not armed)
//!   4. loop_mutation_sticky    — no break: insert mid-loop, next(it) after
//!                                the loop's RuntimeError stays RuntimeError
//!   5. exhausted_disarm        — clean exhaustion, mutate, next(it) is
//!                                StopIteration (disarmed — the negative pin)
//! All five are byte-pinned vs CPython 3.14.7 per tier.

use std::process::Command;

mod common;

/// (name, source, expected stdout per CPython 3.14.7, expected rc).
/// Sources wrap every shape in a FUNCTION: under adaptive tier the hot
/// body compiles to bytecode (the tier the issue names as correct), and
/// tree tier always tree-walks — the pin targets the tree/bytecode
/// divergence exactly.
const PROBES: &[(&str, &str, &str, i32)] = &[
    (
        "break_then_next",
        r#"
def run():
    d = {0: "a", 1: "b", 2: "c", 3: "d"}
    it = iter(d)
    looped = []
    for k in it:
        looped.append(k)
        if len(looped) == 2:
            break
    b = next(it)
    return (looped, b)
print("res:", run())
"#,
        "res: ([0, 1], 2)\n",
        0,
    ),
    (
        "break_then_sticky",
        r#"
def run():
    d = {0: "a", 1: "b", 2: "c"}
    it = iter(d)
    looped = []
    for k in it:
        looped.append(k)
        if len(looped) == 2:
            break
    d[99] = "boom"
    try:
        next(it)
        return ("NORaise", looped)
    except RuntimeError as e:
        return ("RuntimeError", str(e), looped)
print("res:", run())
"#,
        "res: ('RuntimeError', 'dictionary changed size during iteration', [0, 1])\n",
        0,
    ),
    (
        "break_sticky_repull",
        r#"
def run():
    d = {0: "a", 1: "b", 2: "c"}
    it = iter(d)
    looped = []
    for k in it:
        looped.append(k)
        if len(looped) == 2:
            break
    d[99] = "boom"
    verdicts = []
    for _pull in range(2):
        try:
            next(it)
            verdicts.append("NORaise")
        except RuntimeError as e:
            verdicts.append("RuntimeError: " + str(e))
        except StopIteration:
            verdicts.append("RAW-StopIteration")
    return verdicts
print("res:", run())
"#,
        "res: ['RuntimeError: dictionary changed size during iteration', 'RuntimeError: dictionary changed size during iteration']\n",
        0,
    ),
    (
        "loop_mutation_sticky",
        r#"
def run():
    d = {0: "a", 1: "b"}
    it = iter(d)
    first = next(it)
    d[99] = "boom"
    verdicts = []
    for _pull in range(2):
        try:
            next(it)
            verdicts.append("NORaise")
        except RuntimeError as e:
            verdicts.append("RuntimeError: " + str(e))
        except StopIteration:
            verdicts.append("RAW-StopIteration")
    return (first, verdicts)
print("res:", run())
"#,
        "res: (0, ['RuntimeError: dictionary changed size during iteration', 'RuntimeError: dictionary changed size during iteration'])\n",
        0,
    ),
    (
        "exhausted_disarm",
        r#"
def run():
    d = {0: "a"}
    it = iter(d)
    for _k in it:
        pass
    d[5] = "late"
    try:
        next(it)
        return "NORaise"
    except RuntimeError as e:
        return "RuntimeError: " + str(e)
    except StopIteration:
        return "StopIteration"
print("res:", run())
"#,
        "res: StopIteration\n",
        0,
    ),
];

const TIERS: &[(&str, &str)] = &[
    ("tree", "APX_TIER=tree"),
    ("adaptive", "APX_TIER=adaptive"),
    ("bytecode", "APX_TIER=bytecode"),
];

fn run_engine(src: &str, tier: &str) -> (String, String, i32) {
    let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
    (
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        rc,
    )
}

fn run_reference(src: &str) -> Option<(String, i32)> {
    let py = common::reference_or_skip()?;
    let dir = std::env::temp_dir();
    let path = dir.join(format!("gh200_{}.py", std::process::id()));
    std::fs::write(&path, src).expect("write reference probe");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference");
    std::fs::remove_file(&path).ok();
    Some((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    ))
}

/// THE pin: every probe x every tier matches the recorded CPython bytes
/// (and the live reference when one resolves). rc compared separately.
#[test]
fn gh200_sticky_runtimeerror_all_routes() {
    common::interpreter_gate();
    for (name, src, want_out, want_rc) in PROBES {
        if let Some((ref_out, ref_rc)) = run_reference(src) {
            assert_eq!(
                ref_out, *want_out,
                "{name}: live CPython drifted from the recorded bytes"
            );
            assert_eq!(ref_rc, *want_rc, "{name}: live CPython rc drifted");
        }
        for (tier, _label) in TIERS {
            let (out, err, rc) = run_engine(src, tier);
            assert_eq!(
                out, *want_out,
                "{name} [{tier}]: stdout diverges from CPython 3.14.7\nstderr: {err}"
            );
            assert_eq!(rc, *want_rc, "{name} [{tier}]: rc {rc} != {want_rc}");
        }
    }
}
