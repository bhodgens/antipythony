//! Shared resolution of the `ap-run-probe` helper binary for ap-cli fence
//! suites, plus the profile-aware probe deadline (issue #50).
//!
//! Why this file exists: Cargo integration tests under `tests/` are separate
//! crates, so this cannot be a plain path-dep crate (same constraint as
//! `tests/common/mod.rs`). It lives in `tests/common/` so every ap-cli suite
//! that spawns the probe resolves it ONE way instead of keeping a private
//! copy of the `CARGO_TARGET_DIR` / config-redirect ladder. Include it with
//!
//! ```ignore
//! #[path = "common/probe_bin.rs"]
//! mod probe_bin;
//! ```
//!
//! The ladder is the one `crates/ap-run/tests/common/mod.rs::ap_run_probe_bin`
//! already documents (CARGO_BIN_EXE_ap-run-probe, then CARGO_TARGET_DIR, then
//! the workspace's `.cargo/config.toml` redirect via [`target_root`]), extended
//! with the release-profile preference this fence needs:
//!
//!   1. `<root>/release/ap-run-probe` — strict deadline (release is the
//!      profile the 600 s default was calibrated against).
//!   2. `CARGO_BIN_EXE_ap-run-probe` — the cargo-fresh debug bin, when the
//!      running package owns the binary.
//!   3. `<root>/debug/ap-run-probe` — `cargo test --workspace` builds it;
//!      runs with the documented ~10x debug deadline.
//!   4. none of the above — a SETUP error naming the exact build command.
//!      Never a "probe exceeded Ns (hang ...)" verdict: that text accuses the
//!      runtime of a hang when the real problem is a missing helper binary.
//!
//! Deadline policy: `AP_AST_FENCE_DEADLINE_SECS` always wins. Otherwise the
//! release profile keeps the strict 900 s default (re-priced 600 -> 900 in
//! gh #368 — see RELEASE_DEADLINE_SECS), and the debug profile gets
//! 900 s x10 — the debug slowdown calibration documented in this suite since
//! 2026-11-06 (0.24 s/iter release vs 2.3 s/iter debug) and measured again on
//! a fresh tree 2026-11-30 (1594 s wall for the full probe under debug at an
//! explicit 3600 s override; the same probe was killed at the unscaled 600 s).

#![allow(dead_code)] // each suite target compiles the subset it uses

use std::path::{Path, PathBuf};

/// Bin name of the fenced interpreter probe (`crates/ap-run/src/bin/ap_run_probe.rs`).
pub const PROBE_BIN: &str = "ap-run-probe";

/// The exact command that builds the strict-deadline release probe. Named in
/// every diagnostic this module emits so the reader can act instead of
/// hunting the build profile.
pub const RELEASE_BUILD_CMD: &str = "cargo build --release -p ap-run --bin ap-run-probe";

/// The debug build command (`cargo test --workspace` builds this implicitly).
pub const DEBUG_BUILD_CMD: &str = "cargo build -p ap-run --bin ap-run-probe";

/// Deadline for the release probe: the value the suite was calibrated at.
/// Re-priced 600 -> 900 (gh #368): the measured release walls on the loaded
/// dev box are 219-272s (2026-12-11, load 8.6-10.6) - 600s left under 2.5x
/// headroom, and the #372 attribution documented a legitimate run killed by
/// an independent 240s wall watchdog. 900s still catches a truly wedged
/// probe within 15 minutes; AP_AST_FENCE_DEADLINE_SECS overrides per probe.
pub const RELEASE_DEADLINE_SECS: u64 = 900;

/// Debug calibration: debug frames make the probe ~10x slower than release
/// (0.24 s/iter release vs 2.3 s/iter debug, measured 2026-11-06 on the W114
/// real-AST tree; re-confirmed 2026-11-30 on a fresh worktree).
pub const DEBUG_DEADLINE_MULTIPLIER: u64 = 10;

/// Which build of the probe the suite selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeProfile {
    Release,
    Debug,
}

impl ProbeProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            ProbeProfile::Release => "release",
            ProbeProfile::Debug => "debug",
        }
    }
}

