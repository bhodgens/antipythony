//! gh #404 — the warm-widen strict-mode wrong-result differential (ap-run).
//!
//! Drives the REAL compiled interpreter through the exact leaf-14 repro:
//! two warmup calls of the 2^59-crossing augop loop, then the big call,
//! under strict adaptive tiering — byte-exact vs CPython 3.14 on EVERY
//! route (tree, bytecode, adaptive strict, adaptive perf, OSR-off).
//! The regression printed the loop bound (`3000000`) where CPython prints
//! the exact bigint sum; the fix (empty flush on the tier-1 entry-guard
//! fail edge, see gh404_warm_widen_pins.rs) restores byte-exactness on
//! every route while keeping the aug shapes' tier-1 route alive.
//!
//! Runs the shipped `antipythony` binary (env AP_GH404_BIN overrides) so
//! the whole pipeline (tier-up driver, twin hand-off, slot bridge) is
//! under test, not just the codegen crate. Skipped (not failed) when the
//! binary is absent — the gate builds it explicitly.
use std::process::Command;

// Reference-oracle resolution (gh #406): env override first (CI's
// AP_CONFORM_REFERENCE_PYTHON), then PATH python3.14, then the darwin-only
// /opt/homebrew dev path as the local fallback — the bare hardcode spawned
// NotFound on ubuntu (same class as the numpyexec fix in 1b105d77).
fn reference_py() -> String {
    if let Ok(p) = std::env::var("AP_CONFORM_REFERENCE_PYTHON") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    for cand in ["python3.14", "/opt/homebrew/bin/python3.14"] {
        if Command::new(cand)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return cand.to_string();
        }
    }
    panic!(
        "no reference python3.14 resolved (tried AP_CONFORM_REFERENCE_PYTHON, \
         PATH python3.14, /opt/homebrew/bin/python3.14)"
    );
}

const WIDEN: &str = r#"def bench_widen(n):
    acc = 576460752303423488
    j = 0
    while j < n:
        acc += 1000000
        j += 1
    return acc

print(bench_widen(10000))
print(bench_widen(10000))
print(bench_widen(3000000))
"#;

const WIDEN_FOR: &str = r#"def bench_widen(n):
    acc = 576460752303423488
    for j in range(n):
        acc += 1000000
    return acc

print(bench_widen(10000))
print(bench_widen(10000))
print(bench_widen(3000000))
"#;

/// Sub-band warmup (the regression is band-crossing specific): the same
/// shape must stay exact with the accumulator entirely inside the band.
const WIDEN_SUB: &str = r#"def bench_widen(n):
    acc = 100
    j = 0
    while j < n:
        acc += 1000000
        j += 1
    return acc

print(bench_widen(10000))
print(bench_widen(10000))
print(bench_widen(3000000))
"#;

fn bin() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("AP_GH404_BIN") {
        return Some(p.into());
    }
    // Same config-read resolver discipline as probe_bin.rs::target_root /
    // helper_bin.rs::target_root_from: CARGO_TARGET_DIR first, else the
    // workspace .cargo/config.toml target-dir redirect, then historical
    // names, then the bare cargo default.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let mut candidates = vec![];
    if let Ok(d) = std::env::var("CARGO_TARGET_DIR") {
        candidates.push(std::path::PathBuf::from(&d));
    } else {
        let cfg = root.join(".cargo").join("config.toml");
        if let Ok(text) = std::fs::read_to_string(&cfg) {
            for line in text.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("target-dir") {
                    let rest = rest.trim_start();
                    if let Some(v) = rest.strip_prefix('=') {
                        let v = v.trim().trim_matches('"').trim_matches('\'');
                        if !v.is_empty() {
                            candidates.push(root.join(v));
                        }
                    }
                }
            }
        }
    }
    // Historical lane names, then the bare cargo default.
    for name in ["target-0304c", "target-r20", "target"] {
        candidates.push(root.join(name));
    }
    for dir in candidates {
        let p = dir.join("release").join("antipythony");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn reference(work: &std::path::Path, script: &str) -> String {
    let out = Command::new(reference_py())
        .arg("-S")
        .arg(work.join(script))
        .output()
        .expect("spawn reference python3.14");
    assert!(
        out.status.success(),
        "reference run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("reference stdout utf8")
}

fn ours(
    bin: &std::path::Path,
    work: &std::path::Path,
    script: &str,
    envs: &[(&str, &str)],
) -> String {
    let mut cmd = Command::new(bin);
    cmd.arg("run").arg(work.join(script));
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("spawn antipythony");
    assert!(
        out.status.success(),
        "antipythony run failed ({:?}): {}",
        envs,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("stdout utf8")
}

fn write_script(work: &std::path::Path, name: &str, src: &str) {
    std::fs::write(work.join(name), src).expect("write script");
}

#[test]
fn gh404_warm_widen_byte_exact_on_every_route() {
    let Some(bin) = bin() else {
        eprintln!("gh404: no antipythony binary found (build -p ap-cli --bin antipythony); SKIP");
        return;
    };
    let work = std::env::temp_dir().join("gh404_warm_widen");
    let _ = std::fs::create_dir_all(&work);
    write_script(&work, "widen.py", WIDEN);
    write_script(&work, "widen_for.py", WIDEN_FOR);
    write_script(&work, "widen_sub.py", WIDEN_SUB);

    let ref_widen = reference(&work, "widen.py");
    let ref_for = reference(&work, "widen_for.py");
    let ref_sub = reference(&work, "widen_sub.py");
    assert!(
        ref_widen.contains("576463752303423488"),
        "reference oracle: {ref_widen}"
    );

    let routes: &[(&str, Vec<(&str, &str)>)] = &[
        ("tree", vec![("APX_TIER", "tree")]),
        ("bytecode", vec![("APX_TIER", "bytecode")]),
        ("adaptive-strict", vec![("APX_TIER", "adaptive")]),
        (
            "adaptive-perf",
            vec![("APX_TIER", "adaptive"), ("APX_PERF_MODE", "1")],
        ),
        (
            "adaptive-osr-off",
            vec![("APX_TIER", "adaptive"), ("APX_OSR_OFF", "1")],
        ),
    ];
    for (route, envs) in routes {
        assert_eq!(
            ours(&bin, &work, "widen.py", envs),
            ref_widen,
            "gh404 warm widen DIVERGES on route {route} (the Class-S break)"
        );
        assert_eq!(
            ours(&bin, &work, "widen_for.py", envs),
            ref_for,
            "gh404 warm widen (for-range variant) DIVERGES on route {route}"
        );
        assert_eq!(
            ours(&bin, &work, "widen_sub.py", envs),
            ref_sub,
            "gh404 sub-band warm widen DIVERGES on route {route}"
        );
    }
}
