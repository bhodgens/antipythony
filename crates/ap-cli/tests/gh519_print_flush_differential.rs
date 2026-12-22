//! gh519_print_flush_differential — gh #519: print(flush=True) was a no-op
//! (the kwarg was accepted and dropped at builtins.rs); the driver probe
//! printed buffered and a wedged process took ALL buffered progress with it
//! (the gh #435 lane read "zero output" as "hang before case 1").
//!
//! Faces gated (byte-exact vs the CPython 3.14 reference where the oracle
//! is deterministic; the timing rows assert MECHANISM, not wall clock):
//!   1. WEDGE VISIBILITY: a pipe reader sees the flush=True line while the
//!      child is still running (sleep barrier after the print). The default
//!      flush=False posture is the control — the unflushed line must NOT
//!      arrive before the barrier (buffered ordering preserved, per the
//!      ce-s1 merged-stream note the gh435 battery depends on).
//!   2. CLOSED-FILE flush: print(..., file=closed, flush=True) raises
//!      CPython's `ValueError: I/O operation on closed file` (the probe
//!      found flush-on-closed ValueError semantics; surfaced through the
//!      io stream's <closed> flag in the call_io flush arm).
//!   3. Mixed ordering: flush=True interleaved with buffered prints keeps
//!      the byte-exact stdout stream (no reordering, no duplicates).
//!   4. flush=False explicitly passed == default posture (truthiness arm).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use std::io::{BufRead as _, Read as _};
use std::process::Command;
use std::time::Instant;

mod common;

fn antipythony() -> std::path::PathBuf {
    // The debug helper binary (same resolver the other ap-cli suites use).
    common::antipythony_bin()
}
/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!("ap_gh519_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(antipythony()).arg(&tmp));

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
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// Face 1a: the WEDGE scenario — flush=True output reaches a pipe reader
/// BEFORE the child exits (sleep barrier proves the flush happened at the
/// print, not at end-of-run).
#[test]
fn gh519_flush_reaches_pipe_before_exit() {
    common::interpreter_gate();
    let src = "\
import time
print(\"progress-1\", flush=True)
time.sleep(3)
print(\"late-buffered\")
";
    let tmp = std::env::temp_dir().join(format!("ap_gh519_wedge_{}_1.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write wedge probe");

    let mut child = Command::new(antipythony())
        .arg(&tmp)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn antipythony wedge probe");
    let mut out = std::io::BufReader::new(child.stdout.take().expect("pipe"));
    let t0 = Instant::now();
    let mut line = String::new();
    out.read_line(&mut line)
        .expect("read flushed line from pipe");
    let flushed_at = t0.elapsed();
    assert_eq!(
        line, "progress-1\n",
        "flush=True line content diverges (got {line:?})"
    );
    // Drain the rest; the process must exit clean.
    let mut rest = String::new();
    out.read_to_string(&mut rest).expect("drain");
    let status = child.wait().expect("wait wedge probe");
    let exit_at = t0.elapsed();
    assert_eq!(status.code(), Some(0), "wedge probe exit code");
    assert_eq!(rest, "late-buffered\n", "post-barrier line content");
    // MECHANISM (not wall clock): with a real flush the flushed line arrives ~one process
    // startup before the 3s sleep barrier ends, so exit follows the first line by >= the
    // remaining sleep. With a no-op kwarg BOTH lines are buffered and land together at
    // exit: interval ~0. Interval form is robust to cold exec latency of the 235MB debug
    // binary (measured 1.8-3.2s page-in from cargo-run parents on macOS), which wall-clock
    // thresholds misread as "flush is a no-op".
    let interval = exit_at.saturating_sub(flushed_at);
    assert!(
        interval.as_secs_f64() >= 2.5,
        "flushed line and exit are {:.2}s apart — the kwarg is still a no-op \
         (with a real flush the 3s sleep barrier must still be pending after the line lands)",
        interval.as_secs_f64()
    );
    let _ = std::fs::remove_file(&tmp);
}

/// Face 1b (CONTROL): the default flush=False posture stays BUFFERED — the
/// unflushed line must NOT arrive before the barrier (this ordering is what
/// the gh435 battery's merged-stream pins depend on; gh #519 must not
/// change the default).
#[test]
fn gh519_default_posture_stays_buffered() {
    common::interpreter_gate();
    let src = "\
import time
print(\"buffered-early\")
time.sleep(3)
print(\"buffered-late\")
";
    let tmp = std::env::temp_dir().join(format!("ap_gh519_default_{}.py", std::process::id()));
    std::fs::write(&tmp, src).expect("write default-posture probe");

    let mut child = Command::new(antipythony())
        .arg(&tmp)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn antipythony default-posture probe");
    let mut out = std::io::BufReader::new(child.stdout.take().expect("pipe"));
    let t0 = Instant::now();
    let mut line = String::new();
    out.read_line(&mut line).expect("read first line from pipe");
    let elapsed = t0.elapsed();
    assert_eq!(line, "buffered-early\n", "control line content");
    assert!(
        elapsed.as_secs() >= 2,
        "UNFLUSHED line arrived after {:.2}s — the default posture started \
         flushing early (the gh435 merged-stream ordering depends on the \
         buffered default)",
        elapsed.as_secs_f64()
    );
    let mut rest = String::new();
    out.read_to_string(&mut rest).expect("drain");
    let status = child.wait().expect("wait");
    assert_eq!(status.code(), Some(0));
    assert_eq!(rest, "buffered-late\n");
    let _ = std::fs::remove_file(&tmp);
}

/// Face 2: flush on a CLOSED file raises CPython's exact ValueError.
#[test]
fn gh519_flush_on_closed_file_valueerror() {
    common::interpreter_gate();
    assert_differential(
        r#"
import io
f = io.StringIO()
print("before", file=f)
f.close()
try:
    print("x", file=f, flush=True)
except ValueError as e:
    print("VE:", e)
except Exception as e:
    print("E:", type(e).__name__, e)
# the direct flush() face answers the same text
try:
    f.flush()
except ValueError as e:
    print("direct VE:", e)
"#,
    );
}

/// Face 3 + 4: interleaved ordering byte-exact; explicit flush=False equals
/// the default posture.
#[test]
fn gh519_interleaved_ordering_and_false() {
    common::interpreter_gate();
    assert_differential(
        r#"
print("a", flush=True)
print("b")
print("c", flush=True)
print("d")
print("e", flush=False)
import sys
print("f", file=sys.stdout, flush=True)
print("g", file=sys.stdout, flush=False)
"#,
    );
}
