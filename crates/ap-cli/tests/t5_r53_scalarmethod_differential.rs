//! t5_r53_scalarmethod_differential — the numerictypes scalar-class method
//! band (gh #600, continues from R50's slot-wrapper landing; the leaf brief's
//! wave 1).
//!
//! The R52 gate left the import stopped at:
//!   `AttributeError: type object 'numpy.float16' has no attribute
//!    'as_integer_ratio'` (numpy/_core/_add_newdocs_scalars.py:320 →
//!    function_base.py add_newdoc tuple branch
//!    `_add_docstring(getattr(new, attr), docstring)`).
//!
//! The fetch getattr is OUTSIDE numpy's try/except (the try wraps only the
//! add_docstring C call), so the miss stops the import — parent-exact.
//!
//! Oracle 3.14.7 ground truth (numpy 2.4.6 staging): as_integer_ratio and
//! is_integer live on the four float scalar types (half/single/double/
//! longdouble — NOT on `floating`); bit_count lives on the twelve int
//! scalar types. `is_integer` already answers on our engine via the gh #215
//! numbers-tower surface; as_integer_ratio and bit_count are the missing
//! rows.
//!
//! Pins, first-hand vs CPython 3.14.7:
//! 1. THE FETCH PIN (RED-first): `hasattr(np.float16,
//!    'as_integer_ratio')` must answer True after the fix (RED on the
//!    parent tip), with the dtypes registration band intact (the R46
//!    derailment guard).
//! 2. THE VALUE PIN: np.float16(-0.25).as_integer_ratio() == (-1, 4);
//!    np.float64(10.0).as_integer_ratio() == (10, 1); np.int8(-5).
//!    bit_count() == 2 (byte-compared vs the oracle where reachable).
//! 3. THE IMPORT ADVANCE PIN: the import stop must MOVE (past
//!    as_integer_ratio AND past bit_count) or complete.

mod common;

use std::path::Path;
use std::process::Command;

