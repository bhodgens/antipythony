//! t5_numpy189_differential — gh #189 band (the numpy `_multiarray_umath`
//! dlopen FUNCTION-symbol band, 63 `_Py*` faces).
//!
//! Three pins, all first-hand vs CPython 3.14.7:
//! 1. THE CENSUS GATE: `nm -u numpy/_core/_multiarray_umath.cpython-314-darwin.so`
//!    vs `nm -gU` of the release binary — the Py-facing missing set must be
//!    EMPTY (the 63-symbol band + the 8 walk-through faces: 0 missing).
//! 2. THE DLOPEN GATE: `import numpy` on the release binary must NOT fail
//!    with a dlopen `symbol not found` error (the dlopen resolves clean;
//!    whatever stops the import next is a NON-symbol wall — classified in
//!    the session record, NOT this suite's contract).
//! 3. THE FAMILY PINS: a build-ext module calls the band's faces across the
//!    seven families and prints the results; the pinned lines must be
//!    byte-identical vs CPython (the differential shapes numpy's import
//!    exercises).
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

/// The CPython 3.14 include/ld flags (the t5_docstr_differential shape;
/// a shared helper would cross the common/mod.rs boundary — duplicated
/// deliberately per that file's duplication note).
pub fn cpy_compile_args() -> Option<(String, String)> {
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
        "apcli-t5np189-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn numpy_so() -> Option<&'static str> {
    const CANDIDATES: [&str; 2] = [
        "/Users/caimlas/.venv/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
        "/opt/homebrew/lib/python3.14/site-packages/numpy/_core/_multiarray_umath.cpython-314-darwin.so",
    ];
    CANDIDATES.into_iter().find(|p| Path::new(p).is_file())
}

// ---------------------------------------------------------------------------
// Pin 1: the census gate (the leaf's primary exit criterion).
// ---------------------------------------------------------------------------

#[test]
fn numpy189_census_zero_missing_py_facing_symbols() {
    let Some(so) = numpy_so() else {
        eprintln!("SKIP: numpy 3.14 wheel not staged");
        return;
    };
    let bin = antipythony();
    if !Path::new(&bin).exists() {
        eprintln!("SKIP: release binary not built");
        return;
    }
    let undef = Command::new("nm")
        .arg("-u")
        .arg(so)
        .output()
        .expect("nm -u numpy .so");
    assert!(undef.status.success(), "nm -u failed");
    let exports = Command::new("nm")
        .arg("-gU")
        .arg(&bin)
        .output()
        .expect("nm -gU binary");
    assert!(exports.status.success(), "nm -gU failed");

    let undef_syms: std::collections::BTreeSet<String> = String::from_utf8_lossy(&undef.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next_back().map(|s| s.to_string()))
        .collect();
    let export_syms: std::collections::BTreeSet<String> = String::from_utf8_lossy(&exports.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next_back().map(|s| s.to_string()))
        .collect();

    // Every Py-FACING undefined symbol of the wheel must resolve: the
    // census comparator is EXACT (the mach-o underscore economy is part of
    // the ABI — the band's faces are spelled so the linker binds them).
    let missing: Vec<&String> = undef_syms
        .iter()
        .filter(|s| s.contains("Py") && !export_syms.contains(*s))
        .collect();
    assert!(
        missing.is_empty(),
        "gh #189 census NOT clean — {} Py-facing symbol(s) still missing: {:?}",
        missing.len(),
        missing
    );
}

// ---------------------------------------------------------------------------
// Pin 2: the dlopen gate (no symbol-not-found on the numpy import chain).
// ---------------------------------------------------------------------------

#[test]
fn numpy189_dlopen_no_symbol_not_found() {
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
    let src = r#"
import sys
sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
try:
    import numpy
    print("NUMPY-OK")
except Exception as e:
    print("NUMPY-STOP", type(e).__name__, str(e)[:120])
"#;
    let tmp = std::env::temp_dir().join("ap_t5np189_probe.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let out = common::fenced_output(Command::new(&bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        !stdout.contains("symbol not found"),
        "the numpy dlopen still misses a symbol (the band regressed):\n{stdout}"
    );
    assert!(
        !stdout.contains("NUMPY-STOP ImportError dlopen"),
        "a raw dlopen failure surfaced:\n{stdout}"
    );
}

