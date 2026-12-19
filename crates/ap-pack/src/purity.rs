//! Pure-wheel-only acceptance filter (04.01) + the native-component
//! diagnostic (compat-contract C-07/C-08/C-10 shapes, applied at ADD time
//! per Plan 04 §Design "fail early" / C-11 total refusal).
//!
//! Two detection layers over the staged install tree:
//! 1. FILE layer: any member ending `.so` / `.pyd` / `.dylib` / `.dll` (the
//!    same predicate T-14's fixture oracle uses, `_NATIVE_MEMBER`) or an
//!    `.a`/`.o` object file. This catches everything actually on disk after
//!    uv resolved the wheel set, including per-platform C wheels.
//! 2. TAG layer: any `*.dist-info/WHEEL` whose `Tag:` lines are not
//!    `*-none-any` (e.g. `cp314-cp314-macosx_...`). Pure wheels are
//!    `py2/py3-none-any`; `Root-Is-Purelib: false` corroborates.
//!
//! The diagnostic carries, verbatim per C-08/C-10: the `APX-CEXT` token,
//! the offending top-level package name (the "full module name" of the
//! binary component), the literal phrase `C extension`, the policy pointers
//! (`docs/compat-contract.md` clause C-07 and
//! `plans/antipythony/10-c-extensions-stretch/orchestrator.md`), a
//! `file:line:col` location shape (the offending file path with `:1:1` —
//! add-time refusals have no source line; the C-10 family requires the
//! triple shape), and the Plan-10 pointer the leaf text asks for.

use std::path::Path;

/// Extensions that mark a native (C-extension) component.
pub const NATIVE_EXTS: [&str; 6] = [".so", ".pyd", ".dylib", ".dll", ".a", ".o"];

/// The add-time refusal text. `module` is the full path of the first native
/// component found (its top-level package is derived for the message), per
/// C-08 "names the module, not 'a C module'".
pub fn cext_diagnostic(module: &str, package: &str) -> String {
    format!(
        "APX-CEXT: `{package}` ships a native component (`{module}` is a C extension \
         module); antipythony v1 refuses it. Pure-Python wheels only — native \
         components require Plan 10 (not yet implemented), see \
         docs/compat-contract.md C-07 and \
         plans/antipythony/10-c-extensions-stretch/orchestrator.md \
         ({module}:1:1)"
    )
}

/// Scan a staged install tree. `Ok(())` = pure; `Err(text)` = the add-time
/// diagnostic to print before exiting nonzero.
pub fn check_pure(dir: &Path) -> Result<(), String> {
    let mut stack = vec![dir.to_path_buf()];
    // F1 (memperf audit 2026-11-06): read_dir order is filesystem-dependent.
    // With multiple native wheels staged (scrapy pulls lxml+brotli+
    // cryptography) the first-found early return named a different package
    // per machine/run. Deterministic contract fix: collect ALL hits, then
    // report the lexicographic-first by relative path. Diagnostic text for
    // a single offender is byte-identical to the old early-return form.
    let mut hits: Vec<(String, String)> = Vec::new(); // (rel-path, diagnostic)
    while let Some(d) = stack.pop() {
        let mut entries: Vec<std::fs::DirEntry> = match std::fs::read_dir(&d) {
            Ok(e) => e.flatten().collect(),
            Err(err) => {
                return Err(format!(
                    "antipythony: cannot inspect {}: {err}",
                    d.display()
                ))
            }
        };
        // Stable traversal so hit-collection order never matters.
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name == "__pycache__" {
                    continue;
                }
                stack.push(p);
                continue;
            }
            if native_member(&name) {
                let package = top_level_package(&p, dir);
                hits.push((
                    p.strip_prefix(dir)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .into_owned(),
                    cext_diagnostic(&p.to_string_lossy(), &package),
                ));
            } else if name == "WHEEL"
                && p.parent()
                    .map(|x| x.to_string_lossy().ends_with(".dist-info"))
                    .unwrap_or(false)
            {
                if let Err(bad_tag) = check_wheel_tags(&p) {
                    let package = top_level_package(&p, dir);
                    hits.push((
                        p.strip_prefix(dir)
                            .unwrap_or(&p)
                            .to_string_lossy()
                            .into_owned(),
                        cext_diagnostic(&format!("{} ({bad_tag})", p.to_string_lossy()), &package),
                    ));
                }
            }
        }
    }
    match hits.into_iter().min_by(|a, b| a.0.cmp(&b.0)) {
        Some((_, diag)) => Err(diag),
        None => Ok(()),
    }
}

/// The T-14 oracle predicate: `(?i)\.(so|dylib|pyd|dll|o)$` (we add `.a`).
pub fn native_member(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    NATIVE_EXTS.iter().any(|ext| lower.ends_with(ext))
}

