//! gh #228 — platform module FULL surface, byte-exact differential vs
//! /opt/homebrew/bin/python3.14 (this host's oracle).
//!
//! The module face is the vendored pristine CPython 3.14.7 Lib/platform.py
//! (sha 240eba74… == upstream), name-gated over the native stub. Prior WIP
//! (disk-full crash survivor) wired the import gate + sys pins; this leaf
//! adds the three engine fixes the vendored exec exposed and the gate:
//!   1. builtin_type(1-arg) on a NamedTuple-kind instance with a USER class
//!      payload returns the real class (subclass bodies were dropped).
//!   2. NamedTuple-kind instance attr reads fire the descriptor protocol:
//!      plain methods bind, cached_property/property __get__ computes
//!      (platform.uname().processor printed the raw descriptor before).
//!   3. io.TextIOWrapper over an fd-backed source inherits <fdlazy> so
//!      subprocess text-mode reads actually drain the pipe (with a
//!      re-lock self-deadlock in the ctor fixed by copy-out-inner-block).
//!
//! Host-specific pins: libc_ver keeps the FACE differential (post gh #416
//! sys.executable serves the running binary, so the darwin scan of OUR
//! binary answers ('','') like the CPython oracle). RUNNING-INTERPRETER
//! IDENTITY faces (architecture linkage, python build date/compiler,
//! sys.executable/version) are STRUCTURAL (gh #416, gh #409 skew
//! discipline): byte-equality vs a differently-built reference cannot hold
//! cross-host by construction.
//!
//! GATE: >=8 differential cases, stdout byte-exact vs the oracle.
//! Address-bearing reprs (<function ... at 0x…>) are normalized on BOTH
//! sides before compare — the oracle carries its own addresses.

use std::process::Command;

mod common;

fn normalize(b: &[u8]) -> String {
    // Mask 0x… addresses (repr of function/class instances) on both sides.
    let s = String::from_utf8_lossy(b).into_owned();
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'0' && i + 1 < bytes.len() && bytes[i + 1] == b'x' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_hexdigit() {
                j += 1;
            }
            if j > i + 2 {
                out.push_str("0xADDR");
                i = j;
                continue;
            }
        }
        out.push(s[i..].chars().next().unwrap());
        i += s[i..].chars().next().unwrap().len_utf8();
    }
    // gh #228 CI tail: platform.libc_ver() reports the GLIBC symbol-version
    // ceiling of EACH interpreter's own executable (a build artifact of the
    // binary, not a semantic difference): setup-python 3.14.7's binary
    // imports up to GLIBC_2.43 while the engine binary's ceiling is 2.39 on
    // the same host (CI run 50605672582). Mask the version token only.
    let mut masked = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(p) = rest.find("'glibc', '") {
        masked.push_str(&rest[..p + "'glibc', '".len()]);
        rest = &rest[p + "'glibc', '".len()..];
        let n = rest.len().saturating_sub(
            rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')
                .len(),
        );
        masked.push_str("<VER>");
        rest = &rest[n..];
    }
    masked.push_str(rest);
    masked
}

/// Run `src` under both interpreters; assert identical (normalized) stdout.
fn assert_differential(src: &str, tag: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh228_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        normalize(&actual.stdout),
        normalize(&expected.stdout),
        "[{tag}] stdout mismatch"
    );
}

// 1. the issue's repro line: libc_ver() on darwin == ('', '').
#[test]
fn t01_libc_ver() {
    assert_differential(
        r#"
import platform
print(platform.libc_ver())
"#,
        "libc_ver",
    );
}

