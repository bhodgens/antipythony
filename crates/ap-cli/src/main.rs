#![forbid(unsafe_code)] // issue #18 ratchet: measured zero-unsafe crate (src/)
//! `antipythony` — the driver binary (Plan 04 CLI surface).
//!
//! Verbs (04.01 + 04.02):
//! ```text
//! antipythony new <name>            # scaffold: <name>.py + antipythony.toml
//! antipythony add <pkg|file:path>   # uv fetch (pure wheels only) + lock
//! antipythony run <file.py>         # tier-0 execute (deps on sys.path)
//! antipythony run --no-cache ...    # bypass the content-addressed cache
//! antipythony build <file.py> [-o out]  # (04.02) cached compile artifact
//! antipythony cache gc              # clear the build cache
//! ```
//!
//! `--tier 0` is the only execution mode (this binary IS tier-0; other modes
//! are rejected loudly so adaptive/binary gates cannot report green on
//! tier-0 output).

use std::io::Write;
use std::path::{Path, PathBuf};

mod build_ext;

fn main() {
    // 2026-11-06 OOM mitigation: in-process RSS self-guard on EVERY
    // interpreter process, so an unbounded-growth runtime bug aborts the
    // process instead of OOMing the machine (macOS has no OOM killer).
    // AP_MAX_RSS_GB overrides; default = 25% of physical RAM.
    ap_run::rss_guard::start();
    let args: Vec<String> = std::env::args().collect();
    let code = match run(&args) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("{msg}");
            1
        }
    };
    std::process::exit(code);
}

fn usage() -> i32 {
    eprintln!(
        "usage: antipythony <verb> [args]\n\
         \n\
         verbs:\n\
         \x20 new <name>                  scaffold <name>/ with antipythony.toml + <name>.py\n\
         \x20 add <pkg>                   fetch a pure-Python package via uv + lock it\n\
         \x20 add --pure <pkg>            same, but stage the pure members of a mixed resolve (gh #440)\n\
         \x20 run [--no-cache] <file.py>  execute (fetched deps join sys.path)\n\
         \x20 build <file.py> [-o out]    write the cached build artifact\n\
         \x20 build --wasm <file.py>       emit <stem>.wasm (Plan 03 backend)\n\
         \x20 build --pyc <file.py>        emit a CPython-3.14-loadable <stem>.pyc (#351)\n\
         \x20 build --hybrid <file.py>     native binary + embedded wasm payload (04.05)\n\
         \x20 build-ext <src.c> [-o out.so] [--emit-header]   compile a C extension against the antipythony headers (10.03)\n\
         \x20 host <module.wasm> [args]    run a .wasm via the built-in ap-host\n\
         \x20 cache gc                    clear the build cache\n\
         \n\
         \x20 --version                   print name + version (+ commit when built with AP_COMMIT_SHA)\n\
         \x20 --notices                   print the embedded THIRD_PARTY_NOTICES"
    );
    2
}

fn run(args: &[String]) -> Result<i32, String> {
    let mut i = 1;
    // Pre-scan for --tier / --tier-seam (accepted on every verb, forwarded
    // to execution). fp-rollout 03: the override spec is an explicit opt-in
    // seam; no default flips.
    let mut tier: Option<String> = None;
    let mut tier_seam: Option<String> = None;
    let mut perf = false;
    while i < args.len() {
        match args[i].as_str() {
            "--perf" => {
                // Amendment A-4 (gh #352): opt-in perf-mode profile.
                perf = true;
                i += 1;
            }
            "--tier" => {
                tier = Some(
                    args.get(i + 1)
                        .ok_or("antipythony: --tier requires a mode (0 | adaptive | bytecode)")?
                        .clone(),
                );
                i += 2;
            }
            other if other.starts_with("--tier=") => {
                tier = Some(other["--tier=".len()..].to_string());
                i += 1;
            }
            "--tier-seam" => {
                tier_seam = Some(
                    args.get(i + 1)
                        .ok_or("antipythony: --tier-seam requires a spec (tier:name,...))")?
                        .clone(),
                );
                i += 2;
            }
            other if other.starts_with("--tier-seam=") => {
                tier_seam = Some(other["--tier-seam=".len()..].to_string());
                i += 1;
            }
            _ => break,
        }
    }
    if let Some(mode) = &tier {
        if mode != "0" && mode != "bytecode" {
            return Err(format!(
                "antipythony: --tier {mode} is not implemented; this binary runs tier-0 or \
                 the flat-bytecode tier (--tier 0 | --tier bytecode, or omit --tier)"
            ));
        }
    }

    let verb = args.get(i).map(|s| s.as_str());
    // args[i + 1..] panics when i == args.len() (bare `antipythony` with no
    // verb) — clamp the range so verb=None reaches the usage arm instead.
    let rest_start = (i + 1).min(args.len());
    let rest: Vec<&str> = args[rest_start..].iter().map(|s| s.as_str()).collect();
    match verb {
        // No verb (or only flags): print usage instead of panicking on the
        // empty-args slice index (found when writing the README quick-start).
        None => Ok(usage()),
        Some("") | Some("--help") | Some("-h") => Ok(usage()),
        // D1 flags (leaf D13): `--version` / `--notices` in verb position;
        // accepted in verb position ONLY (separate functions in notices.rs
        // to stay out of the 04.05 agent's main.rs verb-addition lanes).
        Some("--version") | Some("version") | Some("-V") => Ok(ap_cli::notices::cmd_version()),
        Some("--notices") | Some("notices") => Ok(ap_cli::notices::cmd_notices()),
        Some("new") => cmd_new(&rest),
        Some("add") => cmd_add(&rest),
        Some("run") => cmd_run(&rest, false, tier.as_deref(), tier_seam.as_deref(), perf),
        Some("build") => cmd_build(&rest),
        Some("build-ext") => build_ext::build_ext(&rest).map(|_| 0),
        Some("cache") => cmd_cache(&rest),
        Some("host") => cmd_host(&rest),
        // Single-file legacy form: `antipythony file.py` (02.02 seam).
        Some(other) if other.ends_with(".py") => {
            let r2: Vec<&str> = vec![other];
            cmd_run(&r2, false, tier.as_deref(), tier_seam.as_deref(), perf)
        }
        Some(other) if other != "run" && rest.iter().any(|a| a.ends_with(".py")) => {
            // `--tier 0 file.py` fell through the pre-scan into verb position.
            let r2: Vec<&str> = std::iter::once(other).chain(rest.iter().copied()).collect();
            cmd_run(&r2, false, tier.as_deref(), tier_seam.as_deref(), perf)
        }
        Some(other) => {
            eprintln!("antipythony: unexpected argument '{other}'");
            Ok(usage())
        }
    }
}