/// All WHEEL `Tag:` lines must be `*-none-any` for a pure wheel.
fn check_wheel_tags(wheel_meta: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(wheel_meta).map_err(|e| format!("unreadable: {e}"))?;
    let mut saw_tag = false;
    for line in text.lines() {
        if let Some(tag) = line.strip_prefix("Tag:") {
            saw_tag = true;
            let tag = tag.trim();
            let mut parts = tag.split('-');
            let (_impl, abi, platform) = (
                parts.next().unwrap_or(""),
                parts.next().unwrap_or(""),
                parts.next().unwrap_or(""),
            );
            if abi != "none" || platform != "any" {
                return Err(format!("non-pure wheel tag `{tag}`"));
            }
        }
    }
    if !saw_tag {
        return Err("WHEEL metadata has no Tag line".to_string());
    }
    Ok(())
}

/// Top-level package dir/file a native member belongs to (the C-08 "full
/// module name" root), relative to the install root.
fn top_level_package(p: &Path, root: &Path) -> String {
    match p.strip_prefix(root) {
        Ok(rel) => {
            let mut comps = rel.components();
            match comps.next() {
                Some(c) => c.as_os_str().to_string_lossy().into_owned(),
                None => p.to_string_lossy().into_owned(),
            }
        }
        Err(_) => p.to_string_lossy().into_owned(),
    }
}

// ---------------------------------------------------------------------------
// F-STAGE (gh #440): per-dist purity partition for `add --pure`
// ---------------------------------------------------------------------------
//
// `check_pure` is all-or-nothing (C-11 total refusal). The `--pure` staging
// seam relaxes ONLY the refusal to a PRUNE: pure-python members of the
// resolved set are staged, native dists are named and left to the ce path.
// C-07 is never weakened: a native member that cannot be attributed to a
// dist (or is shared across verdicts) keeps the total refusal, and the
// pruned remainder is re-validated with the ORIGINAL `check_pure`.

/// Outcome of [`partition_pure`]: the refused native dists that were pruned
/// out of the staging tree (dist-info stem, short reason), in stable order.
#[derive(Debug)]
pub struct Pruned {
    pub skipped: Vec<(String, String)>,
}

/// A resolved dist inside a staged target tree: its `.dist-info` dir plus
/// the top-level entries its wheel owns.
struct Dist {
    /// dist-info dir name minus the suffix: `{name}-{version}`.
    stem: String,
    info_dir: std::path::PathBuf,
    /// Top-level entries claimed as owned by this dist.
    owned: Vec<String>,
}

/// Partition a staged install tree in place: prune the native dists'
/// top-level entries (dir + dist-info) out of `dir`, leaving only the pure
/// members. `Err(diag)` is the same APX-CEXT text as `check_pure` and means
/// the tree could NOT be safely partitioned (zero pure members, or a native
/// file not attributable to exactly one dist) — the caller keeps the C-11
/// total-refusal path.
pub fn partition_pure(dir: &Path) -> Result<Pruned, String> {
    // Whole-tree fast path: already pure => nothing to prune, no surprises.
    if check_pure(dir).is_ok() {
        return Ok(Pruned {
            skipped: Vec::new(),
        });
    }
    let top_entries: Vec<String> = match std::fs::read_dir(dir) {
        Ok(rd) => {
            let mut v: Vec<String> = rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        }
        Err(e) => {
            return Err(format!(
                "antipythony: cannot inspect {}: {e}",
                dir.display()
            ))
        }
    };
    // 1. Enumerate dists + their claimed top-level entries.
    let mut dists: Vec<Dist> = Vec::new();
    for entry in &top_entries {
        let Some(name) = entry.strip_suffix(".dist-info") else {
            continue;
        };
        let info_dir = dir.join(entry);
        let owned = claimed_top_levels(&info_dir, name, &top_entries);
        dists.push(Dist {
            stem: name.to_string(),
            info_dir,
            owned,
        });
    }
    // 2. Per-dist verdict: native by WHEEL tag or by an owned native file.
    let mut native: Vec<(&Dist, String)> = Vec::new(); // (dist, reason)
    let mut pure: Vec<&Dist> = Vec::new();
    for dist in &dists {
        match dist_native_reason(dir, dist) {
            Some(reason) => native.push((dist, reason)),
            None => pure.push(dist),
        }
    }
    // No dist-info at all but check_pure said dirty => the offender is not
    // attributable to any dist. C-07: refuse whole (the caller prints the
    // check_pure diagnostic).
    if pure.is_empty() || dists.is_empty() {
        return Err(check_pure(dir).expect_err("fast path already passed?"));
    }
    // 3. Shared claims across verdicts (namespace-package collisions): a
    //    top-level entry owned by both a pure and a native dist cannot be
    //    split by directory move. C-07: refuse whole.
    for (nd, reason) in &native {
        for pd in &pure {
            if nd
                .owned
                .iter()
                .any(|e| pd.owned.iter().any(|f| f == e) && !e.ends_with(".dist-info"))
            {
                let offender = nd
                    .owned
                    .iter()
                    .find(|e| pd.owned.iter().any(|f| f == *e))
                    .cloned()
                    .unwrap_or_default();
                return Err(cext_diagnostic(
                    &format!("{} [{reason}: shared with `{}`]", offender, pd.stem),
                    &nd.stem,
                ));
            }
        }
    }
    // 4. Prune: remove each native dist's owned top-level entries in place.
    let mut skipped: Vec<(String, String)> = Vec::new();
    for (dist, reason) in &native {
        let mut to_remove: Vec<String> = dist.owned.clone();
        let info_name = dist
            .info_dir
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !to_remove.iter().any(|e| *e == info_name) {
            to_remove.push(info_name);
        }
        for entry in &to_remove {
            let p = dir.join(entry);
            if p.exists() {
                let r = if p.is_dir() {
                    std::fs::remove_dir_all(&p)
                } else {
                    std::fs::remove_file(&p)
                };
                r.map_err(|e| {
                    format!(
                        "antipythony: cannot prune native entry {}: {e}",
                        p.display()
                    )
                })?;
            }
        }
        skipped.push((dist.stem.clone(), reason.clone()));
    }
    skipped.sort();
    // 5. Re-validate the remainder with the ORIGINAL all-or-nothing filter:
    //    a native member that escaped attribution must not sneak through.
    if let Err(diag) = check_pure(dir) {
        return Err(diag);
    }
    Ok(Pruned { skipped })
}

