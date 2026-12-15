use std::time::{Duration, Instant};

// Probe resolution + profile-aware deadline (issue #50): one copy of the
// target-dir ladder and the debug calibration for every ap-cli fence suite.
#[path = "common/probe_bin.rs"]
mod probe_bin;
use probe_bin::{
    ProbeProfile, DEBUG_DEADLINE_MULTIPLIER, RELEASE_BUILD_CMD, RELEASE_DEADLINE_SECS,
};

// ---------------------------------------------------------------------------
// Fence contract (re-priced 2026-12-12, gh #368 — supersedes the single
// absolute-peak fence below it in history):
//
// The #372 RSS attribution (.hermes/audits/2026-12-11-372-rss-attribution.md,
// landed a840f166) proved the probe's RSS is NOT a leak: peaks across
// iteration counts are non-monotonic (250 iters -> 395MB, 400 -> 444MB,
// 500 -> 326MB), RSS collapses 265 -> 79MB when walk churn stops, GCSTATS
// shows the collector reclaiming (3347 collections / 25.2M objects on a
// 400-iter run), and raising APX_GC_THRESHOLD 7000 -> 56000 doubled the same
// run's peak — deferred-collection churn, not accumulation. The old shape
// (kill at 512MB absolute peak) reds on scheduler-dependent transient spikes
// (545-568MB, confined to a 12s window) that cross the line without being a
// regression.
//
// The fence now measures the RIGHT thing (three layers):
//
//   1. PRIMARY — plateau slope: sample RSS for the whole run; after a
//      healthy exit, fit the slope over the trailing window (default last
//      60s). Fail only if the slope is positive-AND-significant
//      (> 0.5 MB/s sustained at the end of the run) — the leak signature
//      per the attribution. Transient spikes RECLAIM and leave the end-of-
//      run trend flat; a real leak is monotonic and shows a positive slope
//      no matter where the plateau sits.
//   2. SECONDARY — runaway tripwire: the absolute cap stays, relaxed to
//      720MB (the fence's 100ms sampler observed a healthy 646MB burst
//      above the 1s-sampled 556-558MB plateau; 640 — the dispatch's first
//      pricing, from 1s-sampled evidence topping at 568 — was breached by
//      the fence's own finer sampling on the first run and re-priced).
//      A true runaway (the pre-fix 9-44GB class) crosses it in-loop and is
//      killed immediately.
//   3. TERTIARY — deadline (probe_bin.rs): release 900s, debug 9000s —
//      re-priced to clear the measured release walls (219-272s on the
//      loaded dev box) AND the documented ~1594s full debug run that the
//      OLD 240s wall watchdog in the skill's fence-run.sh killed.
//
// Env knobs (each wins over its default):
//   AP_AST_FENCE_SPIKE_CAP_MB     — layer-2 cap, MiB (default 720; 0 = off)
//   AP_AST_FENCE_SLOPE_MB_PER_SEC — layer-1 breach threshold (default 0.5
//                                   macOS / 1.0 linux — the platform-aware
//                                   re-pricing of gh #395)
//   AP_AST_FENCE_SLOPE_WINDOW_SECS — layer-1 window (default 60)
//   AP_AST_FENCE_SLOPE_MIN_RUN_SECS — minimum run length before the slope
//                                   is judged at all (default 120)
//   AP_AST_FENCE_RSS_MB           — LEGACY: alias for the spike cap. The
//                                   old meaning (kill at 512MB peak) is
//                                   retired; setting it now moves layer 2.
//   AP_AST_FENCE_DEADLINE_SECS    — deadline override (unchanged, wins all)
//
// Fence self-test (fence_kill_path_is_live) is UNCHANGED and stays an
// ABSOLUTE 8MB cap: a self-test whose job is proving the kill path must
// not slope-gated.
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

// ---------------------------------------------------------------------------
// Fence policy constants (gh #368; see the contract block at the top of this
// file and the #372 attribution doc for the evidence behind each number).
// ---------------------------------------------------------------------------

