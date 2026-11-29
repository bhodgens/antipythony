/*
 * g12pay.c — G12 proof extension: instances with a LARGE tp_basicsize C
 * payload. Creating+releasing many amplifies any payload-block leak so the
 * RSS probe can measure it.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#include <stdio.h>
#endif

typedef struct {
#ifdef APX_CPYTHON_BUILD
    PyObject_HEAD
#endif
    long data[64]; /* 512 bytes of C payload */
} G12Chunk;

#ifdef APX_CPYTHON_BUILD
static PyObject *Chunk_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    (void)args;
    (void)kwds;
    return cls->tp_alloc(cls, 0);
}
#else
static PyObject *Chunk_new(PyObject *cls, PyObject *args) {
    (void)args;
    Py_INCREF(cls);
    return cls;
}
#endif

static PyType_Slot chunk_slots[] = {
    {Py_tp_new, Chunk_new},
    {0, 0},
};
static PyType_Spec chunk_spec = {"g12pay.Chunk", sizeof(G12Chunk), 0, 0};

/* Control: same runtime object model, NO payload block (basicsize 0), so the
   RSS delta between Chunk and Small isolates the payload contribution. */
typedef struct {
#ifdef APX_CPYTHON_BUILD
    PyObject_HEAD
#endif
    long pad;
} G12Small;

#ifdef APX_CPYTHON_BUILD
static PyObject *Small_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    (void)args;
    (void)kwds;
    return cls->tp_alloc(cls, 0);
}
#else
static PyObject *Small_new(PyObject *cls, PyObject *args) {
    (void)args;
    Py_INCREF(cls);
    return cls;
}
#endif

static PyType_Slot small_slots[] = {
    {Py_tp_new, Small_new},
    {0, 0},
};
static PyType_Spec small_spec = {"g12pay.Small", 0, 0, 0};

static PyModuleDef g12pay_module = {
    "g12pay",
    "G12 payload-leak proof",
    -1,
    0,
};

static PyObject *g12pay_init(void) {
    PyObject *m = PyModule_Create(&g12pay_module);
    if (!m) return 0;
    if (PyType_FromSpec(&chunk_spec, chunk_slots) < 0) return 0;
    if (PyType_FromSpec(&small_spec, small_slots) < 0) return 0;
    return m;
}

PyObject *PyInit_g12pay(void) {
    apx_register_module_init("g12pay", g12pay_init);
    return g12pay_init();
}
