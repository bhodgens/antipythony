#![forbid(unsafe_code)] // issue #15 ratchet: measured zero-unsafe crate
#![warn(missing_docs)] // robustness-ci 05.03: public surface is fully documented
//! Differential conformance runner (spawns CPython).
//!
//! Runs each corpus script under a reference interpreter (`python3.14`, falling
//! back to `python3`) and under the implementation under test, then compares
//! stdout bytes, stderr bytes, and exit code.

/// Outcome kind for a single corpus case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseOutcome {
    /// Expected and actual output matched byte-for-byte.
    Pass,
    /// Outputs differed.
    Fail,
    /// A process exceeded its timeout.
    Timeout,
    /// The harness could not run one or both sides (spawn error, missing
    /// interpreter).
    Error,
}

impl CaseOutcome {
    /// Stable lowercase tag used in JSON output.
    pub fn tag(self) -> &'static str {
        match self {
            CaseOutcome::Pass => "pass",
            CaseOutcome::Fail => "fail",
            CaseOutcome::Timeout => "timeout",
            CaseOutcome::Error => "error",
        }
    }
}

/// Captured result of running one interpreter on one script.
#[derive(Debug, Clone)]
pub struct RunResult {
    /// Raw stdout bytes.
    pub stdout: Vec<u8>,
    /// Raw stderr bytes.
    pub stderr: Vec<u8>,
    /// Process exit code, or `None` if killed by a signal.
    pub exit_code: Option<i32>,
}

/// One executed comparison: reference vs implementation.
#[derive(Debug, Clone)]
pub struct CaseResult {
    /// Path of the corpus script.
    pub case: String,
    /// Final outcome.
    pub outcome: CaseOutcome,
    /// Interpreter actually used for the reference side (e.g. `python3`).
    pub reference_interpreter: String,
    /// Reference-side result, if it ran.
    pub expected: Option<RunResult>,
    /// Implementation-side result, if it ran.
    pub actual: Option<RunResult>,
    /// Human-readable diff summary for failures.
    pub diff_summary: Option<String>,
}

impl CaseResult {
    /// True when the case passed.
    pub fn passed(&self) -> bool {
        self.outcome == CaseOutcome::Pass
    }
}

