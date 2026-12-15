//! Canonical test-helper-binary resolver (gh #71).
//!
//! ONE implementation, included by path from every crate whose suites spawn a
//! helper binary (`ap-run-probe`, `ap-run-eval`, `antipythony`, `ap-host`):
//!
//! ```ignore
//! // crates/ap-run/tests/common/mod.rs  (owner; module declared there)
//! pub mod helper_bin;
//! // crates/ap-cli/tests/common/mod.rs  (shares the file, never copies it)
//! #[path = "../../../ap-run/tests/common/helper_bin.rs"]
//! pub mod helper_bin;
//! ```
//!
//! ## Why (three phantom "product regressions" in two sessions)
//!
//! Each of these looked like a runtime bug and cost a diagnosis cycle:
//!
//! 1. `ast_getattr_fence` fell back to the DEBUG probe but kept the release
//!    probe's 600 s deadline — a healthy suite reported a hang (#50 fixed the
//!    deadline half; this file is the resolution half).
//! 2. `gh41_errno_subclass_differential` reported 10/12 failing on a freshly
//!    merged tree because `ap-run-eval` was stale: the gate had rebuilt only
//!    `antipythony`. Same tree passed 12/12 after rebuilding the helper.
//! 3. `bughunt_surrogate_repr` reported 24/24 failing in 0.12 s with
//!    `spawn fenced cmd: No such file or directory` because `CARGO_TARGET_DIR`
//!    was RELATIVE and the per-suite copy joined it to the CHILD's working
//!    directory.
//!
//! And the inverse hazard matters more: a suite that silently spawns a stale
//! helper can PASS when it should fail.
//!
//! ## Contract
//!
//! Resolution order is always `CARGO_BIN_EXE_<name>` (cargo-fresh by
//! construction) first, then the target-dir ladder. Every candidate must
//!
//!   (a) be `CARGO_BIN_EXE_*`-provided or live under the target root,
//!   (b) come from a target root made ABSOLUTE against the test process's own
//!       `current_dir()` (never the child's — bug 3),
//!   (c) EXIST, and
//!   (d) be fresh: not older than the newest build input (the real staleness
//!       signal — `crates/*/src/**`, the manifests, `Cargo.lock`) and not
//!       older than the test binary by more than [`DEFAULT_SLACK_SECS`].
//!
//! A missing or stale candidate is NEVER silently skipped in favour of an
//! older binary: the next candidate must itself pass (c)+(d). When no
//! candidate passes, the resolver panics with a SETUP error naming the exact
//! `cargo build` command and stating that no probe ran — so a broken setup
//! can never read as a product regression (or, worse, hang).
//!
//! ## Why two freshness anchors
//!
//! The test-binary anchor alone is wrong for helpers built in a SEPARATE
//! cargo invocation (a `cargo build --release -p ap-run --bin ap-run-probe`
//! step followed by a 10-minute workspace test build leaves a legitimately
//! older release artifact), and alone it is too slow to catch bug class (2)
//! (the merge was minutes before the gate run). So the authoritative anchor is
//! the newest BUILD INPUT: a helper older than the newest `src`/manifest file
//! it was built from is stale, full stop. The test-binary anchor stays as a
//! second, slack-tolerance check for same-invocation artifacts.

#![allow(dead_code)] // each suite target compiles the subset it uses

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// Prefix every setup failure starts with. Suites and greps key on it.
pub const SETUP: &str = "SETUP error";

/// Slack applied to the test-binary mtime anchor, in seconds.
///
/// Cargo links a package's bins and its integration-test binaries in one
/// invocation with parallel jobs, so the helper can legitimately be a few
/// seconds (occasionally a couple of minutes, on a cold build) older than the
/// test binary. 600 s absorbs that without letting the gh #41 class through
/// (the stale helper there predated a merge that the gate then tested
/// immediately). Override with `AP_HELPER_MTIME_SLACK_SECS`.
pub const DEFAULT_SLACK_SECS: u64 = 600;

