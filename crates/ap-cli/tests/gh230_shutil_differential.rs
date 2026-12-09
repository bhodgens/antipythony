//! gh #230 differential — the shutil public surface (vendored pristine
//! CPython Lib/shutil.py, sha 28a5df64…), byte-exact vs the CPython 3.14
//! reference (tests/common seam, same fence as gh243/gh245).
//!
//! The native shutil stub under-filled dir() by 25 public names. The
//! vendored file IS the face: copyfileobj/copymode/copystat/chown/
//! SameFileError + the archive registry (get_archive_formats/
//! register_archive_format/unregister_archive_format/get_unpack_formats/
//! register_unpack_format/unregister_unpack_format) + the os/sys/stat/
//! errno/fnmatch/collections module attrs. Real file operations
//! (copyfile/copymode/copystat/copytree/rmtree) are exercised against real
//! temp dirs so the OS seams are live, not mocked. get_terminal_size/which
//! stay on the native OS seams (byte-exact vs CPython on this host).
//!
//! Dup: none recorded. Gate companions: values corpus 53/53,
//! stdlib_modules_differential 60/60, gh245 dir suite 18/18.
//! Cites gh #229 (duplicate — closed against this same face).

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
/// Same discipline as gh243_smallmods_differential::assert_differential.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh230_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\nref: {expected_out:?}\nimpl: {actual_out:?}"
    );
}

// ------------------------------------------------------------- dir/__all__ --

#[test]
fn shutil_dir_full_surface() {
    common::interpreter_gate();
    // The 25 missing public names present + the private plumbing absent
    // from BOTH interpreters (byte-exact dir()).
    assert_differential(
        r#"
import shutil
names = dir(shutil)
pub = [n for n in names if not n.startswith("_")]
for n in ("copyfileobj", "copyfile", "copymode", "copystat", "copy", "copy2",
          "copytree", "rmtree", "move", "which", "chown", "SameFileError",
          "Error", "SpecialFileError", "ExecError", "ReadError",
          "RegistryError", "get_archive_formats", "register_archive_format",
          "unregister_archive_format", "get_unpack_formats",
          "register_unpack_format", "unregister_unpack_format",
          "make_archive", "unpack_archive", "ignore_patterns",
          "get_terminal_size", "disk_usage"):
    print(n, n in names)
print(len(pub))
print(shutil.__all__ is not None, "copytree" in shutil.__all__)
"#,
    );
}

// -------------------------------------------------------- exception faces --

#[test]
fn shutil_exceptions_hierarchy() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shutil
print(shutil.SameFileError.__mro__[:3])
print(shutil.Error.__mro__[:2])
print(issubclass(shutil.SameFileError, shutil.Error))
print(issubclass(shutil.SpecialFileError, shutil.Error))
print(issubclass(shutil.ExecError, shutil.Error))
print(issubclass(shutil.ReadError, shutil.Error))
print(issubclass(shutil.RegistryError, shutil.Error))
print(shutil.SameFileError("x").args)
"#,
    );
}

// ------------------------------------------------------------ copyfileobj --

#[test]
fn shutil_copyfileobj_real_io() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shutil, io
src = io.BytesIO(b"hello copyfileobj")
dst = io.BytesIO()
n = shutil.copyfileobj(src, dst)
print(n, dst.getvalue())
src.seek(0); dst = io.BytesIO()
n = shutil.copyfileobj(src, dst, length=7)
print(n, dst.getvalue())
src.seek(0); dst = io.BytesIO()
n = shutil.copyfileobj(src, dst, length=1000)
print(n, dst.getvalue())
try:
    shutil.copyfileobj(io.BytesIO(b"x"), io.BytesIO(), length=0)
except ValueError as e:
    print("ValueError", str(e))
"#,
    );
}

// --------------------------------------------------- copyfile + SameFile --

#[test]
fn shutil_copyfile_samefile_error() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shutil, os, tempfile
d = tempfile.mkdtemp()
a = os.path.join(d, "a.txt")
b = os.path.join(d, "b.txt")
open(a, "w").write("copy me")
ret = shutil.copyfile(a, b)
print(os.path.basename(ret), open(b).read())
try:
    shutil.copyfile(a, a)
except shutil.SameFileError as e:
    print("SameFileError", e.filename, e.filename2)
try:
    shutil.copyfile(a, os.path.join(d, "nope", "x"))
except FileNotFoundError as e:
    print("FileNotFoundError")
"#,
    );
}

// --------------------------------------------- copymode / copystat / chown --

#[test]
fn shutil_copymode_copystat_chown() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shutil, os, stat, tempfile
d = tempfile.mkdtemp()
src = os.path.join(d, "src"); dst = os.path.join(d, "dst")
open(src, "w").write("s"); open(dst, "w").write("d")
os.chmod(src, 0o640)
shutil.copymode(src, dst)
print(oct(stat.S_IMODE(os.stat(dst).st_mode)))
os.chmod(src, 0o755)
shutil.copystat(src, dst)
print(oct(stat.S_IMODE(os.stat(dst).st_mode)))
# chown on the current uid/gid (no privilege needed)
uid, gid = os.getuid(), os.getgid()
shutil.chown(dst, uid, gid)
print(os.stat(dst).st_uid == uid, os.stat(dst).st_gid == gid)
shutil.chown(dst, uid)  # gid-only form
print(os.stat(dst).st_uid == uid)
try:
    shutil.chown(dst, -1)
