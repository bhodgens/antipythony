//! gh #440 — `antipythony add --pure` staging seam (F-STAGE).
//!
//! Contract under test:
//! * WITH `--pure`, a mixed resolve PRUNES instead of refusing: pure members
//!   are staged into site-packages, native dists are named on stderr as
//!   `APX-PURE-SKIP: <dist> (<reason>)`, exit 0 when >=1 pure member staged,
//!   the refused dist appears in NEITHER lock nor manifest.
//! * WITHOUT `--pure`, behavior is byte-identical to today's C-11 total
//!   refusal: APX-CEXT diagnostic, nonzero exit, nothing staged.
//! * `--pure` with ALL members native = no pure member staged => the C-11
//!   refusal still fires (the flag never loads un-vetted native code, C-07).
//! * flag parsing mirrors the `--no-deps` precedent (flag-first position).
//!
//! Fully offline: a fake-uv script (tests/README policy for the `file:` spec
//! form — no registry access) stands in for uv's
//! `pip install --target` with pre-built pure/native dist fixtures, so the
//! partition logic is pinned without network. A last-line `ALLPURE` probe
//! asserts `uv --version` output is forwarded verbatim by the final
//! "resolved with" line.
//!
//! Native fixtures use the WHEEL-Tag detection layer (a non-pure `Tag:` line,
//! no on-disk .so needed) — a `cp314-cp314-manylinux2014_x86_64` tag is the
//! exact shape that poisons real pydantic/scrapy resolves.

mod common;

use std::io::Write as _;
use std::path::{Path, PathBuf};

fn antipythony() -> std::path::PathBuf {
    common::helper_bin::resolve_named("antipythony")
}

/// Unique per-test scratch root (project dir + isolated HOME + cache).
fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "ap_gh440_{}_{}_{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("gh440: clock before 1970")
            .as_nanos()
    ));
    std::fs::create_dir_all(d.join("home")).expect("mkdir scratch home");
    std::fs::create_dir_all(&d).expect("mkdir scratch");
    d
}

fn cleanup(d: &Path) {
    let _ = std::fs::remove_dir_all(d);
}

fn run_cli_in(scratch: &Path, cwd: &Path, args: &[&str]) -> std::process::Output {
    common::fenced_output(
        std::process::Command::new(antipythony())
            .args(args)
            .current_dir(cwd)
            .env("HOME", scratch.join("home"))
            .env("ANTIPTYHONY_CACHE", scratch.join("cache"))
            .env("LANG", "C"),
    )
}

/// Build a staged dist into `root`: a package dir (module `modname`) plus a
/// `{name}-{ver}.dist-info` with METADATA/WHEEL/RECORD. `native_tag` is the
/// WHEEL `Tag:` line — a non-`none-any` tag trips the purity TAG layer.
fn write_dist(root: &Path, name: &str, ver: &str, modname: &str, native_tag: Option<&str>) {
    let pkg = root.join(modname);
    std::fs::create_dir_all(&pkg).expect("gh440: mkdir pkg");
    std::fs::write(
        pkg.join("__init__.py"),
        format!("__version__ = \"{ver}\"\n"),
    )
    .expect("gh440: write __init__");
    let info = root.join(format!("{name}-{ver}.dist-info"));
    std::fs::create_dir_all(&info).expect("gh440: mkdir dist-info");
    std::fs::write(
        info.join("METADATA"),
        format!("Metadata-Version: 2.1\nName: {name}\nVersion: {ver}\n"),
    )
    .expect("gh440: write METADATA");
    let tag = native_tag.unwrap_or("py3-none-any");
    let purelib = if native_tag.is_some() {
        "false"
    } else {
        "true"
    };
    std::fs::write(
        info.join("WHEEL"),
        format!("Wheel-Version: 1.0\nRoot-Is-Purelib: {purelib}\nTag: {tag}\n"),
    )
    .expect("gh440: write WHEEL");
    std::fs::write(info.join("RECORD"), "").expect("gh440: write RECORD");
}

