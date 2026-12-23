//! Shared CPython 3.14 reference-interpreter discovery for the Rust
//! differential suites (robustness-ci leaf 00.02, review findings #3/#4).
//!
//! Resolution ladder (plans/robustness-ci/master.md "Reference python
//! discovery" contract):
//!   1. `AP_CONFORM_REFERENCE_PYTHON` — accepted ONLY if its `--version`
//!      reports Python 3.14.
//!   2. PATH `python3.14` — same version-string check (mirrors the logic at
//!      `crates/ap-conform/src/lib.rs:90-117`).
//!      Deliberately NO bare `python3` fallback and no hardcoded Homebrew path:
//!      tests/README.md rule 5 says anything that runs "CPython" must require a
//!      real Python 3.14 via the `--version` string check.
//!
//! Skip policy (master.md "Skip policy" contract): when no reference is
//! found, `AP_REQUIRE_REFERENCE=1` (set in every CI job that runs
//! differential tests) turns the run into a hard failure — a runner without
//! python3.14 must go red, not report green (finding #3). Without the env
//! var, suites skip with a visible `SKIP:` line so a local box lacking the
//! reference stays green instead of red.
//!
//! Duplication note: Cargo integration tests under `tests/` are separate
//! crates, so this helper is provided as a per-package `tests/common/mod.rs`
//! (declared with `mod common;` in each suite). No new path-dep crate was
//! added; if ap-obj/ap-cli suites are converted later they copy this file.

#![allow(dead_code)] // each suite target compiles the subset it uses

// Single source of truth for the APX_* diagnostic-env scrub lives under
// ap-run/tests/common; share it here by path so both crates use one helper.
#[path = "../../../ap-run/tests/common/diagnostic_env.rs"]
pub mod diagnostic_env;
// ONE shared helper-binary resolver (gh #71), same deal: ap-run owns the file,
// ap-cli includes it by path. No crate keeps a private ladder any more.
mod gate_watchdog;
#[path = "../../../ap-run/tests/common/helper_bin.rs"]
pub mod helper_bin;

/// `antipythony` (debug) — see `helper_bin`.
pub fn antipythony_bin() -> std::path::PathBuf {
    helper_bin::antipythony()
}

/// `antipythony` (release).
pub fn antipythony_release_bin() -> std::path::PathBuf {
    helper_bin::antipythony_release()
}

/// `ap-run-eval` (debug).
pub fn ap_run_eval_bin() -> std::path::PathBuf {
    helper_bin::eval()
}

/// `ap-run-probe` (cargo-fresh debug, else release-with-strict-deadline, else
/// debug). Fence suites that need the profile/deadline policy use
/// `common/probe_bin.rs`, which wraps this.
pub fn probe_bin_path() -> std::path::PathBuf {
    helper_bin::probe()
}

use std::os::fd::AsFd as _;
use std::os::fd::AsRawFd as _;
use std::sync::OnceLock;

/// True when `program --version` succeeds and reports Python 3.14.
/// Pre-3.8 interpreters print `--version` to stderr, so check both streams
/// (same discipline as `crates/ap-conform`'s `is_python_314`).
fn is_python_314(program: &str) -> bool {
    let out = match std::process::Command::new(program)
        .arg("--version")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
    {
        Ok(out) if out.status.success() => out,
        _ => return false,
    };
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    text.contains("Python 3.14")
}

/// One-shot resolution ladder, cached across the suite's tests.
/// `None` = no reference interpreter usable as CPython 3.14 on this host.
fn discover() -> Option<&'static str> {
    static REF: OnceLock<Option<String>> = OnceLock::new();
    REF.get_or_init(|| {
        if let Ok(p) = std::env::var("AP_CONFORM_REFERENCE_PYTHON") {
            if !p.trim().is_empty() {
                if is_python_314(&p) {
                    return Some(p);
                }
                eprintln!(
                    "warning: AP_CONFORM_REFERENCE_PYTHON={p} does not report Python 3.14; \
                     falling back to PATH python3.14"
                );
            }
        }
        if is_python_314("python3.14") {
            return Some("python3.14".to_string());
        }
        None
    })
    .as_deref()
}

/// True when the skip-to-fail policy is requested (CI sets this; master.md
/// "Skip policy" contract). Any value other than empty/"0" counts.
fn require_reference() -> bool {
    match std::env::var("AP_REQUIRE_REFERENCE") {
        Ok(v) => !v.is_empty() && v != "0",
        Err(_) => false,
    }
}