/// Target dir the probe was (or would have been) built into.
///
/// `CARGO_TARGET_DIR` first (shared-target builds), else the workspace's
/// `.cargo/config.toml` `target-dir` redirect, read from disk (cargo does NOT
/// export that redirect to test processes, so the fallback must read it — the
/// old hardcoded-name
/// `target/` default ENOENT'd on CI, 2026-11-25 fix_pass gate).
pub fn target_root() -> PathBuf {
    if let Ok(d) = std::env::var("CARGO_TARGET_DIR") {
        return PathBuf::from(d);
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("probe_bin.rs: manifest dir has a parent")
        .parent()
        .expect("probe_bin.rs: workspace root above the crate dir")
        .to_path_buf();
    // Read the workspace's .cargo/config.toml redirect instead of hardcoding one
    // name: main's committed config carries `target-dir = "target-r20"` (a T5-lane
    // value that got committed), while older checkouts used target-0304c. cargo does
    // NOT export this redirect to test processes, so the ladder must name what the
    // committed config actually says, with the historical names as fallbacks.
    let cfg = root.join(".cargo").join("config.toml");
    if let Ok(text) = std::fs::read_to_string(&cfg) {
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("target-dir") {
                let rest = rest.trim_start();
                if let Some(v) = rest.strip_prefix('=') {
                    let v = v.trim().trim_matches('"').trim_matches('\'');
                    if !v.is_empty() {
                        return root.join(v);
                    }
                }
            }
        }
    }
    // Historical fallbacks (2026-11-25 fix_pass gate era, then the T5-lane commit).
    for name in ["target-0304c", "target-r20"] {
        let p = root.join(name);
        if p.join("release").exists() || p.join("debug").exists() {
            return p;
        }
    }
    root.join("target-0304c")
}

/// Resolve the probe under an explicit target root.
///
/// Split from `target_root()` so the resolution order and the setup-error text
/// are unit-testable without spawning the (multi-minute) probe.
pub fn resolve_in(root: &Path) -> Result<(PathBuf, ProbeProfile), String> {
    let cargo_bin = std::env::var_os("CARGO_BIN_EXE_ap-run-probe").map(PathBuf::from);
    resolve_with(root, cargo_bin)
}

/// `resolve_in` with the cargo-provided bin path injected, so the pins are
/// deterministic regardless of the caller's environment.
pub fn resolve_with(
    root: &Path,
    cargo_bin: Option<PathBuf>,
) -> Result<(PathBuf, ProbeProfile), String> {
    let release = root.join("release").join(PROBE_BIN);
    if release.exists() {
        return Ok((release, ProbeProfile::Release));
    }
    // cargo provides the bin-fresh debug path to integration tests of the
    // package that owns the bin (ap-run); ap-cli suites get the target-dir
    // ladder below instead.
    if let Some(p) = cargo_bin {
        if p.exists() {
            return Ok((p, ProbeProfile::Debug));
        }
    }
    let debug = root.join("debug").join(PROBE_BIN);
    if debug.exists() {
        return Ok((debug, ProbeProfile::Debug));
    }
    Err(setup_error(root))
}

/// The SETUP error: no probe anywhere. Names both build commands, says which
/// one is the strict path, and says explicitly that no probe ran — otherwise
/// the failure reads like a product hang (issue #50).
pub fn setup_error(root: &Path) -> String {
    format!(
        "SETUP error (ast fence): no `{PROBE_BIN}` binary under {} \
         (looked for release/{PROBE_BIN} and debug/{PROBE_BIN}); NO probe was run, \
         so this is a missing test helper, not a runtime hang. Build the strict \
         release probe with:\n    {RELEASE_BUILD_CMD}\nor the debug probe (runs with the \
         {DEBUG_DEADLINE_MULTIPLIER}x debug deadline) with:\n    {DEBUG_BUILD_CMD}\n\
         (`cargo test --workspace` builds the debug probe implicitly.)",
        root.display()
    )
}

/// Effective probe deadline: an explicit `AP_AST_FENCE_DEADLINE_SECS` override
/// always wins; otherwise release keeps the strict default and debug gets the
/// documented ~10x calibration. This is the function the issue #50 pin asserts
/// on — it is pure, so no test has to run the slow probe.
pub fn effective_deadline_secs(profile: ProbeProfile, override_secs: Option<u64>) -> u64 {
    if let Some(secs) = override_secs {
        return secs;
    }
    match profile {
        ProbeProfile::Release => RELEASE_DEADLINE_SECS,
        ProbeProfile::Debug => RELEASE_DEADLINE_SECS.saturating_mul(DEBUG_DEADLINE_MULTIPLIER),
    }
}