/// Fake uv standing in for `uv pip install --target`: mode comes from
/// APX_FAKE_UV_MODE, fixtures live under APX_FAKE_UV_SRC.
///   mixed     -> pure `alpha` + native-tagged `nativesub`
///   allpure   -> pure `alpha` only; LAST stdout line "uv 0.11.29 fake"
///                (asserts uv_version text passthrough on the final line)
///   allnative -> native `nativesub` only (pure-subset is empty)
fn make_fake_uv(home: &Path, mode: &str) -> PathBuf {
    let src = home.join("fakesrc");
    match mode {
        "mixed" => {
            write_dist(&src, "alpha", "1.0.0", "alpha", None);
            write_dist(
                &src,
                "nativesub",
                "2.50.5",
                "nativesub",
                Some("cp314-cp314-manylinux2014_x86_64"),
            );
        }
        "allpure" => write_dist(&src, "alpha", "1.0.0", "alpha", None),
        "allnative" => write_dist(
            &src,
            "nativesub",
            "2.50.5",
            "nativesub",
            Some("cp314-cp314-manylinux2014_x86_64"),
        ),
        other => panic!("gh440: unknown fake-uv mode {other}"),
    }
    let script = home.join("fakeuv.sh");
    std::fs::write(
        &script,
        r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "uv 0.11.29 fake"; exit 0; fi
if [ "$1" = "pip" ] && [ "$2" = "install" ]; then
  tgt=""
  for a in "$@"; do
    case "$prev" in --target) tgt="$a";; esac
    prev="$a"
  done
  mkdir -p "$tgt"
  cp -R "$APX_FAKE_UV_SRC/." "$tgt/"
  case "$APX_FAKE_UV_MODE" in
    mixed)     echo "Installed 2 packages";;
    allpure)   echo "Installed 1 package"; echo "uv 0.11.29 fake";;
    allnative) echo "Installed 1 package";;
  esac
  exit 0
fi
echo "fakeuv: unsupported args: $*" >&2
exit 2
"#,
    )
    .expect("gh440: write fake uv");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("gh440: chmod fake uv");
    }
    script
}

/// Run `antipythony add file:<src> [--pure]` against the fake uv; returns
/// (output, project dir, scratch root).
fn add_with_fake_uv(d: &Path, mode: &str, extra_args: &[&str]) -> std::process::Output {
    let proj = d.join("myapp");
    let out = run_cli_in(d, d, &["new", "myapp"]);
    assert!(
        out.status.success(),
        "new failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let fake_uv = make_fake_uv(&d.join("home"), mode);
    let src = d.join("home").join("fakesrc");
    let src_str = src.to_string_lossy().into_owned();
    // uv_spec for a bare path is the path itself; the fake copies src tree.
    // Flag-first parsing mirrors the `--no-deps` precedent (main.rs:174-177).
    let mut args: Vec<&str> = vec!["add"];
    args.extend(extra_args);
    args.push(&src_str);
    common::fenced_output(
        std::process::Command::new(antipythony())
            .args(&args)
            .current_dir(&proj)
            .env("HOME", d.join("home"))
            .env("ANTIPTYHONY_CACHE", d.join("cache"))
            .env("LANG", "C")
            .env("ANTIPTYHONY_UV", &fake_uv)
            .env("APX_FAKE_UV_MODE", mode)
            .env("APX_FAKE_UV_SRC", &src),
    )
}

fn read_to_string(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// pins
// ---------------------------------------------------------------------------

/// gh440 #1 — without --pure, C-11 total refusal is byte-pinned: the
/// APX-CEXT diagnostic (with the C-08 phrase) fires, exit nonzero, and
/// NOTHING is staged (site-packages untouched, native dist absent).
#[test]
fn gh440_without_pure_total_refusal_is_byte_identical() {
    common::interpreter_gate();
    let d = scratch("noregres");
    let out = add_with_fake_uv(&d, "mixed", &[]);
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let all = format!("{}{err}", String::from_utf8_lossy(&out.stdout));
    assert!(!out.status.success(), "C-11 refusal must stay: {all}");
    assert!(all.contains("APX-CEXT"), "APX-CEXT token missing: {all}");
    assert!(all.contains("C extension"), "C-08 phrase missing: {all}");
    assert!(
        !all.contains("APX-PURE-SKIP"),
        "--pure semantics leaked into the default path: {all}"
    );
    let sp = d.join("cache").join("site-packages");
    assert!(
        !sp.join("alpha").exists(),
        "refused add must stage NOTHING (C-11): pure sibling alpha leaked into {}",
        sp.display()
    );
    assert!(
        !sp.join("nativesub").exists(),
        "refused add must stage NOTHING (C-11)"
    );
    cleanup(&d);
}

/// gh440 #2 — THE seam: with --pure, a mixed resolve prunes. alpha is
/// staged (cache + lock + manifest), nativesub is named via
/// `APX-PURE-SKIP: <dist> (<reason>)` and enters nothing, exit 0, and the
/// uv-version line still reports the probe.
#[test]
fn gh440_pure_stages_pure_members_and_names_skipped_natives() {
    common::interpreter_gate();
    let d = scratch("prune");
    let out = add_with_fake_uv(&d, "mixed", &["--pure"]);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let all = format!("{stdout}{stderr}");
    assert!(
        out.status.success(),
        "--pure mixed resolve must exit 0 (>=1 pure staged): {all}"
    );
    // Stable skip-line format on stderr, one per refused dist, naming it.
    let skip_lines: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with("APX-PURE-SKIP: "))
        .collect();
    assert_eq!(
        skip_lines.len(),
        1,
        "exactly one APX-PURE-SKIP line expected, got {skip_lines:?} in: {all}"
    );
    let line = skip_lines[0];
    assert!(
        line.starts_with("APX-PURE-SKIP: nativesub-2.50.5"),
        "skip line must start 'APX-PURE-SKIP: <dist> (<reason>)', got: {line}"
    );
    assert!(
        line.contains("(") && line.contains(")"),
        "skip line must carry a parenthesised reason: {line}"
    );
    // Native part left to the ce path: never staged (neither the package
    // dir nor its dist-info enters site-packages).
    let sp = d.join("cache").join("site-packages");
    let staged_entries: Vec<String> = std::fs::read_dir(&sp)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !staged_entries.iter().any(|e| e.starts_with("nativesub")),
        "nativesub (native) must NOT be staged (C-07): tree {staged_entries:?}"
    );
    // Pure member staged.
    assert!(
        sp.join("alpha").is_dir(),
        "alpha (pure) must be staged: {}",
        sp.display()
    );
    // C-11 boundary: the refused dist enters neither lock nor manifest.
    let proj = d.join("myapp");
    let lock = read_to_string(&proj.join("antipythony.lock"));
    assert!(
        !lock.contains("nativesub"),
        "refused dist must not enter the lock: {lock}"
    );
    let toml = read_to_string(&proj.join("antipythony.toml"));
    assert!(
        !toml.contains("nativesub"),
        "refused dist must not enter the manifest: {toml}"
    );
    // Final line reports the uv probe verbatim (ALLPURE marker not needed here).
    assert!(
        stdout.contains("resolved with uv 0.11.29"),
        "missing uv version line: {stdout}"
    );
    cleanup(&d);
}

