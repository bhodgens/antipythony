//! `xtask unsafe-baseline` — self-healing regen for docs/unsafe-baseline.txt
//! (gh #642: queue-PR ratchet flapping vs main's daily T5 unsafe-face landings).
//!
//! `cargo run -p xtask -- unsafe-baseline --check`          CI gate: exit 1 on drift
//! `cargo run -p xtask -- unsafe-baseline --fix`            regenerate the baseline at HEAD
//! `cargo run -p xtask -- unsafe-baseline --check-with-fix` regenerate on drift, then verify
//!
//! The inventory itself is NOT reimplemented here: generation shells out to
//! scripts/unsafe_report.sh (the single source of truth the CI drift gate and
//! the issue #15/#18 docs both reference), captures its stdout, and compares
//! the TABLE (header `#` lines dropped — they carry the generating sha and
//! would always drift) against the committed docs/unsafe-baseline.txt.
//!
//! Self-heal path (least-privileged design): ci.yml's fast-lints
//! unsafe-ratchet step runs `--check` and, on drift, prints the exact
//! remediation — a maintainer dispatches the `unsafe-baseline-regen`
//! workflow (workflow_dispatch, contents:write via GITHUB_TOKEN) with the
//! PR number; the workflow checks out the PR head, runs
//! `unsafe-baseline --check-with-fix`, re-verifies `--check` green in-job,
//! commits the regenerated baseline plus an empty guard commit, and pushes
//! to the PR branch. No pull_request_target, no secrets beyond the default
//! token.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const BASELINE: &str = "docs/unsafe-baseline.txt";
const REPORT_SCRIPT: &str = "scripts/unsafe_report.sh";

/// Run scripts/unsafe_report.sh at the workspace root and return its stdout
/// (the full report including the `#` header lines).
fn generate_report(root: &Path) -> String {
    let out = Command::new("bash")
        .arg(root.join(REPORT_SCRIPT))
        .current_dir(root)
        .output()
        .unwrap_or_else(|e| {
            eprintln!("unsafe-baseline: failed to run {REPORT_SCRIPT}: {e}");
            exit(2);
        });
    if !out.status.success() {
        eprintln!(
            "unsafe-baseline: {} exited {}",
            REPORT_SCRIPT,
            out.status.code().unwrap_or(-1)
        );
        eprintln!("{}", String::from_utf8_lossy(&out.stderr));
        exit(2);
    }
    String::from_utf8(out.stdout).unwrap_or_else(|e| {
        eprintln!("unsafe-baseline: report output is not UTF-8: {e}");
        exit(2);
    })
}

/// The comparable inventory: report lines with the `#` header stripped (the
/// header embeds the generating commit sha, which differs between the
/// committed file and any regeneration by design).
fn table(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

fn print_diff(root: &Path, committed: &str, fresh: &str) {
    // Display-only; `diff -u` is present on macOS and every GH runner.
    let base = root.join(".unsafe-baseline.committed.tmp");
    let now = root.join(".unsafe-baseline.fresh.tmp");
    if fs::write(&base, committed).is_ok() && fs::write(&now, fresh).is_ok() {
        let _ = Command::new("diff")
            .args([
                "-u",
                base.to_str().unwrap_or(""),
                now.to_str().unwrap_or(""),
            ])
            .status();
    }
    let _ = fs::remove_file(&base);
    let _ = fs::remove_file(&now);
}

pub(crate) fn run(args: &[String], root: &PathBuf) {
    let check = args.iter().any(|a| a == "--check");
    let fix = args.iter().any(|a| a == "--fix" || a == "--check-with-fix");
    if !check && !fix {
        eprintln!(
            "usage: cargo run -p xtask -- unsafe-baseline [--check] [--fix] [--check-with-fix]\n\
             --check           CI gate: exit 1 when docs/unsafe-baseline.txt drifts from HEAD\n\
             --fix             regenerate docs/unsafe-baseline.txt at HEAD\n\
             --check-with-fix  regenerate on drift, then re-verify (self-heal path)"
        );
        exit(2);
    }

    let baseline_path = root.join(BASELINE);
    let committed = fs::read_to_string(&baseline_path).unwrap_or_else(|e| {
        eprintln!(
            "unsafe-baseline: cannot read {}: {e}",
            baseline_path.display()
        );
        exit(2);
    });

    let fresh = generate_report(root);
    let drifted = table(&committed) != table(&fresh);

    if fix && drifted {
        fs::write(&baseline_path, &fresh).unwrap_or_else(|e| {
            eprintln!(
                "unsafe-baseline: failed to write {}: {e}",
                baseline_path.display()
            );
            exit(2);
        });
        println!(
            "unsafe-baseline: DRIFT — regenerated {} at HEAD (commit the result)",
            BASELINE
        );
    } else if fix {
        println!(
            "unsafe-baseline: no drift — {} already matches HEAD",
            BASELINE
        );
    }

    if check {
        // Re-generate after a fix so the verification reads the post-fix state.
        let verify = if fix {
            generate_report(root)
        } else {
            fresh.clone()
        };
        if table(&committed) != table(&verify) {
            println!(
                "unsafe-baseline: --check FAIL — {} drifts from HEAD:",
                BASELINE
            );
            print_diff(root, &committed, &verify);
            println!("self-heal: regenerate with");
            println!("  cargo run -p xtask -- unsafe-baseline --fix");
            println!(
                "and commit {} — or dispatch the `unsafe-baseline-regen`",
                BASELINE
            );
            println!("workflow (Actions tab) with this PR's number to do it in-job.");
            exit(1);
        }
        println!("unsafe-baseline: --check OK ({} matches HEAD)", BASELINE);
    }
}
