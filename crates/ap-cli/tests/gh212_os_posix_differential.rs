//! gh #212 differential — the os/posix face expansion (DirEntry type +
//! the missing posix names) vs the CPython 3.14 oracle (tests/common seam).
//!
//! Main tip's os module under-filled dir(os) by ~270 public names (EX_*/
//! CLD_*/O_* constants, exec/fork/spawn/wait family, groups, sysconf,
//! DirEntry, the result types). The expansion lands in builtins_modules.rs
//! os212_expand(): the constant bands (darwin libc values), the dir()
//! presence names, frozenset supports_* (gh #230 posture), the DirEntry +
//! statvfs_result/terminal_size/times_result/waitid_result type faces, and
//! a REAL os.system (sh -c, wait-status contract).
//!
//! Gate: dir(os) byte-exact vs CPython 3.14, constant values 69/69, the
//! supports_* frozenset posture, DirEntry presence + scandir smoke.
//! Cites gh #212. Dup: none recorded (the fix-230 DirEntry content was
//! merge-only on the fix-189 lineage — never landed on main).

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
    let tmp = std::env::temp_dir().join(format!("ap_gh212_case_{}_{}.py", std::process::id(), n));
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
}

// ------------------------------------------------------------------ dir(os) --

#[cfg(target_os = "macos")]
#[test]
fn os_dir_byte_exact() {
    common::interpreter_gate();
    // Full public dir(os) — the gh #212 delta (EX_*/CLD_*/O_* constants,
    // exec/fork/spawn/wait, groups, sysconf, DirEntry + result types)
    // must land WITHOUT extras (no SIG* band, no linux-only names).
    assert_differential(
        r#"
import os
print("\n".join(sorted(n for n in dir(os) if not n.startswith("_"))))
"#,
    );
}

// ------------------------------------------------------------- constants ----

#[cfg(target_os = "macos")]
#[test]
fn os_posix_constants_values() {
    common::interpreter_gate();
    // All values printed raw so a wrong value diffs visibly (the values
    // gate: darwin libc constants, not Linux octal).
    assert_differential(
        r#"
import os
names = ["EX_OK","EX_USAGE","EX_DATAERR","EX_NOINPUT","EX_NOUSER","EX_NOHOST",
"EX_UNAVAILABLE","EX_SOFTWARE","EX_OSERR","EX_OSFILE","EX_CANTCREAT","EX_IOERR",
"EX_TEMPFAIL","EX_PROTOCOL","EX_NOPERM","EX_CONFIG","CLD_EXITED","CLD_KILLED",
"CLD_DUMPED","CLD_TRAPPED","CLD_STOPPED","CLD_CONTINUED","O_ACCMODE","O_ASYNC",
"O_DIRECTORY","O_DSYNC","O_EVTONLY","O_EXEC","O_EXLOCK","O_FSYNC","O_NDELAY",
"O_NOCTTY","O_NOFOLLOW_ANY","O_SEARCH","O_SHLOCK","O_SYMLINK","POSIX_SPAWN_CLOSE",
"POSIX_SPAWN_DUP2","POSIX_SPAWN_OPEN","PRIO_PROCESS","PRIO_USER","PRIO_PGRP",
"PRIO_DARWIN_THREAD","PRIO_DARWIN_PROCESS","PRIO_DARWIN_BG","PRIO_DARWIN_NONUI",
"P_ALL","P_PID","P_PGID","P_NOWAIT","P_WAIT","P_NOWAITO","F_LOCK","F_TEST",
"F_TLOCK","F_ULOCK","NGROUPS_MAX","ST_NOSUID","ST_RDONLY","SCHED_OTHER",
"SCHED_FIFO","SCHED_RR","WEXITED","WNOWAIT","WSTOPPED","SEEK_DATA","SEEK_HOLE",
"RTLD_NODELETE","RTLD_NOLOAD"]
for n in names:
    print(n, getattr(os, n))
"#,
    );
}

// -------------------------------------------------------- supports_* sets ---

#[cfg(target_os = "macos")]
#[test]
fn os_supports_frozensets() {
    common::interpreter_gate();
    // gh #230 posture: the supports_* surfaces must be REAL frozensets
    // ({os.stat, ...} <= os.supports_dir_fd evaluates in vendored shutil).
    assert_differential(
        r#"
import os
# CPython 3.14 supports_* sets carry builtin_function_or_method objects
# (unsortable); probe membership on the fixed name rows instead.
allnames = ("access", "chdir", "chmod", "chown", "chflags", "lchflags",
            "lchown", "lstat", "link", "listdir", "mkdir", "mkfifo", "mknod",
            "open", "pathconf", "readlink", "rename", "rmdir", "scandir",
            "stat", "statvfs", "symlink", "truncate", "utime", "unlink")
for n in ("supports_dir_fd", "supports_fd", "supports_effective_ids",
          "supports_follow_symlinks"):
    v = getattr(os, n)
    print(n, type(v).__name__, "".join("1" if getattr(os, x) in v else "0" for x in allnames))
print({"stat"} <= os.supports_dir_fd)
print(os.supports_bytes_environ)
"#,
    );
}

// ------------------------------------------------- DirEntry + result types --

#[cfg(target_os = "macos")]
#[test]
fn os_direntry_and_result_types() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os, tempfile
for t in ("DirEntry", "stat_result", "statvfs_result", "terminal_size",
          "times_result", "uname_result", "waitid_result"):
    print(t, hasattr(os, t))
d = tempfile.mkdtemp()
open(os.path.join(d, "probe.txt"), "w").write("x")
it = os.scandir(d)
ent = next(iter(it))
print(type(ent).__name__)
print(isinstance(ent, os.DirEntry))
print(ent.name, ent.path.endswith("probe.txt"), ent.is_file(), not ent.is_dir())
it.close()
"#,
    );
}

// ------------------------------------------------------- name-table faces --

#[cfg(target_os = "macos")]
#[test]
fn os_confstr_pathconf_sysconf_names() {
    common::interpreter_gate();
    assert_differential(
        r#"
import os
print(type(os.confstr_names).__name__, type(os.pathconf_names).__name__,
      type(os.sysconf_names).__name__)
print("SC_OPEN_MAX" in os.sysconf_names, "PC_NAME_MAX" in os.pathconf_names)
v = os.sysconf("SC_OPEN_MAX")
print(v > 0)
"#,
    );
}

// ------------------------------------------------------------ os.system ----

#[cfg(target_os = "macos")]
#[test]
fn os_system_wait_status() {
    common::interpreter_gate();
    // The face returns the sh(1) wait status: 0 on success, 256 on
    // nonzero exit (low byte), NOT Command's raw code.
    assert_differential(
        r#"
import os
print(os.system("true") == 0)
print(os.system("exit 3") == 768)
print(os.system("false") == 256)
"#,
    );
}

// --------------------------------------------------- last-7 presence row ---

#[cfg(target_os = "macos")]
#[test]
fn os_last7_presence() {
    common::interpreter_gate();
    // The residual names that were still missing after the first wave.
    assert_differential(
        r#"
import os
for n in ("defpath", "get_inheritable", "get_terminal_size", "getenvb",
          "popen", "readinto", "unlockpt"):
    print(n, hasattr(os, n))
print(os.defpath == "/bin:/usr/bin")
print(os.get_inheritable(1) in (True, False))
"#,
    );
}