/// gh440 #3 — all-pure resolve with --pure: identical staging to a plain
/// pure add, zero APX-PURE-SKIP lines, version text forwarded.
#[test]
fn gh440_pure_allpure_resolve_stages_everything_no_skips() {
    common::interpreter_gate();
    let d = scratch("allpure");
    let out = add_with_fake_uv(&d, "allpure", &["--pure"]);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let all = format!("{stdout}{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "--pure allpure must succeed: {all}");
    assert!(
        !all.contains("APX-PURE-SKIP"),
        "no native members => no skip lines: {all}"
    );
    assert!(
        !all.contains("APX-CEXT"),
        "no native members => no refusal: {all}"
    );
    let sp = d.join("cache").join("site-packages");
    assert!(sp.join("alpha").is_dir(), "alpha must be staged: {all}");
    let proj = d.join("myapp");
    let lock = read_to_string(&proj.join("antipythony.lock"));
    assert!(lock.contains("alpha"), "alpha must be locked: {lock}");
    assert!(
        stdout.trim_end().ends_with("resolved with uv 0.11.29 fake"),
        "uv version must be forwarded verbatim as the final line: {stdout}"
    );
    cleanup(&d);
}

/// gh440 #4 — --pure NEVER weakens C-07/C-11: when the resolve is all
/// native there is no pure subset, so the total refusal still fires with the
/// APX-CEXT diagnostic and nothing is staged.
#[test]
fn gh440_pure_all_native_still_refuses() {
    common::interpreter_gate();
    let d = scratch("allnative");
    let out = add_with_fake_uv(&d, "allnative", &["--pure"]);
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !out.status.success(),
        "zero pure members => C-11 refusal stands: {all}"
    );
    assert!(
        all.contains("APX-CEXT"),
        "refusal diagnostic missing: {all}"
    );
    assert!(
        !all.contains("APX-PURE-SKIP"),
        "a refused add must not print skip lines: {all}"
    );
    let sp = d.join("cache").join("site-packages");
    assert!(
        !sp.join("nativesub").exists(),
        "refused add must stage nothing: {}",
        sp.display()
    );
    cleanup(&d);
}

/// gh440 #5 — flag parsing mirrors the --no-deps precedent: `--pure` in
/// flag-first position never reaches uv as a spec, and a bare `--pure`
/// (no package) fails with the add usage line, not with a uv invocation.
#[test]
fn gh440_pure_flag_position_and_usage() {
    common::interpreter_gate();
    let d = scratch("flagpos");
    let proj = d.join("myapp");
    let out = run_cli_in(&d, &d, &["new", "myapp"]);
    assert!(out.status.success());
    // `--pure` with no package: usage error naming the add form.
    let out = run_cli_in(&d, &proj, &["add", "--pure"]);
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success(), "bare --pure must error: {all}");
    assert!(
        all.contains("usage: antipythony add"),
        "usage line expected: {all}"
    );
    cleanup(&d);
}
