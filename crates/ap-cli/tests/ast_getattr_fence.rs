use std::time::{Duration, Instant};

// Probe resolution + profile-aware deadline (issue #50): one copy of the
// target-dir ladder and the debug calibration for every ap-cli fence suite.
#[path = "common/probe_bin.rs"]
mod probe_bin;
use probe_bin::{
    ProbeProfile, DEBUG_DEADLINE_MULTIPLIER, RELEASE_BUILD_CMD, RELEASE_DEADLINE_SECS,
};

// 2026-11-06 harness review: single-tenancy + memory-pressure preflight
// for this suite (same lock file / metrics as the other suites' common
// helpers — this target declares no `mod common`, so the gate seam is local;
// probe resolution comes from common/probe_bin.rs by path above).
// Robustness leaf 00-ci-core/LEAF-gate-watchdog: bounded wait + holder
// liveness + stale takeover live in gate_watchdog.rs (include!d verbatim;
// canonical copy: crates/ap-obj/tests/common/gate_watchdog.rs).
include!("gate_watchdog.rs");

fn interpreter_gate() {
    gate_watchdog_acquire();
}

#[cfg(target_os = "macos")]
fn memory_pressure_ok() -> bool {
    let mut level: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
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
    level <= 2
}

#[cfg(not(target_os = "macos"))]
fn memory_pressure_ok() -> bool {
    if let Ok(avail) = std::fs::read_to_string("/proc/meminfo") {
        for line in avail.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                if let Ok(kb) = rest.trim().trim_end_matches(" kB").trim().parse::<u64>() {
                    return kb > 4 * 1024 * 1024;
                }
            }
        }
    }
    true
}

fn preflight_or_panic() {
    assert!(
        memory_pressure_ok(),
        "memory-pressure preflight: machine under critical memory pressure; \
         ast-getattr fence probe REFUSED to start — free the machine and rerun"
    );
}

// ast_getattr_fence — residual (d) of the 2026-11-05 OOM campaign
// (1648a72): an RSS-gated regression fence for OOM-campaign residual (a),
// the native `_ast` getattr path that materializes ~110 fresh class
// clones per attribute access OUTSIDE the GC heap (ast_bridge/TypeRef
// owner; the vendored `_ast.py` bulk-getattr shim landed in W114
// round-38/363600e avoids it, the core bug remains).
//
// The pre-fix leak OOMed this 64GB box at 9-44GB RSS on import-heavy
// probes. This suite runs the interpreter (target/debug/ap-run-probe,
// built by `cargo test -p ap-cli`) on a probe that does heavy native
// `_ast` getattr work (ast.parse of a 200-def module, then 1000 walks
// x getattr across the node class hierarchy) as a fenced subprocess:
//
//   * RSS cap   : AP_AST_FENCE_RSS_MB, default 512MB — measured HEAD
//                 peak is ~51MB (flat across the full 1000-iteration
//                 run; the pre-fix leak grew unbounded), so 512MB is a
//                 10x headroom tripwire.
//   * Deadline  : AP_AST_FENCE_DEADLINE_SECS wins when set. Otherwise the
//                 deadline follows the selected profile: 600s for the
//                 release probe, 600s x10 for the debug probe (debug frames
//                 make the probe ~10x slower — see common/probe_bin.rs;
//                 measured 1594s wall for a full debug run on a fresh
//                 worktree, 2026-11-30, and >600s on slower boxes). The
//                 release probe is preferred; a missing release binary is a
//                 profile downgrade, not a hang (issue #50), and only a
//                 completely absent probe is a SETUP error naming the exact
//                 `cargo build --release -p ap-run --bin ap-run-probe`.
//   * Sampling  : `ps -o rss=` every 100ms (same seam as the ap-run
//                 differential harness fence, dea6c03); breach = SIGKILL
//                 + distinctive assert.
//
// Fence self-test (fence_kill_path_is_live): a plain Rust child burns
// memory until the fence must fire (8MB cap vs a 4GB allocation target).
// A fence that cannot fire is not a fence — if the kill path ever goes
// green, the sampler or cap plumbing broke and this suite must go red.
//
// CI: runs as part of `cargo test --workspace` in .github/workflows/
// ci.yml (job `rust`). Env overrides keep it runnable on slower boxes:
// set AP_AST_FENCE_RSS_MB=0 to disable the cap (deadline still applies).