// ---------------------------------------------------------------------------
// new
// ---------------------------------------------------------------------------

fn cmd_new(rest: &[&str]) -> Result<i32, String> {
    let name = rest.first().ok_or("usage: antipythony new <name>")?;
    let dir = ap_pack::project::new_project(Path::new("."), name)?;
    println!("created {} (antipythony.toml, {name}.py)", dir.display());
    Ok(0)
}

// ---------------------------------------------------------------------------
// add — the 04.01 uv fetch + lock
// ---------------------------------------------------------------------------

fn cmd_add(rest: &[&str]) -> Result<i32, String> {
    // `--no-deps` form: `antipythony add --no-deps "<req> <req> ..."` installs
    // exactly the named requirements (space-separated uv specs) without
    // transitive resolution. Escape hatch for ecosystems whose uv closure
    // contains platform wheels antipythony must refuse (e.g. scrapy ->
    // lxml/brotli/cryptography): the caller pins the pure subset. The purity
    // filter still runs — anything C-flavored still fails loud (C-11).
    // `--pure` form (gh #440, F-STAGE): relax the C-11 *total refusal* to a
    // *prune* — stage the pure-python members of the mixed resolve, name the
    // refused native dists as `APX-PURE-SKIP: <dist> (<reason>)` on stderr,
    // and leave the native part to the ce path. C-07 stays intact: native
    // code never enters the cache, and un-partitionable trees still refuse
    // whole. Without the flag, behavior is byte-identical to today.
    let mut no_deps = false;
    let mut pure_mode = false;
    let mut rest = rest;
    loop {
        match rest.first() {
            Some(&"--no-deps") if !no_deps => {
                no_deps = true;
                rest = &rest[1..];
            }
            Some(&"--pure") if !pure_mode => {
                pure_mode = true;
                rest = &rest[1..];
            }
            _ => break,
        }
    }
    let spec = rest.first().ok_or(
        "usage: antipythony add [--no-deps] [--pure] <package | req-list | file:<path | .whl>>",
    )?;
    // File-path argument forms: a bare path to a wheel/dir, or `file:<path>`
    // (G-6: the offline form the test track assumes; uv's own convention).
    let uv_spec: String = normalize_spec(spec);

    // Project dir: cwd must be one (or inside one). `new` creates it.
    let proj = ap_pack::manifest::find_project_dir(Path::new("."))
        .ok_or("antipythony: no antipythony.toml here (run `antipythony new <name>` first)")?;
    let mut manifest = ap_pack::manifest::read_manifest(&proj)?.unwrap_or_default();

    // uv version probe FIRST so a uv-absent environment fails with the
    // helpful error before anything is fetched (T-14 missing-uv test).
    let version = ap_pack::uv::uv_version()?;

    // Stage into a temp dir INSIDE the cache root (same volume => atomic
    // rename), inspect for native components, promote only if pure.
    let staging = staging_dir()?;
    let staged = if no_deps {
        ap_pack::uv::install_staged_no_deps(&uv_spec, &staging)?
    } else {
        ap_pack::uv::install_staged(&uv_spec, &staging)?
    };
    // gh #440: with --pure a mixed resolve PRUNES (stage the pure subset,
    // name the native dists on stderr); without it, C-11 total refusal is
    // byte-identical to the pre-flag behavior.
    let mut pruned_skips: Vec<(String, String)> = Vec::new();
    if let Err(diag) = ap_pack::purity::check_pure(&staged.dir) {
        if !pure_mode {
            // C-11: total refusal — nothing enters the cache, lock, or manifest.
            let _ = std::fs::remove_dir_all(&staged.dir);
            return Err(diag);
        }
        match ap_pack::purity::partition_pure(&staged.dir) {
            Ok(pruned) => {
                pruned_skips = pruned.skipped;
                for (dist, reason) in &pruned_skips {
                    eprintln!("APX-PURE-SKIP: {dist} ({reason})");
                }
            }
            Err(diag) => {
                // Un-partitionable (zero pure members / unattributable
                // native file): C-11 total refusal stands.
                let _ = std::fs::remove_dir_all(&staged.dir);
                return Err(diag);
            }
        }
    }
    // The lock pins + summary must reflect what actually got staged: drop
    // the pruned dists (skip stems are `{name}-{version}`, matching the
    // METADATA Name via the `{name}-` prefix).
    let staged_installed: Vec<(String, String)> = if pruned_skips.is_empty() {
        staged.installed.clone()
    } else {
        staged
            .installed
            .iter()
            .filter(|(name, _ver)| {
                !pruned_skips
                    .iter()
                    .any(|(skip, _)| skip.starts_with(&format!("{name}-")))
            })
            .cloned()
            .collect()
    };

    // Promote into the live site-packages.
    let Some(sp) = ap_pack::cache::site_packages_dir() else {
        return Err("antipythony: no cache root (HOME unset?)".to_string());
    };
    std::fs::create_dir_all(&sp)
        .map_err(|e| format!("antipythony: cannot create {}: {e}", sp.display()))?;
    // Merge staging contents into site-packages (uv itself is idempotent on
    // re-add; the merge keeps multiple adds of different packages working).
    merge_dirs(&staged.dir, &sp)?;
    let _ = std::fs::remove_dir_all(&staged.dir);

    // Record: manifest [[dependency]] + lock [[package]] pins.
    let dep_name = display_name(spec);
    if !manifest.dependencies.iter().any(|d| d.name == dep_name) {
        manifest.dependencies.push(ap_pack::manifest::Dep {
            name: dep_name.clone(),
            source: "file-cache".to_string(),
        });
    }
    ap_pack::manifest::write_manifest(&proj, &manifest)?;

    let mut lock = ap_pack::manifest::read_lock(&proj)?.unwrap_or(ap_pack::manifest::Lockfile {
        lock_version: 1,
        created_by: "uv".to_string(),
        packages: Vec::new(),
    });
    for (name, ver) in &staged_installed {
        match lock.packages.iter_mut().find(|p| &p.name == name) {
            Some(p) => p.version = ver.clone(),
            None => lock.packages.push(ap_pack::manifest::LockedPkg {
                name: name.clone(),
                version: ver.clone(),
            }),
        }
    }
    ap_pack::manifest::write_lock(&proj, &lock)?;

    println!(
        "added {dep_name} ({})",
        staged_installed
            .iter()
            .map(|(n, v)| format!("{n}=={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("resolved with {}", version);
    Ok(0)
}

/// `file:/abs/path`, `file:rel`, bare `/abs`, bare `./rel`, bare `.whl` and
/// bare package names all normalize to a uv requirement spec.
fn normalize_spec(spec: &str) -> String {
    if let Some(p) = spec.strip_prefix("file:") {
        return p.to_string();
    }
    // Bare name w/o path separators or extension: registry spec, as-is.
    if !spec.contains('/') && !spec.ends_with(".whl") && !spec.starts_with('.') {
        return spec.to_string();
    }
    spec.to_string()
}

fn display_name(spec: &str) -> String {
    let s = spec.strip_prefix("file:").unwrap_or(spec);
    let base = Path::new(s)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| s.to_string());
    match base.rfind('-') {
        // wheel filename {name}-{ver}-...whl -> name part
        Some(idx) if base.ends_with(".whl") => base[..idx].to_string(),
        _ => {
            if let Some(stripped) = base.strip_suffix(".whl") {
                stripped.split('-').next().unwrap_or(stripped).to_string()
            } else {
                base
            }
        }
    }
}

/// Staging dir: <cache>/staging-<pid>-<nanos> (unique per add, same volume).
fn staging_dir() -> Result<PathBuf, String> {
    let root = ap_pack::cache::cache_root().ok_or("antipythony: no cache root (HOME unset?)")?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Ok(root.join(format!("staging-{}-{nanos}", std::process::id())))
}

/// Promote staging contents into `dst` by MOVING entries (F3, audit
/// 2026-11-06-memperf-bughunt): staging lives inside the cache root (same
/// volume — that's the whole reason `staging_dir()` puts it there), so each
/// top-level entry is an atomic `rename`, not a full-tree copy. The old
/// recursive `std::fs::copy` double-copied every wheel we ever added.
///
/// Semantics preserved exactly (the merged file set + bytes are identical
/// to the old copy-merge):
/// * destination absent → whole entry renamed (dirs keep their tree shape);
/// * collision of two dirs (re-add of the same package: `six/`,
///   `six-*.dist-info/`) → recursive merge, same as before;
/// * file over existing file → overwrite (`rename` replaces atomically,
///   where `copy` overwrote byte-wise — same end state);
/// * EXDEV (cross-volume, e.g. ANTIPTYHONY_CACHE on another fs) → fall back
///   to the old recursive copy for that entry.
fn merge_dirs(src: &Path, dst: &Path) -> Result<(), String> {
    // Entry-not-exists fast path first, then collide-merge below.
    if !dst.exists() {
        match std::fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                return copy_tree(src, dst);
            }
            Err(_) if dst.exists() && src.is_dir() && dst.is_dir() => {
                // Lost a race with a concurrent add that created dst;
                // fall through to the merge path below.
            }
            Err(e) => return Err(format!("cannot move {}: {e}", src.display())),
        }
    }
    if src.is_dir() && dst.is_dir() {
        for e in std::fs::read_dir(src)
            .map_err(|e| format!("cannot read {}: {e}", src.display()))?
            .flatten()
        {
            merge_dirs(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(())
    } else if !src.is_dir() {
        match std::fs::rename(src, dst) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                std::fs::copy(src, dst)
                    .map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
                Ok(())
            }
            Err(e) => Err(format!("cannot move {}: {e}", src.display())),
        }
    } else {
        // dir onto an existing file: the old code failed here too
        // (create_dir_all on a file path). Keep failing loudly.
        Err(format!(
            "cannot merge dir {} onto non-dir {}",
            src.display(),
            dst.display()
        ))
    }
}

