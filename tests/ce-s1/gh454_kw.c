/*
 * gh454_kw.c — gh #454 pin: Python kwargs on ce marker-method calls reach
 * the C method as the bridge's TRAILING dict positional (the e4914d55
 * forwarding, restored after the fa6093c7 revert collateral dropped it).
 *
 * Same-source dual-compile differential (the gh418_421_cefaces.c shape):
 * the antipythony arm builds this via `antipythony build-ext` against
 * apx_python.h; the CPython oracle arm compiles the SAME file against
 * real Python.h via apx_cpython_compat.h, where the method is a
 * METH_KEYWORDS wrapper that PACKS the real kwds dict into the same
 * trailing-dict position the bridge forwards it to. Both arms therefore
 * observe byte-identical tuples and the driver output must match exactly.
 *
 * Faces:
 *  KT.kw(...)   — echo-back: nargs, the positional type names, the sorted
 *                 trailing-dict KEY names, and whether a "self_instance"
 *                 key is present (the pydantic_core validate_python shape
 *                 without naming per-arm type reprs).
 *  KT.kwonly()  — kwargs-ONLY call: fn(x=5) must arrive as nargs=1 with
 *                 the dict (pre-fix: nargs=0, SILENT drop).
 *  KT.ident()   — the receiver rides self (BoundMethod binding intact).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <stdio.h>
#include <string.h>

static int is_dict(PyObject *o) {
    return o && strcmp(apx_DisplayTypeName(o), "dict") == 0;
}

/* The bridge contract: the trailing kwargs dict is the LAST positional
   when it is a dict. Borrowed (may be NULL). */
static PyObject *kwd_dict(PyObject *args) {
    Py_ssize_t n = PyTuple_Size(args);
    if (n >= 1) {
        PyObject *last = PyTuple_GetItem(args, n - 1);
        if (is_dict(last)) {
            return last;
        }
    }
    return 0;
}

/* Echo core over the (positionals..., [kwd-dict]) tuple. */
static PyObject *kw_echo_core(PyObject *args) {
    Py_ssize_t n = PyTuple_Size(args);
    PyObject *kw = kwd_dict(args);
    Py_ssize_t np = kw ? n - 1 : n;
    char buf[512];
    PyObject *out = PyList_New(0);
    if (!out) return 0;
    for (Py_ssize_t i = 0; i < np; i++) {
        snprintf(buf, sizeof buf, "a%ld=%s", (long)i,
                 apx_DisplayTypeName(PyTuple_GetItem(args, i)));
        PyList_Append(out, PyUnicode_FromString(buf));
    }
    if (kw) {
        PyObject *keys = PyDict_Keys(kw);
        if (keys) {
            PyList_Sort(keys);
            Py_ssize_t kn = PyList_Size(keys);
            for (Py_ssize_t j = 0; j < kn; j++) {
                PyObject *k = PyList_GetItem(keys, j); /* borrowed */
                const char *ks = PyUnicode_AsUTF8(k);
                if (!ks) ks = "?";
                Py_ssize_t pos = (Py_ssize_t)strlen(buf) - 1;
                (void)pos;
                snprintf(buf, sizeof buf, "kw=%s", ks);
                PyList_Append(out, PyUnicode_FromString(buf));
            }
            Py_DECREF(keys);
        }
        PyObject *si = PyDict_GetItemString(kw, "self_instance");
        PyList_Append(out, PyUnicode_FromString(si ? "si=1" : "si=0"));
    }
    snprintf(buf, sizeof buf, "nargs=%ld", (long)n);
    PyList_Insert(out, 0, PyUnicode_FromString(buf));
    return out;
}

#ifdef APX_CPYTHON_BUILD
/* Oracle arm: CPython hands real kwds in the 3rd arg; pack it into the
   same trailing-dict position the antipythony bridge forwards. */
static PyObject *m_kw(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (!kwds || PyDict_Size(kwds) == 0) {
        return kw_echo_core(args);
    }
    PyObject *t = PyTuple_New(n + 1);
    if (!t) return 0;
    for (Py_ssize_t i = 0; i < n; i++) {
        PyObject *it = PyTuple_GetItem(args, i); /* borrowed */
        Py_INCREF(it);
        PyTuple_SetItem(t, i, it);
    }
    Py_INCREF(kwds);
    PyTuple_SetItem(t, n, kwds);
    PyObject *r = kw_echo_core(t);
    Py_DECREF(t);
    return r;
}
#else
/* Antipythony arm: kwargs already ride the trailing dict (gh #454
   forwarding on the __ap_ce__. marker-call arm). */
static PyObject *m_kw(PyObject *self, PyObject *args) {
    (void)self;
    return kw_echo_core(args);
}
#endif

/* self rides the handle: the receiver binding must survive. (Nullity
   only — the tp_name DISPLAY spelling (bare vs dotted) is a separate
   recorded face, not this pin.) */
static PyObject *m_ident(PyObject *self, PyObject *args) {
    (void)args;
    return PyUnicode_FromString(self ? "self=OK" : "self=NULL");
}

#ifdef APX_CPYTHON_BUILD
static PyMethodDef kt_methods[] = {
    {"kw", (PyCFunction)(void (*)(void))m_kw, METH_VARARGS | METH_KEYWORDS, 0},
    {"ident", m_ident, METH_VARARGS, 0},
    {0, 0, 0, 0},
};
#else
static PyMethodDef kt_methods[] = {
    {"kw", m_kw, 1, 0},
    {"ident", m_ident, 1, 0},
    {0, 0, 0, 0},
};
#endif

static PyType_Slot kt_slots[] = {
    {Py_tp_methods, kt_methods},
    {0, 0},
};

static PyType_Spec kt_spec = {"gh454_kw.KT", 0, 0, 0};

static PyModuleDef gh454_kw_def = {"gh454_kw", "gh454 kwargs echo face", -1, 0};

PyObject *PyInit_gh454_kw(void) {
    PyObject *m = PyModule_Create(&gh454_kw_def);
    if (!m) return 0;
    if (PyType_FromSpec(&kt_spec, kt_slots) < 0) return 0;
    return m;
}