/// gh #416: structural differential for RUNNING-INTERPRETER IDENTITY faces.
/// These faces report the interpreter's own build identity (version tuple,
/// build date, compiler, machine, executable path) — byte-equality vs a
/// differently-built reference cannot hold cross-host BY CONSTRUCTION
/// (our vendored 3.14.7 darwin-clang build vs ubuntu's 3.14.10 gcc; the
/// gh #409 version-skew discipline). Each side must satisfy the same
/// STRUCTURE predicate instead.
fn assert_structural(src: &str, tag: &str, check: impl Fn(&str, bool) + Send + Sync) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    let tmp = std::env::temp_dir().join(format!("ap_gh228_{}_{}.py", std::process::id(), tag));
    std::fs::write(&tmp, src).expect("write temp case");
    let expected = Command::new(py)
        .arg(&tmp)
        .output()
        .expect("spawn python3.14");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "[{tag}] ap-run-eval failed: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    let ours = normalize(&actual.stdout);
    let theirs = normalize(&expected.stdout);
    check(&ours, true);
    // The reference side is a DIFFERENTLY-BUILT interpreter (gh #409 skew
    // discipline): structural checks only, no vendored-tag identity pins.
    check(&theirs, false);
}

/// Identity lines are 6-strong: executable path, version string,
/// version_info[:3] tuple, hexversion — structural invariants only.
fn check_sys_pins(out: &str, _is_ours: bool) {
    let mut lines = out.lines();
    let exe = lines.next().expect("sys.executable line");
    assert!(!exe.trim().is_empty(), "sys.executable must be non-empty");
    assert!(
        exe.starts_with('/'),
        "sys.executable must be an absolute path, got {exe}"
    );
    // The RUNNING binary's own path (resolved): it must exist on disk.
    assert!(
        std::path::Path::new(exe).is_file(),
        "sys.executable must name the running binary file: {exe}"
    );
    let version = lines.next().expect("sys.version line");
    // Build-agnostic: 3.14.<micro> (main, <date>) [<compiler>] — each side
    // reports its own build.
    let ok_version = version.starts_with("3.14.")
        && version.contains(" (main, ")
        && version.contains(") [")
        && version.ends_with(']');
    assert!(
        ok_version,
        "sys.version must be a CPython-shaped 3.14 build string, got {version}"
    );
    let vi = lines.next().expect("version_info line");
    assert!(
        vi.starts_with("(3, 14, ") && vi.ends_with(')'),
        "version_info[:3] must be a 3.14.x tuple, got {vi}"
    );
    let hexv = lines.next().expect("hexversion line");
    assert_eq!(hexv, "0xADDR", "hexversion normalizes to 0xADDR");
}

// 2. architecture()/machine()/processor() — the Mach-O host pins.
#[test]
fn t02_architecture() {
    // gh #416: bits/linkage report the RUNNING binary's object format —
    // byte-equality vs a differently-built reference cannot hold cross-host
    // ('64bit','ELF') on ubuntu vs ('64bit','Mach-O')/'64bit','' here, the
    // gh #409 skew discipline). Structural on both sides instead: machine()
    // stays a byte differential (uname passthrough, host-equal), bits must
    // be 64bit, linkage must be the platform-plausible object-format token.
    assert_structural(
        r#"
import platform
print(platform.architecture())
"#,
        "architecture_bits",
        |out, is_ours| {
            let line = out.trim();
            assert!(
                line == "('64bit', '')"
                    || line == "('64bit', 'ELF')"
                    || line == "('64bit', 'Mach-O')",
                "architecture() must be (64bit, platform-plausible linkage), got {line}"
            );
        },
    );
    // machine()/processor() are uname passthroughs — host-equal, still a
    // real byte face differential.
    assert_differential(
        r#"
import platform
print(platform.machine())
print(platform.processor())
"#,
        "architecture",
    );
}

