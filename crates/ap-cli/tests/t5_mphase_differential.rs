//! t5_mphase_differential — gh #444: the PEP 489 multi-phase init
//! semantics of the dlopen'd-extension seam, differential vs the CPython
//! 3.14 oracle on a SHARED test extension.
//!
//! tests/ce-s1/mphase.c is built once as N variant .so images (one per
//! PyInit_* export, stem == module name per the ExtensionFileLoader rule).
//! The SAME images are imported by (a) /opt/homebrew/bin/python3.14 and
//! (b) the antipythony release binary; each variant's terminal verdict
//! (`NAME | OK` / `NAME | FAIL <class>: <msg>`) must match byte-for-byte
//! for every variant in the probed truth table.
//!
//! Pins per gap:
//!  (a) one-arg exec ABI + real-layout module object: `mphase` imports and
//!      its exec fn prints MPHASERECV with non-null ob_type/md_dict head
//!      words (a genuine PyModuleObject face, not a wrapper) on BOTH sides;
//!      `mphase2x` proves EVERY exec row runs in table order.
//!  (b) create-slot semantics: `mphasece` (NULL create, no error) ->
//!      SystemError "creation of module %s failed without setting an
//!      exception" on both sides (pre-leaf, our seam ignored the create
//!      return entirely and imported OK — RED).
//!  (c) init validations: `mphasebad` unknown slot ID, `mphasedup` multiple
//!      create slots, `mphasegil` multiple gil slots, `mphasezdup` multiple
//!      multiple-interpreters slots, `mphasemi` negative m_size — the exact
//!      CPython SystemError texts on both sides. Negative slot VALUES
//!      (`mphasezemi`=0, `mphasaneg`, `mphasezneg`) are NOT errors in
//!      CPython 3.14.7 (probed) — recorded truth, not assumed.
//!  `mphasefail`: exec rc!=0 with no error -> SystemError "execution of
//!      module %s failed without setting an exception".
//!
//! Zero-signal rule: every leg must exit rc==0 from the interpreter (a
//! raised exception is a named stop, not a crash).
//!
//! Skip-guards: no cc -> skip; no /opt/homebrew/bin/python3.14 -> the
//! oracle leg is skipped and the RECORDED truth table (probed on this
//! machine, 2026-12-17) is asserted against the antipythony legs instead
//! (activation proof: the mphase OK leg must print MPHASE EXEC-A, so a
//! suite that silently stopped importing would still be caught).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn antipythony() -> String {
    let p = std::env::var("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| probe_bin::target_root())
        .join("release")
        .join("antipythony");
    p.to_string_lossy().into_owned()
}

