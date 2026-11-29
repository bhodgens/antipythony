/*
 * g7_errstate.c — G7 proof extension (leaf 02-capi-mutex-errors).
 *
 * The finding: a C function that SETS an error and RETURNS a value. Our
 * bridge read-and-discarded the error indicator (`let _ = err_is_set();`),
 * returned the value to Python, and left the indicator set — so the stale
 * error surfaced on the NEXT unrelated call:
 *
 *   after stale: miss -> RAISED SystemError lookup failed
 *
 * CPython's call-boundary contract (_Py_CheckFunctionResult) is: an exception
 * set on return makes the return value meaningless, and the boundary raises
 *   SystemError: <built-in function NAME> returned a result with an exception
 *   set
 * chaining the original error as __cause__, consuming the indicator.
 *
 * This is the p3 probe shape, extended with an on-entry indicator readout and
 * a miss/error-distinguishing dict lookup (PyDict_GetItem's "NULL without an
 * error" contract).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif

/* Returns a value WITH an exception still set. */
static PyObject *val_with_err(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyErr_SetString(PyExc_ValueError, "stale error");
    return PyLong_FromLong(42);
}

/* Sets an error, returns NULL: the standard shape. */
static PyObject *null_with_err(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyErr_SetString(PyExc_ValueError, "boom");
    return 0;
}

/* Returns NULL WITHOUT setting an error (protocol violation). */
static PyObject *null_no_err(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    return 0;
}

/* Raises then CLEARS and returns a value: must succeed silently. */
static PyObject *raise_then_clear(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyErr_SetString(PyExc_ValueError, "cleared");
    PyErr_Clear();
    return PyLong_FromLong(7);
}

/* Does this C call ENTER with an error indicator already set? */
static PyObject *occurred_on_entry(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    int occ = PyErr_Occurred() != 0;
    PyErr_Clear();
    return PyLong_FromLong(occ);
}

/* Benign NULL: a dict MISS is NULL with NO error (PyDict_GetItem contract).
 * The fn tells a miss from a real error with PyErr_Occurred(). */
static PyObject *dict_lookup(PyObject *s, PyObject *a) {
    PyObject *d, *k;
    (void)s;
    if (!PyArg_ParseTuple(a, "OO", &d, &k)) {
        return 0;
    }
    PyObject *v = PyDict_GetItem(d, k);
    if (!v) {
        if (PyErr_Occurred()) {
            PyErr_SetString(PyExc_SystemError, "lookup failed");
            return 0;
        }
        Py_RETURN_NONE; /* clean miss */
    }
    Py_IncRef(v);
    return v;
}

static PyMethodDef M[] = {
    {"val_with_err", val_with_err, 1, 0},
    {"null_with_err", null_with_err, 1, 0},
    {"null_no_err", null_no_err, 1, 0},
    {"raise_then_clear", raise_then_clear, 1, 0},
    {"occurred_on_entry", occurred_on_entry, 1, 0},
    {"dict_lookup", dict_lookup, 1, 0},
    {0, 0, 0, 0}};

static PyModuleDef D_ = {"g7_errstate", 0, -1, M};

static PyObject *mi(void) { return PyModule_Create(&D_); }

PyObject *PyInit_g7_errstate(void) {
    apx_register_module_init("g7_errstate", mi);
    return mi();
}
