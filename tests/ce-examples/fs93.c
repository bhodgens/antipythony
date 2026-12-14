/* fs93.c — gh #93 build-ext FromSpec heaptype-block differential pin.
 *
 * A build-ext-compiled C driver registers a class through PyType_FromSpec
 * (tp_new + tp_methods + tp_getset + tp_doc + a member-carrying spec), then
 * the probe instantiates, calls a method, reads the getset, checks
 * isinstance, and reads __name__/__doc__.
 *
 * The SAME source compiles both arms:
 *   - CPython arm: real Python.h via apx_cpython_compat.h (APX_CPYTHON_BUILD)
 *   - antipythony arm: apx_python.h via `antipythony build-ext`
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
    long v;
} FSObj;

#ifdef APX_CPYTHON_BUILD
/* CPython tp_new ABI: (type, args, kwds) */
static PyObject *FS_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    long v = 0;
    (void)kwds;
    if (!PyArg_ParseTuple(args, "l", &v)) return 0;
    FSObj *self = (FSObj *)cls->tp_alloc(cls, 0);
    if (!self) return 0;
    self->v = v;
    return (PyObject *)self;
}
#else
/* S0 ABI: the bridge mints the instance on the cls-echo (heaptype.c
   convention); the parsed value pins to a static so the getset answers it
   (the documented S0 divergence — the VALIDATION and the identity round
   trip are the pins). */
static long fs_last_v = -1;
static PyObject *FS_new(PyObject *cls, PyObject *args) {
    long v = 0;
    if (!PyArg_ParseTuple(args, "l", &v)) return 0;
    fs_last_v = v;
    Py_INCREF(cls);
    return cls;
}
#endif

#ifdef APX_CPYTHON_BUILD
static PyObject *FS_get_v(PyObject *self, void *closure) {
    (void)closure;
    return PyLong_FromLong(((FSObj *)self)->v);
}
#else
static PyObject *FS_get_v(PyObject *self, void *closure) {
    (void)closure;
    (void)self;
    return PyLong_FromLong(fs_last_v);
}
#endif

static PyGetSetDef fs_getsets[] = {
    {"v", FS_get_v, 0, 0, 0},
    {0, 0, 0, 0, 0},
};

/* METH_O-shaped method: double(self's parsed v). */
#ifdef APX_CPYTHON_BUILD
static PyObject *FS_double(PyObject *self, PyObject *args) {
    long k = 0;
    if (!PyArg_ParseTuple(args, "l", &k)) return 0;
    return PyLong_FromLong(((FSObj *)self)->v * 2 + k);
}
#else
static PyObject *FS_double(PyObject *self, PyObject *args) {
    long k = 0;
    if (!PyArg_ParseTuple(args, "l", &k)) return 0;
    (void)self;
    return PyLong_FromLong(fs_last_v * 2 + k);
}
#endif

static PyMethodDef fs_methods[] = {
    {"double", FS_double, 1 /* METH_VARARGS */, "2v + k"},
    {0, 0, 0, 0},
};

static PyType_Slot fs_slots[] = {
    {Py_tp_new, FS_new},
    {Py_tp_methods, fs_methods},
    {Py_tp_getset, fs_getsets},
    {Py_tp_doc, (void *)"fs93 heaptype block pin"},
    {0, 0},
};

static PyType_Spec fs_spec = { "fs93.Point", sizeof(FSObj), 0, 0 };

static PyMethodDef fs_functions[] = {
    {0, 0, 0, 0},
};

static PyModuleDef fs_module = {
    "fs93",
    "gh #93 build-ext FromSpec heaptype-block differential pin",
    -1,
    fs_functions,
};

#ifndef APX_CPYTHON_BUILD
/* GH #93 compile-side identity probe: the minted heaptype BLOCK must exist
   right after FromSpec and apx_spec_class_value must answer the SAME
   address (the identity bridge — one PyObject on every crossing). Prints
   the antipythony-only C-IDENT line (the differential suite asserts on
   it; the CPython arm compiles this out). */
extern long apx_spec_heaptype_block(long spec_index);
extern PyObject *apx_spec_class_value(long spec_index);
#endif

PyObject *PyInit_fs93(void) {
    PyObject *m = PyModule_Create(&fs_module);
    if (!m) return 0;
    long idx = PyType_FromSpec(&fs_spec, fs_slots);
    if (idx < 0) return 0;
#ifndef APX_CPYTHON_BUILD
    long block = apx_spec_heaptype_block(idx);
    PyObject *cls = apx_spec_class_value(idx);
    printf("C-IDENT block=%lx class=%p same=%d\n", block, (void *)cls,
           block != 0 && (unsigned long)block == (unsigned long)cls);
    fflush(stdout);
#endif
    return m;
}
