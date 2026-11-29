/*
 * g11_nullargs.c — G11 proof extension (leaf 03-capi-conversion).
 *
 * The finding: a NULL argument aborted the process ("null pointer dereference",
 * rc -6 / SIGSEGV) at one unprotected deref per C entry point:
 *
 *   PyFloat_AsDouble(NULL)            exports.rs (PyFloat_AsDouble)
 *   PyUnicode_AsUTF8AndSize(NULL, ..) exports.rs (PyUnicode_AsUTF8AndSize)
 *   PyTuple_Size(NULL)                exports.rs (PyTuple_Size)
 *   PyDict_SetItemString(NULL, ..)    exports.rs (PyDict_SetItemString)
 *   PyModule_AddObject(NULL, ..)      exports.rs (PyModule_AddObject)
 *   PyType_GetName(NULL)              exports_pydantic.rs (PyType_GetName)
 *   PyLong_AsLong(NULL)               value_conv.rs as_i64 route
 *
 * Contract under test: every one of them returns the API's own error value with
 * the Python error state SET (SystemError, the "NULL object" convention), and
 * the process survives.
 *
 * ORACLE NOTE — this probe has NO CPython differential arm. CPython 3.14
 * dereferences all seven pointers and dies (SIGSEGV/SIGBUS): passing NULL where
 * an object is required is undefined behaviour there. Our pinned behaviour is
 * the clean exception, and this header is the record of that deliberate
 * divergence. See tests/ce-s1/expected/g11_nullargs_antipythony_stdout.txt.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#include "apx_python.h"
#include <stddef.h>
#include <stdio.h>

/* Report "(return, error-set)" as a Python string so the driver owns the
 * printing (the ce-s1 differential convention). Each probe clears the error
 * after observing it; `g11_propagate` is the one that leaves it set. */
static PyObject *report(const char *what, const char *ret, int occ) {
    char buf[128];
    snprintf(buf, sizeof(buf), "%s ret=%s exc=%s", what, ret, occ ? "set" : "none");
    return PyUnicode_FromString(buf);
}

static PyObject *g11_float(PyObject *self, PyObject *args) {
    char ret[32];
    double d;
    (void)self;
    (void)args;
    d = PyFloat_AsDouble(NULL);
    snprintf(ret, sizeof(ret), "%g", d);
    PyObject *r = report("PyFloat_AsDouble(NULL)", ret, PyErr_Occurred() != NULL);
    PyErr_Clear();
    return r;
}

static PyObject *g11_utf8(PyObject *self, PyObject *args) {
    Py_ssize_t sz = -99;
    const char *p;
    (void)self;
    (void)args;
    p = PyUnicode_AsUTF8AndSize(NULL, &sz);
    PyObject *r = report("PyUnicode_AsUTF8AndSize(NULL)", p ? "ptr" : "NULL",
                         PyErr_Occurred() != NULL);
    PyErr_Clear();
    return r;
}

static PyObject *g11_tuple_size(PyObject *self, PyObject *args) {
    char ret[32];
    Py_ssize_t n;
    (void)self;
    (void)args;
    n = PyTuple_Size(NULL);
    snprintf(ret, sizeof(ret), "%ld", (long)n);
    PyObject *r = report("PyTuple_Size(NULL)", ret, PyErr_Occurred() != NULL);
    PyErr_Clear();
    return r;
}

static PyObject *g11_dict_setitem(PyObject *self, PyObject *args) {
    char ret[32];
    int rc;
    (void)self;
    (void)args;
    rc = PyDict_SetItemString(NULL, "k", Py_None);
    snprintf(ret, sizeof(ret), "%d", rc);
    PyObject *r = report("PyDict_SetItemString(NULL)", ret, PyErr_Occurred() != NULL);
    PyErr_Clear();
    return r;
}

static PyObject *g11_module_addobject(PyObject *self, PyObject *args) {
    char ret[32];
    int rc;
    (void)self;
    (void)args;
    rc = PyModule_AddObject(NULL, "k", Py_None);
    snprintf(ret, sizeof(ret), "%d", rc);
    PyObject *r = report("PyModule_AddObject(NULL)", ret, PyErr_Occurred() != NULL);
    PyErr_Clear();
    return r;
}

static PyObject *g11_type_name(PyObject *self, PyObject *args) {
    PyObject *n;
    (void)self;
    (void)args;
    n = PyType_GetName(NULL);
    PyObject *r = report("PyType_GetName(NULL)", n ? "ptr" : "NULL",
                         PyErr_Occurred() != NULL);
    PyErr_Clear();
    return r;
}

static PyObject *g11_long(PyObject *self, PyObject *args) {
    char ret[32];
    long v;
    (void)self;
    (void)args;
    v = PyLong_AsLong(NULL);
    snprintf(ret, sizeof(ret), "%ld", v);
    PyObject *r = report("PyLong_AsLong(NULL)", ret, PyErr_Occurred() != NULL);
    PyErr_Clear();
    return r;
}

/* Leaves the error state set and returns NULL: the failure must surface in
 * Python as a typed exception (SystemError), not as a silent None and not as
 * a process abort. */
static PyObject *g11_propagate(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    (void)PyFloat_AsDouble(NULL);
    return NULL;
}

static PyMethodDef g11_methods[] = {
    {"n_float", g11_float, 1, "PyFloat_AsDouble(NULL)"},
    {"n_utf8", g11_utf8, 1, "PyUnicode_AsUTF8AndSize(NULL)"},
    {"n_tuple_size", g11_tuple_size, 1, "PyTuple_Size(NULL)"},
    {"n_dictset", g11_dict_setitem, 1, "PyDict_SetItemString(NULL)"},
    {"n_modadd", g11_module_addobject, 1, "PyModule_AddObject(NULL)"},
    {"n_typename", g11_type_name, 1, "PyType_GetName(NULL)"},
    {"n_long", g11_long, 1, "PyLong_AsLong(NULL)"},
    {"n_propagate", g11_propagate, 1, "NULL args -> SystemError"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g11_module = {"g11_nullargs", NULL, -1, g11_methods};

static PyObject *g11_init(void) { return PyModule_Create(&g11_module); }

PyObject *PyInit_g11_nullargs(void) {
    apx_register_module_init("g11_nullargs", g11_init);
    return g11_init();
}
