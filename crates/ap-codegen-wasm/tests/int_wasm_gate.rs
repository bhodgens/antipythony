//! Leaf wasm-bigint (issue #31, continuation): every `tests/corpus/int_wasm`
//! case goes parse → lower_module → ap-host run, and the observable triple
//! (stdout, stderr, exit) must match the CPython 3.14 pins byte-exactly.
//!
//! Pins live in `tests/corpus/int_wasm/expected/` (.stdout / .stderr /
//! .exit), recorded by the reference interpreter per the corpus rules
//! (tests/README.md). This gate is the integer-overflow slice: the corpus
//! only grows — a mismatch is a REAL regression, never a pin edit.
//!
//! Honest scope (NEXT-WASM-BIGINT.md): the >= 3-limb MAGNITUDES are now
//! landed (bh-wasm2, issue #31 tail): FN_BIG_DECSTR renders every limb
//! CPython-exactly, so INT02 (2**64), INT05 (4*2**62), INT06 (23-digit
//! literal), INT09 (-(2**70)), INT10 (2**64 % 1000), INT11 (2**100) and
//! INT12 (mixed 3-limb arithmetic) pin the full-limb print path.
//! Still fail-closed (unsupported): // DIV/FLOORDIV and bitwise/shift with
//! a >i64 operand (loud aprt abort, no corpus case).

use std::path::Path;

/// (case stem, allow-xfail reason) — every case added to the corpus MUST
/// appear here; an empty reason means the case is expected to pass.
const CASES: &[(&str, &str)] = &[
    ("INT01", ""),
    ("INT02", ""),
    ("INT03", ""),
    ("INT04", ""),
    ("INT05", ""),
    ("INT06", ""),
    ("INT07", ""),
    ("INT08", ""),
    ("INT09", ""),
    ("INT10", ""),
    ("INT11", ""),
    ("INT12", ""),
];

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .map(|p| p.to_path_buf())
        .expect("crate at <root>/crates/ap-codegen-wasm")
}

#[test]
fn int_wasm_differential() {
    let root = repo_root();
    let fam = root.join("tests/corpus/int_wasm");
    let exp = fam.join("expected");
    assert!(fam.is_dir(), "corpus family missing: {}", fam.display());

    let mut passed = 0usize;
    let mut xfailed = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for (stem, xfail_reason) in CASES {
        let src = std::fs::read_to_string(fam.join(format!("{stem}.py")))
            .unwrap_or_else(|e| panic!("{stem}: corpus case missing: {e}"));
        let want_stdout = std::fs::read(exp.join(format!("{stem}.stdout")))
            .unwrap_or_else(|e| panic!("{stem}: pin missing: {e}"));
        let want_stderr = std::fs::read(exp.join(format!("{stem}.stderr")))
            .unwrap_or_else(|e| panic!("{stem}: pin missing: {e}"));
        let want_exit: i32 = std::fs::read_to_string(exp.join(format!("{stem}.exit")))
            .unwrap_or_else(|e| panic!("{stem}: pin missing: {e}"))
            .trim()
            .parse()
            .unwrap_or_else(|e| panic!("{stem}: bad exit pin: {e}"));

        let (module, _) = match ap_parse::lower_source(&src) {
            Ok(m) => m,
            Err(e) => {
                failures.push(format!("{stem}: parse error {e:?}"));
                continue;
            }
        };
        let bytes = match ap_codegen_wasm::lower_module(&module) {
            Ok(b) => b,
            Err(ap_codegen_wasm::CodegenError::Unsupported(w)) => {
                if xfail_reason.is_empty() {
                    failures.push(format!("{stem}: lowered as Unsupported({w})"));
                } else {
                    xfailed += 1;
                }
                continue;
            }
            Err(e) => {
                failures.push(format!("{stem}: lower error {e:?}"));
                continue;
            }
        };
        match ap_host::run(&bytes, 256 * 1024) {
            Ok(out) => {
                let ok = out.stdout.as_bytes() == want_stdout
                    && out.stderr.as_bytes() == want_stderr
                    && out.exit_code == want_exit;
                if ok {
                    passed += 1;
                } else if !xfail_reason.is_empty() {
                    xfailed += 1;
                } else {
                    failures.push(format!(
                        "{stem}: MISMATCH\n  want stdout {:?}\n  got  stdout {:?}\n  want stderr {:?}\n  got  stderr {:?}\n  want exit {}\n  got  exit {}",
                        String::from_utf8_lossy(&want_stdout),
                        out.stdout,
                        String::from_utf8_lossy(&want_stderr),
                        out.stderr,
                        want_exit,
                        out.exit_code,
                    ));
                }
            }
            Err(e) => {
                if !xfail_reason.is_empty() {
                    xfailed += 1;
                } else {
                    failures.push(format!("{stem}: host error {e}"));
                }
            }
        }
    }

    eprintln!(
        "int_wasm differential: {} passed, {} xfailed, {} failed (of {})",
        passed,
        xfailed,
        failures.len(),
        CASES.len(),
    );
    assert!(
        failures.is_empty(),
        "int_wasm differential failures:\n{}",
        failures.join("\n"),
    );
}
