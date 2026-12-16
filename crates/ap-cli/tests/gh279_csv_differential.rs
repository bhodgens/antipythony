//! gh #279: csv face gaps vs CPython 3.14 — the post-class-3-recovery
//! remainder: QUOTE_NOTNULL/QUOTE_STRINGS constants, _Dialect + types module
//! attrs, the _csv re-export callables at builtin_function_or_method kind
//! (DictReader/DictWriter as real classes), the full behavior battery
//! (multiline quoted fields, the dialect registry + unknown-dialect Error
//! rows, field_size_limit set/get, DictReader restkey/restval, DictWriter
//! writeheader/extrasaction, Sniffer heuristics), and the reader(42)
//! TypeError divergence named in the issue.
//!
//! Differential vs CPython 3.14 (byte-exact stdout + exit code).

mod common;

fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_gh279_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out,
        actual_out,
        "stdout mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn gh279_csv_face_kinds_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import csv
print(sorted(csv.__all__))
print(csv.QUOTE_ALL, csv.QUOTE_MINIMAL, csv.QUOTE_NONNUMERIC, csv.QUOTE_NONE,
      csv.QUOTE_NOTNULL, csv.QUOTE_STRINGS)
for n in ["Dialect", "Error", "Sniffer", "StringIO", "_Dialect", "excel",
          "excel_tab", "unix_dialect", "types", "DictReader", "DictWriter",
          "field_size_limit", "get_dialect", "list_dialects", "reader",
          "register_dialect", "unregister_dialect", "writer"]:
    print(n, type(getattr(csv, n)).__name__)
print(csv.__version__)
"#,
    );
}

#[test]
fn gh279_csv_behavior_battery_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import csv, io
print(list(csv.reader(io.StringIO("a,b\n1,2\n"))))
print(list(csv.reader(io.StringIO('a,"b\nb",c\n'))))
print(list(csv.reader(io.StringIO('"he said ""hi"""\n'))))
try:
    csv.reader(42)
except TypeError as e:
    print("TypeError:", e)
w = io.StringIO()
csv.writer(w).writerow(["a", "b,c", 'd"e', None, 1])
print(repr(w.getvalue()))
w2 = io.StringIO()
csv.writer(w2, quoting=csv.QUOTE_ALL).writerow(["a", 1])
print(repr(w2.getvalue()))
print(csv.list_dialects())
try:
    csv.get_dialect("nope")
except csv.Error as e:
    print("Error:", e)
csv.register_dialect("mine", delimiter=";")
print("mine" in csv.list_dialects())
print(list(csv.reader(io.StringIO("a;b\n1;2\n"), "mine")))
try:
    csv.unregister_dialect("nope2")
except csv.Error as e:
    print("Error:", e)
try:
    csv.Dialect()
except csv.Error as e:
    print("Error:", e)
print(csv.unix_dialect.lineterminator, csv.excel_tab.delimiter)
print(type(csv.get_dialect("excel")).__name__)
print(csv.field_size_limit(), csv.field_size_limit(1000), csv.field_size_limit())
dr = csv.DictReader(io.StringIO("a,b\n1,2\n3,4\n"))
print(dr.fieldnames, list(dr))
dr2 = csv.DictReader(io.StringIO("a,b\n1,2,3\n"), restkey="rk", restval="rv")
print(list(dr2))
f = io.StringIO()
dw = csv.DictWriter(f, fieldnames=["a", "b"])
dw.writeheader()
dw.writerow({"a": 1, "b": 2})
print(repr(f.getvalue()))
s = csv.Sniffer()
print(s.sniff("a;b;c\n1;2;3\n").delimiter)
print(s.has_header("a,b\n1,2\n"))
print(s.has_header("1,2\n3,4\n"))
"#,
    );
}