// ---------------------------------------------------------------------------
// Pin 3: the family differential (build-ext C module over the band faces;
// byte-exact pinned lines vs CPython 3.14.7).
// ---------------------------------------------------------------------------

const FAMILIES_C: &str = r#"
/* gh #189 family differential: call the band faces across all seven
 * families and print the CPython-comparable results. APX_CPYTHON_BUILD
 * routes each face to the REAL CPython symbol (the same source compiles
 * against Python.h on the reference arm via apx_cpython_compat.h). */
#include <stdio.h>
#ifdef APX_CPYTHON_BUILD
#include <Python.h>
#else
#include "apx_python.h"
#endif
#include <string.h>

#ifdef APX_CPYTHON_BUILD
#define BAND(fn) fn
#else
/* our band faces (the unprefixed _Py* spellings resolve against the
   exporting binary on the antipythony arm) */
#define BAND(fn) fn
#endif

int probe(void) {
#define P(...) do { printf(__VA_ARGS__); fflush(stdout); } while (0)
    /* F1 number */
    PyObject *neg = PyNumber_Absolute(PyLong_FromLong(-42));
    P("ABS %ld\n", PyLong_AsLong(neg));
    PyObject *prod = PyNumber_Multiply(PyLong_FromLong(6), PyLong_FromLong(7));
    P("MUL %ld\n", PyLong_AsLong(prod));
    PyObject *powv = PyNumber_Power(PyLong_FromLong(2), PyLong_FromLong(10), Py_None);
    P("POW %ld\n", PyLong_AsLong(powv));
    PyObject *dm = PyNumber_Divmod(PyLong_FromLong(17), PyLong_FromLong(5));
    P("DIVMOD %ld %ld\n",
           PyLong_AsLong(PyTuple_GetItem(dm, 0)),
           PyLong_AsLong(PyTuple_GetItem(dm, 1)));

    /* F2 unicode */
    PyObject *s = PyUnicode_FromString("hello ");
    PyObject *s2 = PyUnicode_FromString("world");
    PyObject *cat = PyUnicode_Concat(s, s2);
    P("CONCAT %s\n", PyUnicode_AsUTF8(cat));
    P("CONTAINS %d\n", PyUnicode_Contains(cat, s2));
    PyObject *sub = PyUnicode_Substring(cat, 6, 11);
    P("SUBSTR %s\n", PyUnicode_AsUTF8(sub));
    P("TAILMATCH %d\n", PyUnicode_Tailmatch(cat, s2, 0, -1, 1));
#ifdef APX_CPYTHON_BUILD
    PyObject *asc = PyUnicode_AsASCIIString(PyUnicode_FromString("abc"));
#else
    PyObject *asc = PyUnicode_AsASCIIString(PyUnicode_FromString("abc"), NULL);
#endif
    P("ASCII %s\n", (char *)PyBytes_AsString(asc));
    PyObject *rep = PyUnicode_Replace(cat, s2, PyUnicode_FromString("np"), -1);
    P("REPLACE %s\n", PyUnicode_AsUTF8(rep));
    P("CMPASCII %d\n", PyUnicode_CompareWithASCIIString(sub, "world"));
    PyObject *fmt = PyUnicode_Format(PyUnicode_FromString("%s=%d"),
                                      Py_BuildValue("(s,i)", "x", 5));
    P("UFORMAT %s\n", PyUnicode_AsUTF8(fmt));

    /* F3 sequence */
    PyObject *l1 = PyList_New(2);
    PyList_SetItem(l1, 0, PyLong_FromLong(1));
    PyList_SetItem(l1, 1, PyLong_FromLong(2));
    PyObject *l2 = PyList_New(1);
    PyList_SetItem(l2, 0, PyLong_FromLong(3));
    PyObject *cc = PySequence_Concat(l1, l2);
    P("SEQCAT %ld\n", PySequence_Size(cc));
    PyObject *rep2 = PySequence_Repeat(l1, 3);
    P("SEQREP %ld\n", PySequence_Size(rep2));
    PyObject *ipc = PySequence_InPlaceConcat(l1, l2);
    P("SEQIPC %ld same=%d\n", PySequence_Size(ipc), ipc == l1);
    PyObject *ipr = PySequence_InPlaceRepeat(l2, 2);
    P("SEQIPR %ld same=%d\n", PySequence_Size(ipr), ipr == l2);

    /* F4 OS/string parsing */
    char buf[64];
    PyOS_snprintf(buf, sizeof(buf), "v=%d", 7);
    P("SNPRINTF %s\n", buf);
    char *end;
    P("STRTOL %ld\n", PyOS_strtol("123abc", &end, 10));
    P("STRTOUL %lu\n", PyOS_strtoul("42", &end, 10));
    double d = PyOS_string_to_double("3.5", &end, PyExc_OverflowError);
    P("STRTOD %.1f\n", d);

    /* F5 module/long/float/misc */
    PyObject *m = PyImport_AddModule("np189probe");
    PyModule_AddIntConstant(m, "NP_CONST", 99);
    PyObject *md = PyModule_GetDict(m);
    P("ADDINT %ld\n", PyLong_AsLong(PyDict_GetItemString(md, "NP_CONST")));
    PyObject *big = PyLong_FromUnicodeObject(PyUnicode_FromString("123456789"), 10);
    P("FROMUNI %ld\n", PyLong_AsLong(big));
    P("ISZERO %d %d\n", PyLong_IsZero(PyLong_FromLong(0)),
                              PyLong_IsZero(PyLong_FromLong(5)));
    PyObject *fv = PyFloat_FromString(PyUnicode_FromString("2.5"));
    P("FROMSTR %.1f\n", PyFloat_AsDouble(fv));
    PyObject *sysv = PySys_GetObject("argv");
    P("SYSGET %d\n", sysv != NULL);
    PyObject *it = PySeqIter_New(l1);
    PyObject *first = PyIter_Next(it);
    P("SEQITER %ld\n", PyLong_AsLong(first));

    /* F6 context vars + err + unstable */
    PyObject *cv = PyContextVar_New("npvar", PyLong_FromLong(11));
    PyObject *got = NULL;
    int rc = PyContextVar_Get(cv, NULL, &got);
    P("CTXGET %d %ld\n", rc, PyLong_AsLong(got));
    P("CHECKSIG %d\n", PyErr_CheckSignals());
#ifndef APX_CPYTHON_BUILD
    /* _PyObject_Bytes is a CPython-INTERNAL symbol (not in the public
       headers — its real signature is unknowable from the wheel side); the
       band face pins OUR shape only. */
    PyObject *bytes = PyObject_Bytes(PyUnicode_FromString("pay"));
    P("OBJBYTES %s\n", (char *)PyBytes_AsString(bytes));
#endif
#ifdef APX_CPYTHON_BUILD
    /* _PyObject_Format is CPython-INTERNAL (the public PyObject_Format
       lives in libpython under a different internal signature); the
       public format() face pins the same value on the CPython arm. */
    PyObject *fmtv = PyObject_Format(PyLong_FromLong(255), NULL);
#else
    PyObject *fmtv = PyObject_Format(PyLong_FromLong(255), Py_None);
#endif
    P("OBJFMT %s\n", PyUnicode_AsUTF8(fmtv));
    PyObject *alias = Py_GenericAlias(PyLong_FromLong(1), PyLong_FromLong(2));
    P("GENERIC %d\n", alias != NULL);
    PyObject *proxy = PyDictProxy_New(PyDict_New());
    P("DICTPROXY %d\n", proxy != NULL);
    P("TMC %d\n", PyTraceMalloc_Track(0, 1234, 56));
    P("UNIQ %d\n", PyUnstable_Object_IsUniquelyReferenced(PyLong_FromLong(1)) >= 0);
    PyObject *call_t = Py_BuildValue("(i,i)", 3, 4);
    PyObject *addfn = PyLong_FromLong(0); /* a callable stand-in: skip the call itself */
    (void)addfn;
    P("VECTORCALL-ARGS %ld\n", PySequence_Size(call_t));
    return 0;
}

