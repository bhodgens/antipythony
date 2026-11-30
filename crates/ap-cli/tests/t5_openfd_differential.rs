//! t5_openfd_differential — T5 openfd leaf (gh #57): builtin open()/io.open
//! with an INT first argument, byte-exact vs CPython 3.14.7.
//!
//! Ground truth probed live on CPython 3.14.7 (first-hand, this leaf):
//!   - open(pipe_w)            -> TextIOWrapper, .name == fd, mode 'r'
//!   - open(fd,'rb')           -> BufferedReader (bufsize != 0)
//!   - io.open(fd,'wb',0)      -> FileIO (buffering=0 unbuffered raw)
//!   - open(fd,'wb')           -> BufferedWriter
//!   - the fd is WRAPPED, not dup'd: fileno() == fd; close() closes the
//!     ORIGINAL fd unless closefd=False
//!   - open(-1) -> ValueError("negative file descriptor"); bad fd ->
//!     OSError(9, Bad file descriptor)
//!   - NO drain-at-open: io.open(fd) never touches the fd at open time
//!
//! Each case runs under BOTH interpreters; stdout+exit code must be
//! byte-identical (the t5_ctypes_differential harness shape).

mod common;

fn ap_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ap-run-eval")
}

fn differential(src: &str) {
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp =
        std::env::temp_dir().join(format!("ap_t5_openfd_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(ap_bin()).arg(&tmp));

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

/// The core shapes torch's subprocess path exercises: pipe-fd text read,
/// buffered binary read, unbuffered FileIO write-through, closefd=False
/// keep-alive, fd 0/1/2 class surfaces, and the two error shapes.
#[test]
fn t5_openfd_core_shapes_differential() {
    common::interpreter_gate();
    differential(
        r#"
import io, os, sys
out = []
def p(*a):
    out.append(" ".join(str(x) for x in a))

# shape 1: open(pipe_r) default text read
r, w = os.pipe()
os.write(w, b"line1\nline2")
os.close(w)
f = open(r)
p("1", type(f).__name__, f.mode, repr(f.name), f.fileno() == r)
p("1", repr(f.readline()))
f.close()

# shape 2: open(fd,'rb') buffered
r2, w2 = os.pipe()
os.write(w2, b"data123")
os.close(w2)
b = open(r2, 'rb')
p("2", type(b).__name__, repr(b.name), b.read())
b.close()

# shape 3: io.open(fd,'wb',0) unbuffered write-through
r3, w3 = os.pipe()
bw = io.open(w3, 'wb', 0)
p("3", type(bw).__name__, repr(bw.name))
bw.write(b"WR")
bw.close()
p("3", os.read(r3, 10))
os.close(r3)

# shape 4: closefd=False keeps the fd alive across close()
r4, w4 = os.pipe()
k = open(r4, closefd=False)
k.close()
os.write(w4, b'A')
p("4", os.read(r4, 1))
os.close(r4); os.close(w4)

# shape 5: fd 1 class surface (no close: stdout stays live)
f5 = open(1, 'w')
p("5", type(f5).__name__, repr(f5.name))

# shape 6: errors
try:
    open(9999)
except OSError as e:
    p("6", type(e).__name__, e.errno)
try:
    open(-1)
except ValueError as e:
    p("6", type(e).__name__, str(e))

# shape 7: open(0)
f7 = open(0)
p("7", type(f7).__name__, repr(f7.name), f7.mode)

sys.stdout.write("\n".join(out) + "\n")
"#,
    );
}

/// fd-open streams report their REAL io class via type() and __class__
/// (CPython: type(open(0)) is _io.TextIOWrapper).
#[test]
fn t5_openfd_type_surface_differential() {
    common::interpreter_gate();
    differential(
        r#"
import os
r, w = os.pipe()
os.write(w, b"hi")
f = open(r)
print(f.__class__.__name__)
print(type(f).__name__)
f.close()
r2, w2 = os.pipe()
bw = open(w2, 'wb')
print(type(bw).__name__)
bw.close()
os.close(r2)
"#,
    );
}
