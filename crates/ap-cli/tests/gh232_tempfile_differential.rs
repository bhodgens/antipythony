//! gh232 differential — the completed `tempfile` module surface.
//!
//! Byte-exact vs the live CPython 3.14 reference (reference-discovery seam
//! `tests/common/mod.rs`). Path-dependent values (temp file NAMES) are
//! asserted on invariants (prefix/suffix/parent dir); everything else is
//! compared byte-for-byte.
//!
//! Cites gh #232: gettempprefix/gettempprefixb/gettempdirb/mktemp/TMP_MAX/
//! tempdir/template — the 7 missing public names. Exercises the vendored
//! CPython Lib/tempfile.py (wholesale augment) INCLUDING the io.open
//! opener= face NamedTemporaryFile/TemporaryFile depend on, plus the
//! namespace-share fix that makes `tempfile.tempdir = X` visible to
//! gettempdir() (module attr == function globals, CPython semantics).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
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
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh232_tempfile_case_{}_{}.py",
        std::process::id(),
        n
    ));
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

/// gh #232's seven names: every one present, dir() parity on the public face.
#[test]
fn gh232_seven_names_present_differential() {
    assert_differential(
        r#"
import tempfile
print(tempfile.gettempprefix())
print(tempfile.gettempprefixb())
print(tempfile.TMP_MAX)
print(tempfile.template)
print(tempfile.tempdir is None)
print(tempfile.gettempdirb() == tempfile.gettempdir().encode())
print(callable(tempfile.mktemp))
missing = [n for n in ("gettempprefix", "gettempprefixb", "gettempdirb",
                       "mktemp", "TMP_MAX", "tempdir", "template")
           if not hasattr(tempfile, n)]
print("missing:", missing)
"#,
    );
}

/// mktemp: unique, never-created, prefix/suffix honored (no 'text' arg).
#[test]
fn gh232_mktemp_shape_differential() {
    assert_differential(
        r#"
import tempfile, os
p = tempfile.mktemp(suffix=".txt", prefix="gh232probe_")
print(p.endswith(".txt"))
print(os.path.basename(p).startswith("gh232probe_"))
print(os.path.exists(p))
p2 = tempfile.mktemp()
print(os.path.basename(p2).startswith("tmp"))
print(os.path.dirname(p2) == tempfile.gettempdir())
"#,
    );
}

/// NamedTemporaryFile: full create/write/read cycle through io.open(opener=).
#[test]
fn gh232_named_temp_file_cycle_differential() {
    assert_differential(
        r#"
import tempfile, os
with tempfile.NamedTemporaryFile(mode="w+", suffix=".log", prefix="gh232n_",
                                 delete=False) as f:
    f.write("hello gh232")
    name = f.name
print(name.endswith(".log"))
print(os.path.basename(name).startswith("gh232n_"))
print(open(name).read())
os.unlink(name)
# binary mode roundtrip
with tempfile.NamedTemporaryFile(delete=False) as f:
    f.write(b"bin-bytes")
    bname = f.name
print(open(bname, "rb").read() == b"bin-bytes")
os.unlink(bname)
# delete_on_close=False keeps the file
ntf = tempfile.NamedTemporaryFile(delete=False)
ntf.write(b"keep")
ntf.close()
print(open(ntf.name, "rb").read())
os.unlink(ntf.name)
"#,
    );
}

/// TemporaryFile + SpooledTemporaryFile (rollover drains through detach).
#[test]
fn gh232_temp_and_spooled_differential() {
    assert_differential(
        r#"
import tempfile
tf = tempfile.TemporaryFile(mode="w+b")
tf.write(b"tfdata"); tf.seek(0)
print(tf.read()); tf.close()
st = tempfile.SpooledTemporaryFile(max_size=10)
st.write(b"x" * 100)
st.seek(0)
print(len(st.read()))
st.close()
st2 = tempfile.SpooledTemporaryFile()
st2.write(b"small")
st2.seek(0)
print(st2.read()); st2.close()
"#,
    );
}

/// tempdir override visibility: module-global write reaches gettempdir.
#[test]
fn gh232_tempdir_override_differential() {
    assert_differential(
        r#"
import tempfile
tempfile.tempdir = "/tmp"
print(tempfile.gettempdir())
print(tempfile.gettempdirb())
tempfile.tempdir = None
"#,
    );
}

/// mkstemp/mkdtemp with dir=/prefix=/suffix= kwargs (the vendored loop).
#[test]
fn gh232_mkstemp_mkdtemp_kwargs_differential() {
    assert_differential(
        r#"
import tempfile, os
d = tempfile.mkdtemp(prefix="gh232d_")
print(os.path.isdir(d))
print(os.path.basename(d).startswith("gh232d_"))
fd, p = tempfile.mkstemp(suffix=".log", prefix="g232_", dir=d)
os.write(fd, b"z"); os.close(fd)
print(os.path.dirname(p) == d)
print(os.path.basename(p).startswith("g232_"))
print(p.endswith(".log"))
os.unlink(p); os.rmdir(d)
"#,
    );
}

/// TemporaryDirectory context manager over the vendored face.
#[test]
fn gh232_tempdir_ctx_differential() {
    assert_differential(
        r#"
import tempfile, os
with tempfile.TemporaryDirectory(prefix="gh232td_") as td:
    print(os.path.isdir(td))
    print(os.path.basename(td).startswith("gh232td_"))
"#,
    );
}