fn repo_root() -> PathBuf {
    // crates/ap-cli/tests -> repo root
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

const VARIANTS: &[&str] = &[
    "mphase",
    "mphase2x",
    "mphasece",
    "mphasebad",
    "mphasedup",
    "mphasegil",
    "mphasezemi",
    "mphasezdup",
    "mphasezneg",
    "mphasaneg",
    "mphasemi",
    "mphasefail",
];

/// Truth table probed 2026-12-17 against /opt/homebrew/bin/python3.14
/// (3.14.7, arm64) with tests/ce-s1/mphase_truth_probe.py. Values are
/// the terminal `NAME | ...` verdicts.
fn recorded_truth() -> Vec<(&'static str, &'static str)> {
    vec![
        ("mphase", "OK"),
        ("mphase2x", "OK"),
        ("mphasece", "FAIL SystemError: creation of module mphasece failed without setting an exception"),
        ("mphasebad", "FAIL SystemError: module mphasebad uses unknown slot ID 9"),
        ("mphasedup", "FAIL SystemError: module mphasedup has multiple create slots"),
        ("mphasegil", "FAIL SystemError: module mphasegil has more than one 'gil' slot"),
        ("mphasezemi", "OK"),
        ("mphasezdup", "FAIL SystemError: module mphasezdup has more than one 'multiple interpreters' slots"),
        ("mphasezneg", "OK"),
        ("mphasaneg", "OK"),
        ("mphasemi", "FAIL SystemError: module mphasemi: m_size may not be negative for multi-phase initialization"),
        ("mphasefail", "FAIL SystemError: execution of module mphasefail failed without setting an exception"),
    ]
}

/// The per-variant child driver: import the .so, print the verdict line,
/// and (activation proof) the exec marker lines the slots print.
fn child_script() -> String {
    r#"
import sys, os
name = os.environ["MPHASE_NAME"]
sys.path.insert(0, os.environ["MPHASE_DIR"])
try:
    mod = __import__(name)
    print(f"{name} | OK")
except BaseException as e:
    print(f"{name} | FAIL {type(e).__name__}: {str(e)[:200]}")
print("MPHASE-LEG-DONE")
"#
    .to_string()
}

fn build_variants(dir: &Path) -> bool {
    let src = repo_root().join("tests/ce-s1/mphase.c");
    if !src.is_file() {
        eprintln!("SKIP: tests/ce-s1/mphase.c missing");
        return false;
    }
    let cc_ok = Command::new("cc")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !cc_ok {
        eprintln!("SKIP: no C compiler");
        return false;
    }
    let shared = std::fs::read(&src).expect("read mphase.c");
    for v in VARIANTS {
        let c = dir.join(format!("{v}.c"));
        std::fs::write(&c, &shared).unwrap();
        // Plain `.so`: importable on every platform (EXTENSION_SUFFIXES
        // always includes it) — the cc line below is darwin-shaped
        // (-undefined dynamic_lookup), so on linux this variant still skips
        // at the cc-failure guard, but the name no longer assumes darwin.
        let so = dir.join(format!("{v}.so"));
        let st = Command::new("cc")
            .args(["-shared", "-fPIC", "-undefined", "dynamic_lookup", "-o"])
            .arg(&so)
            .arg(&c)
            .output()
            .expect("cc spawn");
        if !st.status.success() {
            eprintln!(
                "SKIP: cc failed for {v}: {}",
                String::from_utf8_lossy(&st.stderr)
            );
            return false;
        }
    }
    true
}

/// Run all variant legs in one interpreter binary, fresh process per leg.
/// Returns (verdict map, all-reached-done, exec-marker-present).
fn run_legs(bin: &str, dir: &Path, driver: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for v in VARIANTS {
        let o = common::fenced_output(
            Command::new(bin)
                .arg(driver)
                .env("MPHASE_DIR", dir)
                .env("MPHASE_NAME", v),
        );
        let rc = o.status.code().unwrap_or(-999);
        let stdout = String::from_utf8_lossy(&o.stdout).to_string();
        assert_eq!(
            rc, 0,
            "{v}: leg signal-exited (rc={rc}) — zero-signal rule; stdout={stdout}"
        );
        assert!(
            stdout.contains("MPHASE-LEG-DONE"),
            "{v}: leg never reached its clean end: {stdout}"
        );
        let verdict = stdout
            .lines()
            .find(|l| l.contains(" | "))
            .map(|l| l.split(" | ").nth(1).unwrap_or("?").to_string())
            .unwrap_or_else(|| format!("NO-VERDICT({stdout})"));
        out.push((v.to_string(), verdict));
    }
    out
}

#[test]
fn mphase_diff_ap_binary_matches_recorded_cpython_truth() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ap_mphase_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    if !build_variants(&dir) {
        return; // skip-guarded inside
    }
    let driver = dir.join("mphase_child.py");
    std::fs::File::create(&driver)
        .unwrap()
        .write_all(child_script().as_bytes())
        .unwrap();

    let results = run_legs(&bin, &dir, &driver);
    for (name, want) in recorded_truth() {
        let got = results
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| panic!("no leg for {name}"));
        // The antipythony verdict must equal the CPython-probed verdict.
        // OK legs may append nothing; FAIL legs carry the exact class+text.
        assert_eq!(
            got, want,
            "variant {name}: antipythony diverged from the CPython 3.14.7 truth table"
        );
    }
    // Activation proof (vacuity rule): the mphase OK leg must show the
    // exec slot actually RAN with a real-layout module arg.
    let o = common::fenced_output(
        Command::new(&bin)
            .arg(&driver)
            .env("MPHASE_DIR", &dir)
            .env("MPHASE_NAME", "mphase"),
    );
    let stdout = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(
        stdout.contains("MPHASE EXEC-A"),
        "exec slot never ran (vacuous OK): {stdout}"
    );
    assert!(
        stdout.contains("MPHASERECV") && stdout.contains("w1_nonnull=1 w2_nonnull=1"),
        "gap (a): exec slot must receive a real-layout module object \
         (ob_type + md_dict head words non-null): {stdout}"
    );
    // mphase2x: BOTH exec rows ran, in order.
    let o2 = common::fenced_output(
        Command::new(&bin)
            .arg(&driver)
            .env("MPHASE_DIR", &dir)
            .env("MPHASE_NAME", "mphase2x"),
    );
    let s2 = String::from_utf8_lossy(&o2.stdout).to_string();
    let ia = s2.find("MPHASE EXEC-A");
    let ib = s2.find("MPHASE EXEC-B");
    assert!(
        ia.is_some() && ib.is_some() && ia < ib,
        "gap (a): both exec rows must run in table order: {s2}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mphase_diff_live_cpython_oracle_agreement() {
    common::interpreter_gate();
    let bin = antipythony();
    let oracle = "/opt/homebrew/bin/python3.14";
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    if !Path::new(oracle).exists() {
        eprintln!("SKIP: no CPython 3.14 oracle");
        return;
    }
    let dir = std::env::temp_dir().join(format!("ap_mphase_oracle_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    if !build_variants(&dir) {
        return;
    }
    let driver = dir.join("mphase_child.py");
    std::fs::File::create(&driver)
        .unwrap()
        .write_all(child_script().as_bytes())
        .unwrap();

    let ours = run_legs(&bin, &dir, &driver);
    let oracle_legs = run_legs(oracle, &dir, &driver);
    // The oracle must agree with the RECORDED table (drift guard: a new
    // CPython patch changing these texts fails here, not silently).
    for (name, want) in recorded_truth() {
        let ov = oracle_legs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        assert_eq!(ov, want, "recorded truth drifted vs live oracle for {name}");
        let av = ours
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        assert_eq!(
            av, ov,
            "differential diverged for {name}: antipythony={av:?} cpython={ov:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
