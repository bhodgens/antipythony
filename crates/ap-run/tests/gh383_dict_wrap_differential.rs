//! gh #383 — STRICT-mode silent-wrap hazard on the widened dict-value
//! load DIFFERENTIAL suite (crates/ap-run/tests/, new file; no existing
//! suite edited).
//!
//! h_subscript_dict_t serves dict values through the FULL i64 domain;
//! strict-mode emit_typed_binop Add/Sub carry the "operands ≤2^59,
//! cannot wrap" contract. A dict value beyond the smi band routed
//! through a typed Subscript+Add region used to iadd-wrap SILENTLY (a
//! Class S wrong VALUE). The fix gates the widened load with the smi
//! range check in strict mode (out-of-band → twin, exact bigint
//! recompute); PERF mode is unchanged (its P1 contract is the
//! overflow-checked full-i64 ops).
//!
//! Runs the probe battery at tests/probes/gh383_dict_wrap.py under
//! THREE engines, byte-comparing stdout AND rc SEPARATELY:
//!   1. reference CPython 3.14 (recorded EXPECTED bytes + live compare),
//!   2. antipythony tree tier  (APX_TIER=tree),
//!   3. antipythony adaptive   (APX_TIER=adaptive) — the widened seam
//!      fires here; the wrap shapes MUST answer CPython-exact.
//!
//! Probe config travels through ENV VARS ONLY (W383_PROBE).

use std::process::Command;

mod common;

/// The 5 probe modes (the issue-body repro shape + domain edges).
const MODES: &[&str] = &["wrap", "wrap_sub", "wrap_bigkey", "smi_ok", "wrap_aug"];

/// Recorded CPython 3.14.7 truth bytes (host: /opt/homebrew/bin/python3.14).
/// 2**62 + 1 = 4611686018427387905 — past the smi band, a Big answer; a
/// silent i64 wrap would print a NEGATIVE number here instead.
fn expected(mode: &str) -> &'static str {
    match mode {
        "wrap" => "4611686018427387905\n",
        "wrap_sub" => "4611686018427387905\n4611686018427387910\n4611686018427387910\n",
        "wrap_bigkey" => "4611686018427387914\n",
        "smi_ok" => "11\n",
        "wrap_aug" => "4611686018427387907\n",
        _ => unreachable!("unknown mode"),
    }
}

fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let mut cmd = Command::new(bin);
    cmd.arg(probe_path()).env("W383_PROBE", mode);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let out = common::fenced_output(&mut cmd);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// Absolute path of the battery probe (checked into the repo, not temp).
fn probe_path() -> std::path::PathBuf {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("tests");
    p.push("probes");
    p.push("gh383_dict_wrap.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// Pinned gate: every mode's ap-run output (adaptive tier — the widened
/// seam + typed regions fire here) matches the recorded CPython 3.14.7
/// bytes + rc 0. Runs with or without a reference interpreter.
#[test]
fn gh383_no_silent_wrap_pinned() {
    common::interpreter_gate();
    let bin = common::probe_bin_path();
    for mode in MODES {
        let (out, rc) = run_engine(&bin, mode, &[("APX_TIER", "adaptive")]);
        assert_eq!(
            out,
            expected(mode),
            "{mode}: adaptive-tier stdout diverges from the recorded CPython 3.14.7 bytes (silent wrap?)"
        );
        assert_eq!(rc, 0, "{mode}: adaptive-tier rc {rc} (expected 0)");
    }
}

/// Live differential: reference CPython vs tree vs adaptive, stdout and
/// rc compared SEPARATELY per mode.
#[test]
fn gh383_no_silent_wrap_differential_live() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("W383_PROBE", mode);
        let ref_out = ref_cmd.output().expect("spawn reference python3.14");
        assert!(
            ref_out.status.success(),
            "{mode}: reference CPython failed: {}",
            String::from_utf8_lossy(&ref_out.stderr)
        );
        let ref_stdout = String::from_utf8_lossy(&ref_out.stdout).into_owned();
        assert_eq!(
            ref_stdout,
            expected(mode),
            "{mode}: live CPython drifted from the recorded bytes"
        );

        for tier in ["tree", "adaptive"] {
            let (out, rc) = run_engine(&bin, mode, &[("APX_TIER", tier)]);
            assert_eq!(
                out, ref_stdout,
                "{mode}: {tier} tier stdout diverges from live CPython"
            );
            assert_eq!(rc, 0, "{mode}: {tier} tier rc {rc} != reference 0");
        }
    }
}
