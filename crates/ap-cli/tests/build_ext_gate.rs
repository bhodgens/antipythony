//! Leaf 10.03 gate: `antipythony build-ext` end-to-end (the graduated verb,
//! both example extensions, byte-exact vs CPython 3.14).
//!
//! Contract under test:
//! 1. the verb compiles a C extension source against include/apx_python.h
//!    into a dlopen-able .so (module-name inference from PyInit_<name>);
//! 2. `import <name>` under antipythony native routes through the ap-ce
//!    dlopen seam and the registries;
//! 3. stdout/stderr/rc are byte-identical with CPython 3.14 running the
//!    SAME source compiled against REAL Python.h (the 10.02 dual-compile
//!    differential-oracle pattern, now gated in CI shape);
//! 4. the module-name-mismatch fail-loud path;
//! 5. the spike extension (10.02) still round-trips byte-exact after the
//!    10.03 shim ABI fixes (ParseTuple 'i' now writes a C int).
//!
//! Reference discovery + fenced interpreter spawns: tests/common (the
//! repo-wide differential-suite discipline). Header discovery for the
//! CPython arm: `python3.14-config --includes/--ldflags` (skipped cleanly
//! when the tool is absent — same policy as the python3.14 skip).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

fn antipythony() -> std::path::PathBuf {
    bin_path("antipythony")
}

/// Resolve a workspace bin through the ONE shared helper resolver (gh #71):
/// `CARGO_BIN_EXE_*` first, `CARGO_TARGET_DIR` made ABSOLUTE (a relative one
/// used to dissolve into the child's cwd), existence + freshness asserted, and
/// a SETUP panic naming the exact build command.
fn bin_path(name: &str) -> std::path::PathBuf {
    common::helper_bin::resolve_named(name)
}