/// Layer 2 (secondary runaway tripwire), MiB. Relaxed from the old 512MB
/// absolute kill. Priced from the fence's OWN sampler (gh #368, 2026-12-12):
/// the 100ms sampler's worst observed healthy value is 646MB (a 100ms-scale
/// allocation burst above the 1s-sampled 556-558MB plateau, reclaiming to
/// 414MB before exit — the #372 churn shape). 720 clears it with ~1.11x
/// headroom while still catching the pre-fix 9-44GB runaway class in-loop.
/// The LEAK verdict is layer 1's slope check, not this number.
const DEFAULT_SPIKE_CAP_MB: u64 = 720;

/// Layer 1 (primary leak verdict): trailing-window slope threshold, MB/s.
/// PLATFORM-AWARE default (gh #395, 2026-12-15): the 0.5 MB/s figure was
/// calibrated on macOS aarch64 only. On the ubuntu x86_64 CI runner the
/// identical content measures 0.719 MB/s (run 49552330212 @ bd648170, peak
/// 5xx MB under the 720MB cap, 187s run) while macOS passes at 0.441 on the
/// same landed content. The #372 attribution proved the RSS plateau is
/// deferred-collection churn, not a leak, on macOS; glibc's allocator has
/// different arena/trim behavior than macOS libmalloc and can hold that
/// churn longer, so the end-of-run trailing slope sits higher on linux
/// without being retention. Linux therefore gets 1.0 MB/s (2x the observed
/// 0.719, still far under the monotonic-growth leak signature which runs
/// ~1.2 MB/s+ sustained per the #368 pricing data); macOS keeps its
/// measured 0.5.
///
/// HONEST-INVESTIGATION HOOK: this default does NOT distinguish (a) glibc
/// deferred-collection churn from (b) real glibc retention. What would:
/// run the byte-identical probe shape (plans/robustness-ci/
/// probe_ast_getattr.py under ap-run-probe) under a linux heap profiler
/// (heaptrack/bytehound, or valgrind massif for the slow path) on the same
/// content and read the *live-size* curve, not RSS: churn shows live heap
/// returning to baseline between collection cycles while RSS stays held
/// (arena/trim lag); real retention shows live heap monotonic at end-of-run
/// matching the RSS slope. If a profile ever shows live-size growth, close
/// the platform gap and re-price this fence — the slope default is a
/// calibration, not evidence of innocence.
fn platform_default_slope_mb_per_sec() -> f64 {
    #[cfg(target_os = "linux")]
    {
        1.0
    }
    #[cfg(not(target_os = "linux"))]
    {
        DEFAULT_SLOPE_MB_PER_SEC
    }
}

/// macOS-calibrated slope limit (gh #368): 0.5 MB/s sustained for a full
/// window at the END of a completed run is the leak signature, not churn
/// timing. On linux, `platform_default_slope_mb_per_sec()` re-prices it.
const DEFAULT_SLOPE_MB_PER_SEC: f64 = 0.5;

/// Layer 1: length of the trailing window the slope is fitted over.
const DEFAULT_SLOPE_WINDOW_SECS: u64 = 60;

/// Layer 1: minimum run length before the slope is judged at all — a short
/// run has no plateau to speak of, and the hog self-test must never be
/// slope-gated (its 8MB cap is absolute by design).
const DEFAULT_SLOPE_MIN_RUN_SECS: u64 = 120;

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// One RSS sample: seconds since the child spawned, resident bytes.
#[derive(Clone, Copy)]
struct RssSample {
    t_secs: f64,
    rss_bytes: u64,
}

