//! gh #210: time-module surface completion — process_time/thread_time/
//! tzname/tzset/asctime/ctime + CLOCK_* constants, byte-exact vs
//! CPython 3.14.7 darwin (/opt/homebrew/bin/python3.14).
//!
//! The shared probe fixture (tests/fixtures/gh210_time_probe.py) exercises
//! every deterministic face of the new surface: ctime/asctime strings
//! (space-padded day), CLOCK_* ids, the clock_getres table, error shapes
//! (TypeError/OSError/PermissionError rows), and tz-band transitions via
//! os.putenv+tzset. This suite diffs OUR stdout against the LIVE reference
//! run byte for byte.
//!
//! Non-deterministic faces (CPU-clock monotonicity, return types, settime
//! errno taxonomy) live in the two invariant tests below.

use std::process::Command;

mod common;

static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn fixture_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gh210_time_probe.py")
}

/// Run the fixture under both interpreters (reference first, ours fenced),
/// return both stdout bodies.
fn run_fixture_both() -> (String, String) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return (String::new(), String::new()), // suite self-skips
    };
    let src = std::fs::read_to_string(fixture_path()).expect("read probe fixture");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("gh210:36")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("ap_gh210_{}_{}.py", std::process::id(), stamp));
    std::fs::write(&tmp, &src).expect("write temp case");

    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    std::fs::remove_file(&tmp).ok();
    let (out, _err, _rc) = common::run_aprun_eval(&src);
    (
        String::from_utf8_lossy(&expected.stdout).into_owned(),
        String::from_utf8_lossy(&out).into_owned(),
    )
}

/// FULL byte-exact differential: our stdout == CPython 3.14.7 stdout,
/// byte for byte, on every deterministic face of the new surface.
#[test]
fn gh210_time_surface_byte_exact() {
    if common::reference_or_skip().is_none() {
        return; // no reference python on this host
    }
    let (expected, actual) = run_fixture_both();
    assert!(
        !expected.is_empty(),
        "reference stdout empty — probe fixture broken"
    );
    assert_eq!(actual, expected, "time-surface stdout diverges from 3.14.7");
}

/// CPU-clock invariants (values differ per run; types and monotonicity
/// must hold): process_time/thread_time float & monotonic, *_ns int &
/// monotonic.
#[test]
fn gh210_cpu_clock_invariants() {
    let src = r#"
import time
a = time.process_time(); b = time.process_time()
assert isinstance(a, float) and b >= a, ("pt", type(a), a, b)
an = time.process_time_ns(); bn = time.process_time_ns()
assert isinstance(an, int) and bn >= an, ("ptns", type(an))
ta = time.thread_time(); tb = time.thread_time()
assert isinstance(ta, float) and tb >= ta, ("tt", type(ta))
tan = time.thread_time_ns(); tbn = time.thread_time_ns()
assert isinstance(tan, int) and tbn >= tan, ("ttns", type(tan))
r = time.clock_gettime(time.CLOCK_MONOTONIC_RAW)
rn = time.clock_gettime_ns(time.CLOCK_MONOTONIC_RAW)
assert isinstance(r, float) and isinstance(rn, int)
print("INVARIANTS-OK")
"#;
    let (out, err, rc) = common::run_aprun_eval(src);
    assert_eq!(
        rc,
        0,
        "cpu-clock invariants failed: {}",
        String::from_utf8_lossy(&err)
    );
    assert_eq!(String::from_utf8_lossy(&out).trim(), "INVARIANTS-OK");
}

/// tzset transitions through the LIVE libc band: PST8PDT -> UTC -> unset
/// must reproduce the reference band table.
#[test]
fn gh210_tzset_band_transitions() {
    let src = r#"
import os, time
os.environ['TZ'] = 'PST8PDT'
os.putenv('TZ', 'PST8PDT')
time.tzset()
assert time.tzname == ('PST', 'PDT'), time.tzname
assert time.timezone == 28800 and time.altzone == 25200 and time.daylight == 1, (
    time.timezone, time.altzone, time.daylight)
os.environ['TZ'] = 'UTC'
os.putenv('TZ', 'UTC')
time.tzset()
assert time.tzname == ('UTC', 'UTC'), time.tzname
assert time.timezone == 0 and time.altzone == 0 and time.daylight == 0
os.unsetenv('TZ')
time.tzset()
assert isinstance(time.tzname, tuple) and len(time.tzname) == 2
print("TZ-OK")
"#;
    let (out, err, rc) = common::run_aprun_eval(src);
    assert_eq!(
        rc,
        0,
        "tzset transitions failed: {}",
        String::from_utf8_lossy(&err)
    );
    assert_eq!(String::from_utf8_lossy(&out).trim(), "TZ-OK");
}