/// Build profile directory under a target root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Release,
    Debug,
}

impl Profile {
    pub fn dir(self) -> &'static str {
        match self {
            Profile::Release => "release",
            Profile::Debug => "debug",
        }
    }

    pub fn as_str(self) -> &'static str {
        self.dir()
    }
}

/// One helper binary's identity: what to look for, who owns it, how to build
/// it, and how to name it in a diagnostic.
#[derive(Debug)]
pub struct Helper {
    /// File name, e.g. `ap-run-probe`.
    pub name: &'static str,
    /// Cargo package that owns the bin.
    pub package: &'static str,
    /// Noun used in the "NO <noun> was run" sentence.
    pub noun: &'static str,
    /// `(label, exact command)` pairs, first one is the default build.
    pub build_cmds: &'static [(&'static str, &'static str)],
}

pub const PROBE: Helper = Helper {
    name: "ap-run-probe",
    package: "ap-run",
    noun: "probe",
    build_cmds: &[
        ("debug", "cargo build -p ap-run --bin ap-run-probe"),
        (
            "release (strict-deadline ast fence)",
            "cargo build --release -p ap-run --bin ap-run-probe",
        ),
    ],
};

pub const EVAL: Helper = Helper {
    name: "ap-run-eval",
    package: "ap-cli",
    noun: "ap-run-eval helper",
    build_cmds: &[
        ("debug", "cargo build -p ap-cli --bin ap-run-eval"),
        (
            "release (fuzz throughput)",
            "cargo build --release -p ap-cli --bin ap-run-eval",
        ),
    ],
};

pub const ANTIPYTHONY: Helper = Helper {
    name: "antipythony",
    package: "ap-cli",
    noun: "antipythony helper",
    build_cmds: &[
        ("debug", "cargo build -p ap-cli --bin antipythony"),
        (
            "release",
            "cargo build --release -p ap-cli --bin antipythony",
        ),
    ],
};

/// Candidates in priority order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cand {
    /// `CARGO_BIN_EXE_<name>` — cargo guarantees this is the bin it just
    /// built for the running package's tests.
    CargoBin,
    /// `<target root>/<profile>/<name>`.
    Profile(Profile),
}

/// Where a resolved helper came from (kept for diagnostics and pins).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    CargoBinExe,
    TargetDir,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub path: PathBuf,
    pub profile: Profile,
    pub source: Source,
}

/// Everything `resolve` consults, injected so the pins are deterministic and
/// never touch the real build tree or the real clock.
#[derive(Clone, Debug)]
pub struct Inputs {
    /// What cargo said (`CARGO_BIN_EXE_<name>`); `None` when this crate does
    /// not own the bin.
    pub cargo_bin: Option<PathBuf>,
    /// Raw `CARGO_TARGET_DIR` — may be RELATIVE (bug 3).
    pub target_dir: Option<PathBuf>,
    /// The TEST process's working directory (never the child's).
    pub cwd: PathBuf,
    /// Workspace root (the directory holding `Cargo.toml` + `crates/`).
    pub workspace_root: PathBuf,
    /// mtime of the running test binary (`current_exe`).
    pub test_bin_mtime: Option<SystemTime>,
    /// Profile the test binary was built in. The test-binary mtime anchor is
    /// only meaningful for candidates from the SAME profile: a release helper
    /// is legitimately older than a debug test binary linked in a later run.
    pub test_bin_profile: Profile,
    /// Newest mtime among the build inputs that produce helpers.
    pub newest_input_mtime: Option<SystemTime>,
    /// Slack for the test-binary anchor.
    pub slack: Duration,
}