/// EXDEV fallback: the pre-F3 recursive copy-merge, byte-for-byte behavior
/// retained for cross-volume staging/cache roots.
fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("cannot create {}: {e}", dst.display()))?;
    for e in std::fs::read_dir(src)
        .map_err(|e| format!("cannot read {}: {e}", src.display()))?
        .flatten()
    {
        let from = e.path();
        let to = dst.join(e.file_name());
        if from.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)
                .map_err(|e| format!("cannot copy {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// run
// ---------------------------------------------------------------------------

fn cmd_run(
    rest: &[&str],
    _wasm: bool,
    tier: Option<&str>,
    tier_seam: Option<&str>,
    perf: bool,
) -> Result<i32, String> {
    let mut path: Option<String> = None;
    let mut no_cache = false;
    let mut wasm = false;
    // Flags-after-verb acceptance (gh #71-adjacent harness contract): the
    // t08 tier harness builds `<impl> run --tier 0 <script>` — the pre-scan
    // above `run()` only covers flags BEFORE the verb. Accept the same
    // flags here and let the PRE-VERB value win when both are present
    // (earlier flag wins; this local default fills the common case).
    let mut tier = tier.map(|s| s.to_string());
    let mut tier_seam = tier_seam.map(|s| s.to_string());
    let mut perf = perf;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "--no-cache" => no_cache = true,
            "--perf" => {
                // Amendment A-4 (gh #352): flags-after-verb acceptance.
                // NOTE: the shared `i += 1` after the match owns the
                // advance — no inner increment (double-advance swallowed
                // the path argument, found by probe).
                perf = true;
            }
            "--tier" => {
                tier = Some(
                    rest.get(i + 1)
                        .ok_or("antipythony: --tier requires a mode (0 | bytecode)")?
                        .to_string(),
                );
                i += 1;
            }
            other if other.starts_with("--tier=") => {
                tier = Some(other["--tier=".len()..].to_string());
            }
            "--tier-seam" => {
                tier_seam = Some(
                    rest.get(i + 1)
                        .ok_or("antipythony: --tier-seam requires a spec")?
                        .to_string(),
                );
                i += 1;
            }
            other if other.starts_with("--tier-seam=") => {
                tier_seam = Some(other["--tier-seam=".len()..].to_string());
            }
            // 04.04: compile to wasm + execute via the embedded ap-host
            // (the Plan-04 CLI surface row; NOT the native tier-0 path —
            // the wasm backend's supported slice applies, fail-loud).
            "--wasm" => {
                wasm = true;
                i += 1;
                continue;
            }
            other if path.is_none() => path = Some(other.to_string()),
            other => return Err(format!("antipythony: unexpected argument '{other}'")),
        }
        i += 1;
    }
    let Some(path) = path else {
        return Err("usage: antipythony run [--no-cache] <file.py>".to_string());
    };
    let source = std::fs::read_to_string(&path)
        .map_err(|e| format!("antipythony: cannot read {path}: {e}"))?;

    // ---- 04.04: `run --wasm` = compile to wasm + execute via ap-host ----
    // No content-addressed cache interaction (the 04.02 cache keys the
    // NATIVE backend; a wasm cache key lands with the Plan-04 cache
    // extension, tracked in docs/run-wasm-anywhere.md).
    if wasm {
        let wasm_bytes = PathBuf::from(std::env::temp_dir()).join(format!(
            "aprun-wasm-{}-{}",
            std::process::id(),
            std::process::id()
        ));
        ap_cli::wasm::build_wasm(&source, &path, &wasm_bytes)?;
        let bytes = std::fs::read(&wasm_bytes).map_err(|e| format!("antipythony: {e}"))?;
        let _ = std::fs::remove_file(&wasm_bytes);
        let mut opts = ap_host::RunOptions::new();
        opts.argv0 = Some(path.clone());
        match ap_host::run_with_options(&bytes, &opts) {
            Ok(out) => {
                print!("{}", out.stdout);
                eprint!("{}", out.stderr);
                return Ok(out.exit_code.clamp(0, 255));
            }
            Err(e) => return Err(format!("ap-host: {e}")),
        }
    }

    // Content-addressed cache (04.02): key = (input bytes, lockfile bytes,
    // toolchain, backend, opt level). `--no-cache` bypasses both read and
    // write. The artifact is the compiled-module marker today (tier-0
    // re-executes the source; 02.06 AoT replaces the payload).
    //
    // B4 (audit 2026-11-06-memperf-bughunt): the cache entry dir is now
    // probed for a `compiled.bin` payload — a future serialized
    // `ap_ir::Module` + `ScopeInfoModule` (see docs/compile-cache-design.md
    // for the format decision). When present and key-matched, tier-0 can
    // skip parse+lower; until that importer-side consumer lands, a
    // key-matched hit is reported and we still fall through to re-parse
    // (the seam, not yet a behavior change — byte-exact output is
    // unchanged either way).
    let script_dir = Path::new(&path)
        .parent()
        .map(|p| {
            // `app.py` yields parent "" — absolutize so upward manifest
            // discovery walks the real directories.
            if p.as_os_str().is_empty() {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            } else {
                p.to_path_buf()
            }
        })
        .unwrap_or_else(|| PathBuf::from("."));
    let lock_bytes = ap_pack::manifest::find_project_dir(&script_dir)
        .and_then(|d| std::fs::read(d.join(ap_pack::manifest::LOCK_FILE)).ok())
        .unwrap_or_default();
    let key = ap_pack::cache::build_key(
        source.as_bytes(),
        &lock_bytes,
        env!("CARGO_PKG_VERSION"),
        "native",
        2,
    );
    let mut cache_entry: Option<PathBuf> = None;
    if !no_cache {
        if let Some(dir) = ap_pack::cache::entry_dir(&key) {
            // B4 read-back seam: a `compiled.bin` payload whose embedded
            // key matches is a serialized-IR HIT. The importer-side
            // consumer (deserialize -> ap_ir::Module + ScopeInfoModule,
            // skip parse+lower) is the other half of B4 and is NOT in this
            // file's ownership; until it lands we probe, surface the hit
            // under AP_DEBUG_CACHE, and fall through to tier-0 re-parse so
            // behavior and output bytes are unchanged.
            if let Some(payload) = ap_pack::cache::compiled_hit(&dir, &key) {
                if std::env::var_os("AP_DEBUG_CACHE").is_some() {
                    eprintln!(
                        "antipythony: compile-cache hit {} (payload not yet consumed — \
                         see docs/compile-cache-design.md)",
                        payload.display()
                    );
                }
            }
            let marker = dir.join("artifact");
            if marker.exists() {
                cache_entry = Some(marker);
            } else {
                let _ = std::fs::write(&marker, source.as_bytes());
                cache_entry = Some(marker);
            }
        }
    }
    // `cache_entry` keeps the entry dir alive for gc accounting and marks
    // the key as populated; execution below is tier-0 re-parse (B4 seam).
    let _ = cache_entry;

    // The tier-0 interpreter consumes ~50KB of native stack per Python frame
    // (recursion_limit 1000 needs ~50MB): run the module on a dedicated
    // thread with a 256MB stack (same contract as ap-run-eval).
    // s016/s023: absolutize the script path — CPython 3.11+ absolutizes
    // __main__.__file__ (warning filenames / linecache keys carry the
    // absolute path) but does NOT resolve symlinks: the INVOKED path with
    // a cwd prefix is what CPython reports (/tmp/x.py stays /tmp/x.py on
    // macOS where /tmp -> /private/tmp). canonicalize() would resolve the
    // symlink and diverge. std::path::absolute has the exact CPython
    // semantics (lexical absolutization, no symlink resolution).
    let script_path = std::path::absolute(&path)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.clone());
    let tier_owned = tier.map(|s| s.to_string());
    let tier_seam_owned = tier_seam.map(|s| s.to_string());
    let perf_owned = perf;
    let exit_code = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || {
            // t5-scalar R32 — the deliberate-lifetime mint auditor (env-gated,
            // read-only): sizes the pin-for-process-lifetime face's leak bound
            // (registry entries + the estimated pinned bytes). Runs on the
            // interpreter thread right BEFORE the module executes (a crash
            // mid-run would otherwise kill the report; the count is monotone
            // — post-run reads would only grow it).
            if std::env::var_os("APX_CE_R32_MINTS").is_some() {
                let (n, bytes) = ap_run::ce_bridge::mint_pin_report();
                eprintln!(
                    "[t5scalar] R32 mint pin: {n} registry entries, ~{bytes} bytes pinned (leak-by-design)"
                );
            }
            // fast-path leaf 02: forward the pre-scanned --tier into
            // run_module's init seam (thread_local — set ON the interpreter
            // thread, same discipline as ap_run_eval's spawned closure).
            match tier_owned.as_deref() {
                Some("0") => ap_run::tier_flag::set("0"),
                Some("bytecode") => ap_run::tier_flag::set("bytecode"),
                Some("adaptive") | Some("jit") => ap_run::tier_flag::set("adaptive"),
                _ => {}
            }
            // fp-rollout 03: explicit per-function override spec (consumed
            // inside run_module's exec_module seam).
            if let Some(spec) = &tier_seam_owned {
                std::env::set_var("APX_TIER_SEAM_OVERRIDE", spec);
            }
            // Amendment A-4 (gh #352): forward --perf into run_module's
            // init seam (thread_local — set ON the interpreter thread,
            // same discipline as the tier flag above).
            if perf_owned {
                ap_run::perf_flag::set();
            }
            let mut out = std::io::stdout();
            let mut err = std::io::stderr();
            let outcome = ap_run::run_module(&source, &script_path, &mut out, &mut err);
            let _ = out.flush();
            let _ = err.flush();
            outcome.exit_code
        })
        .map_err(|e| format!("antipythony: spawn interpreter thread: {e}"))?
        .join()
        .unwrap_or(134); // match a crash exit if the thread panics
    Ok(exit_code)
}

