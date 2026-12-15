//! t5_descfunc_differential — T5 descfunc leaf (gh #75).
//!
//! The RED-first differential pin: a C driver mints the pybind-shaped
//! descriptor (PyCMethod_New def+capsule → the layout-backed
//! PyCFunctionObject block; PyInstanceMethod_New wrap) then CALLS it through
//! both faces, plus the GET_FUNCTION route and the exception behavior.
//! Byte-exact vs CPython 3.14.7 (same source compiled against real
//! Python.h), stdout/stderr/rc triple.
//!
//! RED history: under antipythony the im-wrapped call died with
//! `TypeError: 'str' object is not callable` (the descriptor carried a Str
//! marker func; the instancemethod face had no func@0x10 layout). The leaf's
//! block face (mint_instancemethod_block) + the GET_FUNCTION accessor turn
//! this GREEN — the torch chain advances past that wall (the companion
//! chain pins below).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::path::{Path, PathBuf};
use std::process::Command;

fn antipythony() -> String {
    // config-redirect ladder (shared helper): CARGO_TARGET_DIR first, else the
    // workspace .cargo/config.toml target-dir (probe_bin.rs::target_root).
    let p = std::env::var("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| probe_bin::target_root())
        .join("release")
        .join("antipythony");
    p.to_string_lossy().into_owned()
}

fn scratch_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = std::env::temp_dir().join(format!(
        "apcli-t5descfunc-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// True when the skip-to-fail policy is requested (CI sets this; same
/// contract as `common::reference_or_skip`). Any value other than
/// empty/"0" counts.
fn require_reference() -> bool {
    match std::env::var("AP_REQUIRE_REFERENCE") {
        Ok(v) => !v.is_empty() && v != "0",
        Err(_) => false,
    }
}

/// gh #115 (G09): header-prerequisite failure handler. The old shape
/// returned `None` on ANY python3.14-config failure and the test then
/// `return Ok(())`-equivalent succeeded with no skip line — a green CI run
/// that never compiled or executed the C extension face. Now: under
/// `AP_REQUIRE_REFERENCE=1` a failed headers helper is a HARD failure
/// (mirrors the interpreter contract in tests/common/mod.rs), and locally
/// the skip is visible with the helper's actual stderr surfaced instead of
/// every error treated as absent tooling.
fn headers_prereq_failed(why: &str) -> Option<(String, String)> {
    if require_reference() {
        panic!("python3.14 headers prerequisite failed ({why}) — AP_REQUIRE_REFERENCE=1");
    }
    eprintln!("SKIP: python3.14-config unavailable ({why})");
    None
}

fn cpy_compile_args() -> Option<(String, String)> {
    let inc = match Command::new("python3.14-config").arg("--includes").output() {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            return headers_prereq_failed(&format!(
                "--includes exited {}: {}",
                o.status,
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
        Err(e) => return headers_prereq_failed(&format!("--includes: {e}")),
    };
    let ld = match Command::new("python3.14-config")
        .arg("--ldflags")
        .arg("--embed")
        .output()
    {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            return headers_prereq_failed(&format!(
                "--ldflags --embed exited {}: {}",
                o.status,
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
        Err(e) => return headers_prereq_failed(&format!("--ldflags --embed: {e}")),
    };
    Some((
        String::from_utf8_lossy(&inc.stdout).trim().to_string(),
        String::from_utf8_lossy(&ld.stdout).trim().to_string(),
    ))
}

#[test]
fn t5_descfunc_mint_call_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join("descfunc.c");
    assert!(src.is_file(), "missing {}", src.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, ldflags)) = cpy_compile_args() else {
        // gh #115: this branch now only runs on a LOCAL (non-AP_REQUIRE_REFERENCE)
        // box — the helper panics on prerequisite failure under CI strictness and
        // prints a visible SKIP: line with the tool's stderr otherwise.
        return;
    };
    let dir = scratch_dir("d1");

    // Antipythony arm: the build-ext verb.
    let ap_so = dir.join("libdescfunc.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&src)
        .arg("-o")
        .arg(&ap_so)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .expect("spawn antipythony build-ext");
    assert!(
        out.status.success(),
        "build-ext failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ap_so.is_file(), "verb wrote no {}", ap_so.display());

    // CPython arm: real Python.h.
    let cpy_so = dir.join("descfunc.so");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-O2")
        .arg(&src)
        .arg("-o")
        .arg(&cpy_so)
        .args(ldflags.split_whitespace())
        .output()
        .expect("spawn cc (CPython arm)");
    assert!(
        cc.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let probe = root
        .join("tests")
        .join("ce-examples")
        .join("descfunc_probe.py");
    let ap_out = common::fenced_output(
        Command::new(antipythony())
            .arg("run")
            .arg(&probe)
            .current_dir(&dir)
            .env("LANG", "C")
            .env_remove("APX_EXT_DIR"),
    );
    let cpy_out = Command::new(&*py)
        .arg(&probe)
        .current_dir(&dir)
        .env("LANG", "C")
        .env("PYTHONPATH", &dir)
        .output()
        .expect("spawn python3.14");

    let ap_stdout = String::from_utf8_lossy(&ap_out.stdout).to_string();
    // RED-first wording: the old Str-marker stop must be GONE.
    assert!(
        !ap_stdout.contains("'str' object is not callable"),
        "gh #75 str-not-callable stop still present:\n{ap_stdout}"
    );
    assert_eq!(
        ap_out.stdout, cpy_out.stdout,
        "descfunc stdout diverges (antipythony vs CPython 3.14)\n--- antipythony ---\n{ap_stdout}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&cpy_out.stdout)
    );
    assert_eq!(
        ap_out.stderr,
        cpy_out.stderr,
        "descfunc stderr diverges\n--- antipythony ---\n{}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&ap_out.stderr),
        String::from_utf8_lossy(&cpy_out.stderr)
    );
    assert_eq!(
        ap_out.status.code(),
        cpy_out.status.code(),
        "descfunc exit code diverges"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The torch-chain gate: the gh #75 stop text must be GONE 3x on the
/// release binary (the smoke pin discipline — the new stop is the pybind
/// enum-instance caster SIGSEGV, a distinct structural wall, filed).
#[test]
fn t5_descfunc_torch_chain_past_str_not_callable() {
    let torch_site = "/opt/homebrew/lib/python3.14/site-packages";
    if !std::path::Path::new(&format!("{torch_site}/torch/__init__.py")).exists() {
        return; // torch wheel not staged — skip silently (suite convention).
    }
    let bin = antipythony();
    if !Path::new(&bin).is_file() {
        return; // release binary not built — the chain pins run in the release lane.
    }
    let src = r#"
import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/lib/python3.14")
try:
    import torch
    print("TORCH-OK", torch.__version__)
except Exception as e:
    print("TORCH-STOP", type(e).__name__, str(e)[:120])
"#;
    let tmp = std::env::temp_dir().join("ap_t5_descfunc_torch.py");
    std::fs::write(&tmp, src).expect("write temp case");
    for run in 1..=3 {
        let out = common::fenced_output(std::process::Command::new(&bin).arg(&tmp));
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(
            !stdout.contains("'str' object is not callable"),
            "gh #75 stop still present on run {run}:\n{stdout}"
        );
        // gh #117 (G11 sibling note): the old assert accepted ANY outcome —
        // an exit-by-code run with EMPTY stdout (silent death, the exact
        // release-crash class) contained no old text and passed. Require a
        // validated terminal state: exit by code must classify the chain
        // (TORCH-OK or a named TORCH-STOP); exit by signal is the pinned
        // open wall (the enum-caster SIGSEGV/SIGBUS family, filed).
        match out.status.code() {
            Some(code) => assert!(
                stdout.contains("TORCH-OK") || stdout.contains("TORCH-STOP"),
                "gh #117: run {run} exited by code {code} with NO terminal marker \
                 (silent chain death, not a named stop):\n{stdout:?}"
            ),
            None => {
                // Signal death = the pinned open wall (documented torch
                // SIGSEGV/SIGBUS family); the text assert above still binds.
            }
        }
    }
}