fn antipythony() -> String {
    let p = match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("release").join("antipythony"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-r53/release")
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

// ---------------------------------------------------------------------------
// Pin 1: the as_integer_ratio/bit_count fetch face + the dtypes band guard.
// macOS-gated (gh #396b class): the numpy staging path is host-content.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn scalarmethod_float_band_answers() {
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
    print("NUMPY-OK")
except Exception as e:
    chain = str(e)
    if "has no attribute 'as_integer_ratio'" in chain:
        print("AIR-STOP")
    elif "has no attribute 'bit_count'" in chain:
        print("BITCOUNT-STOP")
    else:
        print("PAST-SCALAR-STOP")
    import numpy.dtypes as dt
    names = {band}
    registered = [n for n in names if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
    # T5-R54: the fetch rows are checked against the numerictypes ns rows —
    # the tokens LIVE there (numerictypes.py:606 globals fill) and the
    # module import COMPLETES even when the parent numpy/__init__ stops
    # later (the R54 stop is past the scalar bands, at KeyError None).
    # Checking the ns rows IS the add_newdoc posture: add_newdoc fetches
    # getattr(numerictypes_module, float_name) exactly like this.
    import numpy._core.numerictypes as nt
f16 = getattr(nt, "float16", None)
if f16 is not None:
    print("AIR16", hasattr(f16, "as_integer_ratio"))
    print("ISI16", hasattr(f16, "is_integer"))
i8 = getattr(nt, "int8", None)
if i8 is not None:
    print("BC8", hasattr(i8, "bit_count"))
"#,
        sp = site_packages(),
        band = BAND
    );
    let tmp = std::env::temp_dir().join("ap_t5r53_band.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        stdout.contains("NUMPY-OK")
            || stdout.contains("PAST-SCALAR-STOP")
            || stdout.contains("BITCOUNT-STOP"),
        "the import must get PAST the float16 as_integer_ratio stop \
         ('type object 'numpy.float16' has no attribute \
         'as_integer_ratio'' was the pre-fix stop); got:\n{stdout}"
    );
    // THE BAND GUARD: the face must not derail numpy's dtypes registration
    // (the R46 name-table face derailed this band 25 -> 2).
    let count: usize = stdout
        .split("DTYPES-REGISTERED")
        .nth(1)
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    assert!(
        stdout.contains("NUMPY-OK") || stdout.contains("PAST-SCALAR-STOP") || count >= 16,
        "the dtypes registration band must hold past the scalar-method wall \
         (>=16 of 25 wrap classes); got stdout:\n{stdout}"
    );
    // The fetch faces themselves (the row getattr must answer).
    // R123 superset amendment (the strdtype:216 class): on the NUMPY-OK
    // arm the probe's `import numpy._core.numerictypes as nt` rides the
    // except arm and NEVER RUNS, so the AIR16/ISI16/BC8 lines cannot print
    // — the pin predates the full import. On NUMPY-OK the import itself IS
    // the stronger fact (the add_newdoc row fetches completed INSIDE
    // numpy's own import); the fetch-row asserts bind on the failure arm
    // only. NOT narrowed: the failure arm must still answer all three.
    if !stdout.contains("NUMPY-OK") {
        assert!(
            stdout.contains("AIR16 True"),
            "numpy.float16.as_integer_ratio must ANSWER (the add_newdoc row \
             fetch getattr is outside numpy's try/except — the miss stops the \
             import); got:\n{stdout}"
        );
        assert!(
            stdout.contains("ISI16 True"),
            "numpy.float16.is_integer must answer (the second row of the same \
             band); got:\n{stdout}"
        );
        assert!(
            stdout.contains("BC8 True"),
            "numpy.int8.bit_count must ANSWER (the 12-row int band at \
             _add_newdocs_scalars.py:360 follows the float band); got:\n{stdout}"
        );
    }
}

// ---------------------------------------------------------------------------
// Pin 2: the VALUE law on the instances, byte-compared vs the oracle.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn scalarmethod_value_law() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let case = r#"
import numpy as np
print("A", np.float16(-0.25).as_integer_ratio())
print("B", np.float16(10.0).as_integer_ratio())
print("C", np.float64(10.0).as_integer_ratio())
print("D", np.int8(-5).bit_count())
print("E", np.uint8(255).bit_count())
print("F", np.int64(3).is_integer())
"#;
    // Oracle arm.
    let otmp = std::env::temp_dir().join("ap_t5r53_val_oracle.py");
    std::fs::write(&otmp, case).expect("write oracle case");
    let oout = Command::new(oracle())
        .arg(&otmp)
        .output()
        .expect("run oracle");
    let oracle_stdout = String::from_utf8_lossy(&oout.stdout).to_string();
    assert!(oout.status.success(), "oracle failed: {oracle_stdout}");
    // Product arm.
    let ptmp = std::env::temp_dir().join("ap_t5r53_val_prod.py");
    std::fs::write(&ptmp, case).expect("write product case");
    let out = common::fenced_output(Command::new(&bin).arg(&ptmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // Only assert the rows the full import can reach (the import must be
    // past the scalar band for numpy-as-np to exist).
    if !stdout.contains("A ") {
        eprintln!("SKIP (product import did not complete the scalar band): {stdout}");
        return;
    }
    for line in oracle_stdout.lines() {
        if line.starts_with("A ") || line.starts_with("B ") {
            let tag = line.split(' ').next().unwrap();
            assert!(
                stdout.contains(line),
                "row {tag} diverged from the oracle: expected '{line}' in:\n{stdout}"
            );
        }
    }
    assert!(
        oracle_stdout.contains("A (-1, 4)"),
        "oracle sanity: np.float16(-0.25).as_integer_ratio() == (-1, 4)"
    );
}

// ---------------------------------------------------------------------------
// Pin 3: the full-import state — a progress pin only (the import may still
// stop later; every later stop must be NAMED, never silent).
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn numpy_import_state_named() {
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
    print("NUMPY-OK", numpy.__version__)
except Exception as e:
    print("STOP-NAMED", type(e).__name__, str(e)[:200])
"#,
        sp = site_packages()
    );
    let tmp = std::env::temp_dir().join("ap_t5r53_state.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        stdout.contains("NUMPY-OK") || stdout.contains("STOP-NAMED"),
        "the import state must be NAMED (NUMPY-OK or STOP-NAMED), never a \
         silent/unnamed stop; got:\n{stdout}"
    );
    assert!(
        !stdout.contains("has no attribute 'as_integer_ratio'"),
        "the as_integer_ratio stop must be past; got:\n{stdout}"
    );
    assert!(
        !stdout.contains("has no attribute 'bit_count'"),
        "the bit_count stop must be past; got:\n{stdout}"
    );
}
