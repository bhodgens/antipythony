//! gh418_421_cefaces_differential — the probe-ce-1 ce/C-API face wave
//! (gh #418 capsule faces, #419 PyUnicode_Format arity errors, #420
//! PyList_Insert segfault + PyTuple_SetItem shared-tuple face, #421
//! PyErr_NormalizeException normalization), A/B vs CPython 3.14.7.
//!
//! The probe battery is the SAME SOURCE dual-compile shape the probe-ce-1
//! sweep used (cefaces.c via tests/ce-examples; APX_CPYTHON_BUILD routes
//! to real Python.h through apx_cpython_compat.h) — the driver runs under
//! BOTH interpreters and every line must be byte-identical.
//!
//! Faces gated (the issue rows that diverged on origin/main):
//!   A6  PyCapsule_New(NULL,...) -> ValueError "PyCapsule_New called with
//!       null pointer" (was: a capsule minted, no error);
//!   A4/A5 the FETCHED class token's tp_name reads ValueError (was:
//!       "object");
//!   B18/B19 PyUnicode_Format("%s %d", ("only-str",)) -> TypeError
//!       "not enough arguments for format string" (was: the per-conversion
//!       "%d format: a real number..." complaint);
//!   C1  PyList_Insert over a PyList_New'd list does not SIGSEGV — the
//!       whole battery prints the 5-row list table (was: rc=139);
//!   C10 PyTuple_SetItem on a Python-passed tuple -> SystemError
//!       "Objects/tupleobject.c:123: bad argument to internal function"
//!       (was: silent success face);
//!   D1/D4 fetched/GetRaisedException class tokens read
//!       ValueError/RuntimeError (was: "object");
//!   D2  NormalizeException normalizes all three shapes: plain
//!       (val str = the message), mismatched-type (cls stays ValueError,
//!       val str = str(old instance)), int value (val str = "33").
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//!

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
        "apcli-gh418421-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn cpy_include_args() -> Option<String> {
    let inc = Command::new("python3.14-config")
        .arg("--includes")
        .output()
        .ok()?;
    if !inc.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&inc.stdout).trim().to_string())
}

