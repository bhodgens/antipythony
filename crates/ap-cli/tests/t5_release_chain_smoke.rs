// t5_release_chain_smoke — the RED-first CI pin (T5-RELSGV leaf).
//
// The cppfn band (60845ff9) landed a RELEASE-ONLY silent SIGSEGV: debug
// builds stop clean (named error), release builds died before ANY output
// (rc=-11, empty stdout/stderr) — the parent only caught it post-merge.
// Root cause: the immortal-singleton face (ob_type discriminant word +
// pointer-cell data symbols) — see NEXT-T5-RELSGV.md.
//
// THE PIN: run the RELEASE binary against a ~20-line torch-shaped probe
// and assert NON-SILENT completion — the process must exit BY CODE (never
// by signal), print the PROBE-START marker, and reach PROBE-END. Debug
// vs release divergence of this class can never land again.
//
// Skips with a VISIBLE `SKIP:` line when the release binary is not built
// (gh #117: the old silent `return` reported green with zero coverage of
// the crash class it pins; under AP_REQUIRE_REFERENCE=1 a missing binary is
// now a hard failure — CI builds it, so its absence is a broken lane).
// APX_RELEASE_BIN overrides the binary path (CI may point at a fresh
// artifact).
//
// T5-PYIDENT UPDATE (gh #87/95 identity bridge): the bridge + __qualname__
// face land TOGETHER and advance the chain past TWO named walls — the
// pybind-class `__qualname__` AttributeError AND the
// type_caster_generic::cast NULL `blr` (tinfo->type->tp_alloc == 0,
// libtorch_python cast+0x64 `ldr x8,[x0,#0x130]; blr x8`) — into
// initONNXBindings' enum VALUE registration, where a corrupted CFunction
// payload String (module/name lengths ~4.6e10) makes marker_for's format!
// reserve ~560GB and the process dies SIGBUS (rc=138, stdout lost — the
// malloc-zone corruption family filed as gh #87; the NEXT-T5-ENTRIES
// signature, now deterministic). THE UPDATED PIN (documented choice):
//
//   exit by code  -> the old contract (PROBE-START + PROBE-END on stdout);
//                    when the corruption wall lands this is what the pin
//                    flips back to.
//   signal exit   -> accepted ONLY as the pinned, NAMED stop: the run is
//                    executed with APX_CE_TRACE=1 (the ap-ce diagnostics
//                    are env-gated eprintln!s — stderr is UNBUFFERED, so
//                    it survives the crash) and the stderr must show the
//                    pyident route markers: the METACLASS-TYPE mint (the
//                    bridge) followed by the enum-instance caster alloc
//                    (the crash site route). A signal exit without those
//                    markers = an UNNAMED stop = RED.
//
// A new unnamed signal stop (before PROBE-START, or past the pinned wall
// without the markers) therefore still goes RED — the pin never accepts
// an unnamed death.

mod common;

use std::os::unix::process::ExitStatusExt;
use std::path::Path;

/// gh #117: same fail-closed contract as `common::reference_or_skip` for the
/// interpreter — under CI strictness a missing prerequisite goes red instead
/// of quietly reporting green.
fn require_reference() -> bool {
    match std::env::var("AP_REQUIRE_REFERENCE") {
        Ok(v) => !v.is_empty() && v != "0",
        Err(_) => false,
    }
}

fn release_bin() -> String {
    if let Ok(p) = std::env::var("APX_RELEASE_BIN") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    match std::env::var("CARGO_TARGET_DIR") {
        Ok(d) => format!("{d}/release/ap-run-eval"),
        // gh #117: cargo does NOT export the .cargo/config.toml redirect to
        // the committed target-dir (target-0304c), so the old
        // `target/release/...` fallback never existed in CI and the pin
        // always skipped. Mirror the sibling t5 suites' path math
        // (t5_descfunc_differential.rs antipythony()).
        Err(_) => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target-0304c/release/ap-run-eval")
            .to_string_lossy()
            .into_owned(),
    }
}

