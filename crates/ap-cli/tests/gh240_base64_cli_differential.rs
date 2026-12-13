//! gh240_base64_cli_differential — gh #240 gate.
//!
//! Completes the base64 legacy CLI-helper band: encode/decode file-object
//! faces, main() (the `python -m base64` CLI shape: -h/-d/-e/-u getopt
//! arm, file argument, piped stdin, the gh-138775 tty-slurp branch, the
//! getopt.error -> usage+exit(2) face), + module attrs (binascii/struct/
//! bytes_types). Byte-exact vs a live CPython 3.14 resolved through the
//! shared reference seam (AP_CONFORM_REFERENCE_PYTHON then PATH
//! python3.14, --version-checked; SKIP unless AP_REQUIRE_REFERENCE=1).
//!
//! The implementation vendored the VERBATIM 3.14 def-band
//! (vendored_stdlib/base64_cli_face.py) — encode/decode/main ride the
//! engine's own exec machinery, so the differential is by construction:
//! any divergence here is an ENGINE gap, not a port typo. The probe
//! drives both interpreters through identical shapes: patched argv,
//! BytesIO-backed stdin wrappers (isatty=False -> buffer path, mirroring
//! the piped-CLI shape), bytes-through-buffer writes, and SystemExit(2)
//! on a bad short option with the exact usage line count.
//!
//! Values corpus: the probe imports only base64/io/sys (S-05-20
//! documented-divergence row posture); no salted hash, no forbidden
//! APIs, wall-clock-free.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit 0.
/// ap-run-eval takes a FILE (no -c / -S), so the source is staged into a
/// unique temp file per call (same shape as gh202_base64_b32_differential).
fn assert_differential(src: &str) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("gh240_b64_{n}_{:?}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("stage gh240 probe");
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => {
            let _ = std::fs::remove_file(&tmp);
            return; // SKIP printed by the seam, or panic under
                    // AP_REQUIRE_REFERENCE=1.
        }
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg(&tmp)
        .output()
        .expect("spawn reference python3.14");
    // CARGO_BIN_EXE resolves to a freshly built binary in the SAME profile
    // as the test (gh #71 discipline).
    let actual = Command::new(env!("CARGO_BIN_EXE_ap-run-eval"))
        .arg(&tmp)
        .output()
        .expect("spawn antipythony");
    let _ = std::fs::remove_file(&tmp);
    let expected_out = String::from_utf8_lossy(&expected.stdout);
    let actual_out = String::from_utf8_lossy(&actual.stdout);
    let case = |tag: &str, text: &str| {
        for (i, line) in text.lines().enumerate() {
            println!("  {tag}{i:03}: {line}");
        }
    };
    if expected_out != actual_out || expected.status.code() != actual.status.code() {
        case("REF", &expected_out);
        case("GOT", &actual_out);
        panic!(
            "gh240 base64 CLI differential diverged: rc ref={:?} got={:?}",
            expected.status.code(),
            actual.status.code()
        );
    }
}

// ---------------------------------------------------------------------------
// Module face: encode/decode(file->file) round-trips, exact error text,
// __doc__ parity, module attrs (binascii/struct/bytes_types).
// ---------------------------------------------------------------------------

#[test]
fn gh240_encode_decode_file_faces_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64, io, os, tempfile
def t(label, fn):
    try:
        print(label, '->', repr(fn()))
    except Exception as e:
        print(label, '!!', type(e).__name__, '|', e)
# module attrs (dir()-band parity; issue body names them explicitly).
print('bytes_types:', base64.bytes_types == (bytes, bytearray))
print('binascii mod:', type(base64.binascii).__name__)
print('struct mod:', type(base64.struct).__name__)
# doc parity (CPython's exact one-liners).
print('enc doc:', base64.encode.__doc__)
print('dec doc:', base64.decode.__doc__)
print('main doc:', base64.main.__doc__)
# encode: multi-chunk (>= MAXBINSIZE so the 57-byte wraparound loop runs)
d = tempfile.mkdtemp()
p = os.path.join(d, 'in.bin')
with open(p, 'wb') as f:
    f.write(b'filedata' * 100)
