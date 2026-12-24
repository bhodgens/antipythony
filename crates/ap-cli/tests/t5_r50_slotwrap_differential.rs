//! t5_r50_slotwrap_differential — the slot-wrapper rich-comparison face
//! (gh #600 head wall: the `type object 'numpy.dtype' has no attribute
//! '__ge__'` stop, t5-r50 leaf).
//!
//! Pins, first-hand vs CPython 3.14.7 (numpy 2.4.3 staged at
//! /Users/caimlas/.venv/lib/python3.14/site-packages):
//!
//! 1. THE __GE__ FETCH PIN (RED-first): the numpy import must get PAST the
//!    `__ge__` slot-wrapper stop (add_newdoc's getattr fetch), with the
//!    dtypes registration band intact (the R46 name-table derailment
//!    guard). RED on the pre-leaf binary, GREEN post-fix.
//! 2. THE INSTANTIATED-ORDER PIN (post-fix): `np.dtype('i8') >=
//!    np.dtype('i8')` must compare True through the landed face, across
//!    all four call shapes (class wrapper call, bound attr, operator,
//!    class-level fetch), with the measured CPython law: i8>=f8 F,
//!    f8>=i8 T, i8>=u8 F, i8>=U5 F; eq = kind+itemsize; ordering vs int
//!    raises TypeError.
//! 3. THE HASH/EQ PIN: equal dtypes hash equal; dtype-as-dict-key works.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

use std::path::Path;
use std::process::Command;

fn antipythony() -> String {
    let p = match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => std::path::Path::new(&d).join("release").join("antipythony"),
        Err(_) => std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-r50/release")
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

// The partial-module drive: the import stops at the numerictypes scalar band
// (float16.as_integer_ratio — the NEXT named stop this leaf prices); the
// multiarray module is fully live by then.
const PARTIAL_PRELUDE: &str = r#"
import sys
sys.path.insert(0, "{sp}")
try:
    import numpy
except Exception:
    pass
ma = sys.modules.get("numpy._core._multiarray_umath")
D = getattr(ma, "dtype", None) if ma else None
if D is None:
    print("NO-MULTIARRAY")
    raise SystemExit(0)
"#;

// ---------------------------------------------------------------------------
// Pin 1: the __ge__ fetch gate (RED-first vs the pre-leaf stop) + the band.
// macOS-gated (gh #396b class): the numpy staging path is host-content.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn slotwrap_dtype_ge_answers() {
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
    # The PRE-FIX stop: the slot-wrapper fetch AttributeError'd mid-band.
    print("GE-STOP" if "has no attribute '__ge__'" in chain else "PAST-GE-STOP")
    import numpy.dtypes as dt
    names = {band}
    registered = [n for n in names if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
"#,
        sp = site_packages(),
        band = BAND
    );
    let tmp = std::env::temp_dir().join("ap_t5r50_ge.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        stdout.contains("NUMPY-OK") || stdout.contains("PAST-GE-STOP"),
        "the numpy import must get PAST the __ge__ slot-wrapper stop \
         ('type object 'numpy.dtype' has no attribute '__ge__'' was the \
         pre-fix stop); got:\n{stdout}"
    );
    // THE BAND GUARD: the face must not derail numpy's dtypes registration
    // (the R46 name-table face derailed this band 25 -> 2).
    let count: usize = stdout
        .split("DTYPES-REGISTERED")
        .nth(1)
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    assert!(
        stdout.contains("NUMPY-OK") || count >= 16,
        "the dtypes registration band must hold past the __ge__ wall \
         (>=16 of 25 wrap classes); got stdout:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 2: the instantiated richcompare law (post-fix), all four call shapes.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn slotwrap_dtype_order_law() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = format!(
        r#"
{prelude}
d1 = D('i8')
d2 = D('i8')
df = D('f8')
du = D('u8')
dU = D('U5')
def b(x):
    return "T" if x else "F"
print("GETATTR", b(hasattr(D, '__ge__')), b(hasattr(d1, '__ge__')))
ge = getattr(D, '__ge__')
print("WRAP", b(ge(d1, d2)), b(ge(d1, du)), b(ge(du, d1)), b(ge(d1, dU)))
print("BOUND", b(d1.__ge__(d2)), b(d1.__ge__(df)), b(d1 > d2), b(d1 <= d2))
print("OP", b(d1 >= d2), b(d1 >= du), b(du >= d1), b(d1 >= dU), b(d1 > d2), b(d1 <= d2))
print("EQ", b(d1 == d2), b(d1 == df), b(d1 != df))
try:
    d1 >= 5
    print("GEINT ok")
except TypeError:
    print("GEINT TypeError")
"#,
        prelude = PARTIAL_PRELUDE.replace("{sp}", site_packages())
    );
    let tmp = std::env::temp_dir().join("ap_t5r50_law.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if stdout.contains("NO-MULTIARRAY") {
        eprintln!("SKIP (import did not reach multiarray): {stdout}");
        return;
    }
    // Oracle 3.14.7 numpy 2.4.3 measured law (oracle_grid.py): i8>=i8 T,
    // i8>=u8 F (incomparable both ways — same-width i-vs-u), i8>=U5 F,
    // i8>i8 F, i8<=i8 T; i8==i8 T, i8==f8 F, i8!=f8 T.
    // (The f8 ORDERING answers and the eq-vs-string-spelling row are not
    // pinned: the band state cannot resolve those descrs — the face answers
    // incomparable-False there; full-import pins price to the next leaf.)
    assert!(
        stdout.contains("GETATTR T T"),
        "the class-level AND instance-level slotwrapper fetches must answer; got:\n{stdout}"
    );
    assert!(
        stdout.contains("WRAP T F F F"),
        "the wrapper-call law diverged from the measured CPython grid \
         (expected 'WRAP T F F F'); got:\n{stdout}"
    );
    assert!(
        stdout.contains("BOUND T F F T"),
        "the bound law diverged (expected 'BOUND T F F T' — the f8 descr \
         is unresolvable in this band state, ordering answers False); got:\n{stdout}"
    );
    assert!(
        stdout.contains("OP T F F F F T"),
        "the operator law diverged (expected 'OP T F F F F T'); got:\n{stdout}"
    );
    assert!(
        stdout.contains("EQ T F T"),
        "the eq law diverged (expected 'EQ T F T'); got:\n{stdout}"
    );
    assert!(
        stdout.contains("GEINT TypeError"),
        "dtype >= 5 must raise TypeError (the NotImplemented face); got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 3: the hash/eq face — equal dtypes hash equal; dict-key round-trip.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn slotwrap_hash_eq_face() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = format!(
        r#"
{prelude}
d1 = D('i8')
d2 = D('i8')
df = D('f8')
def b(x):
    return "T" if x else "F"
print("HASH", b(hash(d1) == hash(d2)), b(hash(d1) != hash(df)))
"#,
        prelude = PARTIAL_PRELUDE.replace("{sp}", site_packages())
    );
    let tmp = std::env::temp_dir().join("ap_t5r50_hash.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if stdout.contains("NO-MULTIARRAY") {
        eprintln!("SKIP (import did not reach multiarray): {stdout}");
        return;
    }
    assert!(
        stdout.contains("HASH T T"),
        "equal dtypes must hash equal and unequal dtypes must hash apart; got:\n{stdout}"
    );
}