// ---------------------------------------------------------------------------
// build
// ---------------------------------------------------------------------------

fn cmd_build(rest: &[&str]) -> Result<i32, String> {
    let mut path: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut target: Option<ap_codegen_native::aot::AotTarget> = None;
    let mut wasm = false;
    let mut hybrid = false;
    let mut pyc = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            // 04.04: the wasm distribution shape. Mutually exclusive with the
            // native AoT flags by inspection (-o/--target/--wasm parsing).
            "--wasm" => {
                wasm = true;
                i += 1;
                continue;
            }
            // #351: the CPython-3.14 .pyc distribution shape.
            "--pyc" => {
                pyc = true;
                i += 1;
                continue;
            }
            // 04.05: the hybrid shape — native binary + embedded wasm
            // payload + embedded-host execution behind flags. Mutually
            // exclusive with --wasm (one artifact type per invocation);
            // checked after parsing below.
            "--hybrid" => {
                hybrid = true;
                i += 1;
                continue;
            }
            "-o" => {
                out = Some(PathBuf::from(
                    rest.get(i + 1)
                        .ok_or("antipythony: -o requires a path")?
                        .to_string(),
                ));
                i += 2;
                continue;
            }
            "--target" => {
                let v = rest
                    .get(i + 1)
                    .ok_or("antipythony: --target requires a triple (macos | linux-musl)")?;
                let t = ap_codegen_native::aot::AotTarget::parse(v).ok_or_else(|| {
                    format!("antipythony: unknown --target '{v}' (supported: macos, linux-musl)")
                })?;
                // Fail loudly on a missing toolchain (no silent fallback).
                if t == ap_codegen_native::aot::AotTarget::LinuxMusl
                    && which("musl-gcc").is_none()
                    && which("x86_64-linux-musl-gcc").is_none()
                    && which("musl-clang").is_none()
                {
                    return Err(
                        "antipythony: --target linux-musl needs a musl cross toolchain \
                         (musl-gcc / musl-clang on PATH) — not found; install one or build \
                         with --target macos"
                            .to_string(),
                    );
                }
                target = Some(t);
                i += 2;
                continue;
            }
            other => {
                if path.is_some() {
                    return Err(format!("antipythony: unexpected argument '{other}'"));
                }
                path = Some(other.to_string());
            }
        }
        i += 1;
    }
    let Some(path) = path else {
        return Err("usage: antipythony build <file.py> [-o out] [--target <triple>]\n       antipythony build --wasm <file.py> [-o out.wasm]\n       antipythony build --hybrid <file.py> [-o out]".to_string());
    };

    // --wasm and --hybrid select one artifact type per invocation. Reject the
    // combination BEFORE either branch runs: the wasm branch returns early, so
    // a guard placed inside the hybrid branch below is unreachable.
    if wasm && hybrid {
        return Err("antipythony: build: --hybrid and --wasm are mutually exclusive".to_string());
    }
    if pyc && (wasm || hybrid) {
        return Err(
            "antipythony: build: --pyc is mutually exclusive with --wasm/--hybrid".to_string(),
        );
    }

    // ---- #351: the CPython-3.14 .pyc distribution shape ----
    if pyc {
        let source = std::fs::read_to_string(&path)
            .map_err(|e| format!("antipythony: cannot read {path}: {e}"))?;
        let out_path = out.unwrap_or_else(|| {
            Path::new(&path)
                .file_stem()
                .map(|s| PathBuf::from(s).with_extension("pyc"))
                .unwrap_or_else(|| PathBuf::from("app.pyc"))
        });
        ap_cli::pyc::build_pyc(&source, &path, &out_path)?;
        println!("built {} (pyc)", out_path.display());
        return Ok(0);
    }

    // ---- 04.04: the wasm distribution shape ----
    if wasm {
        let source = std::fs::read_to_string(&path)
            .map_err(|e| format!("antipythony: cannot read {path}: {e}"))?;
        let out_path = out.unwrap_or_else(|| {
            Path::new(&path)
                .file_stem()
                .map(|s| PathBuf::from(s).with_extension("wasm"))
                .unwrap_or_else(|| PathBuf::from("app.wasm"))
        });
        ap_cli::wasm::build_wasm(&source, &path, &out_path)?;
        println!("built {} (wasm)", out_path.display());
        return Ok(0);
    }
    if hybrid {
        let source = std::fs::read_to_string(&path)
            .map_err(|e| format!("antipythony: cannot read {path}: {e}"))?;
        let out_path = out.unwrap_or_else(|| {
            Path::new(&path)
                .file_stem()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("app"))
        });
        let script_dir = Path::new(&path)
            .parent()
            .map(|p| {
                if p.as_os_str().is_empty() {
                    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                } else {
                    p.to_path_buf()
                }
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let lock_bytes = ap_pack::manifest::find_project_dir(&script_dir)
            .and_then(|d| std::fs::read(d.join(ap_pack::manifest::LOCK_FILE)).ok())
            .unwrap_or_default();
        // backend key "hybrid": a hybrid rebuild never collides with a
        // plain native entry for the same source (different CRT + extra
        // object => different artifact).
        let key = ap_pack::cache::build_key(
            source.as_bytes(),
            &lock_bytes,
            env!("CARGO_PKG_VERSION"),
            "hybrid-aot",
            2,
        );
        let build_dir = ap_pack::cache::entry_dir(&key).unwrap_or_else(|| {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            std::env::temp_dir().join(format!("apbuild-{}-{nanos}", std::process::id()))
        });
        std::fs::create_dir_all(&build_dir)
            .map_err(|e| format!("antipythony: build dir {}: {e}", build_dir.display()))?;
        let t = target.unwrap_or(ap_codegen_native::aot::AotTarget::MacosNative);
        ap_cli::build::build_hybrid_binary(&source, &path, &out_path, t, &build_dir)?;
        println!(
            "built {} (hybrid: native + embedded wasm)",
            out_path.display()
        );
        return Ok(0);
    }

    let source = std::fs::read_to_string(&path)
        .map_err(|e| format!("antipythony: cannot read {path}: {e}"))?;
    let script_dir = Path::new(&path)
        .parent()
        .map(|p| {
            if p.as_os_str().is_empty() {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            } else {
                p.to_path_buf()
            }
        })
        .unwrap_or_else(|| PathBuf::from("."));
    let lock_bytes = ap_pack::manifest::find_project_dir(&script_dir)
        .and_then(|d| std::fs::read(d.join(ap_pack::manifest::LOCK_FILE)).ok())
        .unwrap_or_default();
    let key = ap_pack::cache::build_key(
        source.as_bytes(),
        &lock_bytes,
        env!("CARGO_PKG_VERSION"),
        "native-aot",
        2,
    );
    let out_path = out.unwrap_or_else(|| {
        Path::new(&path)
            .file_stem()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("app"))
    });
    // Build staging: the content-addressed cache entry holds the program
    // object + the build log (identical input -> identical staging, the
    // 04.02 reproducibility seam).
    let build_dir = ap_pack::cache::entry_dir(&key).unwrap_or_else(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("apbuild-{}-{nanos}", std::process::id()))
    });
    std::fs::create_dir_all(&build_dir)
        .map_err(|e| format!("antipythony: build dir {}: {e}", build_dir.display()))?;
    let t = target.unwrap_or(ap_codegen_native::aot::AotTarget::MacosNative);
    // PERF-R1 ghoist: the AOT build process never runs ap-run's tier init,
    // so the APX_NO_GHOIST knob is read HERE too (the same once-per-process
    // pattern; a build with the knob set lowers with the pass disabled).
    ap_codegen_native::ghoist::set_ghoist_kill_switch(
        std::env::var("APX_NO_GHOIST").as_deref() == Ok("1"),
    );
    ap_cli::build::build_binary(&source, &path, &out_path, t, &build_dir)?;
    println!("built {} ({t:?})", out_path.display());
    Ok(0)
}