/// Reference interpreter program for differential suites.
///
/// `Some(program)` when a version-verified Python 3.14 was resolved.
/// When none is found:
/// - `AP_REQUIRE_REFERENCE=1`: panics with the canonical CI message — a
///   missing reference is a hard failure, never a silent green.
/// - otherwise: prints `SKIP: python3.14 not found` to stderr and returns
///   `None`; the calling test must return early (the suite's local-convenience
///   skip shape, kept per tests/README "Running" discipline).
pub fn reference_or_skip() -> Option<&'static str> {
    if let Some(program) = discover() {
        return Some(program);
    }
    if require_reference() {
        panic!("reference interpreter not found (AP_REQUIRE_REFERENCE=1)");
    }
    eprintln!("SKIP: python3.14 not found");
    None
}

/// CPython build flags (`--includes` / `--ldflags --embed`) for the
/// reference-compile arm of the dual-build differential suites.
///
/// Issue #115 (fail-closed prerequisite): the old per-suite copies returned
/// `None` on ANY config failure and the caller silently `return`ed, so a
/// runner with the interpreter but no usable config tool (or a config that
/// exits nonzero) reported GREEN without exercising the extension behavior.
/// Under `AP_REQUIRE_REFERENCE=1` (CI) a missing/failing config is now a hard
/// failure; locally it prints a visible `SKIP:` line first. This honors the
/// same master.md "Skip policy" contract as `reference_or_skip`.
///
/// Tool discovery mirrors build_ext_gate's CI-proven policy: try the PATH
/// `python3.14-config` first, then the sibling of the resolved reference
/// interpreter (`{py}-config`) — hostedtoolcache layouts put the config tool
/// next to the binary but not always on PATH (Linux CI run 46742552497
/// greened build_ext_gate exactly through this fallback).
pub fn cpy_compile_args_or_prereq() -> Option<(String, String)> {
    static CFG: OnceLock<Option<(String, String)>> = OnceLock::new();
    let cached = CFG.get_or_init(|| {
        let mut progs: Vec<String> = vec!["python3.14-config".to_string()];
        if let Some(py) = discover() {
            let derived = format!("{py}-config");
            if !progs.contains(&derived) {
                progs.push(derived);
            }
        }
        let mut last_err = String::from("no python3.14-config candidate resolved");
        for prog in progs {
            let inc = std::process::Command::new(&prog).arg("--includes").output();
            let ld = std::process::Command::new(&prog)
                .arg("--ldflags")
                .arg("--embed")
                .output();
            match (inc, ld) {
                (Ok(inc), Ok(ld)) if inc.status.success() && ld.status.success() => {
                    return Some((
                        String::from_utf8_lossy(&inc.stdout).trim().to_string(),
                        String::from_utf8_lossy(&ld.stdout).trim().to_string(),
                    ));
                }
                (Ok(inc), Ok(ld)) => {
                    last_err = format!(
                        "{prog} exited nonzero: --includes rc={:?} stderr={} | --ldflags --embed rc={:?} stderr={}",
                        inc.status.code(),
                        String::from_utf8_lossy(&inc.stderr).trim(),
                        ld.status.code(),
                        String::from_utf8_lossy(&ld.stderr).trim(),
                    );
                }
                (inc, ld) => {
                    if let Err(e) = inc {
                        last_err = format!("{prog} --includes spawn failed: {e}");
                    }
                    if let Err(e) = ld {
                        last_err = format!("{prog} --ldflags --embed spawn failed: {e}");
                    }
                }
            }
        }
        eprintln!("cpython config prerequisite unavailable: {last_err}");
        None
    });
    if cached.is_some() {
        return cached.clone();
    }
    if require_reference() {
        panic!(
            "python3.14-config unavailable or failing (AP_REQUIRE_REFERENCE=1) — \
             the CPython reference-compile arm cannot run; install the python3.14 \
             dev headers/config tool (issue #115 fail-closed policy)"
        );
    }
    eprintln!("SKIP: python3.14-config not available");
    None
}

// ---------------------------------------------------------------------------
// 2026-11-06 OOM mitigation (2+3+4): cross-process fence + single-tenancy
// gate, copied from crates/ap-run/tests/common/mod.rs (Cargo integration
// tests are separate crates; per the duplication note above, no shared
// path-dep crate exists). Same lock files, same env knobs.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Suite-level single-tenancy lock (2026-11-06 OOM mitigation 4)
// ---------------------------------------------------------------------------