out = io.BytesIO()
with open(p, 'rb') as f:
    base64.encode(f, out)
print('enc len:', len(out.getvalue()), 'tail:', repr(out.getvalue()[-8:]))
p2 = os.path.join(d, 'in.b64')
with open(p2, 'wb') as f:
    f.write(out.getvalue())
out2 = io.BytesIO()
with open(p2, 'rb') as f:
    base64.decode(f, out2)
print('roundtrip:', out2.getvalue() == b'filedata' * 100)
# exact 57-byte chunking: 57 bytes = 19 full groups, no padding line.
out3 = io.BytesIO()
with open(p, 'rb') as f:
    base64.encode(io.BytesIO(f.read(57)), out3)
print('enc 57:', len(out3.getvalue()), repr(out3.getvalue()[-3:]))
# error faces (exact AttributeError/TypeError text from CPython's own
# def-band — the file-object protocol is probed, not pre-validated).
t('enc str', lambda: base64.encode('x', 'y'))
t('enc none', lambda: base64.encode(None, None))
t('enc 1arg', lambda: base64.encode(io.BytesIO(b'x')))
t('dec str', lambda: base64.decode('x', 'y'))
t('dec none', lambda: base64.decode(None, None))
# empty input encodes to nothing.
out4 = io.BytesIO()
base64.encode(io.BytesIO(b''), out4)
print('enc empty:', repr(out4.getvalue()))
# 1-byte input: the '=' pad tail.
out5 = io.BytesIO()
base64.encode(io.BytesIO(b'a'), out5)
print('enc 1:', repr(out5.getvalue()))
# non-multiple-of-3 tail.
out6 = io.BytesIO()
base64.encode(io.BytesIO(b'ab'), out6)
print('enc 2:', repr(out6.getvalue()))
# decode with whitespace/newlines in the stream (a2b discards them).
enc7 = io.BytesIO(b'YWJj\nZGVm\n')
out7 = io.BytesIO()
base64.decode(enc7, out7)
print('dec nl:', repr(out7.getvalue()))
# decode empty stream.
out8 = io.BytesIO()
base64.decode(io.BytesIO(b''), out8)
print('dec empty:', repr(out8.getvalue()))
"#,
    );
}

// ---------------------------------------------------------------------------
// main(): the argv-shape cases the issue calls out — patched argv,
// BytesIO-backed stdin (isatty False -> buffer path, the piped-CLI shape),
// -h usage band, -d/-u decode arms, bad-option getopt.error ->
// usage + SystemExit(2), '-' stdin sentinel.
// ---------------------------------------------------------------------------

#[test]
fn gh240_main_cli_faces_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import base64, io, sys

class OutWrap:
    def __init__(self, buf):
        self.buffer = buf
    def write(self, s):
        pass
    def flush(self):
        pass

class InWrap:
    def __init__(self, buf):
        self.buffer = buf
    def isatty(self):
        return False

real_stdout = sys.stdout
real_stderr = sys.stderr
real_stdin = sys.stdin

# -e (default) over piped-shaped stdin.
out = io.BytesIO()
sin = io.TextIOWrapper(io.BytesIO(b'argvdata'))
sin.isatty = lambda: False
sys.stdin = sin
sys.stdout = OutWrap(out)
sys.argv = ['base64', '-e', '-']
base64.main()
sys.stdout = real_stdout
print('main-e:', repr(out.getvalue()))

# no-option default encodes too.
out0 = io.BytesIO()
sin0 = InWrap(io.BytesIO(b'plain'))
sys.stdin = sin0
sys.stdout = OutWrap(out0)
sys.argv = ['base64']
base64.main()
sys.stdout = real_stdout
print('main-default:', repr(out0.getvalue()))

# -h: the usage band (4 lines; head word; note -h RETURNS, no exit).
sys.argv = ['base64', '-h']
cap = []
class Cap:
    def write(self, s):
        cap.append(s)
    def flush(self):
        pass