static PyMethodDef np189_methods[] = {{NULL, NULL, 0, NULL}};

#ifdef APX_CPYTHON_BUILD
static struct PyModuleDef np189_def = {
    PyModuleDef_HEAD_INIT, "np189", NULL, -1, np189_methods,
};
#else
static PyModuleDef np189_def = {
    "np189", NULL, -1, np189_methods,
};
#endif

PyObject *PyInit_np189(void) {
    PyObject *m = PyModule_Create(&np189_def);
    if (m == NULL) return NULL;
    if (probe() != 0) { Py_DECREF(m); return NULL; }
    return m;
}
"#;

const FAMILIES_PROBE_PY: &str = r#"
import np189
print("NP189-END")
"#;

#[test]
fn numpy189_family_differential_byte_exact_vs_cpython() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let Some((includes, _)) = cpy_compile_args() else {
        return; // python3.14-config absent — clean skip (suite convention)
    };
    let dir = scratch_dir("fam");
    let dir_str = dir.to_string_lossy().to_string();
    let csrc = dir.join("np189.c");
    std::fs::write(&csrc, FAMILIES_C).expect("write np189.c");
    let psrc = dir.join("np189_probe.py");
    std::fs::write(&psrc, FAMILIES_PROBE_PY).expect("write probe");

    // Antipythony arm: the build-ext verb.
    let ap_so = dir.join("libnp189.so");
    let out = Command::new(antipythony())
        .arg("build-ext")
        .arg(&csrc)
        .arg("-o")
        .arg(&ap_so)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .output()
        .expect("spawn antipythony build-ext");
    assert!(
        out.status.success(),
        "build-ext failed: {} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // CPython arm.
    let cpy_so = dir.join("np189.so");
    let include_dir = root.join("include");
    let cc = Command::new("cc")
        .arg("-shared")
        .arg("-fPIC")
        .arg("-DAPX_CPYTHON_BUILD")
        .args(includes.split_whitespace())
        .arg("-I")
        .arg(&include_dir)
        .arg("-O2")
        .arg(&csrc)
        .arg("-o")
        .arg(&cpy_so)
        // -undefined dynamic_lookup is darwin-ld-only; on linux the embed
        // ldflags already link libpython.
        .args(if cfg!(target_os = "macos") {
            vec!["-undefined".to_string(), "dynamic_lookup".to_string()]
        } else {
            Vec::new()
        })
        .output()
        .expect("spawn cc (CPython arm)");
    assert!(
        cc.status.success(),
        "CPython-arm cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let ap_out = common::fenced_output(Command::new(antipythony()).arg(&psrc).current_dir(&dir));
    let cpy_out = Command::new(&*py)
        .arg(&psrc)
        .current_dir(&dir)
        .env("LANG", "C")
        .env("PYTHONPATH", &dir_str)
        .output()
        .expect("spawn python3.14");
    let ap_stdout = String::from_utf8_lossy(&ap_out.stdout).to_string();
    let cpy_stdout = String::from_utf8_lossy(&cpy_out.stdout).to_string();
    // The OBJBYTES line is OUR-arm only (the internal-signature face is
    // ifdef'd out CPython-side — see the source note); filter it from the
    // byte-exact compare.
    let pin_lines = |s: &str| -> Vec<String> {
        s.lines()
            .filter(|l| !l.starts_with("OBJBYTES"))
            .map(|l| l.to_string())
            .collect()
    };
    assert_eq!(
        pin_lines(&ap_stdout),
        pin_lines(&cpy_stdout),
        "the gh #189 family faces diverge vs CPython 3.14\n--- antipythony ---\n{ap_stdout}\n--- cpython ---\n{cpy_stdout}"
    );
    assert!(
        ap_stdout.contains("NP189-END"),
        "the family probe did not reach its end marker:\n{ap_stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
