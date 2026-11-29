/*
 * g5_sharedhandle.c — G5 proof extension (leaf 02-capi-mutex-errors).
 *
 * The finding: one dict handle shared by 4 threads. The handle payload was a
 * `RefCell`, so two threads inside PyDict_SetItemString on the same handle
 * overlapped the borrow and the process aborted with
 *
 *   thread '<unnamed>' panicked at ... : already borrowed: BorrowMutError
 *   fatal runtime error: failed to initiate panic ... (abort)
 *
 * and the emulated refcount (`ob_refcnt: isize`) was a plain non-atomic
 * field the same threads hammered through Py_IncRef/Py_DecRef (a data race
 * the C side is entitled to perform).
 *
 * RED: rc 134 + the RefCell panic. GREEN: all 4 threads complete, no
 * exceptions, dict contents and the emulated refcount stay sane.
 *
 * Same source compiles against real CPython (the GIL serializes the calls
 * there, so its stdout is the differential oracle).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif

static PyObject *g_dict = 0;

static PyObject *mk(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    if (!g_dict) {
        g_dict = PyDict_New();
        Py_IncRef(g_dict);
    }
    Py_IncRef(g_dict);
    return g_dict;
}

/* Write the same key from every thread: the payload write path that used to
 * be a RefCell::borrow_mut. */
static PyObject *hammer(PyObject *s, PyObject *a) {
    long n = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "l", &n)) {
        return 0;
    }
    if (!g_dict) {
        PyErr_SetString(PyExc_SystemError, "no dict");
        return 0;
    }
    for (long i = 0; i < n; i++) {
        PyObject *v = PyLong_FromLong(i);
        if (PyDict_SetItemString(g_dict, "k", v) < 0) {
            Py_DecRef(v);
            return 0;
        }
        Py_DecRef(v);
    }
    Py_RETURN_NONE;
}

/* Balanced INCREF/DECREF pairs from every thread: the ob_refcnt race. */
static PyObject *incref_hammer(PyObject *s, PyObject *a) {
    long n = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "l", &n)) {
        return 0;
    }
    for (long i = 0; i < n; i++) {
        Py_IncRef(Py_None);
        Py_DecRef(Py_None);
        Py_IncRef(g_dict);
        Py_DecRef(g_dict);
    }
    Py_RETURN_NONE;
}

/* The emulated refcount of the shared handle (Py_REFCNT surface). */
static PyObject *shared_refcnt(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    if (!g_dict) {
        Py_RETURN_NONE;
    }
#ifdef APX_CPYTHON_BUILD
    return PyLong_FromLong((long)Py_REFCNT(g_dict));
#else
    return PyLong_FromLong((long)Py_Refcnt(g_dict));
#endif
}

static PyMethodDef M[] = {
    {"mk", mk, 1, 0},
    {"hammer", hammer, 1, 0},
    {"incref_hammer", incref_hammer, 1, 0},
    {"shared_refcnt", shared_refcnt, 1, 0},
    {0, 0, 0, 0}};

static PyModuleDef D_ = {"g5_sharedhandle", 0, -1, M};

static PyObject *mi(void) { return PyModule_Create(&D_); }

PyObject *PyInit_g5_sharedhandle(void) {
    apx_register_module_init("g5_sharedhandle", mi);
    return mi();
}