sys.stdout = Cap()
base64.main()
sys.stdout = real_stdout
text = ''.join(cap)
print('main-h lines:', len(text.splitlines()))
print('main-h head:', text.splitlines()[0].split(' ')[0])
print('main-h dashes:', text.splitlines()[0].count('-h|-d|-e|-u'))

# -d decode arm over an encoded stream (trailing newline included).
enc = InWrap(io.BytesIO(b'aGVsbG8gYmFzZTY0IG1haW4oKQ==\n'))
dec_out = io.BytesIO()
sys.stdin = enc
sys.stdout = OutWrap(dec_out)
sys.argv = ['base64', '-d']
base64.main()
print('main-d:', repr(dec_out.getvalue()))

# -u is a decode alias.
enc2 = InWrap(io.BytesIO(b'YQ==\n'))
dec_out2 = io.BytesIO()
sys.stdin = enc2
sys.stdout = OutWrap(dec_out2)
sys.argv = ['base64', '-u']
base64.main()
print('main-u:', repr(dec_out2.getvalue()))

# file argument: '-' sentinel vs a real path (open(path,'rb')).
import os, tempfile
d = tempfile.mkdtemp()
pf = os.path.join(d, 'x.bin')
with open(pf, 'wb') as f:
    f.write(b'filearg')
out3 = io.BytesIO()
sys.stdout = OutWrap(out3)
sys.argv = ['base64', pf]
base64.main()
sys.stdout = real_stdout
print('main-file:', repr(out3.getvalue()))

# missing file: open() raises FileNotFoundError (raw, no catch in main).
out4 = io.BytesIO()
sys.stdout = OutWrap(out4)
sys.argv = ['base64', '/nonexistent/gh240/xyz']
try:
    base64.main()
    print('main-missing: no raise')
except FileNotFoundError as e:
    sys.stdout = real_stdout
    print('main-missing:', type(e).__name__, e.errno)

# bad option: getopt.error -> redirect stdout=stderr, print msg + usage,
# sys.exit(2) -> SystemExit(2).
errbuf = []
class ErrCap:
    def write(self, s):
        errbuf.append(s)
    def flush(self):
        pass
sys.stderr = ErrCap()
sys.argv = ['base64', '-z']
try:
    base64.main()
    sys.stdout = real_stdout
    print('main-z: no exit')
except SystemExit as e:
    sys.stderr = real_stderr
    sys.stdout = real_stdout
    txt = ''.join(errbuf)
    print('main-z rc:', e.code)
    print('main-z msg:', txt.splitlines()[0])
    print('main-z usage lines:', len(txt.splitlines()))

# multi-option: -d twice + junk positional (getopt returns both; main
# uses args[0] != '-' as the file path -> open raises).
out5 = io.BytesIO()
sys.stdout = OutWrap(out5)
sys.argv = ['base64', '-d', '-d', '/nonexistent/gh240/abc']
try:
    base64.main()
    print('main-dd: no raise')
except FileNotFoundError:
    sys.stdout = real_stdout
    print('main-dd: FileNotFoundError')
sys.stdout = real_stdout

# longer payload through the piped buffer path (> 57 bytes so the
# encode chunking loop iterates inside main).
big = bytes(range(120))
out6 = io.BytesIO()
sin6 = InWrap(io.BytesIO(big))
sys.stdin = sin6
sys.stdout = OutWrap(out6)
sys.argv = ['base64']
base64.main()
sys.stdout = real_stdout
print('main-big len:', len(out6.getvalue()), 'tail:', repr(out6.getvalue()[-6:]))
"#,
    );
}

// ---------------------------------------------------------------------------
// The REAL subprocess CLI shape: `<interp> -m base64` with a piped stdin
// and a file argument — the exact `python -m base64` consumption the
// issue's consumers have. CPython runs `-m base64`; the engine side runs
// a staged driver that execs the module face over sys.argv (the native
// module never runs as __main__; CPython's -m entry calls main() with
// argv[0] = the module file — reproduced with argv[0] patched + the
// same file/piped paths). stdout bytes must match exactly.
// ---------------------------------------------------------------------------

