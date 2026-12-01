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
// Skips silently when the release binary is not built (suite convention:
// gates run cargo build --release first). APX_RELEASE_BIN overrides the
// binary path (CI may point at a fresh artifact).

mod common;

#[test]
fn t5_release_chain_completes_non_silently() {
    common::interpreter_gate();
    let bin = if let Ok(p) = std::env::var("APX_RELEASE_BIN") {
        common::helper_bin::require_explicit(
            &common::helper_bin::EVAL,
            std::path::Path::new(&p),
            "APX_RELEASE_BIN",
        )
    } else {
        // ONE shared ladder (gh #71): the old code hardcoded the RELATIVE
        // `target/release/ap-run-eval`, which resolves against whatever cwd
        // the suite happens to run in. A release helper that IS present is
        // still existence + freshness checked by `require_explicit`.
        let p = common::helper_bin::Inputs::from_env(&common::helper_bin::EVAL)
            .target_root()
            .join("release")
            .join(common::helper_bin::EVAL.name);
        if !p.exists() {
            eprintln!(
                "SKIP: release helper not built at {}; build it with `cargo build --release -p \
                 ap-cli --bin ap-run-eval`",
                p.display()
            );
            return;
        }
        common::helper_bin::require_explicit(&common::helper_bin::EVAL, &p, "release ladder")
    };
    let src = r#"
import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/lib/python3.14")
print("PROBE-START", flush=True)
try:
    import torch
    print("TORCH-OK", torch.__version__, flush=True)
except Exception as e:
    print("TORCH-STOP", type(e).__name__, str(e)[:120], flush=True)
print("PROBE-END", flush=True)
"#;
    let tmp = std::env::temp_dir().join("ap_t5_release_chain_smoke.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(std::process::Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // THE GATE: exit by code, never by signal (SIGSEGV = rc -11 / 139).
    let rc = out.status.code();
    assert!(
        rc.is_some(),
        "RELEASE chain died BY SIGNAL (rc={:?}) — the release-only silent-crash class is back:\n{stdout}",
        out.status.code()
    );
    // The chain must produce OUTPUT (silent = died before any print).
    assert!(
        stdout.contains("PROBE-START"),
        "RELEASE chain produced NO stdout — silent death class:\n{stdout}"
    );
    // The probe must RUN TO COMPLETION (named stop, not mid-chain death).
    assert!(
        stdout.contains("PROBE-END"),
        "RELEASE chain never reached PROBE-END (mid-chain death):\n{stdout}"
    );
}
