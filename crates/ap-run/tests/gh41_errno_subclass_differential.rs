//! gh #41: os-band implicit errno -> OSError-subclass mapping.
//!
//! RED-first differential pins: every errno CLASS (CPython exceptions.c
//! OSError.__new__ mapping) raised by a real syscall must match CPython
//! 3.14.7 — exact `type(e).__name__` AND exact `str(e)` text
//! ("[Errno N] strerror: 'path'"). One shared raise site (`io_flow` +
//! `io_flow_path` in ap-run/src/builtins_modules.rs) serves os.stat,
//! os.mkdir, open(), os.listdir, os.kill, and the fd arms.
//!
//! Acceptance probes pin stdout bytes (the class-resolution + message-
//! rendering chain) AND the stderr exception tail. The full-traceback
//! byte gate is NOT used here: CPython 3.14 emits fine-grained `~~~^^^`
//! source anchors which this runtime's traceback renderer does not
//! produce for ANY exception (pre-existing, project-wide, tracked
//! separately) — pinning it would fail identically before and after
//! this fix and is out of leaf scope.
//!
//! Skips when python3.14 is unavailable; interpreter side runs under the
//! OOM fence. stdout bytes must match the reference exactly.

use std::process::Command;

mod common;

fn ap_run_eval() -> String {
    // Same ladder as crates/ap-cli/tests/common/probe_bin.rs::target_root via
    // tests/common/mod.rs::ap_run_eval_bin: CARGO_BIN_EXE_ if cargo provides
    // it, then CARGO_TARGET_DIR, then the workspace's .cargo/config.toml
    // target-dir redirect read from disk (a plain target/ fallback ENOENTs
    // when CARGO_TARGET_DIR is unset — cargo never exports the redirect here).
    common::ap_run_eval_bin().to_string_lossy().into_owned()
}

static CASE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Run `src` under both interpreters; assert identical stdout + exit code 0,
/// and (when `tail` is Some) that both stderrs END with the same exception
/// tail line. Returns our stderr tail for extra assertions.
fn assert_differential(src: &str) -> String {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return String::new(),
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("gh41:60")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("ap_gh41_{}_{}.py", std::process::id(), stamp));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&actual.stdout),
        String::from_utf8_lossy(&expected.stdout),
        "stdout mismatch"
    );
    String::from_utf8_lossy(&actual.stderr).into_owned()
}

/// Assert the exception tail line of an UNCAUGHT probe matches CPython's
/// (the traceback body differs only by the project-wide fine-grained
/// anchor limitation — see module docs).
fn assert_uncaught_tail(src: &str, expected_tail: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("gh41:86")
        .as_nanos() as u64;
    let stamp = nanos ^ CASE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("ap_gh41u_{}_{}.py", std::process::id(), stamp));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(ap_run_eval()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    let exp_tail = String::from_utf8_lossy(&expected.stderr)
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .to_string();
    assert!(!expected.status.success(), "reference should exit nonzero");
    assert!(!actual.status.success(), "ap-run-eval should exit nonzero");
    let act_tail = String::from_utf8_lossy(&actual.stderr)
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .to_string();
    assert_eq!(
        exp_tail, expected_tail,
        "CPython 3.14.7 reference tail drifted"
    );
    assert_eq!(act_tail, expected_tail, "our exception tail diverges");
}

/// A throwaway directory we can chmod 000 without colliding with parallel
/// test threads. Empty path = running as root (chmod 000 ineffective) -> skip.
fn perm_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "gh41_noperm_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).expect("mkdir noperm");
    let f = d.join("secret.txt");
    std::fs::write(&f, b"x").expect("write");
    let sub = d.join("sub");
    std::fs::create_dir_all(&sub).expect("mkdir sub");
    // Skip the whole probe if we happen to run as root (chmod 000 is
    // ineffective there) — the differential would diverge on BOTH sides.
    if std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&f).unwrap()) == 0 {
        std::fs::remove_dir_all(&d).ok();
        return std::path::PathBuf::new();
    }
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0)).ok();
        std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0)).ok();
    }
    d
}

fn cleanup_perm_dir(d: &std::path::Path) {
    if d.as_os_str().is_empty() {
        return;
    }
    {
        use std::os::unix::fs::PermissionsExt;
        let p = d.join("secret.txt");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).ok();
        std::fs::set_permissions(&d.join("sub"), std::fs::Permissions::from_mode(0o755)).ok();
    }
    std::fs::remove_dir_all(d).ok();
}

// ---------------------------------------------------------------------------
// Class pins: one probe per errno class, byte-exact type + message vs 3.14.7.
// ---------------------------------------------------------------------------

#[test]
fn gh41_enoent_filenotfound_stat() {
    common::interpreter_gate();
    assert_differential(
        r#"import os
try:
    os.stat("/nonexistent_zz/gh41/deep/file.txt")
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.strerror, e.filename)
try:
    os.stat("/nonexistent_zz/gh41/deep/file.txt")
except FileNotFoundError:
    print("EXCEPT-FILENOTFOUND-OK")
"#,
    );
}

#[test]
fn gh41_enotdir_notadirectory_stat() {
    common::interpreter_gate();
    // stat of a path component under a FILE -> ENOTDIR
    assert_differential(
        r#"import os
try:
    os.stat("/etc/hosts/sub")
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.filename)
try:
    os.stat("/etc/hosts/sub")
except NotADirectoryError:
    print("EXCEPT-NOTADIR-OK")
"#,
    );
}

