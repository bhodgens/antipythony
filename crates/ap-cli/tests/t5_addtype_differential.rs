//! t5-addtype (gh #189 round 2): the dtypemeta_wrap_legacy_descriptor
//! `_add_dtype_helper` silent-NULL stop. Chain pin + face pin.
//!
//! 1. THE ADVANCE GATE: `import numpy` on the release binary gets past the
//!    dtypemeta `_add_dtype_helper` wall — ground truth: 24+ legacy dtype
//!    wraps SUCCEED (the whole NPY_NTYPES_LEGACY band registers into
//!    numpy.dtypes) before the next wall. Pre-fix binary: wrap #1 (BoolDType)
//!    NULL'd silently (the shim's va-'s' arm dropped a NULL char* without
//!    setting an error — CPython's va 's' contract maps NULL to None; probed
//!    with a built extension: "Os" + NULL char* => callee receives None,
//!    ret=repr (-5, None)).
//! 2. THE FACE PIN: PyObject_CallFunction("...s...", ..., NULL) — a NULL
//!    alias char* — must hand None to the Python callee and RETURN non-NULL
//!    (byte-shape vs CPython nulltest4 probe).

// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[path = "common/probe_bin.rs"]
mod probe_bin;

use std::path::Path;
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

fn site_packages() -> &'static str {
    "/Users/caimlas/.venv/lib/python3.14/site-packages"
}