/// The `CARGO_BIN_EXE_*` values cargo exports at COMPILE time. Cargo does not
/// re-export them to the test process environment, so these must be
/// `option_env!` literals; each including crate gets its own correct value
/// (`Some` only in the package that owns the bin).
pub fn cargo_bin_for(name: &str) -> Option<&'static str> {
    if name == "ap-run-probe" {
        option_env!("CARGO_BIN_EXE_ap-run-probe")
    } else if name == "ap-run-eval" {
        option_env!("CARGO_BIN_EXE_ap-run-eval")
    } else if name == "antipythony" {
        option_env!("CARGO_BIN_EXE_antipythony")
    } else if name == "ap-host" {
        option_env!("CARGO_BIN_EXE_ap-host")
    } else {
        None
    }
}

/// Absolute-ise `p` against the TEST process's cwd. This is the fix for bug 3:
/// a relative `CARGO_TARGET_DIR` must never be resolved against the child's
/// `current_dir()` (every ap-run suite runs its helper with `current_dir` set
/// to a scratch probe dir).
pub fn absolutise(p: &Path, cwd: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

/// Target root: absolute `CARGO_TARGET_DIR`, else the workspace's
/// `.cargo/config.toml` `target-dir` redirect, read from disk (cargo does NOT
/// export that redirect to test processes — the old hardcoded-name default
/// ENOENT'd wherever the committed config carried a different lane value,
/// 2026-11-25 fix_pass gate and the 2026-12 CI target-0304c sweep). Same
/// config-read discipline as ap-cli's `tests/common/probe_bin.rs::target_root`.
pub fn target_root_from(raw: Option<&Path>, cwd: &Path, workspace_root: &Path) -> PathBuf {
    if let Some(p) = raw {
        return absolutise(p, cwd);
    }
    let cfg = workspace_root.join(".cargo").join("config.toml");
    if let Ok(text) = std::fs::read_to_string(&cfg) {
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("target-dir") {
                let rest = rest.trim_start();
                if let Some(v) = rest.strip_prefix('=') {
                    let v = v.trim().trim_matches('"').trim_matches('\'');
                    if !v.is_empty() {
                        return workspace_root.join(v);
                    }
                }
            }
        }
    }
    // Historical fallbacks, then the bare cargo default.
    for name in ["target-0304c", "target-r20"] {
        let p = workspace_root.join(name);
        if p.join("release").exists() || p.join("debug").exists() {
            return p;
        }
    }
    workspace_root.join("target")
}

/// `<crate dir>` -> `<workspace root>` (two levels up: `crates/<crate>`).
pub fn workspace_root_from_manifest(manifest_dir: &Path) -> PathBuf {
    manifest_dir
        .parent()
        .expect("helper_bin: crate dir has a parent")
        .parent()
        .expect("helper_bin: workspace root above the crate dir")
        .to_path_buf()
}

impl Inputs {
    /// Real environment. Used by every non-pin caller.
    pub fn from_env(h: &Helper) -> Inputs {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let workspace_root = workspace_root_from_manifest(Path::new(env!("CARGO_MANIFEST_DIR")));
        let exe = std::env::current_exe().ok();
        Inputs {
            cargo_bin: cargo_bin_for(h.name).map(PathBuf::from),
            target_dir: std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from),
            cwd,
            workspace_root,
            test_bin_mtime: exe
                .as_ref()
                .and_then(|p| std::fs::metadata(p).ok())
                .and_then(|m| m.modified().ok()),
            test_bin_profile: exe.as_deref().map(profile_of).unwrap_or(Profile::Debug),
            newest_input_mtime: newest_build_input_mtime_cached(),
            slack: std::env::var("AP_HELPER_MTIME_SLACK_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .map(Duration::from_secs)
                .unwrap_or(Duration::from_secs(DEFAULT_SLACK_SECS)),
        }
    }

    pub fn target_root(&self) -> PathBuf {
        target_root_from(self.target_dir.as_deref(), &self.cwd, &self.workspace_root)
    }
}

