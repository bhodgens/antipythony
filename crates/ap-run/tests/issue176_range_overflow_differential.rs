//! issue #176 differential pin: range() iteration at the i64 boundary.
//!
//! Live repro (trunk release binary, pre-fix): `for x in range(0, 2**63-1,
//! 2**62)` yielded 0, 4611686018427387904, then the unchecked `*cur += *step`
//! WRAPPED to negative values and the loop cycled {0, 2**62, -2**63, -2**62}
//! forever — CPython yields exactly [0, 4611686018427387904] and stops.
//!
//! Each probe runs the SAME source under CPython 3.14 (reference) and
//! antipythony in BOTH dispatch tiers — tree-walker (`APX_TIER=0`, iter.rs's
//! PyIterator::next) and bytecode (`APX_TIER=bytecode`, the two
//! bytecode_interp.rs table arms) — requiring byte-identical stdout +
//! stderr + exit code via `common::run_aprun_eval_with_env`.
//!
//! RED behaviour of the unbounded probes pre-fix: the interpreter never
//! terminates, and the fenced executor kills it at the AP_PROBE_TIMEOUT_SECS
//! deadline (default 240s) with a panic (#121 harness class) — a hard FAIL,
//! never a hung suite. The bounded-capture probe additionally shows the
//! WRONG VALUES immediately (the enumerate guard breaks the loop after 9
//! pulls, so the pre-fix cycle is observable without waiting on the fence).
//! Post-fix every probe terminates in milliseconds and matches byte-exact.
//!
//! Skips when python3.14 is unavailable (AP_REQUIRE_REFERENCE unset).

mod common;

fn run_reference(py: &str, src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python3.14");
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

/// Compare one source across the reference and both our tiers.
fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // AP_REQUIRE_REFERENCE unset: local convenience skip
    };
    let (ref_out, ref_err, ref_rc) = run_reference(py, src);
    for tier in ["0", "bytecode"] {
        let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
        assert_eq!(
            (ref_rc, &ref_out, &ref_err),
            (rc, &out, &err),
            "issue176 probe {name} tier {tier}: observable mismatch\n\
             ref rc={ref_rc} out={} err={}\n\
             ours rc={rc} out={} err={}",
            String::from_utf8_lossy(&ref_out),
            String::from_utf8_lossy(&ref_err),
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err),
        );
    }
}

/// The exact issue-repro probe: forward overflow of cur+step past i64::MAX.
/// Unbounded drain — pre-fix this hangs and the fence deadline FAILS it.
#[test]
fn issue176_forward_i64_overflow_terminates() {
    common::interpreter_gate();
    check(
        "forward-overflow",
        "for x in range(0, 2**63 - 1, 2**62):\n    print(x)\nprint(\"DONE\")\n",
    );
}

/// Negative-step mirror: cur+step underflows past i64::MIN.
#[test]
fn issue176_backward_i64_underflow_terminates() {
    common::interpreter_gate();
    check(
        "backward-underflow",
        "for x in range(0, -(2**63 - 1), -(2**62)):\n    print(x)\nprint(\"DONE\")\n",
    );
}

/// Bounded-capture variant of the forward repro: pre-fix the first 9 pulls
/// show the wrapped negative cycle (immediate stdout mismatch, no wait for
/// the fence deadline); post-fix it agrees with CPython on every line.
#[test]
fn issue176_wrapped_values_never_yielded() {
    common::interpreter_gate();
    check(
        "bounded-cycle-capture",
        "for i, x in enumerate(range(0, 2**63 - 1, 2**62)):\n    print(i, x)\n    if i >= 8:\n        break\n",
    );
}

/// Full-span start (i64::MIN) with the same step: exercises the checked
/// advance on the far side of the domain; CPython length is 4.
#[test]
fn issue176_min_start_forward_overflow() {
    common::interpreter_gate();
    check(
        "min-start",
        "for x in range(-(2**63), 2**63 - 1, 2**62):\n    print(x)\nprint(\"DONE\")\n",
    );
}

/// Regression pins: ordinary range shapes around the fix must stay
/// byte-exact in both tiers (the checked_add path is value-identical to the
/// old unchecked += for every non-overflowing advance).
#[test]
fn issue176_ordinary_ranges_unaffected() {
    common::interpreter_gate();
    check(
        "ordinary",
        r#"print(list(range(5)))
print(list(range(0)))
print(list(range(3, 10, 2)))
print(list(range(10, 0, -3)))
print(list(range(-5, 5)))
print(len(range(0, 2**63 - 1, 2**62)))
print(list(range(2**63 - 4, 2**63 - 1)))
print(list(range(-(2**63), -(2**63) + 3)))
s = 0
for x in range(1000):
    s += x
print(s)
r = range(4, 1, -1)
print(r.start, r.stop, r.step)
print(list(range(1, 2**62, 2**60)))
"#,
    );
}
