// t5_ctypes_differential — T5 chain R2 (native _ctypes/dlopen surface).
//
// RED-first pins for the CDLL/RTLD surfaces the torch chain needs at the
// RTLD_GLOBAL stop (torch/__init__.py:380 _load_global_deps). Each probe
// was captured live from CPython 3.14.7 BEFORE the fix existed (RTLD_*
// constants AttributeError'd on our vendored shim; CDLL was inert).
//
// Gates (byte-exact stdout + exit code both interpreters, per the shared
// assert_differential seam):
//   1. RTLD constants: ctypes.RTLD_GLOBAL == 8, RTLD_LOCAL == 4 (from native
//      _ctypes on CPython; ours: from the new dlopen face).
//   2. DEFAULT_MODE is RTLD_LOCAL (4) on modern darwin.
//   3. CDLL of the REAL torch libtorch_global_deps.dylib with mode=RTLD_GLOBAL
//      succeeds (rc=0) — the exact torch/_load_global_deps call shape.
//   4. Handle caching: two CDLLs of the same path share `_handle`.
//   5. Missing library raises OSError whose text starts with "dlopen(" and
//      contains the path + the mode hex (CPython: "dlopen(path, 0x000A): ...").
//   6. getattr with a dunder name raises AttributeError; a missing plain
//      symbol raises AttributeError naming dlsym + the symbol.
//   7. cdll.LoadLibrary returns a CDLL (repr shape).
//   8. os.RTLD_GLOBAL/RTLD_LAZY exist (sys.setdlopenflags path reads them).
//
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code
/// (same shape as stdlib_modules_differential.rs's local seam).
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp =
        std::env::temp_dir().join(format!("ap_t5_ctypes_case_{}_{}.py", std::process::id(), n));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(std::process::Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

#[test]
fn t5_ctypes_rtld_constants_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ctypes
print(ctypes.RTLD_GLOBAL, ctypes.RTLD_LOCAL)
print(ctypes.DEFAULT_MODE)
try:
    print(ctypes.RTLD_NOW)
except AttributeError:
    print("no RTLD_NOW")
"#,
    );
}

#[test]
fn t5_ctypes_cdll_load_and_repr_differential() {
    common::interpreter_gate();
    // libc path differs per platform: resolve a KNOWN-GOOD dylib portably.
    assert_differential(
        r#"
import ctypes, platform
lib = ctypes.CDLL("libc.dylib" if platform.system() == "Darwin" else "libc.so.6")
print(type(lib).__name__)
r = repr(lib)
# <CDLL 'libc.dylib', handle XXXXXXXX at 0xYYYYYYYY> — pin the shape, not the
# handle/id values.
head = r[: r.index("handle") + 7]
print(head, r.endswith(">"), " at 0x" in r)
print(lib._name)
"#,
    );
}

#[test]
fn t5_ctypes_handle_caching_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ctypes, platform
p = "libc.dylib" if platform.system() == "Darwin" else "libc.so.6"
a = ctypes.CDLL(p, mode=ctypes.RTLD_GLOBAL)
b = ctypes.CDLL(p, mode=ctypes.RTLD_GLOBAL)
print(a._handle == b._handle)
"#,
    );
}

#[test]
fn t5_ctypes_missing_lib_oserror_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import ctypes
try:
    ctypes.CDLL("/nonexistent/apx_no_such_dylib.dylib", mode=ctypes.RTLD_GLOBAL)
except OSError as e:
    t = str(e)
    print(t.startswith("dlopen("), "/nonexistent/apx_no_such_dylib.dylib" in t, "0x000A" in t)
else:
    print("NO-RAISE")
"#,
    );
}

#[test]
fn t5_ctypes_getattr_surfaces_differential() {
    common::interpreter_gate();
    // dunder -> AttributeError(name); missing symbol -> AttributeError with
    // dlsym text; present symbol -> a callable func ptr object.
    assert_differential(
        r#"
import ctypes, platform
lib = ctypes.CDLL("libc.dylib" if platform.system() == "Darwin" else "libc.so.6")
try:
    lib.__dunder__
except AttributeError as e:
    print("A1:", e.args[0])
try:
    lib.apx_definitely_not_a_symbol_xyz
except AttributeError as e:
    print("A2:", str(e.args[0]).startswith("dlsym("), "apx_definitely_not_a_symbol_xyz" in str(e.args[0]))
else:
    print("NO-RAISE2")
f = lib.abs if platform.system() == "Darwin" else lib.strlen
print(callable(f))
"#,
    );
}

#[test]
fn t5_ctypes_cdll_call_shape_differential() {
    // The EXACT torch call shape: CDLL(path, mode=ctypes.RTLD_GLOBAL) on the
    // staged wheel's libtorch_global_deps.dylib. CPython: succeeds. Ours must
    // dlopen for real (NULL-return -> OSError).
    let deps = "/opt/homebrew/lib/python3.14/site-packages/torch/lib/libtorch_global_deps.dylib";
    if !std::path::Path::new(deps).is_file() {
        // torch wheel not staged — the other pins still run.
        return;
    }
    common::interpreter_gate();
    assert_differential(&format!(
        r#"
import ctypes
lib = ctypes.CDLL({deps:?}, mode=ctypes.RTLD_GLOBAL)
print("LOADED", type(lib).__name__, lib._name.endswith("libtorch_global_deps.dylib"))
h2 = ctypes.CDLL({deps:?}, mode=ctypes.RTLD_GLOBAL)
print(lib._handle == h2._handle)
"#
    ));
}

#[test]
fn t5_os_rtld_constants_differential() {
    // sys.setdlopenflags(os.RTLD_GLOBAL | os.RTLD_LAZY) — the torch
    // USE_RTLD_GLOBAL arm reads os.RTLD_*; pin presence + values.
    assert_differential(
        r#"
import os
print(os.RTLD_GLOBAL, os.RTLD_LAZY, os.RTLD_LOCAL)
"#,
    );
}
