//! facenames_small_differential — gh #319/#318/#317/#304/#325/#291/#292
//! fleet face-gate: byte-exact dir()-surface kinds + behavior probes vs
//! CPython 3.14.7 (python3.14, this host). One suite, per-issue test fns.
//!
//! Harness convention (ap-run differential suites): probes are written to
//! a temp file and executed by the freshly built antipythony binary and
//! CPython 3.14; stdout bytes must match exactly.

use std::process::{Command, Stdio};

mod common;

/// Run `code` through the freshly built antipythony binary and CPython 3.14;
/// assert stdout bytes are identical.
///
/// gh #409 follow-up: the binary path used to be HARDCODED to the
/// workspace-relative `target-r20/release/antipythony` — invisible to
/// `CARGO_TARGET_DIR` lanes (local worktrees build elsewhere) and to the
/// gh #71 freshness contract, so a stale or absent binary read as 8/8
/// phantom failures. Route through the canonical resolver
/// (`helper_bin::antipythony_release`, target-root ladder + staleness fence)
/// and the shared fence runner, like every other differential suite.
fn assert_bytes_exact(code: &str) {
    let bin = common::antipythony_release_bin();
    let probe = std::env::temp_dir().join(format!(
        "facenames_small_probe_{}_{}.py",
        std::process::id(),
        std::thread::current()
            .name()
            .unwrap_or("t")
            .replace("::", "_")
    ));
    std::fs::write(&probe, code).expect("write probe file");

    // --- antipythony run
    let ap_out = Command::new(&bin)
        .arg("run")
        .arg(probe.to_str().expect("utf8 probe path"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .expect("run antipythony binary (build -p ap-cli into target-r20 first)");

    // --- CPython 3.14 oracle
    let py_out = Command::new("python3.14")
        .arg(probe.to_str().expect("utf8 probe path"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .expect("spawn python3.14 oracle");
    let _ = std::fs::remove_file(&probe);

    let ap_stdout = String::from_utf8_lossy(&ap_out.stdout).to_string();
    let py_stdout = String::from_utf8_lossy(&py_out.stdout).to_string();
    assert!(
        ap_out.status.success(),
        "antipythony run failed (rc={:?}):\n--- probe ---\n{}\n--- ap stdout ---\n{}",
        ap_out.status.code(),
        code,
        ap_stdout
    );
    assert!(
        py_out.status.success(),
        "python3.14 run failed:\n{}",
        py_stdout
    );
    assert_eq!(
        ap_stdout, py_stdout,
        "byte divergence vs CPython 3.14\n--- probe ---\n{}\n--- ap ---\n{}\n--- py ---\n{}",
        code, ap_stdout, py_stdout
    );
}

// ===========================================================================
// gh #319 tokenize
// ===========================================================================
#[test]
fn gh319_tokenize_faces() {
    assert_bytes_exact(
        r#"
import tokenize
out = []
for n in ("_builtin_open", "lookup", "open", "ISEOF", "detect_encoding", "TokenInfo"):
    out.append((n, type(getattr(tokenize, n)).__name__))
print(sorted(out))
"#,
    );
    // behavior: roundtrip (oracle pins the trailing '' ENDMARKER element)
    assert_bytes_exact(
        r#"
import io, tokenize
src = "x = 1  # hi\n"
toks = []
for t in tokenize.generate_tokens(io.StringIO(src).readline):
    toks.append(t.string)
print(toks)
"#,
    );
}

// ===========================================================================
// gh #318 timeit
// ===========================================================================
#[test]
fn gh318_timeit_faces() {
    assert_bytes_exact(
        r#"
import timeit
print(type(timeit._globals).__name__)
print(type(timeit.default_timer).__name__)
print(callable(timeit.default_timer))
print(timeit.timeit("pass", number=1) >= 0.0)
"#,
    );
}

// ===========================================================================
// gh #317 tempfile
// ===========================================================================
#[test]
fn gh317_tempfile_faces() {
    assert_bytes_exact(
        r#"
import tempfile
print(type(tempfile.SpooledTemporaryFile).__name__)
print(type(tempfile._allocate_lock).__name__)
print(type(tempfile._once_lock).__name__)
d = tempfile.mkdtemp()
print(d.startswith(tempfile.gettempdir()))
"#,
    );
}

// ===========================================================================
// gh #304 queue
// ===========================================================================
#[test]
fn gh304_queue_faces() {
    assert_bytes_exact(
        r#"
import queue
print(type(queue.deque).__name__)
print(type(queue.heappush).__name__)
print(type(queue.heappop).__name__)
print(type(queue.time).__name__)
q = queue.Queue()
q.put(7)
print(q.get())
"#,
    );
}

// ===========================================================================
// gh #325 zipfile
// ===========================================================================
#[test]
fn gh325_zipfile_faces() {
    assert_bytes_exact(
        r#"
import io, zipfile
print(type(zipfile.ZipExtFile).__name__)
print(type(zipfile._ZipWriteFile).__name__)
print(type(zipfile.crc32).__name__)
buf = io.BytesIO()
with zipfile.ZipFile(buf, "w") as zf:
    zf.writestr("a.txt", "hello")
buf.seek(0)
with zipfile.ZipFile(buf) as zf:
    print(zf.namelist(), zf.read("a.txt"))
"#,
    );
}

// ===========================================================================
// gh #291 importlib.metadata
// ===========================================================================
#[test]
fn gh291_importlib_metadata_faces() {
    assert_bytes_exact(
        r#"
import importlib.metadata as md
print(type(md._collections).__name__)
print(type(md._functools).__name__)
print(type(md._itertools).__name__)
print(type(md.starmap).__name__)
print(type(md.starmap(lambda x: x, [(1,)])))
print(sorted(n for n in ("_collections", "_functools", "_itertools", "starmap", "version", "distribution") if hasattr(md, n)))
"#,
    );
}

// ===========================================================================
// gh #292 inspect
// ===========================================================================
#[test]
fn gh292_inspect_faces() {
    assert_bytes_exact(
        r#"
import inspect
print(type(inspect.Format).__name__)
print(type(inspect._get_dunder_dict_of_class).__name__)
print(type(inspect._static_getmro).__name__)
print(type(inspect.attrgetter).__name__)
print(type(inspect.iskeyword).__name__)
print(inspect.iskeyword("def"), inspect.iskeyword("notakw"))
def f(a, b: int = 2) -> str:
    pass
print(str(inspect.signature(f)))
"#,
    );
}

// ===========================================================================
// Cross-face: the combined dir()-surface dump for all 7 modules must be
// byte-identical.
// ===========================================================================
#[test]
fn facenames_small_combined_surface() {
    assert_bytes_exact(
        r#"
import json
# tempfile's dir-fd rmtree machinery (_nofollow_mode, _resetflags, _resetperms_at,
# _resetperms_fd, _rmtree_use_dir_fd, _stat) landed upstream AFTER the 3.14.7 tag our
# vendored stdlib freezes (gh #409): a newer reference python exposes them, ours cannot.
# Filter them so the differential compares faces our tag can carry, per the gh #398
# oracle-matched-version discipline.
import tempfile as _tf
_TEMPFILE_PATCH_ADDS = {"_nofollow_mode", "_resetflags", "_resetperms_at",
                        "_resetperms_fd", "_rmtree_use_dir_fd", "_stat"}
# gh #602 T7: _ap_env_flag is antipythony's own env-probe instrumentation
# (vendored inspect.py/annotationlib.py) — present on EVERY platform, absent
# in every CPython oracle. Same skip discipline as the tempfile patch-adds.
_AP_INSTRUMENTATION = {"_ap_env_flag"}
mods = ["tokenize", "timeit", "tempfile", "queue", "zipfile", "inspect"]
out = {}
for mn in mods:
    m = __import__(mn, fromlist=["*"])
    skip = _TEMPFILE_PATCH_ADDS if mn == "tempfile" else set()
    skip = skip | _AP_INSTRUMENTATION
    out[mn] = {n: type(getattr(m, n)).__name__ for n in dir(m)
               if not n.startswith("__") and n not in skip}
import importlib.metadata as md
out["importlib.metadata"] = {n: type(getattr(md, n)).__name__ for n in dir(md) if not n.startswith("__")}
print(json.dumps(out, sort_keys=True))
"#,
    );
}