/// Exclusive whole-invocation lock for EVERY suite that spawns the
/// antipythony interpreter. Taken once per test-binary process (first call
/// wins, held to process exit), NOT per probe: two concurrent `cargo test`
/// invocations of any interpreter-spawning suites fully serialize instead
/// of running dozens of debug-build interpreters concurrently (24 test
/// threads here). This is the repo-wide "single tenancy" gate that the
/// per-probe `HeavyGateLock` alone cannot give (it only covers the suites
/// that call `run_aprun_eval`).
///
/// Lock file: /tmp/aprun_gate_global.lock. Persists in /tmp by the same
/// no-unlink rationale as HeavyGateLock (unlink-after-release race).
///
/// Every suite that spawns `antipythony`/`ap-run-eval`/`ap-run-probe` calls
/// this at the top of each test fn (cheap after the first: one atomic load).
///
/// Robustness (robustness-ci leaf 00-ci-core/LEAF-gate-watchdog): bounded
/// wait + holder-liveness record + stale-holder takeover live in
/// `gate_watchdog.rs`; a wedged holder no longer poisons the suite fleet
/// (see that file's header for the full contract).
pub fn interpreter_gate() {
    gate_watchdog::gate_watchdog_acquire();
}

/// Exclusive cross-process lock for the heavy in-process-tier executor.
/// Held only across one probe's subprocess lifetime; two concurrent
/// `cargo test` invocations of these suites serialize instead of running
/// ~10 GB debug-build interpreters simultaneously (the 2026-11-05 OOM).
struct HeavyGateLock {
    file: std::fs::File,
}

impl HeavyGateLock {
    fn acquire() -> Self {
        let path = std::env::temp_dir().join("aprun_heavy_gate.lock");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .expect("open heavy-gate lock file");
        // Blocking flock: the second gate script waits here, it does not
        // fail. libc is a direct dependency of ap-run (os.utime arm), so it
        // is already in this test crate's dependency closure.
        let rc = unsafe { libc::flock(file.as_fd().as_raw_fd(), libc::LOCK_EX) };
        assert_eq!(rc, 0, "flock on heavy-gate lock failed");
        Self { file }
    }
}

impl Drop for HeavyGateLock {
    fn drop(&mut self) {
        let _ = unsafe { libc::flock(self.file.as_fd().as_raw_fd(), libc::LOCK_UN) };
        // Deliberately do NOT unlink: an unlink-after-release race lets the
        // waiting process's flock be held against a file no future acquirer
        // opens (classic lock-file footgun). The lock file persists in
        // /tmp — harmless.
    }
}

/// Preflight memory-pressure gate (2026-11-06 mitigation 5): refuse to start
/// a heavy interpreter probe when the machine is already under memory
/// pressure — the 2026-11-05 events show a probe STARTING while the box was
/// saturated turns a leak into a full-system stall. Reads
/// kern.memorystatus_vm_pressure_level (macOS, 1=normal 2=warning
/// 3=critical) or checks Linux PSI-free fallback (MemAvailable). Errors OPEN
/// (skip the gate) on any read failure: an unreadable pressure metric must
/// not break the suite, only a READ pressure value gates.
#[cfg(target_os = "macos")]
fn memory_pressure_ok() -> bool {
    let mut level: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    let sysctl_name =
        std::ffi::CString::new("kern.memorystatus_vm_pressure_level").expect("static sysctl name");
    let rc = unsafe {
        libc::sysctlbyname(
            sysctl_name.as_ptr(),
            (&mut level as *mut libc::c_int).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return true; // metric unreadable: gate open
    }
    level <= 2 // normal or warning: proceed; critical (3+): refuse
}

#[cfg(not(target_os = "macos"))]
fn memory_pressure_ok() -> bool {
    if let Ok(avail) = std::fs::read_to_string("/proc/meminfo") {
        for line in avail.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                if let Ok(kb) = rest.trim().trim_end_matches(" kB").trim().parse::<u64>() {
                    return kb > 4 * 1024 * 1024; // > 4GB available
                }
            }
        }
    }
    true // metric unreadable: gate open
}

/// Panic with a distinctive message when the machine is already under
/// critical memory pressure. Called by both fenced runners.
fn preflight_or_panic() {
    assert!(
        memory_pressure_ok(),
        "memory-pressure preflight: machine under critical memory pressure \
         (kern.memorystatus_vm_pressure_level >= 3 / MemAvailable < 4GB); \
         heavy interpreter probe REFUSED to start — free the machine and rerun"
    );
}

