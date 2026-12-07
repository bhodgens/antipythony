//! gh #242 — threading module surface completion: deprecated aliases +
//! getprofile/gettrace + private/dir() names, byte-exact vs CPython 3.14.
//!
//! LANDABLE sweep findings (2026-12-06, duplicate #241):
//!   1. Deprecated module aliases `currentThread` / `activeCount` were
//!      absent (twisted-era `threading.currentThread` imports broke).
//!      CPython 3.14: callable + DeprecationWarning at call, NOT in
//!      __all__.
//!   2. `getprofile` / `gettrace` round-trip face absent; settrace/
//!      setprofile accepted but dropped the hook.
//!   3. Module `__all__` absent; `__doc__` diverged; private dir() names
//!      (WeakSet, _MainThread, _DummyThread, _PyRLock, _CRLock, _LockType,
//!      _ThreadHandle, _DeleteDummyThreadOnDel, _HAVE_THREAD_NATIVE_ID,
//!      _SHUTTING_DOWN) absent.
//!   4. Thread.getName/setName deprecated warnings (3.14 keeps the
//!      methods, warns; isAlive REMOVED — absent both engines).
//!   5. stack_size stores + returns the value (0 = platform default);
//!      values below the platform minimum raise ValueError.
//!
//! Every case runs BOTH interpreters on the same source; stdout bytes +
//! exit code must match exactly (S-05-5 observable-behavior gate).
//! Reference resolution + skip policy live in tests/common/mod.rs.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
/// Mirrors gh234_operator_differential::assert_differential (same fence,
/// same ap-run-eval bin, same temp-case shape).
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
    let tmp = std::env::temp_dir().join(format!("ap_gh242_case_{}_{}.py", std::process::id(), n));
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
        expected_out,
        actual_out,
        "stdout mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    let _ = std::fs::remove_file(&tmp);
}

// ---------------------------------------------------------------------------
// 1. Deprecated module aliases exist, warn + delegate, NOT in __all__.
// ---------------------------------------------------------------------------

#[test]
fn gh242_deprecated_module_aliases() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading, warnings

# Presence (the twisted import shape).
missing = [n for n in ("currentThread", "activeCount", "getprofile", "gettrace")
           if not hasattr(threading, n)]
print("missing:", missing)

# In __all__ or not (CPython 3.14: NOT).
print("in_all:", sorted(n for n in ("currentThread", "activeCount")
                        if n in threading.__all__))

# Warn + delegate semantics (captured warnings: message + category).
with warnings.catch_warnings(record=True) as w:
    warnings.simplefilter("always")
    t = threading.currentThread()
    c = threading.activeCount()
    msgs = [str(x.message) for x in w]
    cats = sorted({x.category.__name__ for x in w})
print("count:", t.name is not None, c >= 1)
for m in msgs:
    print("msg:", m)
print("cats:", cats)

# Alias and modern face agree on the value.
with warnings.catch_warnings(record=True):
    warnings.simplefilter("ignore")
    ok = threading.currentThread() is threading.current_thread()
print("same_obj:", ok)
print("same_count:", threading.activeCount() == threading.active_count())
"#,
    );
}

// ---------------------------------------------------------------------------
// 2. gettrace/getprofile round-trip (None default, set -> get -> clear).
// ---------------------------------------------------------------------------

#[test]
fn gh242_gettrace_getprofile_roundtrip() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading

# Defaults.
print(threading.gettrace(), threading.getprofile())

def f(a, b, c):
    pass
# settrace stores; gettrace returns the SAME object; None clears.
# NOTE: settrace_all_threads/setprofile_all_threads invoke the hook with 3
# frame args in CPython, so the 0-arg shape would raise there — we use a
# 3-arg f to be safe for both forms.

threading.settrace(f)
threading.setprofile(f)
print(threading.gettrace() is f, threading.getprofile() is f)

# settrace_all_threads / setprofile_all_threads store into the same slots.
threading.settrace_all_threads(f)
print(threading.gettrace() is f)
threading.setprofile_all_threads(f)
print(threading.getprofile() is f)

threading.settrace(None)
threading.setprofile(None)
print(threading.gettrace(), threading.getprofile())

# Non-callable junk is accepted-and-stored per CPython 3.14 (validation
# happens at thread start, not at set time).
threading.settrace(42)
print(threading.gettrace())
threading.settrace(None)

# Docstrings byte-exact (3.14 pins these).
print(repr(threading.gettrace.__doc__))
print(repr(threading.getprofile.__doc__))
"#,
    );
}

// ---------------------------------------------------------------------------
// 3. __all__ byte-exact (full list, order + membership).
// ---------------------------------------------------------------------------

#[test]
fn gh242_all_list_byte_exact() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading
print(threading.__all__)
print(len(threading.__all__))
# Deprecated aliases are NOT in __all__.
print([n for n in ("currentThread", "activeCount") if n in threading.__all__])
# __doc__ byte-exact.
print(repr(threading.__doc__))
"#,
    );
}