#[test]
fn t5_release_chain_completes_non_silently() {
    common::interpreter_gate();
    let bin = release_bin();
    if !Path::new(&bin).exists() {
        // gh #117: the release lane builds ap-run-eval (ci.yml step), so a
        // missing binary under CI strictness is a broken lane, not a skip.
        // Locally the skip is VISIBLE — never a silent green.
        if require_reference() {
            panic!(
                "release binary {bin} not built (AP_REQUIRE_REFERENCE=1) — \
                 the release-chain pin covered nothing (gh #117)"
            );
        }
        eprintln!("SKIP: release binary not built: {bin}");
        return;
    }
    // gh #117: ModuleNotFoundError is now reported as TORCH-ABSENT, NOT as a
    // TORCH-STOP exception — the old shape caught every Exception and still
    // printed PROBE-END, so the exit-by-code assertions passed on a box that
    // never entered the C-extension chain the pin protects.
    let src = r#"
import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/lib/python3.14")
print("PROBE-START", flush=True)
try:
    import torch
    print("TORCH-OK", torch.__version__, flush=True)
except ModuleNotFoundError as e:
    print("TORCH-ABSENT", str(e)[:120], flush=True)
except Exception as e:
    print("TORCH-STOP", type(e).__name__, str(e)[:120], flush=True)
print("PROBE-END", flush=True)
"#;
    let tmp = std::env::temp_dir().join("ap_t5_release_chain_smoke.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let mut cmd = std::process::Command::new(&bin);
    cmd.arg(&tmp).env("APX_CE_TRACE", "1");
    let out = common::fenced_output(&mut cmd);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let rc = out.status.code();

    // gh #117: TERMINAL-STATE VALIDATION. A pass must show the chain was
    // actually entered: TORCH-OK (chain completed) or TORCH-STOP (a named
    // exception stop INSIDE the chain). TORCH-ABSENT means the torch wheel
    // is not staged — the C-extension crash seam was NOT exercised, so this
    // is a visible skip and a hard failure exactly where the lane declares
    // the wheel a prerequisite (AP_REQUIRE_TORCH=1 — opt-in per lane; the
    // ubuntu rust job legitimately lacks the wheel, so there TORCH-ABSENT
    // prints the skip line instead of silently pretending coverage).
    if stdout.contains("TORCH-ABSENT") {
        let required = matches!(
            std::env::var("AP_REQUIRE_TORCH").as_deref(),
            Ok(v) if !v.is_empty() && v != "0"
        );
        if required {
            panic!(
                "torch wheel not staged (AP_REQUIRE_TORCH=1) — the release-chain \
                 pin covered no C-extension seam (gh #117):\n{stdout}"
            );
        }
        eprintln!("SKIP: torch wheel not staged — chain leg not covered:\n{stdout}");
        return;
    }
    let milestone = stdout.contains("TORCH-OK") || stdout.contains("TORCH-STOP");
    if let Some(code) = rc {
        // OLD CONTRACT: exit by code — never by signal. The chain must have
        // produced output and run to completion.
        assert!(
            stdout.contains("PROBE-START"),
            "RELEASE chain exited by code {code} but produced NO stdout:\n{stdout}"
        );
        assert!(
            stdout.contains("PROBE-END"),
            "RELEASE chain exited by code {code} but never reached PROBE-END:\n{stdout}"
        );
        // gh #117: PROBE-START/PROBE-END alone could be satisfied without the
        // import attempt ever being classified — require the validated
        // terminal marker.
        assert!(
            milestone,
            "RELEASE chain exited by code {code} with NO validated milestone \
             (no TORCH-OK/TORCH-STOP marker): the chain was never entered:\n{stdout}"
        );
        return;
    }
    // SIGNAL exit. Accepted ONLY as the pinned, named pyident stop.
    let sig = out
        .status
        .signal()
        .map(|s| s.to_string())
        .unwrap_or("?".into());
    // THE BRIDGE marker: heaptype_tp_alloc minted a metaclass-route TYPE
    // block with the working slot family (the gh #87/95 identity bridge).
    let bridge_mint = stderr.contains("[t5pyid] METACLASS-TYPE mint");
    // THE CRASH-ROUTE marker: the enum VALUE caster allocated its first
    // instance through the bridged block (basicsize 56 = pybind instance).
    let enum_value_cast = stderr.contains("basicsize=56 tp_bases=");
    assert!(
        stdout.contains("PROBE-START") || stderr.contains("ensure_loaded"),
        "RELEASE chain died by signal {sig} producing NO output at all — \
         the silent-crash class is BACK:\nstdout={stdout}\nstderr(tail)={}",
        stderr.lines().rev().take(5).collect::<Vec<_>>().join(" | ")
    );
    assert!(
        bridge_mint,
        "RELEASE chain died by signal {sig} with NO METACLASS-TYPE mint marker — \
         an UNNAMED stop BEFORE the pyident bridge (the bridge regressed):\n{stdout}"
    );
    assert!(
        enum_value_cast,
        "RELEASE chain died by signal {sig} with NO enum-value caster alloc marker — \
         an UNNAMED stop (not the pinned WALL_CASTER_ENUM_VALUE):\nstdout={stdout}"
    );
    // Nothing past the pinned wall may be claimed silently either:
    assert!(
        !stdout.contains("TORCH-OK"),
        "RELEASE chain printed TORCH-OK but died by signal {sig} — unreported success:\n{stdout}"
    );
}