/// Run ANY command under the same fence as `run_aprun_eval` (RSS cap +
/// deadline + cross-process heavy lock), collecting full Output.
///
/// 2026-11-06 OOM mitigation 2: the six differential suites that spawn the
/// interpreter via `Command::new(...).output()` had NO memory fence — an
/// unfenced debug-build interpreter that hits a growth bug can take the
/// machine down (the 2026-11-05 jetsam events). Every interpreter-spawning
/// call goes through here instead of bare `.output()`.
///
/// The interpreter-side RSS self-guard (ap_run::rss_guard, default 25% of
/// RAM) also covers these spawns; this fence adds the tighter 6 GB test cap
/// + deadline + the cross-process lock.

/// gh #591: process-global engine-serialization gate (see fenced_output).
/// Acquire/run/release only — the guard is never held across anything that
/// could re-enter `fenced_output`. `AP_SERIAL_ENGINES=0` disables it; when
/// `AP_SERIAL_ENGINES_LOG=1`, emits a timestamped hold line so a run log
/// can prove no two engines overlapped.
fn engine_serial_lock() -> Option<std::sync::MutexGuard<'static, ()>> {
    static SERIAL_ENGINES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    static SERIAL_LOG: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if std::env::var("AP_SERIAL_ENGINES").ok().as_deref() == Some("0") {
        return None;
    }
    let log = std::env::var("AP_SERIAL_ENGINES_LOG").ok().as_deref() == Some("1");
    if log {
        SERIAL_LOG.get_or_init(|| {
            eprintln!(
                "[serial-engines] active (global engine serialization on, pid {})",
                std::process::id()
            );
        });
    }
    let guard = SERIAL_ENGINES.lock().unwrap_or_else(|e| e.into_inner());
    if log {
        eprintln!(
            "[serial-engines] hold    {} ms pid {} tid {:?}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            std::process::id(),
            std::thread::current().id()
        );
    }
    Some(guard)
}