except TypeError as e:
    print("TypeError")
"#,
    );
}

// ------------------------------------------------------- archive registry --

#[test]
fn shutil_archive_registry() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shutil
fmts = shutil.get_archive_formats()
print([n for n, _ in fmts])
ufs = [n for n, _ext, _desc in shutil.get_unpack_formats()]
print("gztar" in fmts[0][0] or "gzip" in fmts[0][0], "tar" in ufs, "zip" in ufs)
shutil.register_archive_format("myfmt", lambda b, kw: None, (()), "custom")
print("myfmt" in [n for n, _ in shutil.get_archive_formats()])
shutil.unregister_archive_format("myfmt")
print("myfmt" in [n for n, _ in shutil.get_archive_formats()])
shutil.register_unpack_format("myufmt", [".xyz"], lambda a, b, c: None)
print("myufmt" in [n for n, _e, _d in shutil.get_unpack_formats()])
shutil.unregister_unpack_format("myufmt")
print("myufmt" in [n for n, _e, _d in shutil.get_unpack_formats()])
try:
    shutil.register_unpack_format("bad", [], lambda: None)
except shutil.RegistryError as e:
    print("RegistryError")
"#,
    );
}

// --------------------------------------------------------------- copytree --

#[test]
fn shutil_copytree_rmtree_roundtrip() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shutil, os, tempfile
d = tempfile.mkdtemp()
tree = os.path.join(d, "tree")
os.makedirs(os.path.join(tree, "sub"))
open(os.path.join(tree, "f.txt"), "w").write("A")
open(os.path.join(tree, "sub", "g.txt"), "w").write("B")
dst = os.path.join(d, "copy")
shutil.copytree(tree, dst)
print(sorted(os.listdir(dst)), open(os.path.join(dst, "sub", "g.txt")).read())
try:
    shutil.copytree(tree, dst)
except FileExistsError as e:
    print("FileExistsError")
shutil.rmtree(dst)
print(os.path.exists(dst))
try:
    shutil.rmtree(os.path.join(d, "missing"), ignore_errors=False)
except FileNotFoundError as e:
    print("FileNotFoundError")
print(shutil.rmtree(os.path.join(d, "missing"), ignore_errors=True))
"#,
    );
}

// ------------------------------------------------- copytree + DirEntry.stat --

#[test]
fn shutil_copytree_direntry_stat_differential() {
    common::interpreter_gate();
    // gh #212 residual: DirEntry.stat raised "not supported", so
    // copytree's _copytree (entry.stat(follow_symlinks=False) per entry
    // in _stat/copystat) failed on every nested tree. The face answers
    // with a real os.stat_result for entry.path (follow=True) / the
    // lstat form (follow=False), cached per entry like CPython. The
    // stat fields are checked for sanity (not byte-printed — st_ino,
    // timestamps and the repr vary across the two interpreters).
    assert_differential(
        r#"
import shutil, os, tempfile
d = tempfile.mkdtemp()
tree = os.path.join(d, "tree")
os.makedirs(os.path.join(tree, "sub", "leaf"))
open(os.path.join(tree, "f.txt"), "w").write("A")
open(os.path.join(tree, "sub", "g.txt"), "w").write("B")
open(os.path.join(tree, "sub", "leaf", "h.txt"), "w").write("C")
dst = os.path.join(d, "copy")
shutil.copytree(tree, dst)
print(sorted(os.listdir(dst)))
print(open(os.path.join(dst, "f.txt")).read(), open(os.path.join(dst, "sub", "g.txt")).read(), open(os.path.join(dst, "sub", "leaf", "h.txt")).read())
# DirEntry.stat directly: a real stat_result with the fs-type sanity bits
entries = list(os.scandir(tree))
e = [x for x in entries if x.name == "f.txt"][0]
st = e.stat()
print(st.st_size, os.stat(tree + "/f.txt").st_size)
print(e.stat(follow_symlinks=False).st_size)
print(e.stat() is e.stat())  # cached: identical object on re-call
de = [x for x in entries if x.name == "sub"][0]
print(de.is_dir())
print(os.path.samestat(os.lstat(tree), os.fstat(os.open(tree, os.O_RDONLY))))
print(os.path.isdir(os.path.join(dst, "sub", "leaf")))
"#,
    );
}

// ------------------------------------------------------------- move + which --

#[test]
fn shutil_move_which_disk_usage() {
    common::interpreter_gate();
    assert_differential(
        r#"
import shutil, os, tempfile
d = tempfile.mkdtemp()
a = os.path.join(d, "a.txt")
open(a, "w").write("move me")
b = os.path.join(d, "b.txt")
shutil.move(a, b)
print(os.path.exists(a), open(b).read())
# move dir into dir
t1 = os.path.join(d, "t1"); os.makedirs(t1)
t2 = os.path.join(d, "t2"); os.makedirs(t2)
shutil.move(t1, t2)
print(os.path.isdir(os.path.join(t2, "t1")))
w = shutil.which("sh", path="/bin")
print(w)
du = shutil.disk_usage("/")
print(du.total > 0, du.free > 0, du.used > 0)
print(len(shutil.get_terminal_size()))
"#,
    );
}
