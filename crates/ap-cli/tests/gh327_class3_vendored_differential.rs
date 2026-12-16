//! gh327_class3_vendored_differential — FACE-NOISE-CLASSES Class 3 gate.
//!
//! The re-exec/augmentation face diffed against live CPython 3.14 via the
//! shared reference seam:
//! - 3a: uuid full dir() + type checks (RESERVED_*/NAMESPACE_* str-ness),
//!   base64 _b32 family presence, csv Dialect/Sniffer/excel family.
//! - 3b: no `_ap_vendored_augmented` or stub internals in dir().
//! - 3c: uuid RESERVED_*/RFC_4122 are str (the pristine vendored source), no
//!   RFC_4122_ / _NSDNS* trailing-underscore mangling leaks.

use std::process::Command;

mod common;

fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp =
        std::env::temp_dir().join(format!("ap_gh327_c3_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// gh #327 3c: uuid RESERVED_*/NS constants — types + no mangled leaks.
#[test]
fn class3_uuid_reserved_and_ns_types() {
    common::interpreter_gate();
    assert_differential(
        r#"
import uuid
for n in ["RESERVED_NCS", "RFC_4122", "RESERVED_MICROSOFT", "RESERVED_FUTURE"]:
    v = getattr(uuid, n)
    print(n, type(v).__name__, repr(v))
for n in ["NAMESPACE_DNS", "NAMESPACE_URL", "NAMESPACE_OID", "NAMESPACE_X500"]:
    v = getattr(uuid, n)
    print(n, type(v).__name__)
print("mangled_leaks", [n for n in dir(uuid) if n.endswith("_") and n != "_"])
print("ns_leaks", [n for n in dir(uuid) if n.startswith("_NS")])
u = uuid.uuid4()
print("uuid4", type(u).__name__, u.version == 4)
print("nil", repr(uuid.NIL))
"#,
    );
}

/// gh #327 3a: uuid dir() parity (names only — the doc's 60-name win).
#[test]
fn class3_uuid_dir_names() {
    common::interpreter_gate();
    assert_differential(
        r#"
import uuid
names = sorted(n for n in dir(uuid) if not n.startswith("__"))
print(len(names))
print(names)
"#,
    );
}

/// gh #327 3a: base64 _b32 family presence (the doc's 26-name win).
#[test]
fn class3_base64_b32_family() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64
names = sorted(n for n in dir(base64) if n.startswith("_b32"))
print(names)
print("_b85 family", sorted(n for n in dir(base64) if n.startswith("_b85")))
print("b32encode", base64.b32encode(b"abc"))
print("b32decode", base64.b32decode(base64.b32encode(b"abc")))
"#,
    );
}

/// gh #327 3a: csv Dialect/Sniffer/excel family (the doc's 13-name win).
#[test]
fn class3_csv_family() {
    common::interpreter_gate();
    assert_differential(
        r#"
import csv, io
for n in ["Dialect", "Sniffer", "excel", "excel_tab", "unix_dialect", "Error", "StringIO", "__version__"]:
    v = getattr(csv, n, None)
    print(n, type(v).__name__)
print("sniff", csv.Sniffer().sniff("a,b,c\n1,2,3").delimiter)
print("excel delim", csv.excel.delimiter)
buf = io.StringIO()
csv.writer(buf).writerow(["x", "y"])
print("roundtrip", buf.getvalue().strip())
"#,
    );
}

/// gh #327 3a: statistics whole-module face (the doc's biggest single win).
#[test]
fn class3_statistics_face() {
    common::interpreter_gate();
    assert_differential(
        r#"
import statistics
print("mean", statistics.mean([1, 2, 3, 4]))
print("stdev", round(statistics.stdev([1, 2, 3, 4]), 6))
print("NormalDist", type(statistics.NormalDist).__name__)
d = statistics.NormalDist(0.0, 1.0)
print("pdf", round(d.pdf(0.0), 6))
print("dircount", len([n for n in dir(statistics) if not n.startswith("__annotate") and n != "__conditional_annotations__"]))
"#,
    );
}

/// gh #327 3b: no marker or stub internals on vendored-exec faces.
#[test]
fn class3_no_marker_or_internals() {
    common::interpreter_gate();
    assert_differential(
        r#"
import uuid, csv, statistics, json, re
for name in ["uuid", "csv", "statistics", "json", "re"]:
    m = __import__(name)
    bad = [n for n in dir(m) if n == "_ap_vendored_augmented" or n.startswith("__ap_")]
    print(name, bad)
"#,
    );
}