// ---------------------------------------------------------------------------
// 4. Private dir() surface (issue text + oracle): names present + kinds.
// ---------------------------------------------------------------------------

#[test]
fn gh242_private_dir_surface() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading

names = ("WeakSet", "_CRLock", "_DeleteDummyThreadOnDel", "_DummyThread",
         "_HAVE_THREAD_NATIVE_ID", "_LockType", "_MainThread", "_PyRLock",
         "_SHUTTING_DOWN", "_ThreadHandle")
missing = [n for n in names if not hasattr(threading, n)]
print("missing:", missing)

# Bool constants pin byte-exact.
print(threading._HAVE_THREAD_NATIVE_ID)
print(threading._SHUTTING_DOWN)

# Callable/type members expose callable/type faces (repr differs between
# engines for dynamically-minted classes, so only assert the KIND).
for n in names:
    import builtins
    v = getattr(threading, n)
    if isinstance(v, str):
        print(n, "str")
    else:
        try:
            v.__call__
            print(n, "callable-ish")
        except AttributeError:
            print(n, type(v).__name__)
"#,
    );
}

// ---------------------------------------------------------------------------
// 5. Thread.getName/setName deprecated warnings; isAlive REMOVED (3.14).
// ---------------------------------------------------------------------------

#[test]
fn gh242_thread_getname_setname() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading, warnings

t = threading.Thread(name="q")
missing = [n for n in ("getName", "setName") if not hasattr(t, n)]
print("missing:", missing)
# 3.14 REMOVED isAlive on instances.
print("isAlive:", hasattr(t, "isAlive"))

with warnings.catch_warnings(record=True) as w:
    warnings.simplefilter("always")
    print(t.getName())
    t.setName("r")
    print(t.name, t.getName())
    msgs = [str(x.message) for x in w]
    cats = sorted({x.category.__name__ for x in w})
for m in msgs:
    print("msg:", m)
print("cats:", cats)
print(repr(t.getName.__doc__))
print(repr(t.setName.__doc__))
"#,
    );
}

// ---------------------------------------------------------------------------
// 6. stack_size: get/set round-trip, 0 = platform default, invalid values
//    raise, non-int raises TypeError.
// ---------------------------------------------------------------------------

#[test]
fn gh242_stack_size_semantics() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading

# Default on this platform (macOS: 0 = platform default).
print(threading.stack_size())

# 0 accepted; the RETURN is the PREVIOUS value (CPython contract).
print(threading.stack_size(0))
print(threading.stack_size())

# Valid values round-trip: setter returns previous, getter returns stored.
print(threading.stack_size(1 << 20))
print(threading.stack_size())

# Below the platform minimum: ValueError with the byte-exact message.
try:
    threading.stack_size(-1)
except ValueError as e:
    print("VE:", e)

try:
    threading.stack_size(1024)
except ValueError as e:
    print("VE:", e)

# Non-int: TypeError (byte-exact message via _thread).
try:
    threading.stack_size("x")
except TypeError as e:
    print("TE:", e)

# bool IS an int: True = 1 -> ValueError (below minimum).
try:
    threading.stack_size(True)
except ValueError as e:
    print("VE:", e)

# Float: TypeError.
try:
    threading.stack_size(1.5)
except TypeError as e:
    print("TE:", e)

# Restore default.
threading.stack_size(0)
print(threading.stack_size())
"#,
    );
}

// ---------------------------------------------------------------------------
// 7. settrace/setprofile/all_threads + getprofile/gettrace callable faces:
//    module attributes exist with __name__ + __module__ == 'threading'.
// ---------------------------------------------------------------------------

#[test]
fn gh242_hook_function_faces() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading

for n in ("gettrace", "getprofile", "settrace", "setprofile",
          "settrace_all_threads", "setprofile_all_threads"):
    f = getattr(threading, n)
    print(n, f.__name__, f.__module__)

# gettrace/getprofile take no args.
try:
    threading.gettrace(1)
except TypeError as e:
    print("GT-arity:", "raises")
"#,
    );
}

// ---------------------------------------------------------------------------
// 8. dir(threading) contains the full required name set (both engines).
// ---------------------------------------------------------------------------

#[test]
fn gh242_dir_membership() {
    common::interpreter_gate();
    assert_differential(
        r#"
import threading

required = ("currentThread", "activeCount", "getprofile", "gettrace",
            "WeakSet", "_CRLock", "_MainThread", "_DummyThread", "_PyRLock",
            "_LockType", "_ThreadHandle", "_SHUTTING_DOWN",
            "_HAVE_THREAD_NATIVE_ID", "_DeleteDummyThreadOnDel",
            "current_thread", "active_count", "stack_size",
            "settrace_all_threads", "setprofile_all_threads",
            "excepthook", "ExceptHookArgs", "_register_atexit", "_RLock")
d = dir(threading)
missing = [n for n in required if n not in d]
print("missing:", missing)
print("__all__:", "__all__" in d)
print("__doc__:", "__doc__" in d)
"#,
    );
}
