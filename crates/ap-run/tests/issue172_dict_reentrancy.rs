//! issue #172 differential — PyDict values_eq re-entrant self-deadlock.
//!
//! Pre-fix, EVERY case below HANGS the interpreter: the dict probe paths
//! ran `values_eq` under the dict's `state` Mutex, and the Obj payload
//! arms lock a KEY's `attrs: Mutex<Gc<PyDict>>` — for `d = c.__dict__;
//! d[c] = 0`, that is the same mutex (std Mutex is not reentrant). The
//! harness fence (common::run_aprun_eval, AP_PROBE_TIMEOUT_SECS) turns the
//! hang into a RED panic ("ap-run-probe killed by fence: deadline") — the
//! #121 fenced-subprocess RED pattern; post-fix the probes run to
//! completion and stdout must be byte-exact vs live CPython 3.14.
//!
//! Ground truth recorded from CPython 3.14.7 (/opt/homebrew/bin/
//! python3.14, 2026-12-01) — pinned as EXPECTED below so a missing/moved
//! reference still gates the hang fix, and compared LIVE whenever the
//! reference resolves (skip policy per tests/README).

use std::process::Command;

mod common;

/// Exact issue repro + follow-up lookups proving the insertion completed
/// (CPython 3.14.7 output, byte-recorded):
///   2\n0\nTrue\n
const CASE_SELF_KEY: &str = "\
class C:
    pass
c = C()
d = c.__dict__
d[c] = 0
d[C()] = 1
print(len(d))
print(d[c])
print(c.__dict__ is d)
";
const EXPECTED_SELF_KEY: &str = "2\n0\nTrue\n";

/// Growth resize with the self key stored (the second hang site: resize_to
/// re-hashed keys under the guard). CPython: len after growth + membership.
const CASE_RESIZE: &str = "\
class C:
    pass
c = C()
d = c.__dict__
d[c] = 0
for i in range(8):
    d['k%d' % i] = i
print(len(d))
print(c in d, 'k3' in d, C() in d)
print(sorted(k for k in d if isinstance(k, str)))
";
const EXPECTED_RESIZE: &str = "\
9
True True False
['k0', 'k1', 'k2', 'k3', 'k4', 'k5', 'k6', 'k7']
";

/// Tuple-keyed recursion: (Obj, Obj) elements reach the payload arms via a
/// non-Obj top-level key. CPython: len 2, hit, value 0.
const CASE_TUPLE: &str = "\
class C:
    pass
c = C()
d = c.__dict__
d[(c,)] = 0
d[(C(),)] = 1
print(len(d))
print((c,) in d)
print(d[(c,)])
";
const EXPECTED_TUPLE: &str = "\
2
True
0
";

/// Membership + delete through the self-key chain (`del` -> pop; the probe
/// sites get_hashed/pop/contains_key all held the guard pre-fix).
const CASE_POP: &str = "\
class C:
    pass
c = C()
d = c.__dict__
d[c] = 0
print(c in d, C() in d, len(d))
del d[c]
print(len(d), c in d)
";
const EXPECTED_POP: &str = "\
True False 1
0 False
";

/// Plain (non-self-keyed) dict with instance keys + payload str/int enum
/// style lookups stay correct through the replay (regression posture).
const CASE_PLAIN: &str = "\
class C:
    pass
c = C()
e = {}
e[c] = 5
e[C()] = 6
print(len(e), e[c], c in e, C() in e)
";
const EXPECTED_PLAIN: &str = "2 5 True False\n";

fn assert_recorded_and_differential(name: &str, src: &str, expected: &str) {
    common::interpreter_gate();
    // Pinned gate FIRST (runs with or without a reference interpreter):
    // a hang trips the fence panic (RED); completion must be byte-exact
    // against the CPython 3.14.7 output recorded for this issue.
    let (stdout, stderr, rc) = common::run_aprun_eval(src);
    assert_eq!(
        rc,
        0,
        "{name}: ap-run-probe exited {rc}: {}",
        String::from_utf8_lossy(&stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&stdout),
        expected,
        "{name}: stdout diverges from the recorded CPython 3.14.7 bytes"
    );
    // Live differential whenever the reference resolves (skip policy).
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let tmp = std::env::temp_dir().join(format!("ap_issue172_{}_{}.py", std::process::id(), name));
    std::fs::write(&tmp, src).expect("write temp case");
    let reference = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    std::fs::remove_file(&tmp).ok();
    assert!(
        reference.status.success(),
        "{name}: reference CPython failed: {}",
        String::from_utf8_lossy(&reference.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&reference.stdout),
        String::from_utf8_lossy(&stdout),
        "{name}: live differential vs CPython mismatch"
    );
    assert_eq!(
        reference.stdout,
        expected.as_bytes(),
        "{name}: recorded EXPECTED bytes drifted from live CPython"
    );
}

#[test]
fn issue172_self_keyed_dict_no_hang() {
    assert_recorded_and_differential("self_key", CASE_SELF_KEY, EXPECTED_SELF_KEY);
}

#[test]
fn issue172_growth_resize_no_hang() {
    assert_recorded_and_differential("resize", CASE_RESIZE, EXPECTED_RESIZE);
}

#[test]
fn issue172_tuple_keyed_no_hang() {
    assert_recorded_and_differential("tuple", CASE_TUPLE, EXPECTED_TUPLE);
}

#[test]
fn issue172_membership_and_del_no_hang() {
    assert_recorded_and_differential("pop", CASE_POP, EXPECTED_POP);
}

#[test]
fn issue172_plain_instance_keyed_dict() {
    assert_recorded_and_differential("plain", CASE_PLAIN, EXPECTED_PLAIN);
}
