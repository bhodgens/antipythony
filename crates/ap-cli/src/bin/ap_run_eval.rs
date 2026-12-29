#![forbid(unsafe_code)]
// issue #18 wave 3 ratchet: measured zero-unsafe target (scripts/unsafe_report.sh + clippy undocumented_unsafe_blocks = 0)
//! `ap-run-eval` — the T-05/T-06 testability bin: parse -> lower ->
//! execute a single .py file; stdout/stderr/exit mirror CPython (C-24).
//!
//! Accepts the documented gate seam `--tier <mode>` (C-31 / 02.03 gate,
//! T-06/T-07/T-08: `ap-conform run … --impl "<bin> --tier 0"`). Modes:
//! `0` (tree-walker only) and `adaptive` (leaf 02.05a — function bodies
//! route through the JIT baseline when the lowering supports them,
//! tree-walker fallback otherwise; byte-identical per the transparency
//! differential). `--tier jit` is accepted as an adaptive alias. Any
//! other mode is rejected loudly rather than silently running tier-0.
//!
//! robustness-ci 05.01: arg parsing moved to clap. The stdout/stderr/exit
//! bytes this bin emits for VALID invocations (and for the semantic errors
//! below) are the pinned test seam and are unchanged; only unrecognized-arg
//! / usage errors now render in clap's format (no suite pins those bytes —
//! verified by grep over tests/ before migration).

use clap::Parser;
use std::io::Write;

/// Parse -> lower -> execute a single .py file (T-05/T-06 testability seam).
#[derive(Parser)]
#[command(name = "ap-run-eval", version)]
struct Args {
    /// Execution tier mode: `0` (tree-walker), `bytecode`, or `adaptive`
    /// (02.05a JIT seam). `jit` is an accepted alias for `adaptive`.
    #[arg(long, value_name = "MODE")]
    tier: Option<String>,

    /// Explicit per-function tier overrides for the fp-rollout 03 seam.
    /// Comma-separated `tier:name` entries, e.g.
    /// `bytecode:outer,adaptive:mid,bytecode:inner`. Must be paired with
    /// `--tier bytecode` to exercise the mixed chain; default OFF.
    #[arg(long, value_name = "SPEC")]
    tier_seam: Option<String>,

    /// Python source file to execute.
    file: String,

    /// Read the program from STDIN instead of opening `file`. The `file`
    /// positional is still required and is used ONLY as the script-path
    /// label (traceback display). Additive test seam (CI flake band
    /// 2026-12-28, run 52387677916): differential suites pipe the source
    /// in-band so no temp file exists on disk for the child to race
    /// against — the `/tmp/ap_uneq_*.py` "cannot read ... No such file"
    /// flake class is eliminated at the root, not retried around.
    /// Existing invocations (no flag) are byte-identical.
    #[arg(long)]
    stdin_source: bool,
}

fn main() {
    // 2026-11-06 OOM mitigation: in-process RSS self-guard (see
    // ap_run::rss_guard). AP_MAX_RSS_GB overrides; default = 25% of RAM.
    ap_run::rss_guard::start();
    let Args {
        tier,
        tier_seam,
        file: path,
        stdin_source,
    } = Args::parse();

    if let Some(mode) = &tier {
        if mode != "0" && mode != "adaptive" && mode != "jit" && mode != "bytecode" {
            eprintln!(
                "ap-run-eval: --tier {mode} is not implemented; this bin runs tier-0, adaptive, \
                 or the flat-bytecode tier (pass --tier 0, --tier adaptive, --tier bytecode, \
                 or omit --tier)"
            );
            std::process::exit(2);
        }
    }

    // --stdin-source: the program comes from STDIN in-band; `file` names the
    // script path only (traceback label). Reads exactly to EOF — the writer
    // must close stdin (Command::Stdio::piped + drop of the write handle,
    // which std's wait_with_output does after the child drains it).
    let source = if stdin_source {
        use std::io::Read as _;
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .unwrap_or_else(|e| {
                eprintln!("ap-run-eval: cannot read stdin: {e}");
                std::process::exit(2);
            });
        buf
    } else {
        match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("ap-run-eval: cannot read {path}: {e}");
                std::process::exit(2);
            }
        }
    };
    let script_path = path.clone();

    // 02.05a: forward the tier into run_module's init seam. The set() lives
    // in the spawned closure below (the interpreter thread) — see the
    // 02.05a-residual FIX note there for why a main-thread set() is a
    // silent no-op (tier_flag is thread_local).

    // The tier-0 interpreter consumes ~50KB of native stack per Python frame,
    // so the default 8MB main-thread stack overflows (SIGABRT) at ~150 frames
    // - BEFORE the recursion_limit guard (1000, frame.rs enter_call) can
    // raise RecursionError. CPython raises RecursionError at depth 1000, so
    // the process must survive that deep: run the module on a dedicated
    // thread with a stack sized for the guard limit (1000 x ~50KB ~ 50MB,
    // rounded up to 256MB). Root fix (smaller interpreter frames) lives in
    // the executor; this keeps the conformance gate honest meanwhile.
    let exit_code = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            // The tier seam init happens HERE (interpreter thread): see the
            // thread_local note above — a set() on the main thread never
            // reaches run_module's take().
            match tier.as_deref() {
                Some("0") => ap_run::tier_flag::set("0"),
                Some("adaptive") | Some("jit") => ap_run::tier_flag::set("adaptive"),
                Some("bytecode") => ap_run::tier_flag::set("bytecode"),
                _ => {}
            }
            // fp-rollout 03: the explicit per-function override spec is
            // consumed by install_tier_seam_for_registry inside run_module.
            // Set it on the INTERPRETER thread (same env-on-thread that
            // ap_run_probe uses) so no main-thread/global side effects.
            if let Some(spec) = &tier_seam {
                std::env::set_var("APX_TIER_SEAM_OVERRIDE", spec);
            }
            let mut out = std::io::stdout();
            let mut err = std::io::stderr();
            let outcome = ap_run::run_module(&source, &script_path, &mut out, &mut err);
            let _ = out.flush();
            let _ = err.flush();
            outcome.exit_code
        })
        .expect("spawn interpreter thread")
        .join()
        .unwrap_or(134); // match a crash exit if the thread panics
    std::process::exit(exit_code);
}