#[test]
fn gh240_main_subprocess_pipe_differential() {
    common::interpreter_gate();
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    // CPython side: the REAL `-m base64` (piped stdin, then -d round-trip).
    let enc = Command::new(py)
        .arg("-S")
        .arg("-m")
        .arg("base64")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write as _;
            let _ = c.stdin.as_mut().unwrap().write_all(&vec![0xAAu8; 200]);
            drop(c.stdin.take());
            c.wait_with_output()
        })
        .expect("run python -m base64");
    assert_eq!(enc.status.code(), Some(0), "reference -m base64 rc");
    // Engine side: staged driver with argv[0]='base64' + piped-equivalent
    // BytesIO stdin (identical bytes through the identical vendored main).
    let driver = r#"
import base64, io, sys
class InWrap:
    def __init__(self, buf):
        self.buffer = buf
    def isatty(self):
        return False
class OutWrap:
    def __init__(self, buf):
        self.buffer = buf
    def write(self, s):
        pass
    def flush(self):
        pass
real = sys.stdout
sys.argv = ['base64']
sys.stdin = InWrap(io.BytesIO(bytes([0xAA] * 200)))
out = io.BytesIO()
sys.stdout = OutWrap(out)
base64.main()
sys.stdout = real
sys.stdout.write(repr(out.getvalue()) + '\n')
"#;
    let tmp = std::env::temp_dir().join(format!("gh240_pipe_{:?}.py", std::process::id()));
    std::fs::write(&tmp, driver).expect("stage pipe driver");
    let actual = Command::new(env!("CARGO_BIN_EXE_ap-run-eval"))
        .arg(&tmp)
        .output()
        .expect("spawn antipythony pipe driver");
    let _ = std::fs::remove_file(&tmp);
    // Compare the ENCODED BYTES: CPython wrote them raw; the engine driver
    // emitted repr() of its buffer. Parse both to bytes and compare.
    let cpython_out = String::from_utf8_lossy(&enc.stdout).to_string();
    let engine_out = String::from_utf8_lossy(&actual.stdout);
    let engine_repr = engine_out.lines().next().unwrap_or("").trim().to_string();
    let engine_bytes = engine_repr
        .strip_prefix('b')
        .and_then(|r| {
            let inner = r.trim_matches(|c| c == '\'' || c == '"');
            // repr-of-bytes escapes: decode \n \xNN via a tiny walk.
            let mut out = Vec::new();
            let mut it = inner.chars();
            while let Some(c) = it.next() {
                match c {
                    '\\' => match it.next() {
                        Some('n') => out.push(b'\n'),
                        Some('t') => out.push(b'\t'),
                        Some('r') => out.push(b'\r'),
                        Some('\\') => out.push(b'\\'),
                        Some('\'') => out.push(b'\''),
                        Some('x') => {
                            let h: String = (0..2).filter_map(|_| it.next()).collect();
                            out.push(u8::from_str_radix(&h, 16).ok()?);
                        }
                        _ => return None,
                    },
                    _ => out.push(c as u8),
                }
            }
            Some(out)
        })
        .unwrap_or_default();
    assert_eq!(
        cpython_out.into_bytes(),
        engine_bytes,
        "gh240 piped-CLI encode bytes diverged (rc got={:?})",
        actual.status.code()
    );
}

// ---------------------------------------------------------------------------
// sys stream faces the CLI rides on: stdout.buffer.write byte counter,
// stdin.isatty live answer (piped gate => False on both sides).
// ---------------------------------------------------------------------------

#[test]
fn gh240_sys_stream_faces_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import sys
# piped gate: isatty False on BOTH interpreters (the reference runs -S
# under a pipe; the engine's live isatty(0) sees the same pipe).
print('stdin.isatty:', sys.stdin.isatty())
# stdout.buffer is a byte-level write face; write returns a count.
n = sys.stdout.buffer.write(b'gh240-buffer\n')
print('buf write n:', n)
# stdin.buffer read (the gate pipes no stdin; EOF -> empty).
b = sys.stdin.buffer.read()
print('stdin buf read:', repr(b))
"#,
    );
}