fn newest_build_input_mtime_cached() -> Option<SystemTime> {
    static MTIME: OnceLock<Option<SystemTime>> = OnceLock::new();
    *MTIME.get_or_init(|| {
        let root = workspace_root_from_manifest(Path::new(env!("CARGO_MANIFEST_DIR")));
        newest_build_input_mtime(&root)
    })
}

/// Newest mtime among the files whose change forces a helper rebuild:
/// `Cargo.toml`, `Cargo.lock`, and every `crates/*/src/**/*.rs`.
///
/// Deliberately EXCLUDES `tests/`: editing a test file rebuilds the test
/// target but not the helper bins, so counting it would manufacture stale
/// verdicts. Includes every crate's `src` because any of them can sit under a
/// helper's dependency graph.
pub fn newest_build_input_mtime(workspace_root: &Path) -> Option<SystemTime> {
    let mut newest: Option<SystemTime> = None;
    let mut consider = |p: &Path| {
        if let Ok(md) = std::fs::metadata(p) {
            if let Ok(t) = md.modified() {
                if newest.is_none_or(|n| t > n) {
                    newest = Some(t);
                }
            }
        }
    };
    consider(&workspace_root.join("Cargo.toml"));
    consider(&workspace_root.join("Cargo.lock"));
    let crates_dir = workspace_root.join("crates");
    let Ok(entries) = std::fs::read_dir(&crates_dir) else {
        return newest;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        consider(&dir.join("Cargo.toml"));
        walk_sources(&dir.join("src"), &mut consider);
    }
    newest
}

fn walk_sources(dir: &Path, consider: &mut impl FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => walk_sources(&p, consider),
            Ok(ft) if ft.is_file() => consider(&p),
            _ => {}
        }
    }
}

fn profile_of(path: &Path) -> Profile {
    if path
        .components()
        .any(|c| c.as_os_str() == std::ffi::OsStr::new("release"))
    {
        Profile::Release
    } else {
        Profile::Debug
    }
}

fn secs_since_epoch(t: SystemTime) -> String {
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => format!("{}s since epoch", d.as_secs()),
        Err(_) => "before 1970".to_string(),
    }
}

/// `Some(reason)` when the helper at `mtime` is stale.
///
/// Primary anchor: the newest BUILD INPUT. A helper older than the newest
/// `crates/*/src` file or manifest cannot have been built from the current
/// sources, which is exactly the gh #41 phantom (helper survived a merge the
/// gate then tested). This anchor never false-positives: editing a test file
/// relinks the test executable but leaves the helper legitimately untouched.
///
/// The test-binary mtime is the SECONDARY anchor and is only consulted when no
/// build-input tree is available (injected pins, exotic layouts). It cannot be
/// a primary signal in this workspace: cargo stages the test executables into
/// `target/debug/build/<crate>/<hash>/out/` and refreshes them on every build,
/// while an unchanged helper bin is not relinked — so "older than the test
/// binary" is normal for a perfectly current helper (measured: helper 11:45,
/// re-staged test binary 11:52 with no source change between them).
fn stale_reason(mtime: SystemTime, inputs: &Inputs, cand_profile: Profile) -> Option<String> {
    match inputs.newest_input_mtime {
        Some(newest) if mtime < newest => Some(format!(
            "older than the newest build input ({})",
            secs_since_epoch(newest)
        )),
        Some(_) => None,
        None => {
            if cand_profile == inputs.test_bin_profile {
                if let Some(test_bin) = inputs.test_bin_mtime {
                    if mtime + inputs.slack < test_bin {
                        return Some(format!(
                            "older than the test binary by more than {}s ({})",
                            inputs.slack.as_secs(),
                            secs_since_epoch(test_bin)
                        ));
                    }
                }
            }
            None
        }
    }
}

