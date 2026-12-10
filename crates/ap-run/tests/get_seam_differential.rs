//! gh #196 Stage B-prime sibling — the dict.get() typed-seam
//! DIFFERENTIAL battery (~13 shapes x 3 configs), byte-exact vs
//! CPython 3.14 (the dict_build_region_differential.rs pattern:
//! subprocess executor, fenced, gated on the reference interpreter).
//!
//! Configs per shape: tree tier / adaptive tier / adaptive +
//! APX_NO_RAW_GET=1 (the kill-switch — must be stdout-identical with
//! plain adaptive: a guaranteed-boxed binary).
//!
//! EXCLUDED (recorded, not pinned): unhashable-key rows (gh #266
//! sibling owns the fix), arity/kwargs rows (Class-S composed-route
//! divergences — see the spec §4 decisions).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::process::Command;

mod common;

/// The ~13 battery shapes (`GET_PROBE` env selects; see get_seam_probe.py).
const MODES: &[&str] = &[
    "hit_smi",
    "hit_big",
    "miss_1arg",
    "miss_2arg",
    "none_value",
    "default_object_identity",
    "default_none_explicit",
    "negative_keys",
    "key_2p62",
    "loop_2arg_fused",
    "loop_1arg_fused",
    "rebound_receiver",
    "nondict_receiver",
    "stored_vs_miss",
];

fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let probe_path = probe_path();
    let mut cmd = Command::new(bin);
    cmd.arg(&probe_path).env("GET_PROBE", mode);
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
    p.push("get_seam_probe.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// The gate: every mode x config matches live CPython 3.14 byte-for-byte
/// (stdout AND rc separately), kill-switch included.
#[test]
fn get_seam_differential_battery() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        // Reference (megabytes; no heavy lock needed).
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("GET_PROBE", mode);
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

        // 2. adaptive tier (the seam fires here).
        let (adapt_out, adapt_rc) = run_engine(&bin, mode, &[("APX_TIER", "adaptive")]);
        assert_eq!(adapt_out, ref_stdout, "{mode}: ADAPTIVE tier diverges");
        assert_eq!(adapt_rc, 0, "{mode}: ADAPTIVE tier rc {adapt_rc}");

        // 3. adaptive + kill-switch: byte-identical with plain adaptive.
        let (kill_out, kill_rc) = run_engine(
            &bin,
            mode,
            &[("APX_TIER", "adaptive"), ("APX_NO_RAW_GET", "1")],
        );
        assert_eq!(kill_out, ref_stdout, "{mode}: APX_NO_RAW_GET=1 diverges");
        assert_eq!(kill_rc, 0, "{mode}: APX_NO_RAW_GET=1 rc {kill_rc}");
    }
}