/// Expand a corpus glob into a sorted, deduplicated list of `.py` file paths.
pub fn expand_corpus(pattern: &str) -> std::io::Result<Vec<String>> {
    let mut files: Vec<String> = glob::glob(pattern)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?
        .filter_map(|entry| entry.ok())
        .map(|path| {
            // s016: BOTH interpreter sides must see the same script path
            // SHAPE — warnings/tracebacks embed `__file__` verbatim, and
            // CPython resolves the path it was handed while ap-run kept the
            // raw relative form, so byte-compare diverged on the first
            // stderr byte (`/Users/...` vs `tests/...`) for every case whose
            // output mentions the file. Canonicalizing here is a no-op when
            // the glob is already absolute.
            path.canonicalize()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| path.to_string_lossy().into_owned())
        })
        .filter(|p| p.ends_with(".py"))
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// Locate the reference interpreter: `AP_CONFORM_REFERENCE_PYTHON` first,
/// then `python3.14`, then `python3`.
///
/// A candidate is accepted ONLY if its `--version` output reports Python
/// 3.14.x. Without the version check, a host lacking `python3.14` would
/// silently use any `python3` (3.9, 3.12, ...) as the "CPython 3.14
/// reference", making every differential verdict meaningless while still
/// printing green. The env override (step 0) is version-checked the same way.
pub fn find_reference_interpreter() -> Option<String> {
    if let Some(env) = std::env::var("AP_CONFORM_REFERENCE_PYTHON")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        if is_python_314(&env) {
            return Some(env);
        }
    }
    for candidate in ["python3.14", "python3"] {
        if is_python_314(candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

/// True when `program --version` succeeds and reports Python 3.14.
/// Pre-3.8 interpreters print `--version` to stderr, so check both streams.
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

/// Run `program args[script]` capturing stdout/stderr/exit code, with timeout.
///
/// S-06-15 (harness contract): BOTH sides launch with a scrubbed environment
/// - only PATH/HOME pass through, plus the pinned locale LANG=C. LC_* is
/// excluded on purpose: CPython's UTF-8-mode auto-detection rewrites
/// LC_CTYPE in its own environment block, so a Python parent leaks it to
/// children and silently changes their locale. Without the scrub, the
/// reference and the implementation can run under different effective
/// locales, and the byte-exact verdict depends on the developer's shell.
///
/// G13/G16 (gh #119 / gh #122): every leg goes through the same bounded
/// spawn/drain machinery (`spawn_bounded`): deadline-bounded pipe joins and
/// process-group termination, so neither a hanging builder nor a
/// descendant holding the pipe write-end can wedge the harness past
/// `timeout`.
pub fn run_with_timeout(
    program: &str,
    args: &[String],
    script: &str,
    timeout: std::time::Duration,
) -> std::io::Result<RunResult> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .arg(script)
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", std::env::var("HOME").unwrap_or_default())
        .env("LANG", "C");
    spawn_bounded(&mut cmd, timeout)
}

/// Bounded pipe-drain grace after the direct child is gone (or killed):
/// the pipes only stay open while a DESCENDANT holds the write end, which
/// is exactly the G16 hang. 30s is generous for a well-behaved case and
/// turns "join forever" into a decidable Timeout outcome.
const DRAIN_GRACE: std::time::Duration = std::time::Duration::from_secs(30);

/// Run an already-configured command with the full timeout contract:
/// deadline-bounded wait, concurrent (deadline-bounded) pipe drains, and
/// process-group kill on timeout so descendant holders die with the child.
///
/// This is the seam the `--impl-binary` / `--impl-wasm` BUILD steps use too
/// (G13, gh #119): a hanging compiler/launcher must yield a Timeout verdict
/// for the case instead of blocking `Command::output()` forever.
///
/// `exit_code: None` signals timeout/kill (same contract as before). On the
/// timeout path the captured bytes are discarded (a partial capture is
/// never comparable).
pub fn spawn_bounded(
    cmd: &mut std::process::Command,
    timeout: std::time::Duration,
) -> std::io::Result<RunResult> {
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::mpsc;

    // G16: put the child in its OWN process group so the timeout kill can
    // reach descendants that inherited the stdout/stderr pipe handles (a
    // forked child holding the write end keeps the drain threads past EOF
    // forever once the direct parent dies). `process_group` is safe std on
    // unix; on Windows the direct-children-only kill is the documented
    // fallback (TerminateProcess does not sweep a tree here).
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        cmd.process_group(0);
    }

    let mut child = cmd
        // stdin policy is the CALLER's (run_with_timeout inherits, matching
        // the historical reference/impl legs; the build seams null it in
        // main.rs so a builder can never block reading a terminal).
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // Pipe-draining threads so the child never blocks on a full pipe. They
    // report through channels so the joins can BOUND (G16): a thread still
    // blocked at the deadline yields `None` instead of hanging the harness.
    let mut stdout_handle = child.stdout.take().expect("stdout piped");
    let mut stderr_handle = child.stderr.take().expect("stderr piped");
    let (otx, orx) = mpsc::channel();
    let (etx, erx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_handle.read_to_end(&mut buf);
        let _ = otx.send(buf);
    });
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_handle.read_to_end(&mut buf);
        let _ = etx.send(buf);
    });

    let recv_bounded =
        |rx: mpsc::Receiver<Vec<u8>>, deadline: std::time::Instant| -> Option<Vec<u8>> {
            let now = std::time::Instant::now();
            let budget = deadline.saturating_duration_since(now).min(DRAIN_GRACE);
            rx.recv_timeout(budget).ok()
        };

    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait()? {
            Some(status) => {
                // Direct child exited — but a live descendant may still
                // hold the pipes open (G16: the OLD unbounded join here
                // hung forever). Bounded drain, then a hard timeout
                // verdict if the writers refuse to die.
                let drain_deadline = std::time::Instant::now() + DRAIN_GRACE;
                let stdout = recv_bounded(orx, drain_deadline);
                let stderr = recv_bounded(erx, drain_deadline);
                match (stdout, stderr) {
                    (Some(o), Some(e)) => {
                        return Ok(RunResult {
                            stdout: o,
                            stderr: e,
                            exit_code: status.code(),
                        })
                    }
                    _ => {
                        // Pipes never reached EOF: descendant(s) outlived
                        // the direct child. Kill the group so the next
                        // case starts clean, and report the timeout shape.
                        kill_process_group(child.id());
                        let _ = child.wait();
                        return Ok(RunResult {
                            stdout: Vec::new(),
                            stderr: Vec::new(),
                            exit_code: None,
                        });
                    }
                }
            }
            None => {
                if std::time::Instant::now() >= deadline {
                    // Kill the whole group, not just the direct child:
                    // descendants holding the pipe handles are what made
                    // the old kill+join sequence hang (G16).
                    let _ = child.kill();
                    kill_process_group(child.id());
                    let _ = child.wait();
                    // Give the drains a BOUNDED window to hit EOF after
                    // the group kill; past it the threads are abandoned
                    // (their pipes die with the OS handles) instead of
                    // joining forever.
                    let drain_deadline = std::time::Instant::now() + DRAIN_GRACE;
                    let _ = recv_bounded(orx, drain_deadline);
                    let _ = recv_bounded(erx, drain_deadline);
                    return Ok(RunResult {
                        stdout: Vec::new(),
                        stderr: Vec::new(),
                        exit_code: None,
                    });
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
}

/// SIGKILL the child's process group (G16). Safe-std implementation: spawn
/// the `kill` utility with the negative PID (group target). `#![forbid(
/// unsafe_code)]` on this crate rules out libc::killpg; if the external
/// `kill` is unavailable the documented fallback is direct-children-only,
/// which the bounded drain above still converts into a decidable Timeout
/// verdict instead of a hang.
#[cfg(unix)]
fn kill_process_group(pid: u32) {
    let _ = std::process::Command::new("kill")
        .arg("-9")
        .arg(format!("-{pid}"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// Windows fallback (documented, per G16's allowance): unix process groups
/// do not exist here, so only the direct child is signalled (via
/// `Child::kill` at the timeout site). The bounded drain still converts a
/// descendant-held pipe into a decidable Timeout verdict instead of a hang.
#[cfg(not(unix))]
fn kill_process_group(_pid: u32) {}

/// Compare two runs and produce a [`CaseResult`].
pub fn compare_case(
    case: &str,
    expected: Option<RunResult>,
    actual: Option<RunResult>,
    expected_missing: bool,
    actual_missing: bool,
    reference_interpreter: &str,
) -> CaseResult {
    if expected_missing || actual_missing {
        return CaseResult {
            case: case.to_string(),
            outcome: CaseOutcome::Error,
            reference_interpreter: reference_interpreter.to_string(),
            expected,
            actual,
            diff_summary: Some(format!(
                "could not run: expected-side {} , actual-side {}",
                if expected_missing {
                    "unavailable"
                } else {
                    "ran"
                },
                if actual_missing { "unavailable" } else { "ran" }
            )),
        };
    }

    let (exp, act) = match (expected, actual) {
        (Some(e), Some(a)) => (e, a),
        _ => {
            return CaseResult {
                case: case.to_string(),
                outcome: CaseOutcome::Error,
                reference_interpreter: reference_interpreter.to_string(),
                expected: None,
                actual: None,
                diff_summary: Some("internal: missing run results".to_string()),
            };
        }
    };

    // J4: a signal-kill (rc None on BOTH legs) used to compare equal and
    // report Pass — two crashed/timed-out runs looked identical. A run that
    // did not exit with a real code is never a pass, on either leg.
    if exp.exit_code.is_none() || act.exit_code.is_none() {
        let summary = format!(
            "signal-kill/timeout: expected rc={:?}, actual rc={:?} \
             (a run without an exit code is never a Pass)",
            exp.exit_code, act.exit_code
        );
        return CaseResult {
            case: case.to_string(),
            outcome: CaseOutcome::Error,
            reference_interpreter: reference_interpreter.to_string(),
            expected: Some(exp),
            actual: Some(act),
            diff_summary: Some(summary),
        };
    }

    if exp.stdout == act.stdout && exp.stderr == act.stderr && exp.exit_code == act.exit_code {
        return CaseResult {
            case: case.to_string(),
            outcome: CaseOutcome::Pass,
            reference_interpreter: reference_interpreter.to_string(),
            expected: Some(exp),
            actual: Some(act),
            diff_summary: None,
        };
    }

    let mut parts = Vec::new();
    if exp.exit_code != act.exit_code {
        parts.push(format!(
            "exit code: expected {:?} != actual {:?}",
            exp.exit_code, act.exit_code
        ));
    }
    if exp.stdout != act.stdout {
        parts.push(diff_bytes("stdout", &exp.stdout, &act.stdout));
    }
    if exp.stderr != act.stderr {
        parts.push(diff_bytes("stderr", &exp.stderr, &act.stderr));
    }
    CaseResult {
        case: case.to_string(),
        outcome: CaseOutcome::Fail,
        reference_interpreter: reference_interpreter.to_string(),
        expected: Some(exp),
        actual: Some(act),
        diff_summary: Some(parts.join("; ")),
    }
}

fn diff_bytes(stream: &str, expected: &[u8], actual: &[u8]) -> String {
    let offset = expected
        .iter()
        .zip(actual.iter())
        .position(|(e, a)| e != a)
        .unwrap_or_else(|| expected.len().min(actual.len()));
    format!(
        "{}: first differing byte at offset {} (expected len {}, actual len {})",
        stream,
        offset,
        expected.len(),
        actual.len()
    )
}

/// Run the full corpus against an implementation command.
pub fn run_corpus(
    files: &[String],
    impl_command: &[String],
    timeout: std::time::Duration,
) -> Result<Vec<CaseResult>, String> {
    if impl_command.is_empty() {
        return Err("empty impl command".to_string());
    }
    let reference = find_reference_interpreter().ok_or_else(|| {
        "no reference interpreter found (need python3.14 or python3 on PATH)".to_string()
    })?;

    let mut results = Vec::new();
    for file in files {
        let expected = run_with_timeout(&reference, &[], file, timeout);
        let actual = run_with_timeout(&impl_command[0], &impl_command[1..], file, timeout);

        let (expected_res, expected_missing) = match expected {
            Ok(r) if r.exit_code.is_none() => (Some(r), false),
            Ok(r) => (Some(r), false),
            Err(_) => (None, true),
        };
        let (actual_res, actual_missing) = match actual {
            Ok(r) => (Some(r), false),
            Err(_) => (None, true),
        };

        // Timeout is signalled by exit_code == None.
        let outcome_is_timeout =
            |r: &Option<RunResult>| matches!(r, Some(r) if r.exit_code.is_none());

        let result = if outcome_is_timeout(&expected_res) || outcome_is_timeout(&actual_res) {
            CaseResult {
                case: file.clone(),
                outcome: CaseOutcome::Timeout,
                reference_interpreter: reference.clone(),
                expected: expected_res,
                actual: actual_res,
                diff_summary: Some("process exceeded timeout and was killed".to_string()),
            }
        } else {
            compare_case(
                file,
                expected_res,
                actual_res,
                expected_missing,
                actual_missing,
                &reference,
            )
        };
        results.push(result);
    }
    Ok(results)
}