/// Resolve `h` against `order`. A candidate that exists but is stale is
/// recorded and SKIPPED — never returned — so a lower-priority FRESH
/// candidate still wins, and a stale one can never be spawned silently.
pub fn resolve(h: &Helper, order: &[Cand], inputs: &Inputs) -> Result<Resolved, String> {
    let root = inputs.target_root();
    let mut notes: Vec<String> = Vec::new();
    for cand in order {
        let (path, source) = match cand {
            Cand::CargoBin => match &inputs.cargo_bin {
                Some(p) => (p.clone(), Source::CargoBinExe),
                None => continue,
            },
            Cand::Profile(pr) => (root.join(pr.dir()).join(h.name), Source::TargetDir),
        };
        match std::fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                notes.push(format!("missing: {}", path.display()));
            }
            Err(e) => notes.push(format!("unreadable: {} ({e})", path.display())),
            Ok(md) => {
                let profile = profile_of(&path);
                // An unreadable mtime is not evidence of staleness: keep the
                // candidate (existence was asserted, which is the hard part).
                let verdict = match md.modified() {
                    Err(_) => None,
                    Ok(mtime) => stale_reason(mtime, inputs, profile),
                };
                match verdict {
                    Some(reason) => notes.push(format!("STALE: {} is {reason}", path.display())),
                    None => {
                        return Ok(Resolved {
                            path,
                            profile,
                            source,
                        })
                    }
                }
            }
        }
    }
    Err(setup_error(h, &root, &notes))
}

/// The SETUP error: no usable helper. Names what was looked for, why each
/// candidate failed, and the exact command that fixes it. Never says "hang",
/// "exceeded", or "failed" — a setup break must not read as a product defect.
pub fn setup_error(h: &Helper, target_root: &Path, notes: &[String]) -> String {
    let mut out = format!(
        "{SETUP} (test helper `{}`, cargo package {}): no usable helper binary.\n\
         NO {} was run — this is a BROKEN TEST SETUP, not a product regression and \
         not a hang.\n\
         Target root (absolute): {}\n",
        h.name,
        h.package,
        h.noun,
        target_root.display()
    );
    if notes.is_empty() {
        out.push_str("Looked for: nothing (no CARGO_BIN_EXE_* and no target-dir candidate)\n");
    } else {
        out.push_str("Looked for:\n");
        for n in notes {
            out.push_str(&format!("  - {n}\n"));
        }
    }
    out.push_str("Build it with:\n");
    for &(label, cmd) in h.build_cmds {
        out.push_str(&format!("    {cmd}    # {label}\n"));
    }
    out.push_str(
        "(a `cargo test --workspace` of the owning package builds the debug helper; \
         an absolute CARGO_TARGET_DIR is required — a relative one is gh #71 bug 3.)",
    );
    out
}

/// Resolve or die. This is what suites call.
pub fn resolve_or_panic(h: &Helper, order: &[Cand]) -> Resolved {
    let inputs = Inputs::from_env(h);
    match resolve(h, order, &inputs) {
        Ok(r) => r,
        Err(setup) => panic!("{setup}"),
    }
}

fn cached(h: &'static Helper, cell: &'static OnceLock<PathBuf>, order: &[Cand]) -> PathBuf {
    cell.get_or_init(|| resolve_or_panic(h, order).path).clone()
}

/// Helper descriptor by bin name, for the generic per-suite `bin_path(name)`
/// shims that predate this module.
pub fn helper_by_name(name: &str) -> Option<&'static Helper> {
    if name == PROBE.name {
        Some(&PROBE)
    } else if name == EVAL.name {
        Some(&EVAL)
    } else if name == ANTIPYTHONY.name {
        Some(&ANTIPYTHONY)
    } else {
        None
    }
}

/// Generic debug-profile resolution by bin name (`bin_path("antipythony")`).
/// Unknown names are a programming error in the suite, not an environment
/// problem, so they get a plain panic that says so.
pub fn resolve_named(name: &str) -> PathBuf {
    let Some(h) = helper_by_name(name) else {
        panic!("{SETUP}: suite asked for unknown helper binary `{name}`");
    };
    let order = [Cand::CargoBin, Cand::Profile(Profile::Debug)];
    resolve_or_panic(h, &order).path
}

