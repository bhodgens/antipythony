//! D2/D3 (P09-DICT-CORE-PRICING) — smi-key dict terminal DIFFERENTIAL
//! suite (crates/ap-run/tests/, new file; no existing suite edited).
//!
//! Runs the probe battery at tests/probes/dict_smi_terminal_probe.py
//! under FOUR engines, byte-comparing stdout AND rc SEPARATELY (never the
//! merged stream):
//!   1. reference CPython 3.14 (recorded EXPECTED bytes + live compare),
//!   2. antipythony tree tier   (APX_TIER=tree),
//!   3. antipythony adaptive    (APX_TIER=adaptive),
//! each of 2–3 ALSO re-run with the kill-switch OFF
//! (APX_DICT_SMI_TERMINAL=0): the smi terminal must be behavior-invisible
//! — OFF stdout == ON stdout == CPython stdout, rc 0 everywhere.
//!
//! Probe config travels through ENV VARS ONLY (D2_PROBE) — sys.argv is
//! not populated past argv[0] in this runtime.
//!
//! Recorded CPython 3.14.7 truth (host /opt/homebrew/bin/python3.14,
//! 2026-12-06; re-checked LIVE whenever the reference resolves).

use std::process::Command;

mod common;

const MODES: &[&str] = &[
    "hit_miss",
    "overwrite_first_key",
    "neg_hash_remap",
    "collapse_bool_float",
    "mixed_smi_str",
    "collisions",
    "del_reinsert",
    "build_dictcomp",
    "build_literal_dupes",
    "unhashable_keyerr",
    "keyerror_text",
    "big_int_keys",
];

fn expected(mode: &str) -> &'static str {
    match mode {
        "hit_miss" => "'a' 'b' 'c'\n'MISS' 'MISS'\n3\n",
        "overwrite_first_key" => "{7: 'two'} 1\n[7]\n",
        "neg_hash_remap" => "'neg' 'MISS'\n{-1: 'neg', 1: 'pos'} 2\n",
        "collapse_bool_float" => "{1: 'c'} 1\n{2: 'y'} 1\n{-0.0: 'z2'} 1\n",
        "mixed_smi_str" => "'seven' 'str7' 'a'\n'MISS' 'MISS'\n3 [7, '7', 'alpha']\n",
        "collisions" => "400 400 0\n'MISS'\n400\n",
        "del_reinsert" => "{19: 2, 27: 3} 'MISS'\n{19: 2, 27: 3, 11: 4} 3 [19, 27, 11]\n",
        "build_dictcomp" => "2000\n(0, 452758069687, 908170575135)\nTrue\n('t', 0, 2001)\n",
        "build_literal_dupes" => "{1: 'c', 2: 'b'} 2\n",
        "unhashable_keyerr" => {
            "TypeError: cannot use 'list' as a dict key (unhashable type: 'list')\n{1: 'a'}\n"
        }
        "keyerror_text" => "KeyError: 7\nNone\n",
        "big_int_keys" => "'big' 'smi' 2\n'big2' 2\n",
        _ => unreachable!("unknown mode"),
    }
}

fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let mut cmd = Command::new(bin);
    cmd.arg(probe_path()).env("D2_PROBE", mode);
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
    p.push("dict_smi_terminal_probe.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// Pinned gate: every mode's ap-run output (tree tier, terminal ON) matches
/// the recorded CPython 3.14.7 bytes + rc 0.
#[test]
fn d2_smi_terminal_pinned_on() {
    common::interpreter_gate();
    let bin = common::probe_bin_path();
    for mode in MODES {
        let (out, rc) = run_engine(&bin, mode, &[("APX_TIER", "tree")]);
        assert_eq!(
            out,
            expected(mode),
            "{mode}: tree-tier stdout diverges from the recorded CPython 3.14.7 bytes"
        );
        assert_eq!(rc, 0, "{mode}: tree-tier rc {rc} (expected 0)");
    }
}

/// Kill-switch differential (tree tier): APX_DICT_SMI_TERMINAL=0 must be
/// byte-identical to the default ON run AND to CPython (OFF == old body).
#[test]
fn d2_smi_terminal_killswitch_off_tree() {
    common::interpreter_gate();
    let bin = common::probe_bin_path();
    for mode in MODES {
        let (on_out, on_rc) = run_engine(&bin, mode, &[("APX_TIER", "tree")]);
        let (off_out, off_rc) = run_engine(
            &bin,
            mode,
            &[("APX_TIER", "tree"), ("APX_DICT_SMI_TERMINAL", "0")],
        );
        assert_eq!(off_out, on_out, "{mode}: kill-switch OFF != ON (tree)");
        assert_eq!(off_rc, on_rc, "{mode}: kill-switch OFF rc != ON rc (tree)");
        assert_eq!(
            off_out,
            expected(mode),
            "{mode}: kill-switch OFF diverges from CPython bytes"
        );
    }
}

/// Live differential: reference CPython vs tree vs adaptive, ON and OFF,
/// stdout and rc compared SEPARATELY per mode. Skip policy per tests/README
/// (SKIP without a reference; hard fail under AP_REQUIRE_REFERENCE=1).
#[test]
fn d2_smi_terminal_differential_live() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("D2_PROBE", mode);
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
            for (sw_val, sw_name) in [("1", "ON"), ("0", "OFF")] {
                let (out, rc) = run_engine(
                    &bin,
                    mode,
                    &[
                        ("APX_TIER", tier),
                        ("APX_DICT_SMI_TERMINAL", sw_val),
                    ],
                );
                assert_eq!(
                    out, ref_stdout,
                    "{mode}: {tier} tier kill-switch {sw_name} stdout diverges from live CPython"
                );
                assert_eq!(
                    rc, 0,
                    "{mode}: {tier} tier kill-switch {sw_name} rc {rc} != reference 0"
                );
            }
        }
    }
}
