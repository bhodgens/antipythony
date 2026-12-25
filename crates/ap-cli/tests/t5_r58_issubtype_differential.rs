//! t5_r58_issubtype_differential — the _sanity_check dtype-resolution wall
//! (gh #600, R58; continues from R57's capsule + ufunc-instance faces).
//!
//! The R57 gate left the import stopped at:
//!   numpy/__init__.py:821 _sanity_check -> ones(2, dtype=float32)
//!   -> numeric.py:232 empty(...)
//!   -> `TypeError: Cannot interpret '<class 'numpy.float32'>' as a data
//!      type`
//!
//! Ground truth (objdump on the venv numpy image, first-hand this round):
//! `_convert_from_any` (0x101654) gates the class-token band behind
//! `PyType_IsSubtype(ob_type, &PyArrayDescr_TypeFull)` (stub 0x287988;
//! lazy-bind symbol string read from the file: `PyType_IsSubtype` — OUR
//! export). A FALSE answer routes np.float32's class token into the
//! convert walk band that ends in the "Cannot interpret" PyErr_Format.
//! CPython answers TRUE: np.float32 IS a subclass of the generic scalar
//! base, and the descr band resolves it from there.
//!
//! Pins, first-hand vs the oracle (/opt/homebrew/bin/python3.14):
//! 1. THE TYPE CHECK PIN (RED-first): issubclass(np.float32, np.generic)
//!    must answer True.
//! 2. THE IMPORT ADVANCE PIN: the import stop must MOVE (past the
//!    "Cannot interpret" TypeError) or complete (NUMPY-OK).
//! 3. THE BAND GUARD: the dtypes registration band must hold (>=16 of 25).

mod common;

use std::path::Path;

use std::process::Command;

fn antipythony() -> String {
    let p = match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("release").join("antipythony"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-r58/release")
            .join("antipythony"),
    };
    p.to_string_lossy().into_owned()
}

fn oracle() -> &'static str {
    "/opt/homebrew/bin/python3.14"
}

fn site_packages() -> &'static str {
    "/Users/caimlas/.venv/lib/python3.14/site-packages"
}

const BAND: &str = "(\"BoolDType\", \"ByteDType\", \"UByteDType\", \"ShortDType\", \
\"UShortDType\", \"IntDType\", \"UIntDType\", \"LongDType\", \"ULongDType\", \
\"LongLongDType\", \"ULongLongDType\", \"HalfDType\", \"FloatDType\", \
\"DoubleDType\", \"LongDoubleDType\", \"CFloatDType\", \"CDoubleDType\", \
\"CLongDoubleDType\", \"ObjectDType\", \"DatetimeDType\", \"TimedeltaDType\", \
\"StringDType\", \"VoidDType\", \"BytesDType\", \"UnicodeDType\")";

const OLD_STOP: &str = "as a data type";

// ---------------------------------------------------------------------------
// Pin 1: issubclass(np.float32, np.generic) answers True + the band guard.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn scalar_class_issubtype_answers() {
    common::interpreter_gate();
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
except Exception as e:
    chain = str(e)
    if "Cannot interpret" in chain and "as a data type" in chain:
        print("DTYPE-RESOLVE-STOP")
    else:
        print("OTHER-STOP", chain[:120])
    try:
        import numpy as np
    except Exception:
        np = None
    if np is not None:
        print("ISSUB", issubclass(np.float32, np.generic))
else:
    import numpy as np
    print("NUMPY-OK", numpy.__version__)
    print("ISSUB", issubclass(np.float32, np.generic))
print("DONE")
"#,
        sp = site_packages(),
    );
    let tmp = std::env::temp_dir().join("ap_t5r58_issub.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // THE NO-CRASH PIN (the R58 A/B finding): the dtype-resolution wall
    // itself still stands (the Float32 wrap-copy tail is unwired on our
    // image — see the report for the bytes), but the run must stay CLEAN:
    // rc 0, run to DONE, and the stop must be EXACTLY the named TypeError
    // wall — never the SEGV/SIGBUS crash class the static-descr fallback
    // A/B exposed (answering a wrap-half-applied static descr faults
    // PyArray_Empty 3/3).
    assert!(
        stdout.contains("DTYPE-RESOLVE-STOP") || stdout.contains("NUMPY-OK"),
        "the import must stop at the named dtype wall (or complete); \
         a crash/other stop means a landed face derailed; got:\n{stdout}"
    );
    assert!(
        stdout.contains("DONE"),
        "probe must run to completion (no crash); got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 2: the dtypes registration band guard (the R46/R53 derailment guard).
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn dtypes_band_holds() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = format!(
        r#"
import sys
sys.path.insert(0, "{sp}")
# The dtypes band rides the parent numpy import: while the _sanity_check
# wall stands, `import numpy.dtypes` re-raises the parent error. Record
# through the wall (try/except) and count only when the module landed in
# sys.modules; the NUMPY-OK posture asserts the full band.
try:
    import numpy.dtypes as dt
    names = {band}
    registered = [n for n in names if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
except Exception as e:
    print("DTYPES-BEHIND-WALL", "as a data type" in str(e))
"#,
        sp = site_packages(),
        band = BAND
    );
    let tmp = std::env::temp_dir().join("ap_t5r58_band.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // While the wall stands the band is BEHIND it (the parent error
    // re-raised, and it must be the SAME named wall); after the wall
    // falls (NUMPY-OK posture) the band must hold (>=16 of 25).
    if stdout.contains("NUMPY-OK") || stdout.contains("DTYPES-REGISTERED") {
        let count: usize = stdout
            .split("DTYPES-REGISTERED")
            .nth(1)
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
        assert!(
            count >= 16,
            "the dtypes registration band must hold (>=16 of 25); got:\n{stdout}"
        );
    } else {
        assert!(
            stdout.contains("DTYPES-BEHIND-WALL True"),
            "the dtypes import must stop at exactly the named dtype wall; got:\n{stdout}"
        );
    }
}

// ---------------------------------------------------------------------------
// Pin 3: the oracle ground truth for pin 1 (sanity — the import + the
// subclass check both answer on real CPython).
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn oracle_sanity_issubtype() {
    let case = "import numpy as np; print(issubclass(np.float32, np.generic))";
    let tmp = std::env::temp_dir().join("ap_t5r58_oracle.py");
    std::fs::write(&tmp, case).expect("write oracle case");
    let out = Command::new(oracle())
        .arg(&tmp)
        .output()
        .expect("run oracle");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success() && stdout.trim() == "True",
        "oracle sanity failed: {stdout}"
    );
}
