//! gh #184 differential — AugAssign (`+=`) in hot loops must take the JIT
//! path, byte-exact vs CPython 3.14, with the list-`+=` aliasing identity
//! preserved.
//!
//! The issue (2026-12-01): `acc += len(s)` inside a `while` loop
//! lower-REJECTED from the JIT (`unsupported IR node: AugAssign`), falling
//! back to the tree-walker — correct but slower. The AugAssign lowering
//! (P09 tier-1 Stage B, Inst::AugOp through the shared aug_binop_value
//! body) landed; these pins hold it:
//!
//! 1. JIT-EXERCISE: the issue's probe shape (`acc += len(s)` inside a
//!    while loop, function-local named workload) must COMPILE under the
//!    adaptive tier — `[TIER-STATS] compiles>=1 fallbacks=0` (and the
//!    `[TIER] fn workload compiled` debug marker) — never the
//!    unsupported-IR fallback.
//! 2. BYTE-EXACT: the probe's output matches the live CPython 3.14
//!    reference under BOTH the tree tier and the adaptive (JIT) tier.
//! 3. ALIASING IDENTITY (S-03-26 in-place protocol): `l1 = [1]; l2 = l1;
//!    l1 += [2]` — l2 must observe the mutation AND `l2 is l1` must be
//!    True (list.__iadd__ returns self, same identity), byte-exact vs
//!    CPython under both tiers. This pin found a REAL bug: the JIT's
//!    h_compare CMP_IS arm (a_ptr_eq) was missing every Gc-backed
//!    container arm, so `x is y` over lists was unconditionally False in
//!    JIT'd bodies.
//!
//! Harness: tests/common seam (reference discovery, fence, APX_* scrub),
//! same discipline as gh206/gh230. APX_TIER / APX_TIER_STATS are scrubbed
//! by diagnostic_env::sanitize, so each tier run re-applies them
//! explicitly.

use std::process::Command;

mod common;

/// The issue's probe shape: function-local named workload, `acc +=
/// len(s)` inside a while loop (plus `s += "x"` — the str-aug neighbor
/// the same lowering serves).
const ISSUE_PROBE: &str = r#"
def workload(items):
    acc = 0
    s = ""
    i = 0
    while i < len(items):
        acc += len(s)
        s += "x"
        i += 1
    return acc, len(s)

print(workload(["a"] * 3))
"#;

/// The list-iadd aliasing identity probe (CPython 3.14.7 semantics:
/// `l1 += [2]` mutates in place, `l2 is l1` True; the `l1 = l1 + [2]`
/// spelling REBINDS and must be False — both pinned against CPython).
const IDENTITY_PROBE: &str = r#"
def aug(n):
    l1 = [1]
    l2 = l1
    i = 0
    while i < n:
        l1 += [2]
        i += 1
    return (l2, l2 is l1)

def plain(n):
    l1 = [1]
    l2 = l1
    i = 0
    while i < n:
        l1 = l1 + [2]
        i += 1
    return (l2, l2 is l1)

a = aug(3)
p = plain(3)
print(a[0], a[1])
print(p[0], p[1])
"#;

/// Run `src` under the given tier env and return (stdout, stderr, rc).
fn run_impl(src: &str, tier: Option<&str>, stats: bool) -> (String, String, i32) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh184_augassign_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    let mut cmd = Command::new(bin);
    if let Some(t) = tier {
        cmd.arg("--tier").arg(t);
    }
    cmd.arg(&tmp);
    if stats {
        cmd.env("APX_TIER_STATS", "1").env("APX_TIER_DEBUG", "1");
    }
    let out = common::fenced_output(&mut cmd);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// CPython reference output (skip-safe via tests/common discovery).
fn reference_stdout(src: &str) -> Option<String> {
    let py = common::reference_or_skip()?;
    let out = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    assert_eq!(
        out.status.code(),
        Some(0),
        "reference run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Gate 1: the issue's probe shape COMPILES under the adaptive tier —
/// `[TIER-STATS] compiles>=1 fallbacks=0` and the `[TIER] fn workload
/// compiled` marker. The `unsupported IR node: AugAssign` fallback shape
/// (fallbacks>=1 with compiles==0) must never come back.
#[test]
fn gh184_augassign_jit_path_is_exercised() {
    common::interpreter_gate();
    let (_out, err, rc) = run_impl(ISSUE_PROBE, Some("adaptive"), true);
    assert_eq!(rc, 0, "probe rc under adaptive: stderr={err}");
    assert!(
        !err.contains("unsupported IR node"),
        "lower-reject resurrected: {err}"
    );
    assert!(
        err.contains("[TIER] fn workload compiled"),
        "the issue's workload never compiled under adaptive — stderr:\n{err}"
    );
    let stats = err
        .lines()
        .find(|l| l.starts_with("[TIER-STATS]"))
        .unwrap_or_else(|| panic!("no [TIER-STATS] line on stderr:\n{err}"));
    // compiles=1 fallbacks=0 execs>=1
    let compiles: u64 = stats
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("compiles=").and_then(|v| v.parse().ok()))
        .expect("[TIER-STATS] compiles field");
    let fallbacks: u64 = stats
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("fallbacks=").and_then(|v| v.parse().ok()))
        .expect("[TIER-STATS] fallbacks field");
    let execs: u64 = stats
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("execs=").and_then(|v| v.parse().ok()))
        .expect("[TIER-STATS] execs field");
    assert!(
        compiles >= 1 && fallbacks == 0 && execs >= 1,
        "JIT-exercise gate: compiled body must run, got `{stats}`"
    );
}

/// Gate 2: the issue probe's stdout is byte-exact vs CPython 3.14 under
/// BOTH tiers (tree and adaptive/JIT).
#[test]
fn gh184_augassign_byte_exact_both_tiers() {
    common::interpreter_gate();
    let Some(expected) = reference_stdout(ISSUE_PROBE) else {
        return;
    };
    for tier in [None, Some("adaptive")] {
        let (out, err, rc) = run_impl(ISSUE_PROBE, tier, false);
        assert_eq!(rc, 0, "probe rc tier={tier:?}: {err}");
        assert_eq!(
            out, expected,
            "stdout mismatch tier={tier:?}\n-- expected --\n{expected}-- actual --\n{out}"
        );
    }
}

/// Gate 3: the list-iadd aliasing identity — in-place mutation observed
/// through the aliased name, `l2 is l1` True for `+=`, False for the
/// plain spelling — byte-exact vs CPython under both tiers. The
/// adaptive-tier row is the pin that failed before the a_ptr_eq
/// container-arm fix.
#[test]
fn gh184_list_iadd_identity_both_tiers() {
    common::interpreter_gate();
    let Some(expected) = reference_stdout(IDENTITY_PROBE) else {
        return;
    };
    for tier in [None, Some("adaptive")] {
        let (out, err, rc) = run_impl(IDENTITY_PROBE, tier, false);
        assert_eq!(rc, 0, "identity probe rc tier={tier:?}: {err}");
        assert_eq!(
            out, expected,
            "identity stdout mismatch tier={tier:?}\n-- expected --\n{expected}-- actual --\n{out}"
        );
        assert!(
            out.contains("True") && out.contains("False"),
            "identity probe must exercise both spellings' outcomes tier={tier:?}: {out}"
        );
    }
}
