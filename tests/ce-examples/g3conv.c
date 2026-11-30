/*
 * g3conv.c — G3 proof extension: an instance converted twice through two
 * separate C-API calls. Under CPython both conversions succeed; the buggy
 * bridge consumed the runtime-side Value on the FIRST conversion (take),
 * so the second raised SystemError "PyObject_GetAttr: NULL object".
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#include <stdio.h>
#include <string.h>
#endif

typedef struct {
#ifdef APX_CPYTHON_BUILD
    PyObject_HEAD
#endif
    long weight;
} G3Box;

#ifdef APX_CPYTHON_BUILD
static PyObject *Box_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    (void)args;
    (void)kwds;
    G3Box *self = (G3Box *)cls->tp_alloc(cls, 0);
    if (!self) return 0;
    self->weight = 0;
    return (PyObject *)self;
}
static int Box_init(PyObject *self, PyObject *args, PyObject *kwds) {
    long w = 0;
    (void)kwds;
    if (!PyArg_ParseTuple(args, "l", &w)) return -1;
    ((G3Box *)self)->weight = w;
    return 0;
}
static PyObject *Box_get_weight(PyObject *self, void *closure) {
    (void)closure;
    return PyLong_FromLong(((G3Box *)self)->weight);
}
#else
static PyObject *Box_new(PyObject *cls, PyObject *args) {
    long w = 0;
    if (!PyArg_ParseTuple(args, "l", &w)) return 0;
    (void)w;
    Py_INCREF(cls);
    return cls;
}
static int Box_init(PyObject *self, PyObject *args, PyObject *kwds) {
    long w = 0;
    (void)kwds;
    if (!PyArg_ParseTuple(args, "l", &w)) return -1;
    G3Box *p = (G3Box *)ApxInstancePayload(self);
    if (!p) {
        PyErr_SetString(PyExc_SystemError, "Box_init: no payload block");
        return -1;
    }
    p->weight = w;
    return 0;
}
static PyObject *Box_get_weight(PyObject *self, void *closure) {
    (void)closure;
    G3Box *p = (G3Box *)ApxInstancePayload(self);
    if (!p) {
        PyErr_SetString(PyExc_SystemError, "weight: no payload block");
        return 0;
    }
    return PyLong_FromLong(p->weight);
}
#endif

/* The G3 probe: convert the SAME receiver twice through two separate
   C-API calls (each PyObject_GetAttrString converts the handle). CPython
   honors both; the take-once bridge made the second conversion NULL. */
static PyObject *Box_twice(PyObject *self, PyObject *args) {
    char buf[128];
    (void)args;
    PyObject *a = PyObject_GetAttrString(self, "weight");
    PyObject *b = PyObject_GetAttrString(self, "weight");
    if (!a || !b) {
        if (PyErr_Occurred()) PyErr_Clear();
        return PyUnicode_FromString("CONV-FAIL");
    }
    snprintf(buf, sizeof buf, "%ld %ld", PyLong_AsLong(a), PyLong_AsLong(b));
    Py_DECREF(a);
    Py_DECREF(b);
    return PyUnicode_FromString(buf);
}

static PyMethodDef box_methods[] = {
    {"twice", Box_twice, 1, "convert self twice via two C-API calls"},
    {0, 0, 0, 0},
};

static PyGetSetDef box_getsets[] = {
    {"weight", Box_get_weight, 0, 0, 0},
    {0, 0, 0, 0, 0},
};

static PyType_Slot box_slots[] = {
    {Py_tp_new, Box_new},
    {Py_tp_init, Box_init},
    {Py_tp_methods, box_methods},
    {Py_tp_getset, box_getsets},
    {0, 0},
};

static PyType_Spec box_spec = {
    "g3conv.Box",
    sizeof(G3Box),
    0,
    0,
};

static PyModuleDef g3conv_module = {
    "g3conv",
    "G3 two-conversion proof",
    -1,
    0,
};

static PyObject *g3conv_init(void) {
    PyObject *m = PyModule_Create(&g3conv_module);
    if (!m) return 0;
    if (PyType_FromSpec(&box_spec, box_slots) < 0) return 0;
    return m;
}

PyObject *PyInit_g3conv(void) {
    apx_register_module_init("g3conv", g3conv_init);
    return g3conv_init();
}