/// Scratch dir for one test (inside std::env::temp_dir; unique per test).
fn scratch_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = std::env::temp_dir().join(format!("apcli-1003-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

/// The repo's include dir (the headers the verb builds against).
fn repo_include() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("include")
        .canonicalize()
        .expect("repo include/")
}

/// `python3.14-config` present? (needed for the CPython-arm compile)
fn py_config() -> Option<String> {
    for prog in ["python3.14-config"] {
        if Command::new(prog)
            .arg("--exists")
            .output()
            .is_ok_and(|o| o.status.success())
            || Command::new(prog)
                .arg("--includes")
                .output()
                .is_ok_and(|o| o.status.success())
        {
            return Some(prog.to_string());
        }
    }
    None
}

struct CpyCompile {
    includes: String,
    ldflags: String,
}

fn cpy_compile_args(pycfg: &str) -> Option<CpyCompile> {
    let inc = Command::new(pycfg).arg("--includes").output().ok()?;
    let ld = Command::new(pycfg)
        .arg("--ldflags")
        .arg("--embed")
        .output()
        .ok()?;
    if !(inc.status.success() && ld.status.success()) {
        return None;
    }
    Some(CpyCompile {
        includes: String::from_utf8_lossy(&inc.stdout).trim().to_string(),
        ldflags: String::from_utf8_lossy(&ld.stdout).trim().to_string(),
    })
}

/// Compile `src` BOTH ways into `dir` (antipythony lib<name>.so via the
/// verb; CPython <name>.so via cc + Python.h). Returns (ap_so, cpy_so).
fn build_both(dir: &Path, src_name: &str) -> (PathBuf, PathBuf, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repo root");
    let src = root.join("tests").join("ce-examples").join(src_name);
    assert!(src.is_file(), "missing example source: {}", src.display());

    // Antipythony arm: the VERB (this is what the gate is about). The
    // default output convention is lib<name>.so BESIDE THE SOURCE; the
    // gate relocates with -o (cross-dir install is exactly the case -o
    // exists for).
    let stem = src_name.strip_suffix(".c").expect(".c source");
    let ap_so = dir.join(format!("lib{stem}.so"));
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&src)
        .arg("-o")
        .arg(&ap_so)
        .output()
        .expect("spawn antipythony build-ext");
    assert!(
        out.status.success(),
        "build-ext failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ap_so.is_file(), "verb wrote no {}", ap_so.display());

    // CPython arm: same source, REAL Python.h (differential oracle).
    let py = common::reference_or_skip().expect("reference resolved by caller");
    let pycfg = py_config().unwrap_or_else(|| format!("{py}-config"));
    let args = cpy_compile_args(&pycfg).expect("python3.14-config --includes/--ldflags failed");
    let cpy_so = dir.join(format!("{stem}.so"));
    let cc_out = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(args.includes.split_whitespace())
        .arg("-O2")
        .arg(&src)
        .arg("-o")
        .arg(&cpy_so)
        .args(args.ldflags.split_whitespace())
        .output()
        .expect("spawn cc (CPython arm)");
    assert!(
        cc_out.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    (ap_so, cpy_so, py.to_string())
}

/// Run `probe` under both interpreters with the respective .so importable
/// (antipythony via cwd, CPython via sys.path[0] == cwd) and require the
/// byte-identical stdout/stderr/rc triple.
fn assert_differential(py: &str, dir: &Path, probe_name: &str, ap_so: &Path, _cpy_so: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repo root");
    let probe = root.join("tests").join("ce-examples").join(probe_name);

    // Antipythony: fenced (repo-wide interpreter discipline); cwd = the
    // scratch dir so the dlopen probe finds lib<name>.so.
    let ap_out = common::fenced_output(
        Command::new(antipythony())
            .arg("run")
            .arg(&probe)
            .current_dir(dir)
            .env("LANG", "C")
            .env_remove("APX_EXT_DIR"),
    );
    // CPython: plain spawn (reference interpreter; not the gate's subject).
    let cpy = Command::new(py)
        .arg(&probe)
        .current_dir(dir)
        .env("LANG", "C")
        .env("PYTHONPATH", dir)
        .output()
        .expect("spawn python3.14");

    let ap_rc = ap_out.status.code().unwrap_or(-1);
    let cpy_rc = cpy.status.code().unwrap_or(-1);
    assert_eq!(
        ap_out.stdout,
        cpy.stdout,
        "{probe_name} stdout diverges (antipythony vs CPython 3.14)\n--- antipythony ---\n{}\n--- AP stderr ---\n{}\n--- AP rc: {:?} ---\n",
        String::from_utf8_lossy(&ap_out.stdout),
        String::from_utf8_lossy(&ap_out.stderr),
        ap_out.status.code()
    );
    assert_eq!(
        ap_out.stderr,
        cpy.stderr,
        "{probe_name} stderr diverges\n--- antipythony ---\n{}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&ap_out.stderr),
        String::from_utf8_lossy(&cpy.stderr)
    );
    assert_eq!(ap_rc, cpy_rc, "{probe_name} exit code diverges");
    assert!(
        !ap_out.stdout.is_empty(),
        "probe produced no output ({} built at {})",
        probe_name,
        ap_so.display()
    );
}

#[test]
fn build_ext_geom_example_byte_exact_vs_cpython() {
    let dir = scratch_dir("geom");
    let (ap_so, cpy_so, py) = build_both(&dir, "geom.c");
    assert_differential(&py, &dir, "geom_probe.py", &ap_so, &cpy_so);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
// G1 (bughunt fixwave) pin: PyObject_VectorcallMethod must resolve the
// method surface the interpreter sees — 0-arg (upper/lower), n-ary
// (find with an argument), and a genuine miss keeping the CPython
// AttributeError dialect. Byte-exact vs CPython 3.14 via the
// dual-compile differential.
fn build_ext_vectorcall_method_byte_exact_vs_cpython() {
    let dir = scratch_dir("vcm");
    let (ap_so, cpy_so, py) = build_both(&dir, "vectorcall_method.c");
    assert_differential(&py, &dir, "vectorcall_method_probe.py", &ap_so, &cpy_so);
    let _ = std::fs::remove_dir_all(&dir);
}

// G3 (bughunt fixwave) pin: an instance converted twice through two separate
// C-API calls must yield the same value both times (the take-once bridge made
// the second conversion NULL: SystemError "PyObject_GetAttr: NULL object").
// Byte-exact vs CPython 3.14 via the dual-compile differential.
#[test]
fn build_ext_two_conversions_byte_exact_vs_cpython() {
    let dir = scratch_dir("g3conv");
    let (ap_so, cpy_so, py) = build_both(&dir, "g3conv.c");
    assert_differential(&py, &dir, "g3conv_probe.py", &ap_so, &cpy_so);
    let _ = std::fs::remove_dir_all(&dir);
}

// G10 (bughunt fixwave) pin: a tp_new that returns a substitute object
// (Py_None / the ctor argument) must become the call result — CPython's
// type_call honors the return. Byte-exact vs CPython 3.14.
// gh #462: g10new.c carries the CACHED-INSTANCE arm too (variant B: tp_new
// returns a PyType_GenericAlloc'd singleton — identity + type name + tp_init
// re-run), the shape the sl-regr fix restored.
#[test]
fn build_ext_tp_new_return_honored_byte_exact_vs_cpython() {
    let dir = scratch_dir("g10new");
    let (ap_so, cpy_so, py) = build_both(&dir, "g10new.c");
    assert_differential(&py, &dir, "g10new_probe.py", &ap_so, &cpy_so);
    let _ = std::fs::remove_dir_all(&dir);
}

// gh #462 (CI blind spot): the weakdict differential (tests/ce-s1 — the
// PyErr_PrintEx print-and-clear + dict-watcher CLEARED-fire + token
// type-name pins) was manual-only, so all three landed-then-lost
// regressions shipped silently. Wire it: same-source dual-compile, both
// arms run the driver; per-stream byte-exact antipythony-vs-CPython AND
// the merged stream (stderr ++ stdout — the committed pin is a 2>&1
// capture where unbuffered stderr lands before the run-end stdout drain)
// byte-exact vs expected/weakdict_cpython314_stdout.txt (all 19 lines).
#[test]
fn build_ext_weakdict_tier_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repo root");
    let src_dir = root.join("tests").join("ce-s1");
    let src = src_dir.join("weakdict.c");
    let driver = src_dir.join("weakdict_driver.py");
    let dir = scratch_dir("weakdict");

    // Antipythony arm: the verb.
    let ap_so = dir.join("libweakdict.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&src)
        .arg("-o")
        .arg(&ap_so)
        .env("APX_INCLUDE", repo_include())
        .output()
        .expect("spawn antipythony build-ext");
    assert!(
        out.status.success(),
        "build-ext failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // CPython arm: the same source against real Python.h (the ce-s1 compat
    // header lives beside the source — -I the source dir).
    let py = common::reference_or_skip().expect("reference resolved by caller");
    let pycfg = py_config().unwrap_or_else(|| format!("{py}-config"));
    let args = cpy_compile_args(&pycfg).expect("python3.14-config failed");
    let cpy_so = dir.join("weakdict.so");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .arg(format!("-I{}", src_dir.display()))
        .args(args.includes.split_whitespace())
        .arg("-O2")
        .arg(&src)
        .arg("-o")
        .arg(&cpy_so)
        .args(args.ldflags.split_whitespace())
        .output()
        .expect("spawn cc (CPython arm)");
    assert!(
        cc.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    // Both arms from the scratch dir (the fresh .so importable; cwd-scoped
    // so sibling ce-s1 build stubs never shadow it).
    let ap_out = common::fenced_output(
        Command::new(antipythony())
            .arg("run")
            .arg(&driver)
            .current_dir(&dir)
            .env("LANG", "C")
            .env_remove("APX_EXT_DIR"),
    );
    let cpy = Command::new(&py)
        .arg(&driver)
        .current_dir(&dir)
        .env("LANG", "C")
        .env("PYTHONPATH", &dir)
        .output()
        .expect("spawn CPython");

    let ap_rc = ap_out.status.code().unwrap_or(-1);
    let cpy_rc = cpy.status.code().unwrap_or(-1);
    assert_eq!(ap_rc, cpy_rc, "weakdict rc diverges");
    assert_eq!(
        ap_out.stdout, cpy.stdout,
        "weakdict stdout diverges (antipythony vs CPython 3.14)\n--- antipythony ---\n{}\n--- cpython ---\n{}\n--- AP stderr ---\n{}",
        String::from_utf8_lossy(&ap_out.stdout),
        String::from_utf8_lossy(&cpy.stdout),
        String::from_utf8_lossy(&ap_out.stderr),
    );
    // The SystemError text embeds the ORACLE'S OWN source line token
    // ("Objects/weakrefobject.c:NNNN: bad argument to internal function").
    // CPython builds at 3.14.7 disagree on that line number across build
    // recipes (homebrew = 1015, actions/setup-python = 1043) - a build
    // artifact of the reference interpreter, not an engine divergence.
    // Compare with the digits of exactly that one token masked out on both
    // sides; everything else stays byte-exact, and the committed pin below
    // still locks the engine's emitted token (1015) byte-for-byte.
    fn mask_lt(b: &[u8]) -> Vec<u8> {
        let s = String::from_utf8_lossy(b).into_owned();
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(i) = rest.find("weakrefobject.c:") {
            out.push_str(&rest[..i + "weakrefobject.c:".len()]);
            rest = &rest[i + "weakrefobject.c:".len()..];
            let digits = rest
                .len()
                .saturating_sub(rest.trim_start_matches(|c: char| c.is_ascii_digit()).len());
            out.push_str("<LINE>");
            rest = &rest[digits..];
        }
        out.push_str(rest);
        out.into_bytes()
    }
    assert_eq!(
        mask_lt(&ap_out.stderr),
        mask_lt(&cpy.stderr),
        "weakdict stderr diverges (after weakrefobject.c:LINE token mask)\n--- antipythony ---\n{}\n--- cpython ---\n{}",
        String::from_utf8_lossy(&ap_out.stderr),
        String::from_utf8_lossy(&cpy.stderr),
    );

    // Pin gate: the merged (stderr ++ stdout) stream byte-exact vs the
    // committed 19-line pin.
    let pin = std::fs::read(
        src_dir
            .join("expected")
            .join("weakdict_cpython314_stdout.txt"),
    )
    .expect("read weakdict pin");
    let mut merged = ap_out.stderr.clone();
    merged.extend_from_slice(&ap_out.stdout);
    assert_eq!(
        pin,
        merged,
        "weakdict arm diverges from the committed merged pin\n--- pin ---\n{}\n--- merged ---\n{}",
        String::from_utf8_lossy(&pin),
        String::from_utf8_lossy(&merged),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_ext_spike_still_byte_exact_after_1003_shim_fixes() {
    let dir = scratch_dir("spike");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("repo root");
    let spike_src = root.join("tests").join("ce-spike").join("spike.c");
    let spike_so = dir.join("libspike.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&spike_src)
        .arg("-o")
        .arg(&spike_so)
        .output()
        .expect("spawn antipythony build-ext");
    assert!(out.status.success(), "spike build-ext failed");

    // CPython arm for the SAME source (the spike's dual-compile shape; the
    // compat header lives beside it). Without this, `import spike` fails
    // under CPython and the differential asserts nothing.
    let py = common::reference_or_skip();
    let Some(py) = py else {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    let pycfg = py_config().unwrap_or_else(|| format!("{py}-config"));
    let args = cpy_compile_args(&pycfg).expect("python3.14-config --includes/--ldflags failed");
    let cpy_so = dir.join("spike.so");
    let cc_out = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(args.includes.split_whitespace())
        .arg("-O2")
        .arg(&spike_src)
        .arg("-o")
        .arg(&cpy_so)
        .args(args.ldflags.split_whitespace())
        .output()
        .expect("spawn cc (CPython arm)");
    assert!(
        cc_out.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let probe_src = r#"import sys
sys.path.insert(0, ".")
import spike
print(spike.add_two(2, 40))
print(spike.greet("antipythony"))
try:
    spike.fails("boom")
except ValueError as e:
    print("caught:", e)
p = spike.Point(3, 4)
print(type(p).__name__)
print(p.scaled(10))
"#;
    let probe = dir.join("spike_gate_probe.py");
    std::fs::write(&probe, probe_src).unwrap();

    let ap_out = common::fenced_output(
        Command::new(antipythony())
            .arg("run")
            .arg(&probe)
            .current_dir(&dir)
            .env("LANG", "C"),
    );
    let cpy = Command::new(py)
        .arg(&probe)
        .current_dir(&dir)
        .env("LANG", "C")
        .env("PYTHONPATH", &dir)
        .output()
        .expect("spawn python3.14");
    assert_eq!(ap_out.stdout, cpy.stdout, "spike stdout diverges");
    assert_eq!(ap_out.stderr, cpy.stderr, "spike stderr diverges");
    assert_eq!(
        ap_out.status.code(),
        cpy.status.code(),
        "spike exit code diverges"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_ext_module_name_mismatch_fails_loud() {
    // PyInit_othername in wrongname.c: the verb must refuse (the loader
    // probes lib<stem>.so for PyInit_<stem>; a mismatch is a silent
    // never-importable .so if built anyway).
    let antipythony = antipythony();
    let dir = scratch_dir("mismatch");
    let src = dir.join("wrongname.c");
    std::fs::write(
        &src,
        r#"#include "apx_python.h"
PyObject *PyInit_othername(void) { return 0; }
"#,
    )
    .unwrap();
    let out = Command::new(&antipythony)
        .arg("build-ext")
        .arg(&src)
        .current_dir(&dir)
        .env("APX_INCLUDE", repo_include())
        .output()
        .expect("spawn antipythony");
    assert!(
        !out.status.success(),
        "PyInit/file mismatch must fail the build, not emit a dead .so"
    );
    let msg = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        msg.contains("PyInit_othername") && msg.contains("wrongname"),
        "error should name both the symbol and the file: {msg}"
    );
    assert!(
        !dir.join("libwrongname.so").exists(),
        "no artifact must be written for a rejected build"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_ext_output_has_zero_framework_load_commands() {
    // Linkage lint row (NEXT-TOPLEVEL-COMPLETION item 0 / the leaf-1005a
    // SEGV gotcha): a .so built by `antipythony build-ext` must carry ZERO
    // Python.framework load commands. Extensions compiled by MANUAL cc with
    // a Python.framework LC_LOAD_DYLIB (e.g. by copying the CPython-arm
    // `python3.14-config --ldflags` line) SEGV intermittently: dyld
    // sometimes binds PyModule_Create2 to the framework instead of the
    // antipythony binary, and the module init dereferences the wrong
    // runtime. The verb never emits framework linkage; this row pins that
    // invariant. See docs/build-ext.md "Never link the framework".
    if !cfg!(target_os = "macos") {
        eprintln!("skipped: otool is a macOS tool; linkage lint runs on macOS only");
        return;
    }
    if Command::new("otool").arg("-V").output().is_err() {
        eprintln!("skipped: otool unavailable");
        return;
    }

    let antipythony = antipythony();
    let dir = scratch_dir("linklint");
    let src = dir.join("linklint.c");
    std::fs::write(
        &src,
        r#"#include "apx_python.h"
static PyMethodDef fns[] = {{0, 0, 0, 0}};
static PyModuleDef mod = {{"linklint", "linkage lint module", -1, fns}};
static PyObject *init(void) { return PyModule_Create(&mod); }
PyObject *PyInit_linklint(void) {
    apx_register_module_init("linklint", init);
    return init();
}
"#,
    )
    .unwrap();
    let so = dir.join("liblinklint.so");
    let out = Command::new(&antipythony)
        .arg("build-ext")
        .arg(&src)
        .arg("-o")
        .arg(&so)
        .current_dir(&dir)
        .env("APX_INCLUDE", repo_include())
        .output()
        .expect("spawn antipythony build-ext");
    assert!(
        out.status.success(),
        "build-ext failed: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(so.is_file(), "verb wrote no {}", so.display());

    let otool = Command::new("otool")
        .arg("-L")
        .arg(&so)
        .output()
        .expect("spawn otool -L");
    assert!(
        otool.status.success(),
        "otool -L failed: {}",
        String::from_utf8_lossy(&otool.stderr)
    );
    let linked = String::from_utf8_lossy(&otool.stdout);
    let framework_lines: Vec<&str> = linked
        .lines()
        .filter(|l| l.contains("Python.framework"))
        .collect();
    assert!(
        framework_lines.is_empty(),
        "build-ext emitted Python.framework load commands (the manual-cc SEGV \
         failure mode; see docs/build-ext.md):\n{linked}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_ext_emit_header_installs_apx_python_h() {
    let antipythony = antipythony();
    let dir = scratch_dir("header");
    let src = dir.join("hdrmod.c");
    std::fs::write(
        &src,
        r#"#include "apx_python.h"
PyObject *PyInit_hdrmod(void) { return 0; }
"#,
    )
    .unwrap();
    let out = Command::new(&antipythony)
        .arg("build-ext")
        .arg(&src)
        .arg("--emit-header")
        .current_dir(&dir)
        .env("APX_INCLUDE", repo_include())
        // The row pins the DOCUMENTED default output convention (lib<name>.so
        // + header beside the source); an inherited APX_EXT_DIR would legally
        // reroute output and is out of contract here.
        .env_remove("APX_EXT_DIR")
        .output()
        .expect("spawn antipythony");
    assert!(
        out.status.success(),
        "build-ext --emit-header failed: {out:?}"
    );
    let hdr = dir.join("apx_python.h");
    assert!(hdr.is_file(), "header not installed beside the output");
    let built = std::fs::read_to_string(&hdr).expect("read installed header");
    let orig = std::fs::read_to_string(repo_include().join("apx_python.h")).expect("read orig");
    assert_eq!(
        built, orig,
        "installed header diverges from the repo header"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
