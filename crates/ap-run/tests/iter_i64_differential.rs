//! gh #268 wall 2 — iter YIELD i64-domain classification: DIFFERENTIAL
//! battery (8 shapes x 4 configs), byte-exact vs CPython 3.14 (the
//! get_seam_differential.rs pattern: subprocess executor, fenced, gated on
//! the reference interpreter).
//!
//! Configs per shape: tree tier / adaptive tier (the widened classification
//! fires here) / adaptive + APX_NO_RAW_ITER=1 / adaptive + APX_NO_RAW_ITER=1
//! + APX_NO_RAW_GETITEM=1. The kill-switch pair guarantees the BOXED route:
//! the widened YIELD arm serves the i64 loop values there too, so all four
//! configs must be stdout-identical — the config matrix isolates the raw
//! seam's contribution while proving the widened boxed arm alone is exact.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::process::Command;

mod common;

/// The 10 battery shapes (`ITERI64_PROBE` env selects; see iter_i64_loop.py).
const MODES: &[&str] = &[
    "dict_bigkeys",
    "dict_bigkeys_miss",
    "list_i64",
    "range_big",
    "mixed",
    "beyond",
    "mutation",
    "strvals",
    "band_compose",
    "gate_band",
];

fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let probe_path = probe_path();
    let mut cmd = Command::new(bin);
    cmd.arg(&probe_path).env("ITERI64_PROBE", mode);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let out = common::fenced_output(&mut cmd);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

fn probe_path() -> std::path::PathBuf {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("tests");
    p.push("probes");
    p.push("iter_i64_loop.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// The gate: every mode x config matches live CPython 3.14 byte-for-byte
/// (stdout AND rc separately), kill-switch configs included.
#[test]
fn iter_i64_differential_battery() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        // Reference (megabytes; no heavy lock needed).
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("ITERI64_PROBE", mode);
        let ref_out = ref_cmd.output().expect("spawn reference python3.14");
        assert!(
            ref_out.status.success(),
            "{mode}: reference CPython failed: {}",
            String::from_utf8_lossy(&ref_out.stderr)
        );
        let ref_stdout = String::from_utf8_lossy(&ref_out.stdout);

        // 1. tree tier.
        let (tree_out, tree_rc) = run_engine(&bin, mode, &[("APX_TIER", "tree")]);
        assert_eq!(tree_out, ref_stdout, "{mode}: TREE tier diverges");
        assert_eq!(tree_rc, 0, "{mode}: TREE tier rc {tree_rc}");

        // 2. adaptive tier (the widened classification fires here).
        let (adapt_out, adapt_rc) = run_engine(&bin, mode, &[("APX_TIER", "adaptive")]);
        assert_eq!(adapt_out, ref_stdout, "{mode}: ADAPTIVE tier diverges");
        assert_eq!(adapt_rc, 0, "{mode}: ADAPTIVE tier rc {adapt_rc}");

        // 3. adaptive + APX_NO_RAW_ITER=1 (raw iter seam off).
        let (kill_out, kill_rc) = run_engine(
            &bin,
            mode,
            &[("APX_TIER", "adaptive"), ("APX_NO_RAW_ITER", "1")],
        );
        assert_eq!(kill_out, ref_stdout, "{mode}: APX_NO_RAW_ITER=1 diverges");
        assert_eq!(kill_rc, 0, "{mode}: APX_NO_RAW_ITER=1 rc {kill_rc}");

        // 4. adaptive + both kill switches (the guaranteed-boxed pair).
        let (kill2_out, kill2_rc) = run_engine(
            &bin,
            mode,
            &[
                ("APX_TIER", "adaptive"),
                ("APX_NO_RAW_ITER", "1"),
                ("APX_NO_RAW_GETITEM", "1"),
            ],
        );
        assert_eq!(
            kill2_out, ref_stdout,
            "{mode}: APX_NO_RAW_ITER=1+APX_NO_RAW_GETITEM=1 diverges"
        );
        assert_eq!(kill2_rc, 0, "{mode}: both kill switches rc {kill2_rc}");
    }
}
