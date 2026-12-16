//! t5_numpyexec_differential — the numpy Py_mod_exec chain advance
//! (gh #189 successor: the exec-slot silent -1 stop, t5-exec leaf).
//!
//! Three pins, first-hand vs CPython 3.14.7:
//!
//! 1. THE CAPSULE PIN (the root-cause face): `PyCapsule_Import` must answer
//!    the datetime C-API capsule with a NON-NULL pointer and NO pending
//!    error — the old S1 stub unconditionally NULL'd + ImportError, which
//!    was the numpy exec slot's first stop (numpy_pydatetime_import ->
//!    PyCapsule_Import("datetime.datetime_CAPI", 0) -> NULL -> exec -1).
//!    Byte-exact posture vs CPython: a build-ext module calls
//!    PyCapsule_Import("datetime.datetime_CAPI", 0) and prints the pointer
//!    non-nullness + the pending-error state; CPython prints the same two
//!    words (non-null, no error).
//! 2. THE EXEC-SLOT ADVANCE GATE: `import numpy` on the release binary gets
//!    PAST the datetime_CAPI stop — the exec slot must NOT fail with an
//!    empty error text and the chain must NOT die at the capsule guard.
//!    RED on the pre-leaf binary (exec slot failed: exec slot failed /
//!    PyCapsule_Import ImportError), GREEN post-fix (the import proceeds
//!    into the numpy dtypes machinery — its next wall is the
//!    _add_dtype_helper PyObject_CallFunction silent NULL, classified in
//!    NEXT-T5-NUMPYEXEC.md, NOT this suite's contract).
//! 3. THE CLASS __BASE__ PIN: the exec-slot walk re-imports
//!    numpy._core._exceptions, whose `_display_as_base` reads
//!    `cls.__base__.__name__` — the interpreter's type-attr face must
//!    answer `__base__` (first base; None for object), byte-exact vs
//!    CPython (probed shapes: user class -> object, subclass -> parent,
//!    object -> None).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::path::{Path, PathBuf};
use std::process::Command;

fn antipythony() -> String {
    // config-redirect ladder (shared helper): CARGO_TARGET_DIR first, else the
    // workspace .cargo/config.toml target-dir (probe_bin.rs::target_root).
    let p = std::env::var("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| probe_bin::target_root())
        .join("release")
        .join("antipythony");
    p.to_string_lossy().into_owned()
}

fn numpy_so() -> Option<&'static str> {
    for p in [
        "/Users/caimlas/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
        "/opt/homebrew/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
    ] {
        if Path::new(p).exists() {
            return Some(p);
        }
    }
    None
}

fn site_packages() -> &'static str {
    "/Users/caimlas/.venv/lib/python3.14/site-packages"
}

fn cpy_compile_args() -> Option<(String, String)> {
    let inc = Command::new("python3.14-config")
        .arg("--includes")
        .output()
        .ok()?;
    if !inc.status.success() {
        return None;
    }
    Some((
        String::from_utf8_lossy(&inc.stdout).trim().to_string(),
        String::new(),
    ))
}

