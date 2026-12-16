//! gh #268 wall 4 — raw-pull to non-dict iterables: DIFFERENTIAL battery
//! (13 shapes x 3 configs), byte-exact vs CPython 3.14 (the
//! iter_i64_differential.rs pattern: subprocess executor, fenced, gated on
//! the reference interpreter).
//!
//! Configs per shape: tree tier / adaptive tier (the extended claim fires
//! here) / adaptive + APX_NO_RAW_ITER=1 (the kill switch — the whole raw
//! install off; no new per-family switch was priced). All three configs
//! must be stdout-identical with CPython: the raw claim is a pure
//! path-selection delta, never a semantics delta.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::process::Command;

mod common;

/// The 13 battery shapes (`RAWPULL_PROBE` env selects; see
/// probes/rawpull_nondict.py).
const MODES: &[&str] = &[
    "list_smi",
    "tuple_smi",
    "range_smi",
    "range_desc",
    "list_i64mixed",
    "range_min_window",
    "list_mixed_type",
    "list_min_element",
    "list_mutate_append",
    "list_mutate_shrink",
    "set_mutate",
    "nested_loops",
    "break_repull",
];

fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let probe_path = probe_path();
    let mut cmd = Command::new(bin);
    cmd.arg(&probe_path).env("RAWPULL_PROBE", mode);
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
    p.push("rawpull_nondict.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// The gate: every mode x config matches live CPython 3.14 byte-for-byte
/// (stdout AND rc separately), kill-switch config included.
#[test]
fn rawpull_nondict_differential() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        // Reference (megabytes; no heavy lock needed).
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("RAWPULL_PROBE", mode);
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

        // 2. adaptive tier (the extended claim fires here).
        let (adapt_out, adapt_rc) = run_engine(&bin, mode, &[("APX_TIER", "adaptive")]);
        assert_eq!(adapt_out, ref_stdout, "{mode}: ADAPTIVE tier diverges");
        assert_eq!(adapt_rc, 0, "{mode}: ADAPTIVE tier rc {adapt_rc}");

        // 3. adaptive + APX_NO_RAW_ITER=1 (raw iter seam off — the
        //    guaranteed-boxed mode; no new per-family kill switch).
        let (kill_out, kill_rc) = run_engine(
            &bin,
            mode,
            &[("APX_TIER", "adaptive"), ("APX_NO_RAW_ITER", "1")],
        );
        assert_eq!(kill_out, ref_stdout, "{mode}: APX_NO_RAW_ITER=1 diverges");
        assert_eq!(kill_rc, 0, "{mode}: APX_NO_RAW_ITER=1 rc {kill_rc}");
    }
}