/// Minimal PATH probe (no out-of-crate dep for one lookup).
fn which(prog: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(prog))
        .find(|cand| cand.is_file())
}

// ---------------------------------------------------------------------------
// host — run a .wasm through the embedded ap-host (04.04 install story)
// ---------------------------------------------------------------------------

/// Parsed `antipythony host` request. gh #114 (G06): the cursor discipline
/// lives in a pure function (`parse_host_args`) so the option/positional
/// interleaving is unit-testable without spawning the interpreter.
#[derive(Debug)]
struct HostRequest {
    module: String,
    args: Vec<String>,
    env: Vec<(String, String)>,
    argv0: Option<String>,
    capture_cap: usize,
}

const HOST_USAGE: &str = "usage: antipythony host <module.wasm> [--arg a] [--env K=V] \
                          [--argv0 name] [--cap n] [args...]";

fn parse_host_args(rest: &[&str]) -> Result<HostRequest, String> {
    // The `run` verb is optional sugar in ap-host (`ap-host run x.wasm` ==
    // `ap-host x.wasm`) — mirror it so both spellings work identically.
    let rest = match rest.first() {
        Some(&"run") => &rest[1..],
        _ => rest,
    };
    let mut wasm_path: Option<String> = None;
    let mut args: Vec<String> = Vec::new();
    let mut env: Vec<(String, String)> = Vec::new();
    let mut argv0: Option<String> = None;
    let mut cap: usize = 262_144;
    let mut i = 0;
    while i < rest.len() {
        // gh #114: advance EXACTLY once per consumed token — the option arms
        // consume flag+value (i += 2), the positional arms consume one token
        // (i += 1). The previous shape advanced i by 2 inside an option arm
        // and then again in a shared tail when the NEXT token was positional,
        // silently dropping it (`host --cap 10 app.wasm` lost the module and
        // returned usage; `host app.wasm --arg one two` dropped `two`).
        match rest[i] {
            "--arg" => {
                args.push(
                    rest.get(i + 1)
                        .ok_or("antipythony host: --arg needs a value")?
                        .to_string(),
                );
                i += 2;
            }
            "--env" => {
                let kv = rest
                    .get(i + 1)
                    .ok_or("antipythony host: --env needs K=V")?
                    .to_string();
                let (k, v) = kv
                    .split_once('=')
                    .ok_or(format!("antipythony host: --env: {kv:?} is not K=V"))?;
                env.push((k.to_string(), v.to_string()));
                i += 2;
            }
            "--argv0" => {
                argv0 = Some(
                    rest.get(i + 1)
                        .ok_or("antipythony host: --argv0 needs a value")?
                        .to_string(),
                );
                i += 2;
            }
            "--cap" => {
                cap = rest
                    .get(i + 1)
                    .ok_or("antipythony host: --cap needs a value")?
                    .parse::<usize>()
                    .map_err(|_| "antipythony host: --cap is not a byte count".to_string())?;
                i += 2;
            }
            other if wasm_path.is_none() => {
                wasm_path = Some(other.to_string());
                i += 1;
            }
            other => {
                args.push(other.to_string());
                i += 1;
            }
        }
    }
    let Some(module) = wasm_path else {
        return Err(HOST_USAGE.to_string());
    };
    Ok(HostRequest {
        module,
        args,
        env,
        argv0,
        capture_cap: cap,
    })
}