/// `ap-run-probe`: cargo-fresh debug bin first, then release (the strict
/// ast-fence path), then debug. Order preserved from #50: release outranks the
/// debug ladder so the fence keeps its strict deadline whenever a release
/// probe is actually present and fresh.
pub fn probe() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    cached(
        &PROBE,
        &BIN,
        &[
            Cand::CargoBin,
            Cand::Profile(Profile::Release),
            Cand::Profile(Profile::Debug),
        ],
    )
}

/// `ap-run-eval`, debug (what every differential suite diffed against).
pub fn eval() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    cached(
        &EVAL,
        &BIN,
        &[Cand::CargoBin, Cand::Profile(Profile::Debug)],
    )
}

/// `antipythony`, debug.
pub fn antipythony() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    cached(
        &ANTIPYTHONY,
        &BIN,
        &[Cand::CargoBin, Cand::Profile(Profile::Debug)],
    )
}

/// `antipythony`, release (tier-stats gates need an optimised build).
pub fn antipythony_release() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    cached(
        &ANTIPYTHONY,
        &BIN,
        &[Cand::Profile(Profile::Release), Cand::CargoBin],
    )
}

/// Explicitly-pointed helper (env overrides such as `AP_FUZZ_EVAL_BIN`,
/// `APX_RELEASE_BIN`): still asserts existence AND freshness, because an
/// override that points at a stale binary is the same phantom-regression
/// class. `origin` names the env var in the diagnostic.
pub fn require_explicit(h: &Helper, path: &Path, origin: &str) -> PathBuf {
    let inputs = Inputs::from_env(h);
    let path = absolutise(path, &inputs.cwd);
    match std::fs::metadata(&path) {
        Err(e) => panic!(
            "{SETUP} ({origin}={}): {e}.\nNO {} was run — BROKEN TEST SETUP, not a product \
             regression.\nBuild it with:\n    {}",
            path.display(),
            h.noun,
            h.build_cmds[0].1
        ),
        Ok(md) => {
            if let Ok(mtime) = md.modified() {
                if let Some(reason) = stale_reason(mtime, &inputs, profile_of(&path)) {
                    panic!(
                        "{SETUP} ({origin}={}): {reason}.\nNO {} was run — BROKEN TEST SETUP, not a \
                         product regression.\nRebuild it with:\n    {}",
                        path.display(),
                        h.noun,
                        h.build_cmds[0].1
                    );
                }
            }
            path
        }
    }
}

