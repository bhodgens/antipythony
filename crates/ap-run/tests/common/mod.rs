//! Shared test-support helpers for the ap-run differential suites.
//!
//! Executor model (memory-OOM mitigation, 2026-11-05): every probe runs the
//! interpreter in a SUBPROCESS (`ap-run-probe` bin, `CARGO_BIN_EXE_`-fresh),
//! never in-process via `ap_run::run_module` inside the test binary. The
//! tracing-GC heap accumulated by probe N previously stayed resident into
//! probe N+1 — the gc_differential suite alone reached ~10 GB RSS and, when
//! two gate scripts launched overlapping `cargo test` invocations of the
//! same suite, ~21 GB, which contributed to an OOM that killed unrelated
//! processes on this box. A subprocess's heap dies with the process.
//!
//! Cross-process serialization: `run_aprun_eval` takes an exclusive flock
//! on `/tmp/aprun_heavy_gate.lock` for the duration of each probe. Two
//! cargo test invocations of the heavy suites can no longer overlap their
//! interpreters; the second waits instead of doubling the footprint.
//! The reference (CPython) side never takes the lock — it is megabytes.

#![allow(dead_code)] // each suite target compiles the subset it uses

pub mod diagnostic_env;
mod gate_watchdog;
pub mod helper_bin;

use std::os::fd::AsFd as _;
use std::os::fd::AsRawFd as _;
use std::sync::atomic::{AtomicU64, Ordering};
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

// ---------------------------------------------------------------------------
// Subprocess executor (ap-run-probe) + heavy-suite cross-process lock
// ---------------------------------------------------------------------------

/// Sequence counter for unique temp probe filenames across a process.
static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

// In-band stdin payload staged by `fenced_output_with_stdin` for the child
// spawned in the SAME test thread immediately after (see that fn). A
// thread_local because the spawn is on the caller's thread, one payload
// per call; `fenced_output` (payload None) never touches it.
thread_local! {
    static STDIN_PAYLOAD: std::cell::RefCell<Option<Vec<u8>>> =
        const { std::cell::RefCell::new(None) };
}

/// Unique temp probe path for suites that stage their OWN probe files
/// (not through run_aprun_eval_with_env): pid + a process-wide sequence
/// counter, so parallel test threads in the same cargo-test process never
/// collide on the same temp filename (gh #365 pid-only keying did).
pub fn unique_probe_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "{}_{}_{}.py",
        tag,
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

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
        // SAFETY: flock(2) on our own opened fd with LOCK_EX is total; the
        // kernel owns all lock state and the fd is valid for this process.
        let rc = unsafe { libc::flock(file.as_fd().as_raw_fd(), libc::LOCK_EX) };
        assert_eq!(rc, 0, "flock on heavy-gate lock failed");
        Self { file }
    }
}

impl Drop for HeavyGateLock {
    fn drop(&mut self) {
        // SAFETY: flock(2) LOCK_UN on an fd we still own; releasing an
        // already-released lock is a no-op (result ignored).
        let _ = unsafe { libc::flock(self.file.as_fd().as_raw_fd(), libc::LOCK_UN) };
        // Deliberately do NOT unlink: an unlink-after-release race lets the
        // waiting process's flock be held against a file no future acquirer
        // opens (classic lock-file footgun). The lock file persists in
        // /tmp — harmless.
    }
}

/// gh #591: process-global engine-serialization gate, shared by
/// `fenced_output` and `run_aprun_eval_with_env`. ONE fenced engine
/// subprocess at a time across ALL suites in a cargo-test invocation: each
/// integration test target is its own process with its own libtest thread
/// pool, so per-suite mutexes (db94cc7e) only serialized within one file
/// while sibling suites still started engines concurrently — the remaining
/// linux fence-hang band. The static lives in the shared tests/common
/// harness, so every suite in this test binary serializes against every
/// other; the existing HeavyGateLock covers the cross-binary direction.
/// Acquire/run/release only — the guard drops when the child is reaped and
/// its pipes drained, and neither executor re-enters the other: no
/// deadlock. `AP_SERIAL_ENGINES=0` opts out (powerful multi-core runners);
/// `AP_SERIAL_ENGINES_LOG=1` emits timestamped hold lines so a run log can
/// prove no two engines overlapped.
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
pub fn fenced_output(cmd: &mut std::process::Command) -> std::process::Output {
    fenced_output_with_stdin(cmd, None)
}