// 3. python_version_tuple / python_build / python_branch / python_compiler /
//    python_revision / python_version / python_implementation — the packaging
//    foundational names (issue: setuptools/wheel-tag probes).
#[test]
fn t03_python_meta() {
    // gh #416: these faces report the RUNNING interpreter's build identity.
    // Byte-equality vs the reference cannot hold cross-host (our vendored
    // 3.14.7 darwin-clang build vs ubuntu's 3.14.10 gcc-15.2 build; the
    // gh #409 skew discipline): version_info must equal OUR vendored tag
    // tuple (3,14,7); build-date/compiler must be non-empty and
    // platform-plausible. The implementation face stays a byte differential.
    assert_structural(
        r#"
import platform
print(platform.python_version_tuple())
print(platform.python_build())
print(platform.python_compiler())
print(platform.python_implementation())
"#,
        "python_meta_identity",
        |out, is_ours| {
            let lines: Vec<&str> = out.lines().collect();
            if is_ours {
                assert_eq!(
                    lines[0], "('3', '14', '7')",
                    "python_version_tuple must be our vendored tag (3,14,7)"
                );
            } else {
                // The reference is a differently-built interpreter (gh #409
                // skew discipline): structural 3.14.x check only.
                let ref_tag = lines[0];
                assert!(
                    ref_tag.starts_with("('3', '14',"),
                    "reference python_version_tuple must be 3.14.x, got {ref_tag}"
                );
            }
            // python_build: (buildno, builddate) — both non-empty, date
            // plausibly a CPython build stamp ('main', '<date> <time>').
            let build = lines[1];
            assert!(
                build.starts_with("('main', '") && build.ends_with("')"),
                "python_build must be (main, <build-date>) tuple, got {build}"
            );
            let compiler = lines[2];
            assert!(
                compiler.starts_with("Clang ") || compiler.starts_with("GCC "),
                "python_compiler must be a non-empty clang/gcc string, got {compiler}"
            );
            assert_eq!(lines[3], "CPython", "implementation face");
        },
    );
    // branch/revision are build-independent ('main' / '') — keep the face.
    assert_differential(
        r#"
import platform
print(platform.python_branch())
print(platform.python_revision())
"#,
        "python_meta_branch",
    );
}

// 4. system / release / version / system_alias — uname passthroughs.
#[test]
fn t04_system_release() {
    assert_differential(
        r#"
import platform
print(platform.system())
print(platform.release())
print(platform.version())
print(platform.system_alias(platform.system(), platform.release(), platform.version()))
"#,
        "system_release",
    );
}

// 5. uname(): the full 6-field result INCLUDING the cached_property processor
//    (the descriptor-protocol fix) + _fields + iteration.
#[test]
fn t05_uname_full() {
    assert_differential(
        r#"
import platform
u = platform.uname()
print(u.system == "Darwin", u.machine == "arm64", u.node != "")
print(u.processor)
print(len(u) == 6, sorted(u._fields) == sorted(["system", "node", "release", "version", "machine", "processor"]))
print(tuple(u)[5] == u.processor)
print(u[5])
"#,
        "uname_full",
    );
}

// 6. win32_* / java_ver / ios_ver / android_ver — the non-darwin faces must
//    exist AND match the oracle's darwin answers.
#[test]
fn t06_nonnative_faces() {
    assert_differential(
        r#"
import platform
print(platform.win32_ver())
print(platform.win32_edition())
print(platform.win32_is_iot())
print(platform.java_ver())
print(platform.java_ver() == ('', '', ('', '', ''), ('', '', '')))
print(platform.android_ver())
print(platform.android_ver() == ('', '', '', '', ''))
"#,
        "nonnative_faces",
    );
}

// 7. freedesktop_os_release: raises OSError (no /etc/os-release on darwin) —
//    the raise must be byte-equal too (message + type).
#[test]
fn t07_freedesktop_os_release_raises() {
    assert_differential(
        r#"
import platform
try:
    platform.freedesktop_os_release()
except OSError as e:
    print(type(e).__name__, str(e))
"#,
        "freedesktop_raises",
    );
}

// 8. dir(platform) surface: the ~27 missing names + module attrs present and
//    sorted-identical to the oracle. Our internal `_ap_vendored_augmented`
//    marker is excluded on our side (documented gh #236 posture).
#[test]
fn t08_dir_surface() {
    assert_differential(
        r#"
import platform
names = [n for n in dir(platform) if not n.startswith("__") and n != "_ap_vendored_augmented"]
need = ["libc_ver", "architecture", "python_version_tuple", "python_build",
        "python_branch", "python_compiler", "python_revision", "release",
        "version", "system_alias", "uname_result", "java_ver", "win32_ver",
        "win32_edition", "win32_is_iot", "freedesktop_os_release", "ios_ver",
        "android_ver", "AndroidVer", "IOSVersionInfo", "invalidate_caches",
        "os", "re", "sys", "collections", "functools", "itertools"]
print(all(n in names for n in need))
print(names == sorted(names))
print(len(names))
"#,
        "dir_surface",
    );
}