/// Top-level entries a dist owns. Primary source: `RECORD` (the wheel
/// manifest uv installs from) first path components. Fallbacks for sparse
/// fixtures: `top_level.txt`, then the conventional module dir named after
/// the dist (`-`/`.` -> `_`).
fn claimed_top_levels(info_dir: &Path, stem: &str, top_entries: &[String]) -> Vec<String> {
    let mut owned: Vec<String> = Vec::new();
    let claim = |rel: &str, owned: &mut Vec<String>| {
        if let Some(first) = rel.split('/').next() {
            let first = first.to_string();
            if !first.is_empty()
                && !first.ends_with(".dist-info")
                && top_entries.contains(&first)
                && !owned.contains(&first)
            {
                owned.push(first);
            }
        }
    };
    if let Ok(text) = std::fs::read_to_string(info_dir.join("RECORD")) {
        for line in text.lines() {
            if let Some(path) = line.split(',').next() {
                claim(path, &mut owned);
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(info_dir.join("top_level.txt")) {
        for line in text.lines() {
            claim(line.trim(), &mut owned);
        }
    }
    if owned.is_empty() {
        let module = stem
            .rsplit_once('-')
            .map(|(n, _)| n.replace(['-', '.'], "_"))
            .unwrap_or_else(|| stem.to_string());
        if top_entries.contains(&module) {
            owned.push(module);
        }
    }
    owned
}

/// Why this dist is native, or None if pure. Tag layer first (cheaper and
/// the shape real mixed resolves poison with), then an owned-file scan.
fn dist_native_reason(root: &Path, dist: &Dist) -> Option<String> {
    let wheel = dist.info_dir.join("WHEEL");
    if wheel.exists() {
        if let Err(bad_tag) = check_wheel_tags(&wheel) {
            return Some(bad_tag);
        }
    }
    let mut stack: Vec<std::path::PathBuf> = dist
        .owned
        .iter()
        .map(|e| root.join(e))
        .filter(|p| p.is_dir())
        .collect();
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "__pycache__" {
                    stack.push(p);
                }
            } else if native_member(&name) {
                let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy();
                return Some(format!("native component {rel}"));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F1 (memperf audit 2026-11-06): with MULTIPLE native offenders staged,
    /// the refusal must name the lexicographic-first by relative path —
    /// never a filesystem-order-dependent pick.
    #[test]
    fn check_pure_reports_lexicographic_first_offender() {
        let root = std::env::temp_dir().join(format!("apx_purity_f1_{}", std::process::id()));
        let pkg_a = root.join("apkg_a/lib");
        let pkg_z = root.join("zpkg_b/lib");
        std::fs::create_dir_all(&pkg_a).expect("purity.rs:166");
        std::fs::create_dir_all(&pkg_z).expect("purity.rs:167");
        std::fs::write(pkg_z.join("zfirst.so"), b"").expect("purity.rs:168");
        std::fs::write(pkg_a.join("asecond.dylib"), b"").expect("purity.rs:169");

        let err = check_pure(&root).expect_err("purity.rs:171");
        assert!(
            err.contains("apkg_a"),
            "diagnostic must name the lexicographic-first offender (apkg_a), got: {err}"
        );
        std::fs::remove_dir_all(&root).expect("purity.rs:176");
    }

    #[test]
    fn check_pure_clean_tree_is_ok() {
        let root = std::env::temp_dir().join(format!("apx_purity_ok_{}", std::process::id()));
        std::fs::create_dir_all(root.join("pkg/__pycache__")).expect("purity.rs:182");
        std::fs::write(root.join("pkg/mod.py"), b"x = 1").expect("purity.rs:183");
        std::fs::write(root.join("pkg/__pycache__/mod.pyc"), b"").expect("purity.rs:184");
        assert!(check_pure(&root).is_ok());
        std::fs::remove_dir_all(&root).expect("purity.rs:186");
    }

    /// gh #440: partition_pure prunes the native dist (dir + dist-info),
    /// keeps the pure dist, and reports the skip with a stable order.
    #[test]
    fn partition_pure_prunes_native_keeps_pure() {
        let root = std::env::temp_dir().join(format!("apx_part_ok_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        mk_dist(&root, "alpha", "1.0.0", "alpha", "py3-none-any", false);
        mk_dist(
            &root,
            "nativesub",
            "2.50.5",
            "nativesub",
            "cp314-cp314-macosx_11_0_arm64",
            true,
        );
        let pruned = partition_pure(&root).expect("mixed tree must partition");
        assert_eq!(
            pruned.skipped,
            vec![(
                "nativesub-2.50.5".to_string(),
                "non-pure wheel tag `cp314-cp314-macosx_11_0_arm64`".to_string()
            )],
            "skip list must name the pruned dist with its reason"
        );
        assert!(root.join("alpha").is_dir(), "pure member survives");
        assert!(!root.join("nativesub").exists(), "native dir pruned");
        assert!(root.join("alpha-1.0.0.dist-info").is_dir());
        assert!(!root.join("nativesub-2.50.5.dist-info").exists());
        assert!(check_pure(&root).is_ok(), "remainder is pure");
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    /// gh #440: an all-native tree has no pure subset => the C-11 Err path.
    #[test]
    fn partition_pure_all_native_returns_refusal() {
        let root = std::env::temp_dir().join(format!("apx_part_ng_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        mk_dist(
            &root,
            "nativesub",
            "2.50.5",
            "nativesub",
            "cp314-cp314-manylinux_x86_64",
            true,
        );
        let err = partition_pure(&root).expect_err("zero pure members must refuse");
        assert!(err.contains("APX-CEXT"), "refusal diagnostic: {err}");
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    /// gh #440: a tree that is already pure partitions to zero skips.
    #[test]
    fn partition_pure_all_pure_is_noop() {
        let root = std::env::temp_dir().join(format!("apx_part_pp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        mk_dist(&root, "alpha", "1.0.0", "alpha", "py3-none-any", false);
        let pruned = partition_pure(&root).expect("all-pure partitions trivially");
        assert!(pruned.skipped.is_empty());
        assert!(root.join("alpha").is_dir());
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    /// Build a staged dist in `root`: module dir + dist-info with the given
    /// WHEEL Tag; `native_file` also drops a `.so` inside the module dir.
    fn mk_dist(root: &Path, name: &str, ver: &str, module: &str, tag: &str, native_file: bool) {
        let pkg = root.join(module);
        std::fs::create_dir_all(&pkg).expect("mk_dist pkg");
        std::fs::write(pkg.join("__init__.py"), b"x = 1").expect("mk_dist init");
        if native_file {
            std::fs::write(pkg.join(format!("_native.{tag}.so")), b"ELF").expect("mk_dist so");
        }
        let info = root.join(format!("{name}-{ver}.dist-info"));
        std::fs::create_dir_all(&info).expect("mk_dist info");
        std::fs::write(
            info.join("METADATA"),
            format!("Metadata-Version: 2.1\nName: {name}\nVersion: {ver}\n"),
        )
        .expect("mk_dist meta");
        std::fs::write(
            info.join("WHEEL"),
            format!("Wheel-Version: 1.0\nRoot-Is-Purelib: true\nTag: {tag}\n"),
        )
        .expect("mk_dist wheel");
        std::fs::write(info.join("RECORD"), "").expect("mk_dist record");
    }
}