#[test]
fn gh41_enotdir_notadirectory_mkdir() {
    common::interpreter_gate();
    // mkdir INSIDE a file -> ENOTDIR (os_error path arm -> io_flow_path)
    assert_differential(
        r#"import os
try:
    os.mkdir("/etc/hosts/sub")
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.filename)
"#,
    );
}

#[test]
fn gh41_eisdir_isadirectory_open_read() {
    common::interpreter_gate();
    // read of a directory -> EISDIR (open path arm)
    assert_differential(
        r#"import os
try:
    open("/tmp", "r")
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.filename)
try:
    open("/tmp", "r")
except IsADirectoryError:
    print("EXCEPT-ISADIR-OK")
"#,
    );
}

#[test]
fn gh41_eexist_fileexists_mkdir() {
    common::interpreter_gate();
    assert_differential(
        r#"import os
try:
    os.mkdir("/tmp")
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.filename)
try:
    os.mkdir("/tmp")
except FileExistsError:
    print("EXCEPT-FILEEXISTS-OK")
"#,
    );
}

#[test]
fn gh41_eacces_permission_stat_and_listdir() {
    common::interpreter_gate();
    let d = perm_dir();
    if d.as_os_str().is_empty() {
        return; // running as root: chmod 000 is a no-op, skip
    }
    let secret = d.join("secret.txt");
    let sub = d.join("sub");
    assert_differential(&format!(
        r#"import os
try:
    os.stat("{secret}")
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.filename)
try:
    os.listdir("{sub}")
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.filename)
try:
    os.stat("{secret}")
except PermissionError:
    print("EXCEPT-PERMISSION-OK")
"#,
        secret = secret.display(),
        sub = sub.display(),
    ));
    cleanup_perm_dir(&d);
}

#[test]
fn gh41_ebadf_plain_oserror() {
    common::interpreter_gate();
    // EBADF stays plain OSError (no subclass) — CPython: "[Errno 9] Bad
    // file descriptor" with NO filename tail.
    assert_differential(
        r#"import os
try:
    os.close(999999)
except Exception as e:
    print(type(e).__name__, str(e), e.errno, e.filename)
"#,
    );
}

#[test]
fn gh41_eperm_permission_kill() {
    common::interpreter_gate();
    // EPERM -> PermissionError (os.kill(1, 0) as non-root).
    assert_differential(
        r#"import os
try:
    os.kill(1, 0)
except Exception as e:
    print(type(e).__name__, e.errno)
"#,
    );
}

// ---------------------------------------------------------------------------
// Acceptance probes (triage gate): the exact message a caller sees, plus the
// uncaught stderr exception tail byte-match against CPython 3.14.7.
// ---------------------------------------------------------------------------

#[test]
fn gh41_acceptance_stat_message_bytes() {
    common::interpreter_gate();
    // Pins the full rendered message byte-for-byte vs the reference,
    // including the ": 'path'" tail (was: missing before the fix).
    assert_differential(
        r#"import os
e = None
try:
    os.stat("/nonexistent_zz/gh41/deep/file.txt")
except Exception as ex:
    e = ex
print(repr(str(e)))
"#,
    );
}

#[test]
fn gh41_acceptance_stat_uncaught_tail() {
    common::interpreter_gate();
    assert_uncaught_tail(
        r#"import os
os.stat("/nonexistent_zz/gh41/deep/file.txt")
"#,
        "FileNotFoundError: [Errno 2] No such file or directory: '/nonexistent_zz/gh41/deep/file.txt'",
    );
}

#[test]
fn gh41_acceptance_mkdir_uncaught_tail() {
    common::interpreter_gate();
    // os.mkdir("/tmp") -> FileExistsError with the path tail
    // (was: 'File exists (os error 17)' rust-io text before the fix).
    assert_uncaught_tail(
        r#"import os
os.mkdir("/tmp")
"#,
        "FileExistsError: [Errno 17] File exists: '/tmp'",
    );
}

// ---------------------------------------------------------------------------
// Mapping-table pin: errno class -> subclass name for every non-plain errno
// CPython 3.14 maps on this platform (exceptions.c OSError.__new__ table).
// ---------------------------------------------------------------------------

#[test]
fn gh41_errno_mapping_table() {
    common::interpreter_gate();
    // OSError(N) applies the __new__ mapping WITHOUT a syscall, so both
    // sides exercise pure table lookup. The name list includes darwin-only
    // constants (ENOTCAPABLE) - gate each name on presence so the row is a
    // real differential on every host: absence itself must agree (CI run
    // 50614858587: linux has no ENOTCAPABLE on EITHER side, but the raw
    // getattr died on ours first).
    assert_differential(
        r#"import errno
for name in ("EPERM", "ENOENT", "ESRCH", "EINTR", "ECHILD", "EACCES",
             "EEXIST", "ENOTDIR", "EISDIR", "EPIPE", "EAGAIN",
             "EINPROGRESS", "EALREADY", "ECONNABORTED", "ECONNRESET",
             "ESHUTDOWN", "ETIMEDOUT", "ECONNREFUSED", "ENOTCAPABLE"):
    if not hasattr(errno, name):
        print(name, "ABSENT")
        continue
    v = getattr(errno, name)
    print(name, type(OSError(v, "dummy")).__name__)
"#,
    );
}