/// `antipythony host <module.wasm> [args...]` — the ap-host runner reachable
/// under the main CLI's name for users who only installed `antipythony`
/// (docs/run-wasm-anywhere.md's "no separate binary" path). The standalone
/// `ap-host` binary (same crate, `cargo build -p ap-host`) stays the
/// canonical shipped runner; this verb forwards to the SAME library entry so
/// the observable behavior (byte-exact stdout/stderr, rc propagation, the
/// 126/127 refusal codes) is identical in both shapes.
fn cmd_host(rest: &[&str]) -> Result<i32, String> {
    let req = parse_host_args(rest)?;
    let path = req.module;
    let bytes =
        std::fs::read(&path).map_err(|e| format!("antipythony host: cannot read {path}: {e}"))?;
    let mut opts = ap_host::RunOptions::new();
    opts.capture_cap = req.capture_cap;
    opts.args = req.args;
    opts.env = req.env;
    opts.argv0 = Some(req.argv0.unwrap_or_else(|| {
        Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone())
    }));
    match ap_host::run_with_options(&bytes, &opts) {
        Ok(out) => {
            print!("{}", out.stdout);
            eprint!("{}", out.stderr);
            Ok(out.exit_code.clamp(0, 255))
        }
        Err(e) => Err(format!("ap-host: {e}")),
    }
}