/// The full face battery: the same cefaces.c the probe sweep ran, built
/// through the build-ext verb (antipythony arm) and real Python.h with
/// APX_CPYTHON_BUILD (CPython arm); the driver output must be byte-identical.
#[test]
fn gh418_421_cefaces_battery_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let csrc_in = root
        .join("tests")
        .join("ce-examples")
        .join("gh418_421_cefaces.c");
    assert!(csrc_in.is_file(), "missing {}", csrc_in.display());
    let driver_in = root
        .join("tests")
        .join("ce-examples")
        .join("gh418_421_cefaces_probe.py");
    assert!(driver_in.is_file(), "missing {}", driver_in.display());
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some(includes) = cpy_include_args() else {
        return; // python3.14-config absent — clean skip (suite convention)
    };
    let dir = scratch_dir("bat");
    let dir_str = dir.to_string_lossy().to_string();

    // Antipythony arm: the build-ext verb.
    let csrc = dir.join("cefaces.c");
    std::fs::copy(&csrc_in, &csrc).expect("copy cefaces.c");
    let ap_so = dir.join("libcefaces.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&csrc)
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

    // CPython arm: real Python.h + the compat header.
    let cpy_so = dir.join("cefaces.so");
    let ce_examples = root.join("tests").join("ce-examples");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&ce_examples)
        .arg("-O2")
        .arg(&csrc)
        .arg("-o")
        .arg(&cpy_so)
        // -undefined dynamic_lookup is darwin-ld-only; on linux the embed
        // ldflags already link libpython.
        .args(if cfg!(target_os = "macos") {
            vec!["-undefined".to_string(), "dynamic_lookup".to_string()]
        } else {
            Vec::new()
        })
        .output()
        .expect("spawn cc (CPython arm)");
    assert!(
        cc.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let probe = dir.join("probe_cefaces.py");
    std::fs::copy(&driver_in, &probe).expect("copy driver");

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
        .env("PYTHONPATH", &dir_str)
        .output()
        .expect("spawn python3.14");

    let ap_stdout = String::from_utf8_lossy(&ap_out.stdout).to_string();
    let cpy_stdout = String::from_utf8_lossy(&cpy_out.stdout).to_string();
    assert!(
        ap_stdout.contains("DONE"),
        "the antipythony arm died before the end marker (the C1-class SIGSEGV \
         shape regressed?):\n{ap_stdout}\nstderr: {}",
        String::from_utf8_lossy(&ap_out.stderr)
    );
    // Same oracle-build artifact as the weakdict gate: the C5 row embeds
    // CPython's OWN SystemError source token (Objects/listobject.c:NNNN)
    // whose line number differs per 3.14.7 build recipe (homebrew = 306,
    // actions/setup-python = 328; identical messages otherwise). Mask the
    // digits of every `.c:NNNN:` token on BOTH sides; all other bytes stay
    // exact, and crates/ap-ce unit pins keep OUR emitted token (306)
    // byte-exact (ce_s1_containers_units rows).
    fn mask_c_lines(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(i) = rest.find(".c:") {
            out.push_str(&rest[..i + 3]);
            rest = &rest[i + 3..];
            let digits = rest
                .len()
                .saturating_sub(rest.trim_start_matches(|c: char| c.is_ascii_digit()).len());
            if digits > 0 {
                out.push_str("<LINE>");
                rest = &rest[digits..];
            }
        }
        out.push_str(rest);
        out
    }
    assert_eq!(
        mask_c_lines(&ap_stdout),
        mask_c_lines(&cpy_stdout),
        "the gh #418-#421 ce face battery diverges vs CPython 3.14 (after .c:LINE token mask)\n--- antipythony ---\n{ap_stdout}--- cpython ---\n{cpy_stdout}"
    );
    assert_eq!(
        ap_out.status.code(),
        cpy_out.status.code(),
        "exit code diverges (a C1-class crash is a hard fail)"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pin 2: the Python-level % arity band rides the same percent_format the
/// C-API face uses — the Python-side differential must stay exact too
/// (the #419 fix touches the shared layer).
#[test]
fn gh419_percent_arity_python_side_byte_exact() {
    common::interpreter_gate();
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let cases = [
        ("'%s %d' % ('only-str',)", "B18"),
        ("'%d %d' % (1,)", "B19"),
        ("'%d' % ()", "empty"),
        ("'%d %d' % ('x',)", "type-first"),
        ("'%*d' % ()", "star"),
        ("'%%' % ()", "percent"),
        ("'%' % ()", "incomplete"),
        ("'%' % (1,)", "incomplete-arg"),
        ("'a%b' % (1,)", "unsupported"),
        ("'%(a)s-%(b)d' % {'a': 'k', 'b': 7}", "mapping"),
        ("'%(a)d %(b)d' % {'a': 1}", "mapping-missing"),
        ("'%s' % (1, 2)", "toomany"),
        ("'[%8.2f]' % (3.14159,)", "width"),
    ];
    let mut src = String::from("for tag, code in [\n");
    for (code, tag) in &cases {
        src.push_str(&format!("    ({tag:?}, {code}),\n"));
    }
    src.push_str("]:\n    try:\n        print(tag, repr(code))\n    except Exception as e:\n        print(tag, type(e).__name__, str(e))\n");

    let expected = Command::new(py)
        .arg("-c")
        .arg(&src)
        .env("LANG", "C")
        .output()
        .expect("spawn python3.14");
    let tmp = std::env::temp_dir().join(format!("ap_gh419_py_{}.py", std::process::id()));
    std::fs::write(&tmp, &src).expect("write temp case");
    let actual = common::fenced_output(Command::new(env!("CARGO_BIN_EXE_ap-run-eval")).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected_out, actual_out,
        "the Python-level %% arity/error band diverges vs CPython 3.14\n--- expected ---\n{expected_out}--- actual ---\n{actual_out}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}