/// Dump probe source + run it under ap-run-probe as a fenced subprocess.
/// Returns (outcome, peak_rss_bytes). `cap_override_mb`/`deadline_override`
/// shrink the fence for the kill-path self-test.
fn run_fenced(
    cap_override_mb: Option<u64>,
    deadline_override: Option<u64>,
) -> (Result<(std::process::Output, i32), String>, u64) {
    let rss_cap_mb = cap_override_mb
        .or_else(|| {
            std::env::var("AP_AST_FENCE_RSS_MB")
                .ok()
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(512);
    let override_secs = deadline_override.or_else(|| {
        std::env::var("AP_AST_FENCE_DEADLINE_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
    });

    let root = probe_bin::target_root();
    let (bin, profile) = match probe_bin::resolve_in(&root) {
        Ok(found) => found,
        // No probe at all: refuse to run. Naming the build command here is the
        // whole point — a missing helper must never surface as a probe hang.
        Err(setup) => panic!("{setup}"),
    };
    // Issue #50: the deadline follows the PROFILE. The old code resolved 600s
    // before the fallback and then ran the ~10x-slower debug probe against it,
    // so a healthy suite failed the workspace gate with a text that read like a
    // runtime hang. Overrides still win (effective_deadline_secs, pinned).
    let deadline_secs = probe_bin::effective_deadline_secs(profile, override_secs);
    if profile == ProbeProfile::Debug {
        eprintln!(
            "ast_getattr_fence: release probe missing under {} — using the DEBUG probe \
             ({}x debug calibration, effective deadline {deadline_secs}s). \
             Fast strict path: {RELEASE_BUILD_CMD}",
            root.display(),
            DEBUG_DEADLINE_MULTIPLIER,
        );
    }

    let src = include_str!("../../../plans/robustness-ci/probe_ast_getattr.py");
    let dir = std::env::temp_dir().join(format!(
        "apx_ast_getattr_probe_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("ast_getattr_fence.rs:116")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("ast_getattr_fence.rs:121");
    let path = dir.join("probe_ast_getattr.py");
    std::fs::write(&path, src).expect("ast_getattr_fence.rs:123");

    let mut child = std::process::Command::new(&bin)
        .arg(&path)
        .current_dir(&dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn ap-run-probe");

    let pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(deadline_secs);
    let mut peak_rss_bytes: u64 = 0;
    let outcome = loop {
        match child.try_wait().expect("wait probe") {
            Some(status) => {
                if let Some(kb) = rss_kb_of(pid) {
                    let b = kb.saturating_mul(1024);
                    if b > peak_rss_bytes {
                        peak_rss_bytes = b;
                    }
                }
                let out = child.wait_with_output().expect("collect probe output");
                break Ok((out, status.code().unwrap_or(-1)));
            }
            None => {
                if let Some(kb) = rss_kb_of(pid) {
                    let b = kb.saturating_mul(1024);
                    if b > peak_rss_bytes {
                        peak_rss_bytes = b;
                    }
                    if rss_cap_mb > 0 && b > rss_cap_mb * 1024 * 1024 {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(format!(
                            "memory: probe RSS reached {}MB, over the {}MB fence",
                            b / (1024 * 1024),
                            rss_cap_mb
                        ));
                    }
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    // Name the profile: on the debug fallback a timeout is a
                    // calibration/build-profile question before it is a
                    // runtime hang (issue #50).
                    let why = match profile {
                        ProbeProfile::Release => format!(
                            "deadline: release probe exceeded {deadline_secs}s \
                             (strict default {RELEASE_DEADLINE_SECS}s; hang or pathological growth)"
                        ),
                        ProbeProfile::Debug => format!(
                            "deadline: debug probe exceeded {deadline_secs}s \
                             ({RELEASE_DEADLINE_SECS}s x{DEBUG_DEADLINE_MULTIPLIER} debug \
                             calibration; a real hang is unlikely before this — build the \
                             release probe with `{RELEASE_BUILD_CMD}` or raise \
                             AP_AST_FENCE_DEADLINE_SECS to separate profile slowness \
                             from a runtime hang)"
                        ),
                    };
                    break Err(why);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    };
    let _ = std::fs::remove_dir_all(&dir);
    (outcome, peak_rss_bytes)
}

/// Burn memory until killed: allocation climbs to a 512 MiB self-guard
/// (64x the 8MB self-test cap) and then HOLDS — the fence must SIGKILL the
/// child before the guard; an accidental UNFENCED hog (fence broken) peaks
/// at 512MB and spins visibly instead of exiting like a passing test.
/// Never raise this back toward gigabytes: this child can run without a
/// fence when invoked manually.
fn memory_hog() {
    // Fence-perf fix 2026-11-06: the old shape (1MB extends to a 256MB
    // HOG-SURVIVED exit) could FINISH before the parent's 100ms RSS sample
    // tick on a release build (~30ms total) — the fence never sampled a
    // breach and the kill-path self-test went red. New shape: allocate 16MB
    // chunks up to a 512MB self-guard, then HOLD the memory and spin until
    // the fence SIGKILLs us. An unfenced manual run now tops out at 512MB
    // instead of exiting early — the fence must fire; if the sampler/cap
    // plumbing is broken the hog spins (visible, bounded) rather than
    // passing silently.
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    loop {
        let mut c = vec![0u8; 16 << 20];
        // Commit EVERY page: vec![0u8; N] is calloc-backed (zero pages stay
        // uncommitted — RSS never crosses the cap and the sampler misses the
        // breach; observed on release 2026-11-06). Writing one byte per 16MB
        // chunk commits one PAGE only — same problem. A full pass commits all.
        for b in c.iter_mut() {
            *b = 1;
        }
        chunks.push(c);
        if chunks.len() * 16 >= 512 {
            // Self-guard reached: hold and wait for the fence (or a human).
            loop {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// Fenced-subprocess driver shared by both tests: spawns a prepared
/// Command, applies the (cap, deadline) fence, returns outcome + peak.
fn fenced_child_cmd(
    cmd: &mut std::process::Command,
    cap_mb: u64,
    deadline_secs: u64,
) -> (Result<(std::process::Output, i32), String>, u64) {
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().expect("spawn fenced child");

    let pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(deadline_secs);
    let mut peak_rss_bytes: u64 = 0;
    let outcome = loop {
        match child.try_wait().expect("wait fenced child") {
            Some(status) => {
                if let Some(kb) = rss_kb_of(pid) {
                    let b = kb.saturating_mul(1024);
                    if b > peak_rss_bytes {
                        peak_rss_bytes = b;
                    }
                }
                let out = child.wait_with_output().expect("collect fenced child");
                break Ok((out, status.code().unwrap_or(-1)));
            }
            None => {
                if let Some(kb) = rss_kb_of(pid) {
                    let b = kb.saturating_mul(1024);
                    if b > peak_rss_bytes {
                        peak_rss_bytes = b;
                    }
                    if cap_mb > 0 && b > cap_mb * 1024 * 1024 {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(format!(
                            "memory: child RSS reached {}MB, over the {}MB fence",
                            b / (1024 * 1024),
                            cap_mb
                        ));
                    }
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!(
                        "deadline: child exceeded {deadline_secs}s (hang or pathological growth)"
                    ));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    };
    (outcome, peak_rss_bytes)
}

#[test]
fn ast_getattr_leak_fence() {
    interpreter_gate();
    preflight_or_panic();
    let rss_cap_mb: u64 = std::env::var("AP_AST_FENCE_RSS_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(512);

    let (outcome, peak) = run_fenced(None, None);
    match outcome {
        Ok((out, code)) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(code, 0, "probe exited {code}; stderr:\n{stderr}");
            assert!(
                stdout.contains("FIELDS-TOTAL"),
                "probe did not reach its completion marker; stdout:\n{stdout}"
            );
            let cap = rss_cap_mb * 1024 * 1024;
            assert!(
                peak <= cap,
                "probe completed but peak RSS {}MB exceeds the {}MB fence (leak regression)",
                peak / (1024 * 1024),
                rss_cap_mb
            );
            println!(
                "ok: peak RSS {}MB <= {}MB cap; stdout marker present",
                peak / (1024 * 1024),
                rss_cap_mb
            );
        }
        Err(why) => panic!("ap-run-probe killed by fence: {why}"),
    }
}

#[test]
fn fence_kill_path_is_live() {
    // HOG MODE must be checked FIRST, before any lock acquisition: when
    // re-executed BY this test (below), the child must burn memory
    // immediately — taking the interpreter gate here would deadlock against
    // the parent's held flock (2026-11-06 harness review follow-up).
    if std::env::var("AP_AST_FENCE_HOG").is_ok() {
        memory_hog();
        return;
    }
    // 2026-11-06 harness review: single-tenancy + preflight (the hog child
    // is itself fenced at 8MB, so the footprint is bounded regardless).
    interpreter_gate();
    preflight_or_panic();
    // HOG MODE: when re-executed BY this test (below), the child detects
    // AP_AST_FENCE_HOG=1 and burns memory instead of running the suite.
    // This gate is what makes the re-exec SAFE: without it the child would
    // run the full test suite INCLUDING this very test, re-spawning
    // exponentially (a fork bomb — this is exactly what happened on
    // 2026-11-06 when the self-test ran unfixed).
    // The hog is this test binary re-executed with HOG env + a test filter,
    // so the child runs ONLY this test (which hogs and is fenced). The fence
    // must SIGKILL it before it reaches the (now modest) 256MB hog target.
    let hog = std::env::current_exe().expect("current_exe");
    let mut hog_cmd = std::process::Command::new(&hog);
    hog_cmd
        .args(["fence_kill_path_is_live", "--exact"])
        .env("AP_AST_FENCE_HOG", "1");
    let (outcome, _peak) = fenced_child_cmd(&mut hog_cmd, 8, 120);
    match outcome {
        Ok((out, _)) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            panic!(
                "FENCE DID NOT FIRE: hog survived at cap=8MB (stdout: {stdout}) — \
                 sampler or cap plumbing is broken"
            );
        }
        Err(why) => {
            assert!(
                why.starts_with("memory:"),
                "expected the MEMORY arm to fire, got: {why}"
            );
            println!("ok: kill path fired ({why})");
        }
    }
}

/// Resident set size of `pid` in KiB via `ps -o rss=` (macOS + Linux).
fn rss_kb_of(pid: u32) -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    text.parse().ok()
}

// ---------------------------------------------------------------------------
// Issue #50 pins. Unit level only: nothing below spawns ap-run-probe, so no
// pin depends on the ~1600s debug probe run. They assert the contract the old
// code broke — the deadline follows the selected profile, an explicit
// env/argument override wins, and a missing helper is a SETUP error naming the
// exact build command rather than a "probe exceeded Ns" hang verdict.
// ---------------------------------------------------------------------------

/// Scratch dir for resolution pins (unique per process + call).
fn pin_dir(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "apx_probe_bin_pin_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("pin_dir clock")
            .as_nanos()
    ))
}

#[test]
fn pin_release_probe_keeps_strict_deadline() {
    assert_eq!(RELEASE_DEADLINE_SECS, 600, "release calibration moved");
    assert_eq!(
        probe_bin::effective_deadline_secs(ProbeProfile::Release, None),
        600
    );
}

#[test]
fn pin_debug_probe_deadline_is_scaled() {
    assert_eq!(DEBUG_DEADLINE_MULTIPLIER, 10, "debug calibration moved");
    assert_eq!(
        probe_bin::effective_deadline_secs(ProbeProfile::Debug, None),
        600 * 10,
        "the debug fallback must not inherit the release deadline (issue #50)"
    );
}

#[test]
fn pin_explicit_deadline_override_wins_for_both_profiles() {
    for profile in [ProbeProfile::Release, ProbeProfile::Debug] {
        assert_eq!(
            probe_bin::effective_deadline_secs(profile, Some(42)),
            42,
            "AP_AST_FENCE_DEADLINE_SECS must win over the {} default",
            profile.as_str()
        );
    }
}

#[test]
fn pin_resolver_prefers_release_then_debug() {
    let root = pin_dir("order");
    std::fs::create_dir_all(root.join("release")).expect("mkdir release");
    std::fs::create_dir_all(root.join("debug")).expect("mkdir debug");
    std::fs::write(root.join("release/ap-run-probe"), b"").expect("write release stub");
    std::fs::write(root.join("debug/ap-run-probe"), b"").expect("write debug stub");

    let (bin, profile) = probe_bin::resolve_with(&root, None).expect("release present");
    assert_eq!(profile, ProbeProfile::Release);
    assert_eq!(bin, root.join("release/ap-run-probe"));

    std::fs::remove_file(root.join("release/ap-run-probe")).expect("rm release stub");
    let (bin, profile) = probe_bin::resolve_with(&root, None).expect("debug present");
    assert_eq!(profile, ProbeProfile::Debug);
    assert_eq!(bin, root.join("debug/ap-run-probe"));

    std::fs::remove_dir_all(&root).expect("cleanup");
}

#[test]
fn pin_missing_probe_is_setup_error_naming_build_command() {
    let root = pin_dir("missing");
    std::fs::create_dir_all(&root).expect("mkdir root");
    let err = probe_bin::resolve_with(&root, None).expect_err("absent probe must be an error");

    assert!(err.contains("SETUP error"), "not a setup error: {err}");
    assert!(
        err.contains("cargo build --release -p ap-run --bin ap-run-probe"),
        "setup error must name the exact release build command: {err}"
    );
    assert!(
        err.contains("NO probe was run"),
        "setup error must say no probe ran: {err}"
    );
    assert!(
        !err.contains("hang or pathological growth"),
        "a missing helper must not read as a product hang: {err}"
    );

    std::fs::remove_dir_all(&root).expect("cleanup");
}
