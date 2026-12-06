//! D4 (P09-DICT-CORE-PRICING) — dict.build typed region DIFFERENTIAL
//! suite (crates/ap-run/tests/, new file; no existing suite edited).
//!
//! Runs the probe battery at tests/probes/dict_build_region.py under
//! THREE engines and byte-compares stdout AND rc SEPARATELY (never the
//! merged stream):
//!   1. reference CPython 3.14 (recorded EXPECTED bytes + live compare),
//!   2. antipythony tree tier  (APX_TIER=tree),
//!   3. antipythony adaptive   (APX_TIER=adaptive).
//!
//! Probe config travels through ENV VARS ONLY (D4_PROBE) — sys.argv is
//! not populated past argv[0] in this runtime.
//!
//! Shapes covered (CPython 3.14.7 truth recorded per mode): basic
//! dictcomp order/values, str keys, duplicate keys (later-wins +
//! first-position), rehash past the 2/3-load boundary (order preserved),
//! mixed key types, key/value expression evaluation order, dict-literal
//! displays, comprehension filters, nested for-clauses, NON-dict store
//! targets (list assignment + IndexError + tuple TypeError), function vs
//! module level, unhashable keys, None keys/values.
//!
//! Known pre-existing divergence (base-commit, NOT introduced by D4):
//! the unhashable-key TypeError text — ours "unhashable type: 'list'",
//! CPython "cannot use 'list' as a dict key (unhashable type: 'list')"
//! — probed identical on base abba4646; the `unhashable_key` mode is
//! EXCLUDED from the byte gates here and pinned in its own test as a
//! documented divergence, both sides rc 0.

use std::process::Command;

mod common;

/// The 13 probe modes. `unhashable_key` is the documented-divergence mode.
const MODES: &[&str] = &[
    "basic",
    "str_keys",
    "dup_keys",
    "rehash",
    "mixed_types",
    "value_exprs",
    "dict_literal",
    "filtered",
    "nested_loops",
    "non_dict_target",
    "func_vs_module",
    "unhashable_key",
    "none_values",
];

/// Recorded CPython 3.14.7 truth bytes (host: /opt/homebrew/bin/python3.14).
fn expected(mode: &str) -> &'static str {
    match mode {
        "basic" => "5\n[(3, 30), (1, 10), (2, 20), (5, 50), (4, 40)]\n",
        "str_keys" => "3\n[('alpha', 5), ('beta', 4), ('gamma', 5)]\n",
        "dup_keys" => {
            "3\n[(1, 1), (2, 2), (3, 3)]\n[(7, 'v2'), (8, 'v4'), (9, 'v3')]\n"
        }
        "rehash" => concat!(
            "64\n",
            "[(0, 0), (1, 2), (2, 4), (3, 6), (4, 8), (5, 10), (6, 12), (7, 14)]\n",
            "[(56, 112), (57, 114), (58, 116), (59, 118), (60, 120), (61, 122), (62, 124), (63, 126)]\n",
            "4032\n",
        ),
        "mixed_types" => {
            "5\n[(1, '1'), ('two', 'two'), ((3, 4), '(3, 4)'), (5, '5'), ('six', 'six')]\n"
        }
        "value_exprs" => "[(0, 0), (1, 1), (2, 4)]\n['k0', 'v0', 'k1', 'v1', 'k2', 'v2']\n",
        "dict_literal" => "3\n[(1, 'a'), (2, 'b'), (3, 'c')]\n[(1, 'z'), (2, 'y')]\n",
        "filtered" => "5\n[(0, 0), (2, 6), (4, 12), (6, 18), (8, 24)]\n",
        "nested_loops" => "6\n[(0, (0, 0)), (1, (0, 1)), (10, (1, 0)), (11, (1, 1))]\n",
        "non_dict_target" => concat!(
            "[0, 100, 200]\n",
            "IndexError: list assignment index out of range\n",
            "TypeError: 'tuple' object does not support item assignment\n",
        ),
        "func_vs_module" => "[(4, -4), (5, -5), (6, -6)]\n[(10, 11), (20, 21)]\n",
        "unhashable_key" => {
            // DIVERGENCE (documented, pre-existing on base): ours
            // "TypeError: unhashable type: 'list'"; CPython's longer text.
            "TypeError: unhashable type: 'list'\n"
        }
        "none_values" => "3\n[(1, None), (2, None), (3, None)]\n[(None, 0), (1, 1)]\n",
        _ => unreachable!("unknown mode"),
    }
}

/// Run one engine on the battery probe with a mode. Returns (stdout, rc).
fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let probe_path = probe_path();
    let mut cmd = Command::new(bin);
    cmd.arg(&probe_path).env("D4_PROBE", mode);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    // Fenced: RSS cap + deadline + cross-process heavy lock + env scrub.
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
    p.push("dict_build_region.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// Pinned gate: every mode's ap-run output (tree tier) matches the recorded
/// CPython 3.14.7 bytes + rc 0. Runs with or without a reference interpreter.
#[test]
fn d4_dict_build_boundary_pinned() {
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

/// Live differential: reference CPython vs tree vs adaptive, stdout and rc
/// compared SEPARATELY per mode. The documented unhashable-key text
/// divergence (pre-existing on base) pins rc 0 both sides and is excluded
/// from the byte gate in the live compare (its own test pins the bytes).
#[test]
fn d4_dict_build_differential_live() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        if *mode == "unhashable_key" {
            continue; // documented divergence — pinned separately below
        }
        // Reference (megabytes; no heavy lock needed).
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("D4_PROBE", mode);
        let ref_out = ref_cmd.output().expect("spawn reference python3.14");
        assert!(
            ref_out.status.success(),
            "{mode}: reference CPython failed: {}",
            String::from_utf8_lossy(&ref_out.stderr)
        );
        let ref_stdout = String::from_utf8_lossy(&ref_out.stdout);
        assert_eq!(
            ref_stdout,
            expected(mode),
            "{mode}: live CPython drifted from the recorded bytes"
        );

        // Tree tier.
        let (tree_out, tree_rc) = run_engine(&bin, mode, &[("APX_TIER", "tree")]);
        assert_eq!(
            tree_out, ref_stdout,
            "{mode}: TREE tier stdout diverges from live CPython"
        );
        assert_eq!(tree_rc, 0, "{mode}: TREE tier rc {tree_rc} != reference 0");

        // Adaptive tier.
        let (adapt_out, adapt_rc) = run_engine(&bin, mode, &[("APX_TIER", "adaptive")]);
        assert_eq!(
            adapt_out, ref_stdout,
            "{mode}: ADAPTIVE tier stdout diverges from live CPython"
        );
        assert_eq!(
            adapt_rc, 0,
            "{mode}: ADAPTIVE tier rc {adapt_rc} != reference 0"
        );
    }
}

/// The documented pre-existing divergence: the unhashable-key TypeError
/// text (ours shorter than CPython's; probed identical on base abba4646).
/// Pins OUR bytes + rc 0 on both tiers so a NEW divergence cannot hide
/// behind the exclusion above.
#[test]
fn d4_unhashable_key_documented_divergence() {
    common::interpreter_gate();
    let bin = common::probe_bin_path();
    let want = expected("unhashable_key");
    for tier in ["tree", "adaptive"] {
        let (out, rc) = run_engine(&bin, "unhashable_key", &[("APX_TIER", tier)]);
        assert_eq!(
            out,
            want.to_string(),
            "unhashable_key ({tier}): stdout drifted from the RECORDED divergence"
        );
        assert_eq!(rc, 0, "unhashable_key ({tier}): rc {rc}");
    }
}