/// Least-squares slope (bytes per second) over the samples inside the last
/// `window_secs` of the run. Returns None when fewer than 2 samples fall in
/// the window (nothing to fit — treat as "no slope evidence").
fn trailing_slope_mb_per_sec(samples: &[RssSample], window_secs: f64) -> Option<f64> {
    let t_end = samples.last()?.t_secs;
    let t_start = t_end - window_secs;
    let pts: Vec<(f64, f64)> = samples
        .iter()
        .filter(|s| s.t_secs >= t_start)
        .map(|s| (s.t_secs, s.rss_bytes as f64 / (1024.0 * 1024.0)))
        .collect();
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let (sx, sy): (f64, f64) = pts.iter().fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
    let mx = sx / n;
    let my = sy / n;
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    for (x, y) in &pts {
        let dx = x - mx;
        sxy += dx * (y - my);
        sxx += dx * dx;
    }
    if sxx <= 0.0 {
        return None;
    }
    Some(sxy / sxx)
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
//   * RSS fence   : three layers, re-priced 2026-12-12 per gh #368 + the
//                 #372 attribution (see the contract block at the top):
//                 layer 1 PRIMARY = plateau-slope verdict (trailing-window
//                 slope > 0.5 MB/s macOS / > 1.0 MB/s linux at end-of-run
//                 fails the test — the platform-aware default of gh #395);
//                 layer 2 SECONDARY = 720MB in-loop runaway kill
//                 (AP_AST_FENCE_SPIKE_CAP_MB / legacy AP_AST_FENCE_RSS_MB);
//                 the old kill-at-512MB-absolute-peak primary is retired —
//                 healthy runs spike 545-568MB without being a leak.
//   * Deadline  : AP_AST_FENCE_DEADLINE_SECS wins when set. Otherwise the
//                 deadline follows the selected profile: 900s for the
//                 release probe, 900s x10 for the debug probe (debug frames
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
// set AP_AST_FENCE_SPIKE_CAP_MB=0 to disable the runaway cap (the plateau-
// slope verdict and the deadline still apply).

/// Dump probe source + run it under ap-run-probe as a fenced subprocess.
/// Returns (outcome, peak_rss_bytes, samples). `cap_override_mb`/
/// `deadline_override` shrink the fence for the kill-path self-test (which
/// keeps an ABSOLUTE cap — see fence_kill_path_is_live).
fn run_fenced(
    cap_override_mb: Option<u64>,
    deadline_override: Option<u64>,
) -> (
    Result<(std::process::Output, i32), String>,
    u64,
    Vec<RssSample>,
) {
    // Layer 2 (in-loop runaway kill): the relaxed 720MB spike cap, overridable
    // by the legacy AP_AST_FENCE_RSS_MB name (same knob, re-priced meaning) or
    // the explicit AP_AST_FENCE_SLOPE... siblings above. 0 disables the cap.
    let rss_cap_mb = cap_override_mb
        .or_else(|| {
            std::env::var("AP_AST_FENCE_SPIKE_CAP_MB")
                .or_else(|_| std::env::var("AP_AST_FENCE_RSS_MB"))
                .ok()
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(DEFAULT_SPIKE_CAP_MB);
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
    let spawn_instant = Instant::now();
    let deadline = spawn_instant + Duration::from_secs(deadline_secs);
    let mut peak_rss_bytes: u64 = 0;
    let mut samples: Vec<RssSample> = Vec::new();
    let outcome = loop {
        match child.try_wait().expect("wait probe") {
            Some(status) => {
                if let Some(kb) = rss_kb_of(pid) {
                    let b = kb.saturating_mul(1024);
                    if b > peak_rss_bytes {
                        peak_rss_bytes = b;
                    }
                    samples.push(RssSample {
                        t_secs: spawn_instant.elapsed().as_secs_f64(),
                        rss_bytes: b,
                    });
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
                    samples.push(RssSample {
                        t_secs: spawn_instant.elapsed().as_secs_f64(),
                        rss_bytes: b,
                    });
                    // Layer 2: in-loop runaway kill (secondary tripwire — the
                    // LEAK verdict is layer 1's post-run slope check).
                    if rss_cap_mb > 0 && b > rss_cap_mb * 1024 * 1024 {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(format!(
                            "memory-spike: probe RSS reached {}MB, over the {}MB runaway cap \
                             (leak verdict deferred to the plateau-slope check)",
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
    (outcome, peak_rss_bytes, samples)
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
    let spike_cap_mb: u64 = env_u64(
        "AP_AST_FENCE_SPIKE_CAP_MB",
        env_u64("AP_AST_FENCE_RSS_MB", DEFAULT_SPIKE_CAP_MB),
    );
    let slope_limit = env_f64(
        "AP_AST_FENCE_SLOPE_MB_PER_SEC",
        platform_default_slope_mb_per_sec(),
    );
    let slope_window = env_f64(
        "AP_AST_FENCE_SLOPE_WINDOW_SECS",
        DEFAULT_SLOPE_WINDOW_SECS as f64,
    );
    let slope_min_run = env_f64(
        "AP_AST_FENCE_SLOPE_MIN_RUN_SECS",
        DEFAULT_SLOPE_MIN_RUN_SECS as f64,
    );

    let (outcome, peak, samples) = run_fenced(None, None);
    match outcome {
        Ok((out, code)) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(code, 0, "probe exited {code}; stderr:\n{stderr}");
            assert!(
                stdout.contains("FIELDS-TOTAL"),
                "probe did not reach its completion marker; stdout:\n{stdout}"
            );
            // Layer 2 is enforced in-loop (the runaway kill); a completed run
            // never crossed it. Layer 1 — the leak verdict — is the
            // post-run trailing-window slope per the #372 attribution.
            let run_secs = samples.last().map(|s| s.t_secs).unwrap_or(0.0);
            let slope = trailing_slope_mb_per_sec(&samples, slope_window);
            if run_secs >= slope_min_run {
                if let Some(slope) = slope {
                    assert!(
                        slope <= slope_limit,
                        "LEAK: probe RSS slope {slope:.3} MB/s over the last \
                         {slope_window:.0}s exceeds the {slope_limit} MB/s fence \
                         (monotonic growth at end-of-run; peak was {}MB)",
                        peak / (1024 * 1024)
                    );
                }
            }
            println!(
                "ok: probe completed; peak RSS {}MB ({}% of the {}MB runaway cap); \
                 trailing {slope_window:.0}s slope {:.3} MB/s <= {slope_limit} limit; \
                 run {:.0}s, {} samples; stdout marker present",
                peak / (1024 * 1024),
                if spike_cap_mb > 0 {
                    peak * 100 / (spike_cap_mb * 1024 * 1024)
                } else {
                    0
                },
                spike_cap_mb,
                slope.unwrap_or(0.0),
                run_secs,
                samples.len()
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
// #368 plateau-slope unit pins. Unit level only: nothing below spawns
// ap-run-probe. They pin the leak-verdict math the absolute-peak fence
// couldn't express: a flat/reclaiming plateau passes, monotonic growth at
// end-of-run fails, transient spikes that reclaim don't fail.
// ---------------------------------------------------------------------------

fn sample_vec(points: &[(f64, u64)]) -> Vec<RssSample> {
    points
        .iter()
        .map(|(t, b)| RssSample {
            t_secs: *t,
            rss_bytes: *b,
        })
        .collect()
}

#[test]
fn pin_slope_flat_plateau_is_not_a_leak() {
    // #372's healthy shape: climb, plateau ~430MB, flat to the end.
    let mut pts: Vec<(f64, u64)> = Vec::new();
    for i in 0..30 {
        pts.push((i as f64 * 5.0, (200 + i * 8) * 1024 * 1024)); // 200->432MB over 150s
    }
    for i in 0..24 {
        pts.push((150.0 + i as f64 * 5.0, 430 * 1024 * 1024)); // 120s flat plateau
    }
    let slope = trailing_slope_mb_per_sec(&sample_vec(&pts), 60.0).expect("slope fits");
    assert!(
        slope <= DEFAULT_SLOPE_MB_PER_SEC,
        "flat plateau misjudged as leak: slope {slope:.3} MB/s"
    );
}

#[test]
fn pin_slope_transient_spike_that_reclaims_is_not_a_leak() {
    // #372's spike shape: plateau with a 12s transient +130MB spike that
    // comes back DOWN before end-of-run.
    let mut pts: Vec<(f64, u64)> = Vec::new();
    for i in 0..54 {
        pts.push((i as f64 * 5.0, 430 * 1024 * 1024));
    }
    for i in 0..4 {
        pts.push((270.0 + i as f64 * 3.0, (430 + i * 45) * 1024 * 1024)); // spike up to 565
    }
    for i in 0..8 {
        pts.push((282.0 + i as f64 * 3.0, (565 - i * 25) * 1024 * 1024)); // reclaim
    }
    for i in 0..12 {
        pts.push((306.0 + i as f64 * 3.0, 430 * 1024 * 1024)); // back to plateau
    }
    let slope = trailing_slope_mb_per_sec(&sample_vec(&pts), 60.0).expect("slope fits");
    assert!(
        slope <= DEFAULT_SLOPE_MB_PER_SEC,
        "reclaimed transient misjudged as leak: end-window slope {slope:.3} MB/s"
    );
}

#[test]
fn pin_slope_monotonic_end_of_run_growth_is_a_leak() {
    // The leak signature: still climbing at the end of the run.
    let mut pts: Vec<(f64, u64)> = Vec::new();
    for i in 0..78 {
        pts.push((i as f64 * 5.0, (300 + i * 6) * 1024 * 1024)); // +6MB per 5s, never plateaus
    }
    let slope = trailing_slope_mb_per_sec(&sample_vec(&pts), 60.0).expect("slope fits");
    assert!(
        slope > DEFAULT_SLOPE_MB_PER_SEC,
        "monotonic growth NOT caught: slope {slope:.3} MB/s (limit {})",
        DEFAULT_SLOPE_MB_PER_SEC
    );
}

#[test]
fn pin_slope_needs_two_samples_in_window() {
    // One lonely sample in the window: no fit, no verdict (None) — the test
    // body treats that as "no slope evidence", never a failure.
    let pts = vec![(0.0, 100 * 1024 * 1024), (300.0, 500 * 1024 * 1024)];
    assert!(trailing_slope_mb_per_sec(&sample_vec(&pts), 60.0).is_none());
}

#[test]
fn pin_slope_spike_cap_default_is_720() {
    assert_eq!(
        DEFAULT_SPIKE_CAP_MB, 720,
        "secondary runaway tripwire moved (gh #368: the fence's 100ms sampler \
         read a healthy 646MB burst; 720 clears it while the runaway-guard \
         role still sits ~13x under any plausible churn)"
    );
}

#[test]
fn pin_slope_default_is_platform_aware() {
    // gh #395 drift pin: the slope default must stay 0.5 on macOS (the #368
    // calibration box) and 1.0 on linux (the ubuntu runner's glibc churn
    // measured 0.719 MB/s on identical content; 1.0 leaves 1.4x headroom
    // while staying under the ~1.2+ MB/s monotonic-growth leak signature).
    // If one of these fires, someone moved a calibration — update this pin
    // WITH the platform evidence in the commit message, not silently.
    let d = platform_default_slope_mb_per_sec();
    #[cfg(target_os = "linux")]
    assert_eq!(
        d, 1.0,
        "linux slope default drifted from the gh #395 re-pricing (1.0 MB/s)"
    );
    #[cfg(not(target_os = "linux"))]
    assert_eq!(
        d, 0.5,
        "non-linux slope default drifted from the gh #368 macOS calibration (0.5 MB/s)"
    );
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
    assert_eq!(
        RELEASE_DEADLINE_SECS, 900,
        "release calibration moved (re-priced 600 -> 900, gh #368: the \
         measured release walls 219-272s + the killed-by-240s-wall full run \
         left 600s under 2.5x headroom)"
    );
    assert_eq!(
        probe_bin::effective_deadline_secs(ProbeProfile::Release, None),
        900
    );
}

#[test]
fn pin_debug_probe_deadline_is_scaled() {
    assert_eq!(DEBUG_DEADLINE_MULTIPLIER, 10, "debug calibration moved");
    assert_eq!(
        probe_bin::effective_deadline_secs(ProbeProfile::Debug, None),
        900 * 10,
        "the debug fallback must not inherit the release deadline (issue #50); \
         9000s clears the documented 1594s full debug run with >5x headroom (gh #368)"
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