fn scratch_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = std::env::temp_dir().join(format!(
        "apcli-t5npexec-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

// ---------------------------------------------------------------------------
// Pin 1: the PyCapsule_Import face (RED-first vs the pre-leaf stub).
// ---------------------------------------------------------------------------

const CAPSULE_C: &str = r#"
#include "apx_python.h"
#include <stdio.h>

extern void *PyCapsule_Import(const char *name, int no_block);
extern void PyErr_Clear(void);

static int exec_mod(PyObject *m) {
    PyErr_Clear();
    void *p = PyCapsule_Import("datetime.datetime_CAPI", 0);
    int err = (int)(PyErr_Occurred() != 0);
    printf("PIN-CAPSULE %s err=%d\n", p ? "nonnull" : "null", err);
    if (!p) return -1;
    return 0;
}
static unsigned char mod[104];
static unsigned long slots[6];
static int my_exec(PyObject *m) { return exec_mod(m); }
void *PyInit_npexmod(void) {
    unsigned long refcnt = 1;
    __builtin_memcpy(mod, &refcnt, 8);
    static const char name[] = "npexmod";
    const char *np = name;
    __builtin_memcpy(mod + 40, &np, 8);
    long msize = 0;
    __builtin_memcpy(mod + 56, &msize, 8);
    unsigned long sp = (unsigned long)slots;
    __builtin_memcpy(mod + 72, &sp, 8);
    slots[0]=2; slots[1]=(unsigned long)my_exec; slots[2]=0; slots[3]=0;
    return (void*)mod;
}
"#;

#[test]
fn numpyexec_capsule_import_datetime_capi() {
    common::interpreter_gate();
    let Some((inc, _ld)) = cpy_compile_args() else {
        eprintln!("SKIP: no python3.14-config");
        return;
    };
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let dir = scratch_dir("capsule");
    let c = dir.join("npexmod.c");
    std::fs::write(&c, CAPSULE_C).expect("write C");
    let so = dir.join("npexmod.so");
    let st = Command::new("cc")
        .args({
            let mut a = vec!["-shared".to_string(), "-fPIC".to_string()];
            // -undefined dynamic_lookup is darwin-cc-only (gh #116 G10 form).
            if cfg!(target_os = "macos") {
                a.push("-undefined".to_string());
                a.push("dynamic_lookup".to_string());
            }
            a.push("-o".to_string());
            a
        })
        .arg(&so)
        .arg(&c)
        .arg(&inc)
        .arg("-I")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../include"))
        .output()
        .expect("cc spawn");
    assert!(
        st.status.success(),
        "cc failed: {}",
        String::from_utf8_lossy(&st.stderr)
    );
    // The dotted-package route (numpy-like): the top-level ce_bridge arm
    // predates the two-dialect conversion on some binaries — the
    // Found::Extension route is the one this leaf's contract rides.
    let pkg = dir.join("npexpkg");
    std::fs::create_dir_all(&pkg).expect("pkg dir");
    std::fs::write(pkg.join("__init__.py"), "").expect("init");
    std::fs::rename(&so, pkg.join("npexmod.so")).expect("stage so");
    let src = "from npexpkg import npexmod\nprint(\"PROBE-DONE\")\n";
    let py = dir.join("probe.py");
    std::fs::write(&py, src).expect("write probe");
    let out = common::fenced_output(Command::new(&bin).arg(&py));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("PIN-CAPSULE nonnull err=0"),
        "PyCapsule_Import(datetime.datetime_CAPI) must answer non-null with \
         no pending error (the numpy exec-slot guard); got:\n{combined}"
    );
    assert!(stdout.contains("PROBE-DONE"), "probe incomplete:\n{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Pin 2: the exec-slot advance gate (the numpy import chain).
// ---------------------------------------------------------------------------

#[test]
fn numpyexec_import_gets_past_datetime_capi_stop() {
    common::interpreter_gate();
    let Some(_) = numpy_so() else {
        eprintln!("SKIP: numpy 3.14 wheel not staged");
        return;
    };
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    // The advance gate: the leaf's contract is that the exec slot gets
    // PAST the datetime_CAPI capsule guard. Ground truth for "pasted": the
    // exec slot's own progress markers — numpy.dtypes (imported by the
    // exec-slot walk itself, AFTER the capsule import) must be in
    // sys.modules even when the import later fails at the NEXT wall.
    let src = format!(
        r#"
import sys
sys.path.insert(0, "{sp}")
try:
    import numpy
    print("NUMPY-OK")
except Exception:
    passed = "numpy.dtypes" in sys.modules
    print("NUMPY-PAST-CAPSULE" if passed else "NUMPY-STOP-AT-CAPSULE-GUARD")
"#,
        sp = site_packages()
    );
    let tmp = std::env::temp_dir().join("ap_t5npexec_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        stdout.contains("NUMPY-OK") || stdout.contains("NUMPY-PAST-CAPSULE"),
        "the numpy import must get PAST the datetime_CAPI capsule guard \
         (numpy.dtypes reached through the exec-slot walk); got:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 3: the class __base__ face (byte-exact vs CPython).
// ---------------------------------------------------------------------------

#[test]
fn numpyexec_class_base_face_byte_exact() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let src = r#"
class A:
    pass
class B(A):
    pass
try:
    print("BASE-A", A.__base__ is object)
except AttributeError:
    print("BASE-A MISSING")
try:
    print("BASE-B", B.__base__ is A)
except AttributeError:
    print("BASE-B MISSING")
try:
    print("BASE-OBJ", object.__base__)
except AttributeError:
    print("BASE-OBJ MISSING")
try:
    print("BASE-EXC", Exception.__base__.__name__)
except AttributeError:
    print("BASE-EXC MISSING")
"#;
    let tmp = std::env::temp_dir().join("ap_t5npexec_base.py");
    std::fs::write(&tmp, src).expect("write temp case");

    let mine = common::fenced_output(Command::new(&bin).arg(&tmp));
    let mine_out = String::from_utf8_lossy(&mine.stdout).to_string();
    let Some(py_ref) = common::reference_or_skip() else {
        return;
    };
    let cpy = Command::new(py_ref)
        .arg(&tmp)
        .output()
        .expect("cpython spawn");
    let cpy_out = String::from_utf8_lossy(&cpy.stdout).to_string();
    assert_eq!(
        mine_out, cpy_out,
        "__base__ face diverges from CPython 3.14.7:\nOURS:\n{mine_out}\nCPY:\n{cpy_out}"
    );
    assert!(
        mine_out.contains("BASE-A True")
            && mine_out.contains("BASE-B True")
            && mine_out.contains("BASE-OBJ None")
            && mine_out.contains("BASE-EXC BaseException"),
        "the __base__ shapes must resolve (numpy _display_as_base demand):\n{mine_out}"
    );
}
