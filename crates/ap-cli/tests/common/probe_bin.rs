//! `ap-run-probe` resolution + the profile-aware probe deadline for the ap-cli
//! fence suites (issue #50, issue #71).
//!
//! Path resolution is NOT implemented here any more: it delegates to the ONE
//! shared resolver, `crates/ap-run/tests/common/helper_bin.rs`, which prefers
//! `CARGO_BIN_EXE_*`, makes `CARGO_TARGET_DIR` absolute, asserts the helper
//! exists AND is fresh, and panics with a SETUP message naming the exact build
//! command instead of letting a missing/stale probe read as a product hang
//! (gh #71). This file keeps only the ap-cli-specific policy on top:
//!
//!   1. `CARGO_BIN_EXE_ap-run-probe` — when cargo built it for this package.
//!   2. `<root>/release/ap-run-probe` — the profile the strict default was
//!      calibrated against, so the strict deadline still applies whenever a
//!      fresh release probe exists.
//!   3. `<root>/debug/ap-run-probe` — the debug probe, run with the documented
//!      ~10x debug deadline.
//!   4. none usable — SETUP error naming both build commands. Never a
//!      "probe exceeded Ns (hang ...)" verdict: that text accuses the runtime
//!      of a hang when the real problem is a missing helper binary.
//!
//! Deadline policy: `AP_AST_FENCE_DEADLINE_SECS` always wins. Otherwise the
//! release profile keeps the strict 900 s default (re-priced 600 -> 900 in
//! gh #368 — see RELEASE_DEADLINE_SECS), and the debug profile gets
//! 900 s x10 — the debug slowdown calibration documented in this suite since
//! 2026-11-06 (0.24 s/iter release vs 2.3 s/iter debug) and measured again on
//! a fresh tree 2026-11-30 (1594 s wall for the full probe under debug at an
//! explicit 3600 s override; the same probe was killed at the unscaled 600 s).

#![allow(dead_code)] // each suite target compiles the subset it uses

#[path = "../../../ap-run/tests/common/helper_bin.rs"]
mod helper_bin;

use std::path::{Path, PathBuf};

/// Bin name of the fenced interpreter probe (`crates/ap-run/src/bin/ap_run_probe.rs`).
pub const PROBE_BIN: &str = helper_bin::PROBE.name;

/// The exact command that builds the strict-deadline release probe. Named in
/// every diagnostic this module emits so the reader can act instead of
/// hunting the build profile.
pub const RELEASE_BUILD_CMD: &str = helper_bin::PROBE.build_cmds[1].1;

/// The debug build command (`cargo test --workspace` builds this implicitly).
pub const DEBUG_BUILD_CMD: &str = helper_bin::PROBE.build_cmds[0].1;

/// Deadline for the release probe: the value the suite was calibrated at.
///
/// Re-priced 600 -> 900 (gh #368): the measured release walls on the loaded
/// dev box are 219-272s (2026-12-11, load 8.6-10.6) — 600s left under 2.5x
/// headroom, and the #372 attribution documented a legitimate run killed by
/// an independent 240s wall watchdog. 900s still catches a truly wedged
/// probe within 15 minutes; AP_AST_FENCE_DEADLINE_SECS overrides per probe.
pub const RELEASE_DEADLINE_SECS: u64 = 900;

/// Debug calibration: debug frames make the probe ~10x slower than release
/// (0.24 s/iter release vs 2.3 s/iter debug, measured 2026-11-06 on the W114
/// real-AST tree; re-confirmed 2026-11-30 on a fresh worktree — a full debug
/// run measured 1594s wall, which the 9000s effective debug deadline clears
/// with >5x headroom).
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

    fn from_shared(p: helper_bin::Profile) -> Self {
        match p {
            helper_bin::Profile::Release => ProbeProfile::Release,
            helper_bin::Profile::Debug => ProbeProfile::Debug,
        }
    }
}

/// Target dir the probe was (or would have been) built into: absolute
/// `CARGO_TARGET_DIR` (a RELATIVE one is resolved against this test process's
/// cwd, gh #71 bug 3), else the workspace's `.cargo/config.toml` redirect
/// `target-0304c` — cargo does NOT export that redirect to test processes.
pub fn target_root() -> PathBuf {
    let inputs = helper_bin::Inputs::from_env(&helper_bin::PROBE);
    inputs.target_root()
}

/// Resolution order for the ap-cli fence: cargo-fresh bin, then release
/// (strict deadline), then debug (scaled deadline).
fn order() -> [helper_bin::Cand; 3] {
    [
        helper_bin::Cand::CargoBin,
        helper_bin::Cand::Profile(helper_bin::Profile::Release),
        helper_bin::Cand::Profile(helper_bin::Profile::Debug),
    ]
}

/// Resolve the probe under an explicit target root.
///
/// Split from `target_root()` so the resolution order and the setup-error text
/// are unit-testable without spawning the (multi-minute) probe.
pub fn resolve_in(root: &Path) -> Result<(PathBuf, ProbeProfile), String> {
    resolve_with(root, None)
}

/// `resolve_in` with the cargo-provided bin path injected, so the pins are
/// deterministic regardless of the caller's environment.
pub fn resolve_with(
    root: &Path,
    cargo_bin: Option<PathBuf>,
) -> Result<(PathBuf, ProbeProfile), String> {
    let mut inputs = helper_bin::Inputs::from_env(&helper_bin::PROBE);
    inputs.target_dir = Some(root.to_path_buf());
    if cargo_bin.is_some() {
        inputs.cargo_bin = cargo_bin;
    }
    let found = helper_bin::resolve(&helper_bin::PROBE, &order(), &inputs)?;
    Ok((found.path, ProbeProfile::from_shared(found.profile)))
}

/// The SETUP error: no usable probe. Names both build commands, says which
/// one is the strict path, and says explicitly that no probe ran — otherwise
/// the failure reads like a product hang (issues #50, #71).
pub fn setup_error(root: &Path) -> String {
    helper_bin::setup_error(&helper_bin::PROBE, root, &[])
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