#[cfg(test)]
mod host_parse_tests {
    use super::parse_host_args;

    // gh #114 regression pins: option arms must NOT swallow the token after
    // their value (the old shared-tail double-advance dropped positionals).
    #[test]
    fn option_before_module_keeps_module() {
        let r = parse_host_args(&["--cap", "10", "app.wasm"]).expect("parses");
        assert_eq!(r.module, "app.wasm");
        assert_eq!(r.capture_cap, 10);
        assert!(r.args.is_empty());
    }

    #[test]
    fn args_after_option_keep_every_positional() {
        let r = parse_host_args(&["app.wasm", "--arg", "one", "two"]).expect("parses");
        assert_eq!(r.module, "app.wasm");
        assert_eq!(r.args, ["one".to_string(), "two".to_string()]);
    }

    #[test]
    fn interleaved_options_and_positionals() {
        let r = parse_host_args(&[
            "--arg", "a", "mod.wasm", "--env", "K=V", "b", "--argv0", "prog", "c",
        ])
        .expect("parses");
        assert_eq!(r.module, "mod.wasm");
        assert_eq!(r.args, ["a".to_string(), "b".to_string(), "c".to_string()]);
        assert_eq!(r.env, [("K".to_string(), "V".to_string())]);
        assert_eq!(r.argv0.as_deref(), Some("prog"));
    }

