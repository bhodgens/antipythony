/*
 * g10_tp_new.c — G10 proof extension (leaf 04-capi-lifecycle).
 *
 * The finding: the result of tp_new was newref'd and DISCARDED; the is_new
 * path then ALWAYS minted a fresh runtime instance and ran tp_init on it. So
 *   - a tp_new returning Py_None produced a real A() (CPython: None, and
 *     tp_init is SKIPPED because None is not an instance of A), and
 *   - a tp_new returning a cached instance lost its identity and re-ran the
 *     allocator (CPython: the same object, tp_init runs on it each call).
 *
 * Same source, both runtimes (`-DAPX_CPYTHON_BUILD` against real headers):
 *
 *   CPython 3.14.7 target (expected/g10_tp_new_cpython314_stdout.txt):
 *     A is None: True | type: NoneType | inits: 0
 *     B identity: True | type: B | inits: 2
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <stdio.h>

static PyObject *g_cached = 0;
static long g_inits = 0;

/* Variant A: tp_new returns Py_None. */
static PyObject *A_new(PyObject *cls, PyObject *args) {
    (void)cls;
    (void)args;
    Py_IncRef(Py_None);
    return Py_None;
}
static int A_init(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)self;
    (void)args;
    (void)kwds;
    g_inits++;
    return 0;
}

/* Variant B: tp_new returns a CACHED instance of the same type. */
static PyObject *B_new(PyObject *cls, PyObject *args) {
    (void)args;
    if (!g_cached) {
        g_cached = PyType_GenericAlloc(cls, 0);
        if (!g_cached) return 0;
    }
    Py_IncRef(g_cached);
    return g_cached;
}
static int B_init(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)self;
    (void)args;
    (void)kwds;
    g_inits++;
    return 0;
}

static PyObject *inits(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    return PyLong_FromLong(g_inits);
}
static PyObject *reset(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    g_inits = 0;
    Py_RETURN_NONE;
}

static PyMethodDef g10_methods[] = {
    {"inits", inits, 1, "number of tp_init calls"},
    {"reset", reset, 1, "reset the tp_init counter"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g10_module = {"g10_tp_new", NULL, -1, g10_methods};

static PyType_Slot SA[] = {{Py_tp_new, A_new}, {Py_tp_init, A_init}, {0, 0}};
static PyType_Spec SPA = {"g10_tp_new.A", 0, 0, 0};
static PyType_Slot SB[] = {{Py_tp_new, B_new}, {Py_tp_init, B_init}, {0, 0}};
static PyType_Spec SPB = {"g10_tp_new.B", 0, 0, 0};

static PyObject *g10_init(void) {
    PyObject *m = PyModule_Create(&g10_module);
    if (!m) return 0;
    if (PyType_FromSpec(&SPA, SA) < 0) return 0;
    if (PyType_FromSpec(&SPB, SB) < 0) return 0;
    return m;
}

PyObject *PyInit_g10_tp_new(void) {
    apx_register_module_init("g10_tp_new", g10_init);
    return g10_init();
}