// ---------------------------------------------------------------------------
// Pins (gh #71). Pure: no probe is ever spawned, no real target dir touched.
// Run alone with `cargo test -p ap-run --test helper_resolver_pin`.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "apx_helper_bin_pin_{tag}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir scratch");
        dir
    }

    /// Write `path` as a stub helper and force its mtime.
    fn stub(path: &Path, mtime: SystemTime) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("mkdir stub parent");
        }
        std::fs::write(path, b"").expect("write stub");
        let f = std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open stub");
        f.set_times(std::fs::FileTimes::new().set_modified(mtime))
            .expect("set stub mtime");
    }

    fn inputs(root: &Path) -> Inputs {
        // cwd is deliberately the scratch dir: a relative CARGO_TARGET_DIR in
        // the pin is resolved against a cwd that is NOT the process's.
        Inputs {
            cargo_bin: None,
            target_dir: Some(root.to_path_buf()),
            cwd: root.to_path_buf(),
            workspace_root: root.to_path_buf(),
            test_bin_mtime: None,
            test_bin_profile: Profile::Debug,
            newest_input_mtime: None,
            slack: Duration::from_secs(DEFAULT_SLACK_SECS),
        }
    }

    /// Pin 1 (bug 3): a RELATIVE `CARGO_TARGET_DIR` resolves to an ABSOLUTE
    /// helper path, against the test process's cwd — never the child's.
    /// RED on the per-suite copies: they returned `rel/debug/ap-run-eval`,
    /// which then ENOENT'd once the helper ran with `current_dir(child)`.
    #[test]
    fn pin_relative_target_dir_resolves_absolute() {
        let root = scratch("relative");
        let cwd = root.join("cwd");
        std::fs::create_dir_all(&cwd).expect("mkdir cwd");
        stub(&cwd.join("reltarget/debug/ap-run-eval"), SystemTime::now());

        let ins = Inputs {
            target_dir: Some(PathBuf::from("reltarget")),
            cwd: cwd.clone(),
            ..inputs(&cwd)
        };
        let got = resolve(&EVAL, &[Cand::Profile(Profile::Debug)], &ins).expect("stub is fresh");
        assert!(
            got.path.is_absolute(),
            "helper path must be absolute, got {}",
            got.path.display()
        );
        assert_eq!(got.path, cwd.join("reltarget/debug/ap-run-eval"));
        // And it is spawnable from anywhere, which a relative path never was.
        assert!(got.path.exists(), "{} must exist", got.path.display());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pin 2 (bug class 3 / missing helper): the SETUP message names the
    /// exact build command and says no helper ran.
    #[test]
    fn pin_missing_helper_is_setup_error_naming_build_command() {
        let root = scratch("missing");
        let ins = inputs(&root);
        let err = resolve(&EVAL, &[Cand::Profile(Profile::Debug)], &ins)
            .expect_err("absent helper must be an error");
        assert!(err.contains(SETUP), "not a setup error: {err}");
        assert!(
            err.contains("cargo build -p ap-cli --bin ap-run-eval"),
            "setup error must name the exact build command: {err}"
        );
        assert!(
            err.contains("NO ap-run-eval helper was run"),
            "setup error must state that no helper ran: {err}"
        );
        assert!(
            err.contains("not a hang"),
            "setup error must say the setup broke rather than read as a hang: {err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pin 3 (bug 2, gh #41): a helper older than the test binary is stale and
    /// produces the STALE-specific message, not a run and not a silent pick.
    #[test]
    fn pin_stale_helper_reports_stale_setup_error() {
        let root = scratch("stale");
        let now = SystemTime::now();
        stub(
            &root.join("debug/ap-run-eval"),
            now - Duration::from_secs(6 * 3600),
        );
        let ins = Inputs {
            test_bin_mtime: Some(now),
            ..inputs(&root)
        };
        let err = resolve(&EVAL, &[Cand::Profile(Profile::Debug)], &ins)
            .expect_err("stale helper must be an error");
        assert!(err.contains("STALE"), "not the stale verdict: {err}");
        assert!(
            err.contains("older than the test binary"),
            "stale message must say what it is older than: {err}"
        );
        assert!(
            err.contains("cargo build -p ap-cli --bin ap-run-eval"),
            "stale message must name the build command: {err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pin 4: the happy path returns the fresh helper, untouched.
    #[test]
    fn pin_happy_path_returns_fresh_helper() {
        let root = scratch("happy");
        let now = SystemTime::now();
        stub(&root.join("debug/ap-run-eval"), now);
        let ins = Inputs {
            test_bin_mtime: Some(now),
            newest_input_mtime: Some(now - Duration::from_secs(3600)),
            ..inputs(&root)
        };
        let got = resolve(&EVAL, &[Cand::Profile(Profile::Debug)], &ins).expect("fresh helper");
        assert_eq!(got.path, root.join("debug/ap-run-eval"));
        assert_eq!(got.profile, Profile::Debug);
        assert_eq!(got.source, Source::TargetDir);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pin 5 (the gh #41 anchor): a helper OLDER than the newest build input
    /// is stale even when no test binary is involved — this is what catches
    /// "gate rebuilt only antipythony, helper survived the merge".
    #[test]
    fn pin_helper_older_than_newest_build_input_is_stale() {
        let root = scratch("input");
        let now = SystemTime::now();
        stub(
            &root.join("debug/ap-run-eval"),
            now - Duration::from_secs(30 * 60),
        );
        let ins = Inputs {
            newest_input_mtime: Some(now),
            ..inputs(&root)
        };
        let err = resolve(&EVAL, &[Cand::Profile(Profile::Debug)], &ins)
            .expect_err("helper older than the sources must be an error");
        assert!(
            err.contains("older than the newest build input"),
            "must name the source anchor: {err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pin 6 (acceptance a): `CARGO_BIN_EXE_*` outranks the target-dir ladder,
    /// and a stale CARGO_BIN_EXE is skipped rather than silently used.
    #[test]
    fn pin_cargo_bin_exe_preferred_and_stale_cargo_bin_rejected() {
        let root = scratch("cargoenv");
        let now = SystemTime::now();
        stub(&root.join("debug/ap-run-eval"), now);
        let cargo_bin = root.join("elsewhere/debug/ap-run-eval");
        stub(&cargo_bin, now);

        let ins = Inputs {
            cargo_bin: Some(cargo_bin.clone()),
            test_bin_mtime: Some(now),
            ..inputs(&root)
        };
        let got = resolve(
            &EVAL,
            &[Cand::CargoBin, Cand::Profile(Profile::Debug)],
            &ins,
        )
        .expect("cargo bin is fresh");
        assert_eq!(got.path, cargo_bin);
        assert_eq!(got.source, Source::CargoBinExe);

        // Stale CARGO_BIN_EXE -> falls through to the fresh target-dir copy,
        // and the stale candidate is named in no verdict because one passed.
        stub(&cargo_bin, now - Duration::from_secs(6 * 3600));
        let got = resolve(
            &EVAL,
            &[Cand::CargoBin, Cand::Profile(Profile::Debug)],
            &ins,
        )
        .expect("fresh ladder candidate wins");
        assert_eq!(got.path, root.join("debug/ap-run-eval"));
        assert_eq!(got.source, Source::TargetDir);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pin 8: the false-positive control. A helper that is older than a
    /// freshly re-staged test executable but NEWER than every build input is
    /// FRESH — editing a test file relinks the test binary and must not
    /// condemn a helper that still matches the sources (measured live: helper
    /// 11:45, test binary 11:52, no source change, helper perfectly current).
    #[test]
    fn pin_helper_older_than_restaged_test_binary_is_still_fresh() {
        let root = scratch("restaged");
        let now = SystemTime::now();
        stub(
            &root.join("debug/ap-run-probe"),
            now - Duration::from_secs(1500),
        );
        let ins = Inputs {
            test_bin_mtime: Some(now),
            newest_input_mtime: Some(now - Duration::from_secs(3 * 3600)),
            ..inputs(&root)
        };
        let got = resolve(&PROBE, &[Cand::Profile(Profile::Debug)], &ins)
            .expect("a helper newer than every build input is current");
        assert_eq!(got.path, root.join("debug/ap-run-probe"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Pin 7: the real workspace scan sees build inputs on this tree — a
    /// silent `None` anchor would disable pin 5 in production.
    #[test]
    fn pin_newest_build_input_mtime_covers_workspace_sources() {
        let root = workspace_root_from_manifest(Path::new(env!("CARGO_MANIFEST_DIR")));
        let newest = newest_build_input_mtime(&root)
            .unwrap_or_else(|| panic!("no build inputs under {}", root.display()));
        let src_file = root.join("crates/ap-run/src/lib.rs");
        assert!(
            src_file.exists(),
            "workspace layout moved: {}",
            src_file.display()
        );
        let src_mtime = std::fs::metadata(&src_file)
            .and_then(|m| m.modified())
            .expect("src mtime");
        assert!(
            newest >= src_mtime,
            "the anchor must cover crate sources ({} < {})",
            secs_since_epoch(newest),
            secs_since_epoch(src_mtime)
        );
    }
}
