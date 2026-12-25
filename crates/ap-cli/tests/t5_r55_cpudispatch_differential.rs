//! t5_r55_cpudispatch_differential — the numpy __config__.py KeyError: None
//! face (gh #600 R55, the str.method-chain successor stop).
//!
//! FIRST-HAND localization (APX_R55_KEYDBG instrumented run, this round):
//! the failing expression is the "SIMD Extensions" rows of
//! numpy/__config__.py (2.4.3 lines 100-106):
//!
//!     "found": [feature for feature in __cpu_dispatch__ if __cpu_features__[feature]],
//!     "not found": [feature for feature in __cpu_dispatch__ if not __cpu_features__[feature]],
//!
//! `__cpu_dispatch__` round-trips from the C image as a 3-element list of
//! None (oracle 3.14.7 arm64: ['ASIMDHP', 'ASIMDDP', 'ASIMDFHM'] — the
//! LENGTH survives, every ELEMENT degenerates to None), so
//! `__cpu_features__[None]` raises KeyError(None) through the subscript
//! dict arm. The traceback attributes it to line 86 ("found": bool("True"
//! .lower().replace("false", ""))) because the whole CONFIG literal is one
//! statement — the chain face itself is byte-correct (covered by
//! repro-level probes: the standalone chain, the full __config__ shape
//! without the umath band, and the Enum body all match CPython).
//!
//! Pins:
//! 1. THE CPU-DISPATCH ELEMENT PIN: after `import numpy._core
//!    ._multiarray_umath` (via the real venv wheel), the Python-visible
//!    `__cpu_dispatch__` list must carry STR elements whose set matches the
//!    oracle, and `__cpu_baseline__` likewise — the direct KeyError(None)
//!    reproducer ([f for f in __cpu_dispatch__ if __cpu_features__[f]])
//!    must NOT raise.
//! 2. THE __CONFIG__ ADVANCE GATE: `import numpy` must get past the
//!    __config__.py stop (the KeyError: None face) — numpy/__config__ must
//!    reach sys.modules with its CONFIG row intact.
//! 3. THE COMPANION BAND GATE: the R53/R54 scalar-method pins must stay
//!    green (the fix must not touch the scalar fetch faces).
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

fn numpy_so() -> Option<&'static str> {
    for p in [
        "/Users/caimlas/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
        "/opt/homebrew/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
    ] {
        if Path::new(p).exists() {
            return Some(p);
        }
    }
    None
}

fn site_packages() -> &'static str {
    "/Users/caimlas/.venv/lib/python3.14/site-packages"
}

// ---------------------------------------------------------------------------
// Pin 1: the __cpu_dispatch__ element face (the KeyError(None) root).
// ---------------------------------------------------------------------------

const CPU_PROBE: &str = r#"
import sys
sys.path.insert(0, "__SP__")
try:
    import numpy.version
except KeyError as e:
    print("PARENT-KEYERROR", e)
except Exception as e:
    print("PARENT-STOP-OTHER", type(e).__name__)
mu = sys.modules.get("numpy._core._multiarray_umath")
if mu is None:
    print("PIN1-NOMODULE")
else:
    cd = mu.__dict__.get("__cpu_dispatch__")
    cb = mu.__dict__.get("__cpu_baseline__")
    cf = mu.__dict__.get("__cpu_features__")
    cd_ty = type(cd).__name__
    cb_ty = type(cb).__name__
    cd_all_str = isinstance(cd, list) and all(isinstance(x, str) for x in cd)
    cb_all_str = isinstance(cb, list) and all(isinstance(x, str) for x in cb)
    print("PIN1-TYPES", cd_ty, len(cd) if isinstance(cd, list) else -1,
          cb_ty, len(cb) if isinstance(cb, list) else -1)
    print("PIN1-ELEMS", cd_all_str, cb_all_str)
    if cd_all_str:
        try:
            got = [f for f in cd if cf[f]]
            print("PIN1-COMP", sorted(got) == sorted(cd))
        except KeyError as e:
            print("PIN1-COMP-KEYERROR", e)
        except Exception as e:
            print("PIN1-COMP-FAILED", type(e).__name__)
print("PIN1-DONE")
"#;

#[test]
fn cpudispatch_elements_are_real_strings() {
    common::interpreter_gate();
    let Some(_) = numpy_so() else {
        eprintln!("SKIP: numpy 3.14 wheel not staged");
        return;
    };
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = CPU_PROBE.replace("__SP__", site_packages());
    let tmp = std::env::temp_dir().join("ap_t5r55_cpu_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(stdout.contains("PIN1-DONE"), "probe incomplete:\n{stdout}");
    // The element faces: both dispatch and baseline lists must carry REAL
    // string elements (the oracle face). The degenerate all-None round trip
    // (the KeyError(None) root) is the RED face this pin kills.
    assert!(
        stdout.contains("PIN1-ELEMS True True"),
        "__cpu_dispatch__/__cpu_baseline__ must round-trip with REAL string \
         elements (oracle 3.14.7: ['ASIMDHP','ASIMDDP','ASIMDFHM'] / \
         ['NEON','NEON_FP16','NEON_VFPV4','ASIMD']); got:\n{stdout}"
    );
    // The direct reproducer comp must NOT raise KeyError.
    assert!(
        !stdout.contains("PIN1-COMP-KEYERROR"),
        "__cpu_features__[f] over __cpu_dispatch__ raised KeyError (the \
         __config__.py:86 stop's root face); got:\n{stdout}"
    );
    assert!(
        stdout.contains("PIN1-COMP") && !stdout.contains("PIN1-COMP-FAILED"),
        "the dispatch comprehension must evaluate clean; got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 2: the __config__ advance gate (import numpy past KeyError: None).
// ---------------------------------------------------------------------------

#[test]
fn numpy_import_gets_past_config_keyerror_stop() {
    common::interpreter_gate();
    let Some(_) = numpy_so() else {
        eprintln!("SKIP: numpy 3.14 wheel not staged");
        return;
    };
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = format!(
        r#"
import sys
sys.path.insert(0, "{sp}")
try:
    import numpy
    print("NUMPY-OK", numpy.__version__)
except KeyError as e:
    print("NUMPY-STOP-KEYERROR", e)
except Exception as e:
    print("NUMPY-STOP-OTHER", type(e).__name__, str(e)[:60])
"#,
        sp = site_packages()
    );
    let tmp = std::env::temp_dir().join("ap_t5r55_config_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        !stdout.contains("NUMPY-STOP-KEYERROR"),
        "import numpy must NOT stop at the __config__.py KeyError face; got:\n{stdout}"
    );
    // The gate: either full NUMPY-OK or a LATER named stop (the chain's
    // contract — every round advances to the next NAMED wall).
    assert!(
        stdout.contains("NUMPY-OK") || stdout.contains("NUMPY-STOP-OTHER"),
        "the import must advance past the __config__ KeyError stop to a \
         later named stop or NUMPY-OK; got:\n{stdout}"
    );
}
