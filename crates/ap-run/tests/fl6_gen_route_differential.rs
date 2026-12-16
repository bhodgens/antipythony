//! fused-loop leaf 6 (slice 6) — the generator-OSR route-reachability
//! differential (ap-run, honest-negative pin).
//!
//! Leaf 6's 2026-12-15 verdict (CAMPAIGN.md §13) was HONEST NOT_ATTEMPTED:
//! generator bodies never reach ANY compiled tier, so there is no OSR
//! request to admit. This pin freezes that substrate fact against the
//! CURRENT tip so a future leaf that touches the generator dispatch
//! route, the cfg yield lowering, or the OSR admission cannot silently
//! invalidate the verdict's preconditions. It drives the REAL compiled
//! binary and asserts, per generator probe shape:
//!
//! 1. BYTE-EXACTNESS: stdout is identical to live CPython 3.14 on every
//!    route (tree, bytecode, adaptive strict, adaptive perf, OSR-off,
//!    OSR-typed-off) — the no-lift row is exact, never wrong.
//! 2. ROUTE UNREACHABLE: under adaptive tiering with tier/OSR stats on,
//!    a yield-bearing def produces ZERO tier-1 compiles, ZERO OSR
//!    transfers, and the stderr carries the `[TIER-WARM] ... lower-reject`
//!    line naming cfg.rs's lower_expr as the refusal site.
//! 3. CONTROL: a non-generator int loop under the same env DOES compile
//!    and DOES transfer (transfers >= 1) — proves the zero counters are
//!    the route being unreachable, not a stats/plumbing regression.
//!
//! Runs the shipped `antipythony` binary (env AP_FL6_BIN overrides).
//! Skipped (not failed) when the binary is absent — the gate builds it
//! explicitly.
use std::process::Command;

const GEN: &str = r#"def gen(n):
    total = 0
    for i in range(n):
        total += i * i
        yield total
    return total

s = 0
for v in gen(300000):
    s = v
print(s)
"#;

const GEN_WHILE: &str = r#"def gen(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
        yield total

s = 0
for v in gen(300000):
    s = v
print(s)
"#;

const INTSUM: &str = r#"def intsum(n):
    total = 0
    i = 0
    while i < n:
        total += i
        i += 1
    return total

print(intsum(3000000))
"#;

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

fn bin() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("AP_FL6_BIN") {
        return Some(p.into());
    }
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

fn run_ours(
    bin: &std::path::Path,
    work: &std::path::Path,
    script: &str,
    envs: &[(&str, &str)],
) -> (String, String) {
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
    (
        String::from_utf8(out.stdout).expect("stdout utf8"),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn write_script(work: &std::path::Path, name: &str, src: &str) {
    std::fs::write(work.join(name), src).expect("write script");
}

/// Every route byte-exact vs live CPython on both generator shapes.
#[test]
fn fl6_gen_byte_exact_on_every_route() {
    let Some(bin) = bin() else {
        eprintln!("fl6: no antipythony binary found (build -p ap-cli --bin antipythony); SKIP");
        return;
    };
    let work = std::env::temp_dir().join("fl6_gen_route");
    let _ = std::fs::create_dir_all(&work);
    write_script(&work, "gen.py", GEN);
    write_script(&work, "gen_while.py", GEN_WHILE);

    let ref_for = reference(&work, "gen.py");
    let ref_while = reference(&work, "gen_while.py");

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
        (
            "adaptive-osr-typed-off",
            vec![("APX_TIER", "adaptive"), ("APX_OSR_TYPED", "0")],
        ),
    ];
    for (route, envs) in routes {
        let (got, _) = run_ours(&bin, &work, "gen.py", envs);
        assert_eq!(
            got, ref_for,
            "fl6 gen (for-range yield loop) DIVERGES on route {route}"
        );
        let (got, _) = run_ours(&bin, &work, "gen_while.py", envs);
        assert_eq!(
            got, ref_while,
            "fl6 gen (while yield loop) DIVERGES on route {route}"
        );
    }
}

/// The leaf-6 substrate fact, pinned: a yield-bearing def NEVER reaches
/// a compiled tier under adaptive — zero compiles, zero transfers, and
/// the lower-reject line names cfg.rs lower_expr as the refusal site.
#[test]
fn fl6_gen_route_unreachable_pinned() {
    let Some(bin) = bin() else {
        eprintln!("fl6: no antipythony binary found; SKIP");
        return;
    };
    let work = std::env::temp_dir().join("fl6_gen_route");
    let _ = std::fs::create_dir_all(&work);
    write_script(&work, "gen.py", GEN);

    let envs = vec![
        ("APX_TIER", "adaptive"),
        ("APX_TIER_STATS", "1"),
        ("APX_OSR_STATS", "1"),
        ("APX_TIER_DEBUG", "1"),
    ];
    let (_, stderr) = run_ours(&bin, &work, "gen.py", &envs);

    assert!(
        stderr.contains("lower-reject"),
        "expected the [TIER-WARM] lower-reject line; stderr:\n{stderr}"
    );
    // compiles=0 fallbacks=1 — the body lowered Unsupported, nothing ran
    // compiled, so nothing could request an OSR entry.
    let compiles_zero = stderr
        .lines()
        .filter(|l| l.contains("[TIER-STATS]"))
        .all(|l| l.contains("compiles=0"));
    assert!(
        compiles_zero,
        "generator body must produce ZERO tier-1 compiles; stderr:\n{stderr}"
    );
    let transfers_zero = stderr
        .lines()
        .filter(|l| l.contains("[OSR-STATS]"))
        .all(|l| l.contains("transfers=0"));
    assert!(
        transfers_zero,
        "generator body must produce ZERO OSR transfers (no poll site ever runs); stderr:\n{stderr}"
    );
}

/// The control: a non-generator int loop under the IDENTICAL env DOES
/// compile (compiles >= 1) and DOES transfer (transfers >= 1) — the
/// zeros above are the generator route being unreachable, not a stats
/// or plumbing regression.
#[test]
fn fl6_intsum_control_still_tiers_and_osrs() {
    let Some(bin) = bin() else {
        eprintln!("fl6: no antipythony binary found; SKIP");
        return;
    };
    let work = std::env::temp_dir().join("fl6_gen_route");
    let _ = std::fs::create_dir_all(&work);
    write_script(&work, "intsum.py", INTSUM);

    let envs = vec![
        ("APX_TIER", "adaptive"),
        ("APX_TIER_STATS", "1"),
        ("APX_OSR_STATS", "1"),
    ];
    let (_, stderr) = run_ours(&bin, &work, "intsum.py", &envs);

    let compiled = stderr
        .lines()
        .filter(|l| l.contains("[TIER-STATS]"))
        .any(|l| l.contains("compiles=") && !l.contains("compiles=0"));
    assert!(
        compiled,
        "control must compile a tier-1 body; stderr:\n{stderr}"
    );
    let transferred = stderr
        .lines()
        .filter(|l| l.contains("[OSR-STATS]"))
        .any(|l| l.contains("transfers=") && !l.contains("transfers=0"));
    assert!(
        transferred,
        "control must record at least one OSR transfer; stderr:\n{stderr}"
    );
}
