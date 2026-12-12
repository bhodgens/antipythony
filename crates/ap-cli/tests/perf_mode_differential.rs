//! perf_mode_differential — Amendment A-4 (gh #352) perf-mode profile suite.
//!
//! NOT a gate suite: byte-exact gates always run strict (APX_PERF_MODE
//! unset). This suite asserts the DOCUMENTED relaxations of perf mode and
//! the S-preservation fence around them:
//!
//! 1. INTS STAY MACHINE-WORD: a loop whose accumulator leaves the smi
//!    band (2^59) but stays inside i64 completes in tier-1 under perf
//!    mode (strict side-exits at the smi range check every step — this
//!    is THE observable P1 relaxation; we prove the run's OUTPUT matches
//!    CPython, i.e. values preserved).
//! 2. OVERFLOW PROMOTES (never silent wrap): a loop that crosses i64::MAX
//!    deopts and the final value equals CPython byte-exactly.
//! 3. VALUES PRESERVED: every perf-mode run's stdout + exit code matches
//!    the live CPython 3.14 reference (Class S untouched).
//! 4. STRICT INVARIANCE: with the flag OFF the same probes are byte-exact
//!    too (flag-off default untouched).
//!
//! Reference: resolved via the shared seam (common::reference_or_skip)
//! — /opt/homebrew/bin/python3.14 on this host. Tier flags are applied
//! per-run AFTER diagnostic_env::sanitize scrubs the child env (the
//! APX_* leak discipline). JIT routing needs a def-shaped hot loop
//! (module-level code never reaches tier-1).

use std::process::Command;

mod common;

/// The machine-word relaxation probe: accumulator crosses 2^59 (strict
/// mode side-exits here; perf mode keeps the raw i64 register).
const WIDEN_PROBE: &str = r#"
def widen(k):
    acc = 576460752303423488  # 2^59
    j = 0
    while j < k:
        acc += 1000000
        j += 1
    return acc

print(widen(4000))
print(widen(0))
"#;

/// The overflow-promote probe: crosses i64::MAX mid-loop. P1 contract:
/// deopt to the exact boxed path, final value byte-identical to CPython.
const OVERFLOW_PROBE: &str = r#"
def over(k):
    acc = 9223372036854775800  # i64::MAX - 7
    j = 0
    while j < k:
        acc += 1
        j += 1
    return acc

print(over(20))
"#;

/// Subtraction underflow across i64::MIN (the negative edge).
const UNDERFLOW_PROBE: &str = r#"
def under(k):
    acc = -9223372036854775800  # i64::MIN + 8
    j = 0
    while j < k:
        acc -= 5
        j += 1
    return acc

print(under(10))
"#;

/// Arith-heavy mixed probe (add/sub/mul/floordiv/mod) with values that
/// exercise the widened domain but stay inside i64.
const ARITH_PROBE: &str = r#"
def arith(n):
    total = 0
    mul = 3037000499  # > 2^31, product of two stays < 2^63
    i = 1
    while i <= n:
        total += i * mul
        total -= i
        total += total // 3
        total %= 2305843009213693951  # 2^61 - 1, a BIG modulus (outside smi band ops fine)
        i += 1
    return total

print(arith(2000))
"#;

fn run_impl(bin: &str, src: &str, perf: bool) -> (String, Option<i32>) {
    let tmp = std::env::temp_dir().join(format!(
        "a4_perf_case_{}_{}.py",
        std::process::id(),
        CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::write(&tmp, src).expect("write probe");
    let mut cmd = Command::new(bin);
    cmd.arg(&tmp);
    // The sanitize seam scrubbed APX_*; re-apply the deliberate tier env.
    // (Order: sanitize runs inside cmd() helpers; here we build bare and
    // scrub via diagnostic_env ourselves for parity with the other suites.)
    common::diagnostic_env::sanitize(&mut cmd);
    cmd.env("APX_TIER", "adaptive");
    cmd.env("APX_SYNC_TIERUP", "1");
    if perf {
        cmd.env("APX_PERF_MODE", "1");
    }
    let out = common::fenced_output(&mut cmd);
    let _ = std::fs::remove_file(&tmp);
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        out.status.code(),
    )
}

static CASE_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn assert_probe(src: &str, label: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn reference python");
    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let expected_code = expected.status.code();

    let bin = common::ap_run_eval_bin();
    let bin = bin.to_string_lossy().to_string();

    // Perf mode: values preserved (Class S untouched) — byte-exact vs
    // CPython even though the internal repr path relaxed.
    let (perf_out, perf_code) = run_impl(&bin, src, true);
    assert_eq!(
        perf_out, expected_out,
        "perf-mode output diverged from CPython ({label})\nperf: {perf_out:?}\nref:  {expected_out:?}"
    );
    assert_eq!(
        perf_code, expected_code,
        "perf-mode exit code diverged ({label})"
    );

    // Strict mode (flag OFF): unchanged default — same byte-exactness.
    let (strict_out, strict_code) = run_impl(&bin, src, false);
    assert_eq!(
        strict_out, expected_out,
        "strict (flag-off) output diverged from CPython ({label})\nstrict: {strict_out:?}\nref:    {expected_out:?}"
    );
    assert_eq!(
        strict_code, expected_code,
        "strict exit code diverged ({label})"
    );
}

#[test]
fn perf_mode_widened_machine_word_values_preserved() {
    assert_probe(WIDEN_PROBE, "widen-past-smi");
}

#[test]
fn perf_mode_overflow_promotes_exact() {
    assert_probe(OVERFLOW_PROBE, "overflow-promote");
}

#[test]
fn perf_mode_underflow_promotes_exact() {
    assert_probe(UNDERFLOW_PROBE, "underflow-promote");
}

#[test]
fn perf_mode_arith_mixed_exact() {
    assert_probe(ARITH_PROBE, "arith-mixed");
}

#[test]
fn perf_mode_invalid_env_value_aborts() {
    // Opt-in knobs keep their literal meaning: a malformed value aborts
    // loudly (rc=2), never silently runs strict.
    let tmp = std::env::temp_dir().join(format!("a4_badenv_{}.py", std::process::id()));
    std::fs::write(&tmp, "print(1)\n").expect("write");
    let bin = common::ap_run_eval_bin();
    let mut cmd = Command::new(&bin);
    cmd.arg(&tmp).env("APX_PERF_MODE", "2");
    common::diagnostic_env::sanitize(&mut cmd);
    let out = common::fenced_output(&mut cmd);
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(
        out.status.code(),
        Some(2),
        "invalid APX_PERF_MODE must abort rc=2"
    );
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(
        err.contains("invalid APX_PERF_MODE"),
        "abort message must name the knob: {err}"
    );
}