    #[test]
    fn run_verb_sugar_still_stripped() {
        let r = parse_host_args(&["run", "--cap", "8", "x.wasm"]).expect("parses");
        assert_eq!(r.module, "x.wasm");
        assert_eq!(r.capture_cap, 8);
    }

    #[test]
    fn missing_module_is_usage_error() {
        let e = parse_host_args(&["--arg", "only"]).unwrap_err();
        assert!(e.starts_with("usage: antipythony host"), "{e}");
    }

    #[test]
    fn option_without_value_errors() {
        assert!(parse_host_args(&["a.wasm", "--cap"]).is_err());
        assert!(parse_host_args(&["a.wasm", "--env", "notkv"]).is_err());
    }
}

// ---------------------------------------------------------------------------
// cache
// ---------------------------------------------------------------------------

fn cmd_cache(rest: &[&str]) -> Result<i32, String> {
    match rest {
        ["gc"] => {
            let n = ap_pack::cache::gc_build_cache()?;
            println!("cache gc: removed {n} build entries");
            Ok(0)
        }
        _ => Err("usage: antipythony cache gc".to_string()),
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    /// Snapshot of a tree: relative path -> bytes, so the rename-merge and
    /// the old copy-merge can be compared for identical file SET + CONTENTS
    /// (the F3 contract: same-volume promotion must not change what lands
    /// in site-packages).
    fn snapshot(root: &Path, cur: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(cur).expect("main.rs:559").flatten() {
            let p = e.path();
            if p.is_dir() {
                snapshot(root, &p, out);
            } else {
                let rel = p
                    .strip_prefix(root)
                    .expect("main.rs:564")
                    .to_string_lossy()
                    .into_owned();
                out.push((rel, std::fs::read(&p).expect("main.rs:565")));
            }
        }
    }

    fn snap(root: &Path) -> Vec<(String, Vec<u8>)> {
        let mut v = Vec::new();
        snapshot(root, root, &mut v);
        v.sort();
        v
    }

    fn seed(tag: &str) -> (PathBuf, PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base =
            std::env::temp_dir().join(format!("apmerge-{tag}-{}-{nanos}", std::process::id()));
        let src = base.join("src");
        let _dst = base.join("dst");
        std::fs::create_dir_all(src.join("pkg/sub")).expect("main.rs:586");
        std::fs::create_dir_all(src.join("pkg-1.0.dist-info")).expect("main.rs:587");
        std::fs::write(src.join("pkg/__init__.py"), b"__version__ = '1.0'\n").expect("main.rs:588");
        std::fs::write(src.join("pkg/sub/mod.py"), b"X = 1\n").expect("main.rs:589");
        std::fs::write(src.join("pkg-1.0.dist-info/METADATA"), b"Name: pkg\n")
            .expect("main.rs:590");
        std::fs::write(src.join("top.py"), b"print('top')\n").expect("main.rs:591");
        (base, src)
    }

    #[test]
    fn rename_merge_matches_copy_merge_on_fresh_dst() {
        let (base, src) = seed("fresh");
        // merge_dirs MOVES (rename), so the copy arm needs its own pristine
        // staging tree — same content, independent source.
        let (base2, src2) = seed("fresh-copy");
        let via_rename = base.join("dst-rename");
        let via_copy = base2.join("dst-copy");
        std::fs::create_dir_all(&via_rename).expect("main.rs:603");
        std::fs::create_dir_all(&via_copy).expect("main.rs:604");
        merge_dirs(&src, &via_rename).expect("rename merge");
        copy_tree(&src2, &via_copy).expect("copy merge");
        assert_eq!(snap(&via_rename), snap(&via_copy));
        assert_eq!(
            snap(&via_rename).len(),
            4,
            "merged set: pkg/__init__.py, pkg/sub/mod.py, dist-info/METADATA, top.py"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn collision_dirs_merge_and_file_overwrites() {
        // Re-add semantics: dst already has pkg/ with an extra installed
        // file, plus a stale top.py. Rename-merge must merge into pkg/
        // (keeping the extra file) and overwrite top.py — identical to the
        // old copy-merge's end state.
        let (base, src) = seed("collision");
        let (base2, src2) = seed("collision-copy");
        let via_rename = base.join("dst-rename");
        let via_copy = base2.join("dst-copy");
        for d in [&via_rename, &via_copy] {
            std::fs::create_dir_all(d.join("pkg")).expect("main.rs:627");
            std::fs::write(d.join("pkg/stay.py"), b"installed earlier\n").expect("main.rs:628");
            std::fs::write(d.join("top.py"), b"STALE\n").expect("main.rs:629");
        }
        merge_dirs(&src, &via_rename).expect("rename merge");
        copy_tree(&src2, &via_copy).expect("copy merge");
        assert_eq!(snap(&via_rename), snap(&via_copy));
        let s = snap(&via_rename);
        assert!(
            s.iter()
                .any(|(p, b)| p == "pkg/stay.py" && b == b"installed earlier\n"),
            "collision merge keeps pre-existing files: {s:?}"
        );
        assert!(
            s.iter()
                .any(|(p, b)| p == "top.py" && b == b"print('top')\n"),
            "new file must replace the stale one: {s:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