// 9. uname_result class mechanics: subclassing keeps the body (type identity),
//    cached_property caching, __reduce__ shape.
#[test]
fn t09_uname_result_subclass() {
    assert_differential(
        r#"
import platform, functools
class U(platform.uname_result):
    @functools.cached_property
    def doubled_machine(self):
        return self.machine + "-x"
u = U("Darwin", "n", "25.6.0", "v", "arm64")
print(u.doubled_machine)
print(u.doubled_machine)
print(type(u).__name__)
print(len(u), u[0])
import copy
r = u.__reduce__()
print(r[0] is platform.uname_result)
"#,
        "uname_subclass",
    );
}

// 10. IOSVersionInfo / AndroidVer class attrs + invalidate_caches callable.
#[test]
fn t10_misc_classes() {
    assert_differential(
        r#"
import platform
print(callable(platform.IOSVersionInfo))
print(callable(platform.AndroidVer))
print(callable(platform.invalidate_caches))
print(platform.IOSVersionInfo.__name__, platform.AndroidVer.__name__)
"#,
        "misc_classes",
    );
}

// 11. sys pins the platform layer consumes: executable real path + version
//     string byte-exact (platform._sys_version parses it).
#[test]
fn t11_sys_pins() {
    // gh #416: sys.executable is the RUNNING binary's resolved path —
    // byte-equality vs the reference cannot hold cross-host BY CONSTRUCTION
    // (each interpreter names its own binary; the gh #409 skew discipline).
    // Structure on both sides: absolute, non-empty, an existing file;
    // version/version_info/hexversion must be OUR vendored tag identity
    // (3.14.7 / (3,14,7) / 0x30E07F0) — ours byte-equal, reference has its
    // own build (checked build-agnostically for shape).
    assert_structural(
        r#"
import sys
print(sys.executable)
print(sys.version)
print(sys.version_info[:3])
print(hex(sys.hexversion))
"#,
        "sys_pins",
        check_sys_pins,
    );
    // Our side must carry the vendored tag EXACTLY (3,14,7 / 0x30E07F0):
    // pinned standalone against OUR binary (no reference compare — the
    // reference carries its own build identity on a skewed host).
    let py = common::reference_or_skip();
    if py.is_none() {
        return;
    }
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh228_sys_pins_vendored_{}.py",
        std::process::id()
    ));
    std::fs::write(
        &tmp,
        "import sys\nprint(sys.version_info[:3])\nprint(hex(sys.hexversion))\n",
    )
    .expect("write temp case");
    let actual = common::fenced_output(Command::new(common::ap_run_eval_bin()).arg(&tmp));
    std::fs::remove_file(&tmp).ok();
    assert!(
        actual.status.success(),
        "ap-run-eval failed for vendored pins"
    );
    let out = String::from_utf8_lossy(&actual.stdout);
    let mut lines = out.lines();
    assert_eq!(
        lines.next(),
        Some("(3, 14, 7)"),
        "vendored tag version_info"
    );
    assert_eq!(lines.next(), Some("0x30e07f0"), "vendored tag hexversion");
}

// 12. platform-level text pipeline: subprocess text-mode (the TextIOWrapper
//     fdlazy fix) drives platform._Processor.from_subprocess; check_output
//     text=True returns decoded str (not '' / not bytes).
#[test]
fn t12_subprocess_text_mode() {
    assert_differential(
        r#"
import subprocess
out = subprocess.check_output(["uname", "-p"], text=True)
print(type(out).__name__, out.strip())
p = subprocess.Popen(["uname", "-p"], stdout=subprocess.PIPE, text=True)
so, _ = p.communicate()
print(type(so).__name__, so.strip())
"#,
        "subprocess_text",
    );
}