// ---------------------------------------------------------------------------
// Pin 1: the exec slot gets past the dtypemeta _add_dtype_helper wall.
// Ground truth: numpy.dtypes lands in sys.modules WITH the wrapped legacy
// DType classes registered (the _add_dtype_helper setattr side effects —
// np.dtypes.BoolDType et al exist) even though the import later fails at
// the NEXT wall. Pre-fix: BoolDType (wrap #1) never registered.
//
// macOS-gated (gh #396b, CI 49601861176): the probe hardcodes the OWNER's
// macOS numpy staging path (`site_packages()` above; the numpy wheel + its
// darwin .so exist only there). On ubuntu CI no wheel is staged: `import
// numpy` raises ModuleNotFoundError BEFORE any dtypemeta work, the except
// arm's `import numpy.dtypes` dies the same way, and the probe exits with
// EMPTY stdout — a red that measures staging, not the wall. The pin's
// ground truth is also mac-specific: the >=16-of-25 band and the exec-slot
// wall sequence were measured against the darwin _multiarray_umath image
// (the t5 numpy chain leaves' probe target). Follows the suite-gating
// precedent for host-content pins (gh212 655e2b09, fw3 2acebabc, gh238
// 77512fc6); pin 2 below stays platform-neutral and runs on ubuntu.
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[test]
fn addtype_exec_gets_past_dtypemeta_add_helper_wall() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    // numpy.dtypes is imported by _add_dtype_helper itself (`from numpy
    // import dtypes`) at the FIRST wrap; the wrapped classes appear as it
    // registers them. BoolDType registration happens at wrap #1 — the
    // pre-fix silent-NULL point.
    let src = format!(
        r#"
import sys
sys.path.insert(0, "{sp}")
try:
    import numpy
    print("NUMPY-OK")
except Exception:
    import numpy.dtypes as dt
    # The legacy band: BoolDType is the FIRST wrap (the pre-fix silent stop).
    registered = [n for n in ("BoolDType", "ByteDType", "UByteDType", "ShortDType",
                              "UShortDType", "IntDType", "UIntDType", "LongDType",
                              "ULongDType", "LongLongDType", "ULongLongDType",
                              "HalfDType", "FloatDType", "DoubleDType",
                              "LongDoubleDType", "CFloatDType", "CDoubleDType",
                              "CLongDoubleDType", "ObjectDType", "DatetimeDType",
                              "TimedeltaDType", "StringDType", "VoidDType",
                              "BytesDType", "UnicodeDType") if hasattr(dt, n)]
    print("DTYPES-REGISTERED", len(registered))
"#,
        sp = site_packages()
    );
    let tmp = std::env::temp_dir().join("ap_t5addtype_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let count: usize = stdout
        .split("DTYPES-REGISTERED")
        .nth(1)
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    assert!(
        stdout.contains("NUMPY-OK") || count >= 16,
        "the numpy import must register the legacy DType band past the \
         _add_dtype_helper wall (>=16 of the 25 wrap classes registered; \
         pre-fix binary registers 0 — BoolDType was wrap #1); \
         got stdout:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 2: the va-'s' NULL char* face (the fix itself). A build-ext module
// whose fn calls PyObject_CallFunction(fn, "Os", obj, NULL) — the exact
// dtypemeta_wrap shape — must SUCCEED with alias=None seen by the callee.
// Ground truth: CPython 3.14.7 (nulltest4 probe): repr = (-5, None).
// ---------------------------------------------------------------------------

#[test]
fn callfunction_os_null_alias_face_byte_exact() {
    common::interpreter_gate();
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    // Compile the probe extension against the interpreter headers.
    let Some((inc, _)) = cpy_compile_args() else {
        eprintln!("SKIP: python3.14-config unavailable");
        return;
    };
    let dir = std::env::temp_dir().join("ap_t5addtype_ext");
    std::fs::create_dir_all(&dir).ok();
    let c = dir.join("apxnullalias.c");
    std::fs::write(
        &c,
        r#"
#include <Python.h>
#include <stdio.h>
static PyObject *probe(PyObject *self, PyObject *args) {
    /* A module-level Python fn with (a, alias=None): the _add_dtype_helper
       shape. A NULL char* in the va 's' slot must reach the callee as None
       (CPython va-'s' contract) and the call must RETURN non-NULL. */
    const char *setup =
        "def helper(a, alias=None):\n"
        "    return (a, alias)\n";
    PyObject *glb = PyDict_New();
    PyDict_SetItemString(glb, "__builtins__", PyEval_GetBuiltins());
    if (!PyRun_String(setup, Py_file_input, glb, glb)) return NULL;
    PyObject *fn = PyDict_GetItemString(glb, "helper");
    PyObject *five = PyLong_FromLong(-5);
    PyObject *r = PyObject_CallFunction(fn, "Os", five, NULL);
    Py_DECREF(five);
    if (r == NULL) return NULL;  /* propagate: error state carries */
    PyObject *repr = PyObject_Repr(r);
    Py_DECREF(r);
    PyObject *out = PyUnicode_FromString(PyUnicode_AsUTF8(repr));
    Py_DECREF(repr);
    return out;
}
static PyMethodDef M[] = {{"probe", probe, METH_NOARGS, NULL}, {NULL,NULL,0,NULL}};
static struct PyModuleDef DEF = {PyModuleDef_HEAD_INIT, "apxnullalias", NULL, -1, M};
PyMODINIT_FUNC PyInit_apxnullalias(void) { return PyModule_Create(&DEF); }
"#,
    )
    .expect("write ext source");
    let so = dir.join("apxnullalias.so");
    let cc = Command::new("cc")
        .args({
            let mut a = vec!["-shared".to_string()];
            // -undefined dynamic_lookup + -arch arm64 are darwin-cc-only.
            if cfg!(target_os = "macos") {
                a.push("-undefined".to_string());
                a.push("dynamic_lookup".to_string());
                a.push("-arch".to_string());
                a.push("arm64".to_string());
            }
            a
        })
        .arg("-I")
        .args(
            inc.split_whitespace()
                .map(|s| s.strip_prefix("-I").unwrap_or(s)),
        )
        .arg(&c)
        .arg("-o")
        .arg(&so)
        .output()
        .expect("cc");
    if !cc.status.success() {
        eprintln!(
            "SKIP: ext compile failed: {}",
            String::from_utf8_lossy(&cc.stderr)
        );
        return;
    }
    let both = |bin: &str, label: &str| -> String {
        let src = dir.join("drv.py");
        std::fs::write(
            &src,
            format!(
                "import sys\nsys.path.insert(0, \"{dir}\")\nimport apxnullalias\nprint(apxnullalias.probe())\n",
                dir = dir.display()
            ),
        )
        .unwrap();
        let out = if label == "cpy" {
            // PATH-resolved reference (the /opt/homebrew hardcode is darwin-only).
            // If no reference exists the run still proceeds on ours only.
            Command::new(common::reference_or_skip().unwrap_or("python3.14"))
                .arg(&src)
                .output()
                .expect("cpy run")
        } else {
            common::fenced_output(Command::new(bin).arg(&src))
        };
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    // The bin arg is ignored for "cpy" — the closure resolves the reference
    // itself via common::reference_or_skip (gh #406: no darwin hardcode).
    let cpy_out = both("", "cpy");
    let apx_out = both(&bin, "apx");
    assert_eq!(
        cpy_out.trim(),
        apx_out.trim(),
        "the va-'s' NULL-alias face must be byte-exact vs CPython (repr (-5, None)); \
         cpy={cpy_out:?} apx={apx_out:?}"
    );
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
        String::from_utf8_lossy(&inc.stdout).to_string(),
        String::new(),
    ))
}
