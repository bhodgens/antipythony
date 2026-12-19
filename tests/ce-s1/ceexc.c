/*
 * ceexc.c — gh #455 differential pin: PyErr_SetObject instance fidelity
 * (FACE 1) + PyObject_Call dispatching a Python-defined class __init__
 * (FACE 2).
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h, APX_CPYTHON_BUILD) — the same-source
 * differential-oracle pattern. Byte-exact stdout vs CPython 3.14.7 is
 * THE gate (shapes first-hand-recorded from the sl-validator
 * raiseprobe7/7b probes in the gh #438 thread).
 *
 * Probes:
 *  M1  PyObject_Call(PyClass, args) from the shim RUNS __init__ (the
 *      side-effect flag + the attrs it sets) and returns a real instance
 *      of the Python class;
 *  M2  PyErr_SetObject(cls, inst) -> the handler binds THE SAME OBJECT
 *      (identity vs the shim-parked instance; FACE 1: the old path
 *      reminted from (class, msg) so `e is inst` was always False);
 *  M3  instance attrs set in __init__ (title/payload incl. a non-str
 *      payload) survive to the handler (the remint dropped them);
 *  M4  a Python method defined on the class resolves on the caught
 *      instance (a reminted plain-Exception lost the class's methods);
 *  M5  isinstance through the class hierarchy on the caught instance.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <string.h>

static PyObject *g_cls = 0;
static PyObject *g_last = 0;

static PyObject *ce_setcls(PyObject *self, PyObject *args) {
    (void)self;
    Py_XDECREF(g_cls);
    g_cls = PyTuple_GetItem(args, 0);
    Py_INCREF(g_cls);
    return Py_None;
}

/* M1: construct the Python-defined class THROUGH the C-API call route. */
static PyObject *ce_make(PyObject *self, PyObject *args) {
    (void)self;
    if (!g_cls) return PyUnicode_FromString("NO-CLS");
    return PyObject_Call(g_cls, args, 0);
}

/* M2..M6: build an instance via PyObject_Call, set a C-side attribute
   (the pydantic ValidationError.errors()-style payload — FACE 1's core:
   attrs set in C must survive the raise), park it, raise it via
   PyErr_SetObject. Returns NULL (the driver never sees a value). */
static PyObject *ce_raiseit(PyObject *self, PyObject *args) {
    PyObject *inst = ce_make(self, args);
    if (!inst) return 0;
    PyObject *num = PyLong_FromLong(4271);
    if (num) {
        (void)PyObject_SetAttrString(inst, "cpayload", num);
        Py_DECREF(num);
    }
    Py_XDECREF(g_last);
    g_last = inst;
    Py_INCREF(inst);
    PyErr_SetObject(g_cls, inst);
    Py_DECREF(inst);
    return 0;
}

/* The parked instance for the identity row (new ref, same object). */
static PyObject *ce_last(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    if (!g_last) Py_RETURN_NONE;
    Py_INCREF(g_last);
    return g_last;
}

static PyMethodDef ms[] = {
    {"setcls", ce_setcls, 1, 0},
    {"make", ce_make, 1, 0},
    {"raiseit", ce_raiseit, 1, 0},
    {"last", ce_last, 1, 0},
    {0, 0, 0, 0},
};
static PyModuleDef def = {"ceexc", "ceexc", -1, ms};
PyObject *PyInit_ceexc(void) { return PyModule_Create(&def); }
