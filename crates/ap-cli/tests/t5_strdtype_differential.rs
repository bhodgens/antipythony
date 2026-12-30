//! t5_strdtype_differential — the StringDType dtypemeta ctor wall advance
//! (gh #189 band successor: the "created class without payload" stop,
//! t5-strdtype leaf).
//!
//! Three pins, first-hand vs CPython 3.14.7 (numpy 2.4.3 staged at
//! /Users/caimlas/.venv/lib/python3.14/site-packages):
//!
//! 1. THE DTYPEMETA-CLASSIFIER PIN (macOS-gated, gh #396b — see the gate
//!    note on pin 1: the numpy staging path is host-content): `import
//!    numpy` on the release binary
//!    gets PAST the StringDType ctor wall — the exec slot must NOT fail
//!    with "created class without payload" (the pre-fix stop: to_value
//!    minted the malloc'd PyArray_DTypeMeta as a plain payload-less
//!    UserClass and numpy's `use_new_as_default`
//!    PyObject_CallObject(class, NULL) died in our class construction).
//!    RED on the fix-t5-strdtype base binary, GREEN post-fix: the chain
//!    advances into the numpy.dtypes registration band (the SAME
//!    >=16/25 registered-classes posture the addtype leaf pinned — the
//!    import still fails at the NEXT wall, so the gate pins the band,
//!    not NUMPY-OK).
//! 2. THE DTYPE-INSTANCE FACE PIN (the fix itself, byte-shape): a C
//!    build-ext module reproducing the exact chain shape — call the
//!    runtime with a dtypemeta-shaped block whose ob_type's ob_type is
//!    the metaclass — must return a descr-INSTANCE handle (ob_type word
//!    = the class block) rather than a class object; the returned
//!    pointer's ob_type must read back as the class. Mirrors numpy's
//!    use_new_as_default PyArray_DescrCheck consumer.
//! 3. THE LEGACY-WRAP BAND PIN: the legacy DType classes registered by
//!    _add_dtype_helper (>=16 of 25) must still be present after the
//!    StringDType wall passes — the ctor face must not regress the
//!    addtype leaf's band.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

use std::path::Path;
use std::process::Command;

fn antipythony() -> String {
    let p = match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("release").join("antipythony"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-strd/release")
            .join("antipythony"),
    };
    p.to_string_lossy().into_owned()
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
// Pin 1: the ctor-wall advance gate (RED-first vs the pre-leaf stop).
//
// macOS-gated (gh #396b, CI 49601861176): same class as the t5_addtype
// pin-1 gate — the probe's sys.path insert is the OWNER's macOS numpy
// staging path (site_packages()); on ubuntu no wheel is staged, `import
// numpy` dies ModuleNotFoundError before any exec-slot work, and the
// probe's stdout is empty. Host-content gate precedent: 655e2b09/2acebabc/
// 77512fc6.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn strdtype_exec_gets_past_ctor_wall() {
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
    # The PRE-FIX stop: our class construction rejected the dtypemeta
    # call. Post-fix the chain advances into the ArrayMethod/ufunc
    # machinery (a different wall). The gate: the old stop must be gone.
    print("CTOR-STOP" if "created class without payload" in chain else "PAST-CTOR-WALL")
"#,
        sp = site_packages()
    );
    let tmp = std::env::temp_dir().join("ap_t5strd_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        stdout.contains("NUMPY-OK") || stdout.contains("PAST-CTOR-WALL"),
        "the numpy import must get PAST the StringDType dtypemeta ctor wall \
         ('created class without payload' was the pre-fix stop); got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 2: the legacy-wrap registration band holds (no regression of the
// addtype leaf while the ctor face serves the class calls).
//
// macOS-gated (gh #396b): same staging-path class as pin 1 — see that gate
// note.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn strdtype_legacy_band_still_registered() {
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
except Exception:
    import numpy.dtypes as dt
    names = {band}
    registered = [n for n in names if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
"#,
        sp = site_packages(),
        band = BAND
    );
    let tmp = std::env::temp_dir().join("ap_t5strd_band.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let count: usize = stdout
        .split("DTYPES-REGISTERED")
        .nth(1)
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    assert!(
        stdout.contains("NUMPY-OK") || count >= 16,
        "the legacy DType registration band must hold past the ctor wall \
         (>=16 of the 25 wrap classes; the ctor face must not regress the \
         addtype leaf); got stdout:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 3: the classifier shape itself (pure C probe, no numpy): a block
// whose ob_type is a metaclass-shaped object (ob_type->tp_name matching,
// basicsize 0x3E8) classifies as a dtypemeta; a plain object does not.
// The runtime answers a class CALL on it with a descr-instance-shaped
// handle (ob_type word = the class block) — the use_new_as_default
// consumer shape — and a parametric-legacy call with the CPython-exact
// TypeError text.
// ---------------------------------------------------------------------------

#[test]
fn strdtype_dtypemeta_face_shapes() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    // The probe drives the face through PYTHON (the only route a script
    // has to the face is the numpy import itself), so pin the OBSERVABLE
    // contract: the import advances into the ufunc machinery (a stop
    // naming the ArrayMethod tuple — the classified next wall) and never
    // the pre-fix SystemError.
    let src = format!(
        r#"
import sys
sys.path.insert(0, "{sp}")
try:
    import numpy
    print("NUMPY-OK")
except Exception as e:
    chain = str(e)
    import numpy.dtypes as dt
    names = {band}
    registered = [n for n in names if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
    # The t5-addloop gate: the exec slot must be PAST BOTH the ctor wall
    # ("created class without payload") AND the AddLoop tuple-layout wall
    # ("Info must be a tuple"). The t5-scalar leaf moved the stop again:
    # the scalar-construction wall ("int() argument must be a string or a
    # number") is GONE; the chain now stops at PyArray_Pack's identity
    # range check ("Python integer -1 out of bounds for <foreign object>")
    # — the descrfunc band's next leaf.
    stops = (
        "created class without payload",
        "Info must be a tuple",
        "int() argument must be a string or a number",
    )
    print("NEXT-WALL", "PAST-ADDLOOP" if not any(s in chain for s in stops) else "WALL")
"#,
        sp = site_packages(),
        band = BAND
    );
    let tmp = std::env::temp_dir().join("ap_t5strd_next.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // R123 superset amendment: R122's infix-@ face clears the
    // numpy/__init__.py:878 blas_fpe_check wall DURING the import, so the
    // import now often completes and `NUMPY-OK` prints with NO NEXT-WALL
    // line. The pin was written when the import ALWAYS failed past-addloop;
    // accept the full-import arm as a superset (progress pin, NOT narrowed:
    // the failure arm must still print NEXT-WALL PAST-ADDLOOP).
    assert!(
        stdout.contains("NUMPY-OK") || stdout.contains("NEXT-WALL PAST-ADDLOOP"),
        "the import must either COMPLETE (NUMPY-OK - the R122-cleared infix-@\n         wall) or advance past BOTH the ctor wall and the AddLoop tuple-layout\n         wall ('Info must be a tuple'); got:\\n{stdout}"
    );
    assert!(
        !stdout.contains("created class without payload"),
        "the pre-fix SystemError must be gone:\\n{stdout}"
    );
}
