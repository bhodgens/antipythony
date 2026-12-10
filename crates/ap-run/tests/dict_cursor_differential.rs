//! D1 (P09-DICT-CORE-PRICING) — dict.iter epoch-validated cursor
//! DIFFERENTIAL suite (crates/ap-run/tests/, new file; no existing suite
//! edited — issue172/issue175b pins untouched).
//!
//! Runs the probe battery at tests/probes/dict_cursor_mutation.py under
//! THREE engines and byte-compares stdout AND rc SEPARATELY (never the
//! merged stream):
//!   1. reference CPython 3.14 (recorded EXPECTED bytes + live compare),
//!   2. antipythony tree tier  (APX_TIER=tree),
//!   3. antipythony adaptive   (APX_TIER=adaptive).
//!
//! Probe config travels through ENV VARS ONLY (D1_PROBE) — sys.argv is
//! not populated past argv[0] in this runtime.
//!
//! Boundary contract (probed live on CPython 3.14.7, 2026-12-05):
//!   set_new / del / popitem / clear / sticky / before_first_pull
//!       -> RuntimeError('dictionary changed size during iteration')
//!          at the NEXT pull, sticky forever (di_used = -1)
//!   set_existing / pop_absent / del_reinsert -> NO error, iteration
//!          continues (size unchanged; CPython compares di_used only)
//!   after_exhaustion / empty / reiter -> clean StopIteration shapes,
//!          the exhausted iterator is DISARMED (di->di_dict = NULL)
//!   loop_set_existing -> the classic legal overwrite shape completes
//!   loop_del          -> the classic del-mid-loop shape raises mid-body

use std::process::Command;

mod common;

/// The 14 probe modes. Each produces a multi-line truth table.
const MODES: &[&str] = &[
    "set_new",
    "set_existing",
    "del",
    "popitem",
    "pop_absent",
    "clear",
    "del_reinsert",
    "sticky",
    "before_first_pull",
    "after_exhaustion",
    "empty",
    "reiter",
    "loop_set_existing",
    "loop_del",
];

/// Recorded CPython 3.14.7 truth bytes (host: /opt/homebrew/bin/python3.14,
/// 2026-12-05). Pinned FIRST so a missing/moved reference still gates the
/// RuntimeError boundary; compared LIVE whenever the reference resolves.
fn expected(mode: &str) -> &'static str {
    match mode {
        "set_new" => "first='a'\npull0=RuntimeError:dictionary changed size during iteration\n",
        "set_existing" => {
            "first='a'\npull0='b'\npull1='c'\npull2='d'\nb_now=99\n"
        }
        "del" => "first='a'\npull0=RuntimeError:dictionary changed size during iteration\n",
        "popitem" => "first='a'\npull0=RuntimeError:dictionary changed size during iteration\n",
        "pop_absent" => {
            "first='a'\npop_res=None\npull0='b'\npull1='c'\npull2='d'\n"
        }
        "clear" => "first='a'\npull0=RuntimeError:dictionary changed size during iteration\n",
        "del_reinsert" => "first='a'\npull0='b'\npull1='c'\npull2='e'\n",
        "sticky" => concat!(
            "first='a'\n",
            "pull0=RuntimeError:dictionary changed size during iteration\n",
            "pull1=RuntimeError:dictionary changed size during iteration\n",
            "pull2=RuntimeError:dictionary changed size during iteration\n",
            "pull3=RuntimeError:dictionary changed size during iteration\n",
            "after_restore=RuntimeError:dictionary changed size during iteration\n",
        ),
        "before_first_pull" => {
            "first='a'\npull0=RuntimeError:dictionary changed size during iteration\n"
        }
        "after_exhaustion" => {
            "first='a'\nloop_count=4\nrepull=RuntimeError:dictionary changed size during iteration\n"
        }
        "empty" => "first='a'\nempty_count=0\nafter_grow=['x']\n",
        "reiter" => "first='a'\ns1=['a', 'b', 'c', 'd']\ns2=['a', 'b', 'c', 'd']\n",
        "loop_set_existing" => {
            "first='a'\ncompleted=[('a', 100), ('b', 200), ('c', 300), ('d', 400)]\n"
        }
        "loop_del" => "first='a'\nseen=['a', 'b', 'c', 'd']\nerr=None\n",
        _ => unreachable!("unknown mode"),
    }
}

/// Run one engine on the battery probe with a mode. Returns (stdout, rc).
fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let probe_path = probe_path();
    let mut cmd = Command::new(bin);
    cmd.arg(&probe_path).env("D1_PROBE", mode);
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
    p.push("dict_cursor_mutation.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// Pinned gate: every mode's ap-run output (tree tier) matches the recorded
/// CPython 3.14.7 bytes + rc 0. Runs with or without a reference interpreter.
#[test]
fn d1_dict_cursor_boundary_pinned() {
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
/// compared SEPARATELY per mode. Skip policy per tests/README (SKIP without
/// a reference; hard fail under AP_REQUIRE_REFERENCE=1).
#[test]
fn d1_dict_cursor_differential_live() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        // Reference (megabytes; no heavy lock needed — fenced_command takes
        // the per-probe lock only for the antipythony side).
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("D1_PROBE", mode);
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

        // Adaptive tier (JIT loop bodies pull through the same iter seam).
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

/// Bytecode tier: the ForNext fast-path arms (the two DictCursor pull sites
/// in bytecode_interp.rs). Same truth table; runs only when the tier exists
/// (always today) — kept as a separate test so a fast-path regression names
/// the tier.
#[test]
fn d1_dict_cursor_bytecode_tier() {
    common::interpreter_gate();
    let bin = common::probe_bin_path();
    for mode in MODES {
        let (out, rc) = run_engine(&bin, mode, &[("APX_TIER", "bytecode")]);
        assert_eq!(
            out,
            expected(mode),
            "{mode}: BYTECODE tier stdout diverges from the recorded CPython 3.14.7 bytes"
        );
        assert_eq!(rc, 0, "{mode}: BYTECODE tier rc {rc} (expected 0)");
    }
}

/// Builtin next() route: the sticky RuntimeError must also surface through
/// the explicit `next(it)` protocol (builtins.rs next_registered), not just
/// the for-loop pulls. Pinned shape (CPython probed): the for-loop and the
/// manual chain produce identical verdicts.
#[test]
fn d1_explicit_next_route() {
    common::interpreter_gate();
    let src = "\
d = {'a': 1, 'b': 2, 'c': 3}
it = iter(d)
print(next(it))
d['z'] = 26
try:
    print(next(it))
except RuntimeError as e:
    print('RuntimeError:', e)
try:
    print(next(it))
except RuntimeError as e:
    print('RuntimeError:', e)
";
    let want = "a\nRuntimeError: dictionary changed size during iteration\n\
                RuntimeError: dictionary changed size during iteration\n";
    let (out, _stderr, rc) = common::run_aprun_eval(src);
    assert_eq!(rc, 0, "explicit-next probe rc {rc}");
    assert_eq!(
        String::from_utf8_lossy(&out),
        want,
        "explicit next() diverges from the recorded CPython bytes"
    );
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let tmp = std::env::temp_dir().join(format!("ap_d1_next_{}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write temp probe");
    let reference = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn reference");
    std::fs::remove_file(&tmp).ok();
    assert_eq!(
        String::from_utf8_lossy(&reference.stdout),
        String::from_utf8_lossy(&out),
        "explicit next(): live differential mismatch"
    );
}
