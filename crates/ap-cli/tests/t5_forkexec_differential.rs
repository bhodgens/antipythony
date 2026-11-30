// t5_forkexec_differential — T5 forkexec leaf (gh #62): REAL
// _posixsubprocess.fork_exec + os.waitpid/waitstatus band, byte-exact vs
// CPython 3.14.7.
//
// RED-FIRST pins (captured live from CPython 3.14.7 BEFORE the fix — every
// case below fails on the pre-leaf binary: fork_exec raise-stub
// NotImplementedError, waitpid (0,0) stub, WIFEXITED-const-not-callable,
// waitstatus_to_exitcode identity stub):
//
//   1. os.waitstatus_to_exitcode real: exit status -> code, signalled ->
//      negative, stopped -> ValueError
//      ("process stopped by delivery of signal N"), W-core -> ValueError.
//   2. os.WIFEXITED/WEXITSTATUS/WIFSIGNALED/WTERMSIG/WIFSTOPPED/WSTOPSIG/
//      WCOREDUMP are CALLABLE functions (the stub ships ints) with CPython's
//      bit math on darwin (16-bit status: exit<<8, core 0x80, sig 0x7f
//      stopped / low 7 bits signalled).
//   3. os.waitpid on a reaped pid raises ChildProcessError
//      ("[Errno 10] No child processes"); the (0,0) stub silently succeeds.
//   4. subprocess.run(["echo","hi"]) END-TO-END: CompletedProcess with
//      args/returncode and stdout=None (no capture) — the THE-GATE shape.
//   5. subprocess.run(..., capture_output=True) byte-exact stdout/stderr
//      bytes + returncode (the stretch-goal differential, one pipe each
//      way -> the selectors single-read fast path).
//   6. exit code propagation (sh -c 'exit 3' -> 3) and signal death
//      (kill -TERM $$ -> returncode -15).
//   7. FileNotFoundError taxonomy: exec failure over the errpipe handshake
//      surfaces as FileNotFoundError with errno 2 + the filename
//      ("[Errno 2] No such file or directory: '<path>'").
//   8. check=True raising CalledProcessError with the CPython __str__ text.
//   9. cwd= honored + env= honored (byte-exact observable effect).
//
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code
/// (same shape as t5_openfd_differential.rs / t5_ctypes_differential.rs).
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
    let tmp = std::env::temp_dir().join(format!(
        "ap_t5_forkexec_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(bin).arg(&tmp));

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

#[test]
fn t5_fe_waitstatus_to_exitcode_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
print(os.waitstatus_to_exitcode(0), os.waitstatus_to_exitcode(0x300))
print(os.waitstatus_to_exitcode(0x0f))
try:
    os.waitstatus_to_exitcode(0x7f)
except ValueError as e:
    print("VE:", e)
try:
    os.waitstatus_to_exitcode(0x827f)
except ValueError as e:
    print("VE2:", e)
"#,
    );
}

#[test]
fn t5_fe_waitstatus_helpers_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
print(callable(os.WIFEXITED), callable(os.WEXITSTATUS), callable(os.WIFSTOPPED))
print(callable(os.WIFSIGNALED), callable(os.WTERMSIG), callable(os.WSTOPSIG), callable(os.WCOREDUMP))
print(os.WIFEXITED(0x300), os.WEXITSTATUS(0x300))
print(os.WIFSIGNALED(0x0f), os.WTERMSIG(0x0f), os.WIFEXITED(0x0f))
print(os.WIFSTOPPED(0x7f), os.WSTOPSIG(0x7f))
print(os.WCOREDUMP(0x80 | 0x300), os.WCOREDUMP(0x300))
print(os.WIFCONTINUED(0xffff))
"#,
    );
}

#[test]
fn t5_fe_waitpid_echild_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os, errno
try:
    os.waitpid(999999, 0)
except ChildProcessError as e:
    print("CPE:", e.errno, e)
print(os.WNOHANG)
"#,
    );
}

#[test]
fn t5_fe_run_basic_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import subprocess
r = subprocess.run(["echo", "hi"])
print("rc:", r.returncode)
print("stdout:", r.stdout)
print("args:", r.args)
print(type(r).__name__)
"#,
    );
}

#[test]
fn t5_fe_run_capture_output_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import subprocess
r = subprocess.run(["echo", "hi"], capture_output=True)
print(repr(r.stdout), repr(r.stderr), r.returncode)
r2 = subprocess.run(["/bin/sh", "-c", "echo out; echo err 1>&2"], capture_output=True)
print(repr(r2.stdout), repr(r2.stderr), r2.returncode)
"#,
    );
}

#[test]
fn t5_fe_run_exitcode_signal_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import subprocess
r3 = subprocess.run(["/bin/sh", "-c", "exit 3"])
print("rc3:", r3.returncode)
r4 = subprocess.run(["/bin/sh", "-c", "kill -TERM $$"])
print("rcTERM:", r4.returncode)
"#,
    );
}

#[test]
fn t5_fe_run_exec_failure_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import subprocess
try:
    subprocess.run(["/nonexistent-cmd-xyz"])
except FileNotFoundError as e:
    print("FNF:", e.errno, repr(e.filename), e)
try:
    subprocess.run(["nonexistent-relative-cmd-xyz"])
except FileNotFoundError as e:
    print("FNF2:", e.errno, repr(e.filename))
"#,
    );
}

#[test]
fn t5_fe_run_check_calledprocess_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import subprocess
try:
    subprocess.run(["/bin/sh", "-c", "exit 7"], check=True)
except subprocess.CalledProcessError as e:
    print("CPE:", e.returncode, e.cmd)
    print(str(e))
r = subprocess.run(["/bin/sh", "-c", "exit 0"], check=True)
print("ok:", r.returncode)
"#,
    );
}

#[test]
fn t5_fe_run_cwd_env_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os, subprocess
r = subprocess.run(["pwd"], capture_output=True, cwd="/tmp")
print(r.stdout.decode() == "/private/tmp\n", r.returncode)
r2 = subprocess.run(["/bin/sh", "-c", "echo $T5FE_PROBE"], capture_output=True,
                    env={"T5FE_PROBE": "zorp", "PATH": os.environ.get("PATH", "")})
print(repr(r2.stdout), r2.returncode)
"#,
    );
}

#[test]
fn t5_fe_run_devnull_stdin_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import subprocess
r = subprocess.run(["cat"], capture_output=True, stdin=subprocess.DEVNULL)
print(repr(r.stdout), r.returncode)
# stdout=DEVNULL: child writes to the void, parent captures nothing
r2 = subprocess.run(["echo", "into-the-void"], stdout=subprocess.DEVNULL)
print(r2.stdout, r2.returncode)
"#,
    );
}