pub fn fenced_output(cmd: &mut std::process::Command) -> std::process::Output {
    // Scrub inherited APX_* diagnostics from the shell (false-RED stats
    // line); explicit per-test env is re-applied by sanitize().
    diagnostic_env::sanitize(cmd);
    preflight_or_panic();
    // gh #591 GLOBAL engine serialization: ONE fenced engine subprocess at
    // a time across ALL suites in a cargo-test invocation. Each integration
    // test target is its own process with its own test threads, so a
    // per-suite mutex (db94cc7e) only serialized within one file — the
    // abc band still fenced out because sibling suites started engines
    // concurrently. This static lives in the shared tests/common harness,
    // so every suite that calls fenced_output serializes against every
    // other suite in the same test BINARY (libtest runs all of a binary's
    // suites on one thread pool); the existing HeavyGateLock below covers
    // the cross-binary direction. Simple acquire/run/release: the guard
    // drops only after the child is reaped and its pipes drained, and
    // fenced_output never calls anything that re-enters it — no deadlock.
    //
    // AP_SERIAL_ENGINES=0 opts out (powerful multi-core runners where the
    // concurrent-startup window is not a hazard).
    let _serial_engines = engine_serial_lock();
    let _lock = HeavyGateLock::acquire();
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| {
            panic!(
                "spawn fenced cmd: {e} — program={:?} cwd={:?}",
                cmd.get_program(),
                cmd.get_current_dir()
            )
        });

    let timeout_secs: u64 = std::env::var("AP_PROBE_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(240);
    let rss_cap_bytes: u64 = std::env::var("AP_PROBE_MAX_RSS_GB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(6)
        .saturating_mul(1024 * 1024 * 1024);

    let pid = child.id();
    // T5-GENALLOC harness fix: DRAIN stdout/stderr concurrently. The chain
    // probes run with APX_CE_TRACE=1 whose stderr can exceed the OS pipe
    // buffer (the numpy-chain trace is ~1MB); an undrained pipe deadlocks
    // the child mid-print and the fence deadline-kills a healthy run (the
    // 02.05e race-harness lesson, ported to the ap-cli fence).
    //
    // G15 (gh #121) hardening: the drains report through mpsc channels so
    // every join below is BOUNDED. The previous shape thread::spawn'd the
    // readers and `join()`ed them unconditionally — a child that forks a
    // descendant holding the pipe write end (or one killed while its
    // group survives) kept the readers blocked past EOF and the FENCE
    // itself hung forever in `join`, defeating its own deadline. A drain
    // that misses its grace window is abandoned (the OS reclaims the
    // handles) and reported as a fence violation instead.
    let so = child.stdout.take().expect("fenced stdout pipe");
    let se = child.stderr.take().expect("fenced stderr pipe");
    let (so_tx, so_rx) = std::sync::mpsc::channel();
    let (se_tx, se_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut r = std::io::BufReader::new(so);
        use std::io::Read;
        let _ = r.read_to_end(&mut buf);
        let _ = so_tx.send(buf);
    });
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut r = std::io::BufReader::new(se);
        use std::io::Read;
        let _ = r.read_to_end(&mut buf);
        let _ = se_tx.send(buf);
    });
    // Grace window for the pipes to reach EOF after the child is gone/killed.
    // Same order as ap-conform's DRAIN_GRACE (30s): a healthy killed child
    // closes its pipes in milliseconds; anything still open past this is a
    // descendant holder, and the fence must DECIDE, not hang.
    const DRAIN_GRACE: std::time::Duration = std::time::Duration::from_secs(30);
    let drain_bounded = |rx: std::sync::mpsc::Receiver<Vec<u8>>| -> Option<Vec<u8>> {
        rx.recv_timeout(DRAIN_GRACE).ok()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let mut rss_fail_count: u32 = 0;
    const RSS_FAIL_LIMIT: u32 = 20; // 2s of sampling blindness -> kill
    let fence_violation: Option<String> = loop {
        match child.try_wait().expect("wait fenced child") {
            Some(_status) => break None,
            None => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Some(format!(
                        "deadline: exceeded {timeout_secs}s (hang or pathological growth)"
                    ));
                }
                if rss_cap_bytes > 0 {
                    match footprint_bytes_of(pid) {
                        Some(bytes) => {
                            rss_fail_count = 0;
                            if bytes > rss_cap_bytes {
                                let _ = child.kill();
                                let _ = child.wait();
                                break Some(format!(
                                    "memory: footprint {:.2} GB exceeded the {}GB fence",
                                    bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                                    rss_cap_bytes / (1024 * 1024 * 1024)
                                ));
                            }
                        }
                        None => {
                            rss_fail_count += 1;
                            if rss_fail_count >= RSS_FAIL_LIMIT {
                                let _ = child.kill();
                                let _ = child.wait();
                                break Some(format!(
                                    "memory-fence blind: {rss_fail_count} consecutive \
                                     footprint-sample failures; killed to avoid an \
                                     unfenced run"
                                ));
                            }
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    };
    if let Some(why) = fence_violation {
        // Drain the pipes BOUNDED (G15): on the fence path the killed
        // child's pipes normally reach EOF immediately, but a descendant
        // that inherited the write end can keep a reader blocked forever —
        // the old unbounded `join()` here let the FENCE itself hang past
        // its own deadline. Timeout = abandon the capture, keep the verdict.
        let _ = drain_bounded(so_rx);
        let _ = drain_bounded(se_rx);
        panic!("fenced_output killed by fence: {why}");
    }
    let status = child.wait().expect("collect fenced status");
    let stdout = drain_bounded(so_rx);
    let stderr = drain_bounded(se_rx);
    if stdout.is_none() || stderr.is_none() {
        // G15: exited cleanly but a pipe never reached EOF within the grace
        // window — a live descendant holds it. Report loudly instead of
        // hanging or returning a truncated capture as if complete.
        panic!(
            "fenced_output: child exited (status {status}) but its stdout/stderr \
             pipes did not reach EOF within {}s — a descendant is still \
             holding the pipe write end",
            DRAIN_GRACE.as_secs()
        );
    }
    std::process::Output {
        status,
        stdout: stdout.unwrap_or_default(),
        stderr: stderr.unwrap_or_default(),
    }
}

/// Resident footprint of `pid` in BYTES. macOS: proc_pid_rusage
/// ri_phys_footprint (jetsam's own metric). Linux: /proc/<pid>/status VmRSS.
/// `None` = unreadable - the watchdog counts consecutive failures and kills
/// the child (fail closed). Mirrors crates/ap-run/tests/common/mod.rs.
#[cfg(target_os = "macos")]
fn footprint_bytes_of(pid: u32) -> Option<u64> {
    unsafe {
        let mut info: libc::rusage_info_v0 = std::mem::zeroed();
        let rc = libc::proc_pid_rusage(
            pid as libc::c_int,
            libc::RUSAGE_INFO_V0,
            &mut info as *mut _ as *mut libc::rusage_info_t,
        );
        if rc != 0 {
            return None;
        }
        Some(info.ri_phys_footprint)
    }
}

#[cfg(not(target_os = "macos"))]
fn footprint_bytes_of(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.trim().trim_end_matches(" kB").trim().parse().ok()?;
            return Some(kb * 1024);
        }
    }
    None
}
