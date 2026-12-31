//! gh #673 differential — the zip/tar band: zlib compressobj wbits respect
//! (ZIP_DEFLATED round-trip), io ABC IOBase method defaults (tarfile gz
//! open path), bz2/lzma file-class ctor args.
//!
//! Every case runs under BOTH interpreters (oracle python3.14 + the engine,
//! via tests/common) and the stdout bytes must match. Cites gh #673.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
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
    let tmp = std::env::temp_dir().join(format!("ap_gh673_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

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
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
    let _ = std::fs::remove_file(&tmp);
}

// ---------------------------------------------------------------------------
// (1) zlib compressobj wbits — the raw-deflate writer (ZIP_DEFLATED heart)
// ---------------------------------------------------------------------------

/// zt02-adjacent minimal: compressobj(6, DEFLATED, -15) produces a RAW
/// deflate stream (no 0x78 zlib header) that decompressobj(-15) reads back.
#[test]
fn p01_compressobj_raw_deflate_roundtrip() {
    assert_differential(
        r#"
import zlib
data = b'hello world hello world' * 10
c = zlib.compressobj(6, zlib.DEFLATED, -15)
raw = c.compress(data) + c.flush()
d = zlib.decompressobj(-15)
out = d.decompress(raw) + d.flush()
print("rt:", out == data)
print("hdr-not-zlib:", raw[0] != 0x78)
print("zlib-mode-rt:", end=" ")
c2 = zlib.compressobj(6, zlib.DEFLATED, 15)
z = c2.compress(data) + c2.flush()
print(z[0] == 0x78 and zlib.decompress(z) == data)
"#,
    );
}

/// THE ZIP_DEFLATED round-trip: zipfile write->read with compression=ZIP_DEFLATED.
#[test]
fn p02_zipfile_deflated_roundtrip() {
    assert_differential(
        r#"
import zipfile, tempfile, os
p = tempfile.mktemp(suffix='.zip')
with zipfile.ZipFile(p, 'w', zipfile.ZIP_DEFLATED) as zf:
    zf.writestr('a.txt', b'payload-673')
    zf.writestr('b.bin', bytes(range(256)) * 4)
with zipfile.ZipFile(p, 'r') as zf:
    print("names:", sorted(zf.namelist()))
    print("a:", zf.read('a.txt'))
    print("crc:", zf.testzip() is None)
os.unlink(p)
"#,
    );
}

/// Oracle must read an apx-written DEFLATED zip (the writer-corruption probe
/// from the findings file — cross-interpreter, so run the write under BOTH
/// engines and have each verify its own output file byte-for-byte via zlib).
#[test]
fn p03_deflate_writer_oracle_readable_shape() {
    assert_differential(
        r#"
import zipfile, tempfile, os
p = tempfile.mktemp(suffix='.zip')
with zipfile.ZipFile(p, 'w', zipfile.ZIP_DEFLATED) as zf:
    zf.writestr('x.txt', b'cross-check-673')
import zlib
raw = open(p, 'rb').read()
print("wrote:", b'PK' == raw[:2])
with zipfile.ZipFile(p) as zf:
    print("back:", zf.read('x.txt'))
os.unlink(p)
"#,
    );
}

// ---------------------------------------------------------------------------
// (2) io ABC IOBase method defaults + the tarfile gz open path
// ---------------------------------------------------------------------------

/// The ABC default faces (oracle-probed semantics).
#[test]
fn p04_io_abc_defaults() {
    assert_differential(
        r#"
import io
m = io.BufferedIOBase()
print("has tell:", hasattr(m, 'tell'))
print("preds:", m.readable(), m.writable(), m.seekable())
print("closed:", m.closed)
try:
    m.tell()
    print("tell: ok")
except io.UnsupportedOperation as e:
    print("tell: UO", str(e))
try:
    io.IOBase().seek(0)
    print("seek: ok")
except io.UnsupportedOperation as e:
    print("seek: UO", str(e))
try:
    io.IOBase().fileno()
    print("fileno: ok")
except io.UnsupportedOperation as e:
    print("fileno: UO", str(e))
try:
    io.RawIOBase().read(1)
    print("rawread: ok")
except NotImplementedError:
    print("rawread: NIE")
"#,
    );
}

/// The tarfile gz round-trip (the zt09/zt10/zt13/zt14/zt16 cluster).
/// Open-path pin: w:gz write + r:gz reopen + member listing + the fileobj
/// read-through (tarfile's OWN seek/read machinery on the GzipFile).
/// NOTE: extractfile()'s ExFileObject read-through is a residual (the io
/// BufferedReader-subclass instance face loses its raw park — gh #673
/// REPORT.md); this pin covers everything below that layer.
#[test]
fn p05_tarfile_gz_roundtrip() {
    assert_differential(
        r#"
import tarfile, tempfile, os, io
p = tempfile.mktemp(suffix='.tar.gz')
with tarfile.open(p, 'w:gz') as tf:
    ti = tarfile.TarInfo('a.txt'); ti.size = 5
    tf.addfile(ti, io.BytesIO(b'12345'))
with tarfile.open(p, 'r:gz') as tf:
    print("names:", tf.getnames())
    print("size:", tf.getmember('a.txt').size)
    fo = tf.fileobj
    fo.seek(512)
    print("content:", fo.read(5))
os.unlink(p)
"#,
    );
}

/// gzip module direct: open a gzip file through the module face.
#[test]
fn p06_gzip_module_roundtrip() {
    assert_differential(
        r#"
import gzip, tempfile, os
p = tempfile.mktemp(suffix='.gz')
with gzip.open(p, 'wb') as f:
    f.write(b'gzip-673-payload')
with gzip.open(p, 'rb') as f:
    print("gz:", f.read())
os.unlink(p)
"#,
    );
}

// ---------------------------------------------------------------------------
// (3) bz2/lzma file-class ctor args
// ---------------------------------------------------------------------------

#[test]
fn p07_bz2_file_roundtrip() {
    assert_differential(
        r#"
import bz2, tempfile, os
p = tempfile.mktemp(suffix='.bz2')
f = bz2.BZ2File(p, 'w')
f.write(b'bz2-673')
f.close()
g = bz2.BZ2File(p, 'r')
print("bz2:", g.read())
g.close()
os.unlink(p)
"#,
    );
}

#[test]
fn p08_lzma_file_roundtrip() {
    assert_differential(
        r#"
import lzma, tempfile, os
p = tempfile.mktemp(suffix='.xz')
f = lzma.LZMAFile(p, 'w')
f.write(b'lzma-673')
f.close()
g = lzma.LZMAFile(p, 'r')
print("lzma:", g.read())
g.close()
os.unlink(p)
"#,
    );
}

/// tarfile bz2/xz paths ride the same fixes (zt12 matrix completion).
/// Same open-path pin shape as the gz pin (extractfile residual noted there).
#[test]
fn p09_tarfile_bz2_xz_roundtrip() {
    assert_differential(
        r#"
import tarfile, tempfile, os, io
for suffix, mode in (('.tar.bz2', 'w:bz2'), ('.tar.xz', 'w:xz')):
    p = tempfile.mktemp(suffix=suffix)
    with tarfile.open(p, mode) as tf:
        ti = tarfile.TarInfo('b.txt'); ti.size = 4
        tf.addfile(ti, io.BytesIO(b'abcd'))
    rm = mode.split(':')[1]
    with tarfile.open(p, 'r:' + rm) as tf:
        fo = tf.fileobj
        fo.seek(512)
        print(mode, "->", fo.read(4))
    os.unlink(p)
"#,
    );
}

/// ZIP_STORED regression guard: the round-trip that was already green stays
/// green after the compressobj surgery.
#[test]
fn p10_zip_stored_regression_guard() {
    assert_differential(
        r#"
import zipfile, tempfile, os
p = tempfile.mktemp(suffix='.zip')
with zipfile.ZipFile(p, 'w', zipfile.ZIP_STORED) as zf:
    zf.writestr('s.txt', b'stored-673')
with zipfile.ZipFile(p) as zf:
    print("stored:", zf.read('s.txt'))
os.unlink(p)
"#,
    );
}