/// Same fence, with an optional IN-BAND stdin payload for the child.
///
/// CI flake band (run 52387677916): differential suites that previously
/// staged a shared /tmp source file for the child to read now pipe the
/// bytes in-band (`Some(bytes)`), removing the shared filesystem artifact
/// the "cannot read /tmp/....py: No such file or directory" flake class
/// raced against. `None` keeps the historical null stdin — every existing
/// caller is byte-identical. The fence loop itself is untouched: this only
/// swaps the child's stdin Stdio and writes the payload right after spawn,
/// then closes the write handle so the child sees EOF (it reads to end of
/// input before interpreting). On the fence-kill path the handle drops with
/// the panic, closing the pipe — a blocked reader dies with the kill it is
/// already being given, so no new hang surface.
pub fn fenced_output_with_stdin(
    cmd: &mut std::process::Command,
    stdin_bytes: Option<&[u8]>,
) -> std::process::Output {
    // Diagnostic env keys must not leak from the invoking shell into a
    // probe: an inherited APX_TIER_STATS stats line can become stderr's
    // last line and break exception-tail byte pins (false RED).
    diagnostic_env::sanitize(cmd);
    preflight_or_panic();
    // gh #591 GLOBAL engine serialization (see engine_serial_lock).
    let _serial_engines = engine_serial_lock();
    let _lock = HeavyGateLock::acquire();
    match stdin_bytes {
        None => {
            cmd.stdin(std::process::Stdio::null());
        }
        Some(bytes) => {
            cmd.stdin(std::process::Stdio::piped());
            STDIN_PAYLOAD.with(|slot| *slot.borrow_mut() = Some(bytes.to_vec()));
        }
    }
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn fenced cmd: {e}"));
    // In-band stdin: write the payload right after spawn, then DROP the
    // write half so the child sees EOF (it reads to end of input). A
    // single write of a few hundred bytes never fills the 64KB pipe
    // buffer, so this cannot block even before the child reads.
    let stdin_payload = STDIN_PAYLOAD.with(|slot| slot.borrow_mut().take());
    if let Some(bytes) = stdin_payload {
        if let Some(mut handle) = child.stdin.take() {
            use std::io::Write as _;
            handle
                .write_all(&bytes)
                .unwrap_or_else(|e| panic!("write fenced stdin: {e}"));
            // handle drops here -> EOF for the child.
        }
    }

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
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let mut rss_fail_count: u32 = 0;
    const RSS_FAIL_LIMIT: u32 = 20; // 2s of sampling blindness -> kill
    let fence_violation: Option<String> = loop {
        match child.try_wait().expect("wait fenced child") {
            Some(_status) => break None,
            None => {
                if std::time::Instant::now() >= deadline {
                    // gh #591 diagnostic: capture the wedged child's state BEFORE the kill so the
                    // CI log tells us spin-vs-block without a gdb attach on the runner.
                    let diag = wedged_child_diag(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    break Some(format!(
                        "deadline: exceeded {timeout_secs}s (hang or pathological growth){diag}"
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
        // Drain whatever the killed child produced so CI logs show HOW FAR
        // it got (a fork-starved runner shows a truncated-but-progressing
        // stream; a true deadlock shows an empty one).
        let partial = child.wait_with_output().ok();
        if let Some(out) = partial {
            eprintln!(
                "fence-kill partial stdout ({} bytes): {}",
                out.stdout.len(),
                String::from_utf8_lossy(&out.stdout)
            );
            eprintln!(
                "fence-kill partial stderr ({} bytes): {}",
                out.stderr.len(),
                String::from_utf8_lossy(&out.stderr)
            );
        } else {
            eprintln!("fence-kill: no partial output collected");
        }
        panic!("fenced_output killed by fence: {why}");
    }
    child.wait_with_output().expect("collect fenced output")
}

/// Resolve a helper binary through the ONE shared resolver (gh #71):
/// `CARGO_BIN_EXE_*` first, then the absolute target-dir ladder, with an
/// existence AND freshness check and a SETUP panic naming the build command.
///
/// The per-suite copies this replaces silently ran a stale binary (gh #41:
/// 10/12 phantom failures) or a nowhere-resolving relative one (bughunt_surrogate_repr:
/// 24/24 in 0.12 s with `No such file or directory`).
fn ap_run_probe_bin() -> std::path::PathBuf {
    helper_bin::probe()
}

/// `ap-run-probe` path for suites that spawn it directly (public form of the
/// resolver above; same caching, same SETUP contract).
pub fn probe_bin_path() -> std::path::PathBuf {
    helper_bin::probe()
}

/// `ap-run-eval` (debug) path for suites that spawn it directly.
pub fn ap_run_eval_bin() -> std::path::PathBuf {
    helper_bin::eval()
}

/// `antipythony` (debug) path for suites that spawn it directly.
pub fn antipythony_bin() -> std::path::PathBuf {
    helper_bin::antipythony()
}

/// `antipythony` (release) path — tier-stats gates need an optimised build.
pub fn antipythony_release_bin() -> std::path::PathBuf {
    helper_bin::antipythony_release()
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
    // SAFETY: sysctlbyname with a static NUL-terminated name; old/newp pair
    // is a live c_int + its exact size (kernel clamps size on short writes);
    // the write side is NULL/0 (read-only query).
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr() as *const libc::c_char,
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

/// Run one probe through the ap-run interpreter as a SUBPROCESS.
/// Returns (stdout, stderr, exit code).
///
/// Per-probe subprocess = per-probe heap teardown; no accumulation across
/// the suite's probes. The lock serializes heavy probes across processes.
///
/// Hard fence (2026-11-05 OOM mitigation, hardened 2026-11-06): each probe
/// gets a wall-clock deadline (default 240s, overridable with
/// AP_PROBE_TIMEOUT_SECS) and a resident-memory cap (default 6 GB,
/// overridable with AP_PROBE_MAX_RSS_GB; 0 disables). One unittest probe
/// was observed growing to ~44 GB RSS on this 64 GB box before dying; with
/// the fence a pathological probe is SIGKILLed at the cap, the suite's
/// assert fails with a distinctive message, and unrelated processes on the
/// box survive.
///
/// 2026-11-06 hardening (post-fence jetsam events 17:58/18:01): RSS now
/// comes from `proc_pid_rusage` (in-process syscall, jetsam's footprint
/// metric) instead of a `ps` subprocess — under memory pressure the `ps`
/// spawn could FAIL and silently disable the fence. Poll interval tightened
/// 250ms -> 100ms (the clone-leak class grows ~2 GB/s). A failed RSS read
/// is counted; N consecutive failures kill the probe (fail closed) instead
/// of polling forever blind.
pub fn run_aprun_eval(src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    run_aprun_eval_with_env(src, &[])
}

/// Same fenced probe executor, with EXPLICIT per-child env (applied AFTER
/// the diagnostic-env scrub). Used by suites such as risk4_ic_version that
/// must set `APX_TIER`/`APX_IC_AUDIT` per probe without mutating process-
/// global state (parallel test threads share the parent environment).
pub fn run_aprun_eval_with_env(src: &str, extra_env: &[(&str, &str)]) -> (Vec<u8>, Vec<u8>, i32) {
    preflight_or_panic();
    // gh #591 GLOBAL engine serialization (see engine_serial_lock): the
    // abc_class / async_with bands spawn engines through this executor,
    // not fenced_output, and were the remaining linux fence-hang band.
    let _serial_engines = engine_serial_lock();
    let _lock = HeavyGateLock::acquire();
    let dir = std::env::temp_dir().join(format!(
        "aprun-probe-{}-{}",
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create probe temp dir");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("write probe.py");

    let timeout_secs: u64 = std::env::var("AP_PROBE_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(240);
    let rss_cap_bytes: u64 = std::env::var("AP_PROBE_MAX_RSS_GB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(6)
        .saturating_mul(1024 * 1024 * 1024);

    let bin = ap_run_probe_bin();
    // Same diagnostic-env scrub as fenced_output: no inherited APX_TIER /
    // APX_TIER_STATS from the invoking shell (false-RED stats line).
    // PER-CHILD env is applied AFTER the scrub, so explicit gate controls
    // (APX_TIER, APX_IC_AUDIT) reach this probe and no other test thread.
    let mut cmd = diagnostic_env::clean_command(&bin);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .arg(&path)
        .current_dir(&dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("spawn {bin:?}: {e}"));

    // Watchdog: poll exit status + footprint every 100ms. Footprint comes
    // from proc_pid_rusage (macOS) / VmRSS (Linux) — no subprocess, so the
    // fence survives memory pressure. A pathological probe is killed at the
    // cap; a hung one at the deadline.
    let pid = child.id();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    let mut rss_fail_count: u32 = 0;
    const RSS_FAIL_LIMIT: u32 = 20; // 20 x 100ms = 2s of blindness -> kill
    let outcome = loop {
        match child.try_wait().expect("wait probe") {
            Some(status) => {
                let out = child.wait_with_output().expect("collect probe output");
                break Ok((out.stdout, out.stderr, status.code().unwrap_or(-1)));
            }
            None => {
                let now = std::time::Instant::now();
                if now >= deadline {
                    // gh #591 diagnostic: capture the wedged probe's state BEFORE the kill
                    // (linux utime/stime jiffies + wchan) so CI logs distinguish spin vs block.
                    let diag = wedged_child_diag(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!(
                        "deadline: exceeded {timeout_secs}s (hang or pathological growth); \
                         raise AP_PROBE_TIMEOUT_SECS only if the probe is legitimately slow{diag}"
                    ));
                }
                if rss_cap_bytes > 0 {
                    match footprint_bytes_of(pid) {
                        Some(bytes) => {
                            rss_fail_count = 0;
                            if bytes > rss_cap_bytes {
                                let _ = child.kill();
                                let _ = child.wait();
                                break Err(format!(
                                    "memory: footprint {:.2} GB exceeded the \
                                     {}GB fence (AP_PROBE_MAX_RSS_GB); this probe's \
                                     interpreter path is growing unbounded",
                                    bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                                    rss_cap_bytes / (1024 * 1024 * 1024)
                                ));
                            }
                        }
                        None => {
                            rss_fail_count += 1;
                            // Fail closed: the fence must never degrade into
                            // an unfenced run (the 17:58/18:01 events).
                            if rss_fail_count >= RSS_FAIL_LIMIT {
                                let _ = child.kill();
                                let _ = child.wait();
                                break Err(format!(
                                    "memory-fence blind: {rss_fail_count} consecutive \
                                     footprint-sample failures; killed to avoid an \
                                     unfenced run (proc_pid_rusage/VmRSS unreadable)"
                                ));
                            }
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    match outcome {
        Ok(triple) => triple,
        Err(why) => panic!("ap-run-probe killed by fence: {why}"),
    }
}

/// Resident footprint of `pid` in BYTES. macOS: proc_pid_rusage
/// ri_phys_footprint (jetsam's own metric). Linux: /proc/<pid>/status VmRSS.
/// `None` = unreadable (process gone, or the metric is unavailable) — the
/// watchdog counts consecutive failures and kills the probe (fail closed).
#[cfg(target_os = "macos")]
fn footprint_bytes_of(pid: u32) -> Option<u64> {
    // SAFETY: proc_pid_rusage writes at most size_of(rusage_info_v0) bytes
    // into `info` (a live, correctly-typed local cast to the opaque
    // rusage_info_t*); RUSAGE_INFO_V0 is the version matching the struct;
    // a dead/foreign pid just returns an error code. zeroed() on the plain
    // C POD struct is a valid initial value.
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

/// gh #591: best-effort diagnostic for a fence-timed-out child. Linux reads
/// /proc/<pid>/stat (utime/stime jiffies -> spin vs block) and /proc/<pid>/wchan
/// (the kernel wait channel for a blocked task). Darwin: nothing reliable without
/// an entitlement, so we report "no proc diagnostics". Always returns a string.
fn wedged_child_diag(pid: u32) -> String {
    let stat = format!("/proc/{pid}/stat");
    let wchan = format!("/proc/{pid}/wchan");
    let mut out = String::from(" [");
    if let Ok(s) = std::fs::read_to_string(&stat) {
        // fields 14/15 (1-indexed) are utime/stime after the comm field's parens
        if let Some(rest) = s.split_once(')') {
            let fields: Vec<&str> = rest.1.split_whitespace().collect();
            // after ')' the next field is state (field 3); utime is field 14 ->
            // index 11 in this slice; stime index 12.
            if fields.len() > 12 {
                let utime: u64 = fields[11].parse().unwrap_or(0);
                let stime: u64 = fields[12].parse().unwrap_or(0);
                out.push_str(&format!(" utime={utime} stime={stime} jiffies"));
            }
        }
    }
    if let Ok(w) = std::fs::read_to_string(&wchan) {
        let w = w.trim();
        if !w.is_empty() {
            out.push_str(&format!(" wchan={w}"));
        }
    }
    if out == " [" {
        return String::new();
    }
    out.push(']');
    out
}
