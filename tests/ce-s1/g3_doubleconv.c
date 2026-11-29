/*
 * g3_doubleconv.c — G3 proof extension (leaf 03-capi-conversion).
 *
 * The finding: converting the SAME ce instance twice was not stable. The
 * ce->runtime value map entry was REMOVED by the first conversion
 * (value_conv.rs `take_runtime_value`), so
 *   - the next conversion answered None -> the runtime raised
 *     "SystemError: PyObject_GetAttr: NULL object", and
 *   - when the instance travelled as a CALL ARGUMENT the marshalling arm
 *     dropped it, so the callee saw nargs=0 instead of nargs=1
 *     ("a call passes 0 arguments").
 *
 * Box is the p2/payload probe shape (tp_new + tp_basicsize payload + a method
 * that returns self). Same source compiles against apx_python.h (antipythony)
 * and Python.h (CPython 3.14 differential oracle) — the APX_CPYTHON_BUILD split
 * is payload.c's, verbatim: on CPython the instance IS the struct (PyObject_HEAD
 * + tp_alloc); on antipythony the runtime owns the block and C reaches it
 * through ApxInstancePayload.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <stddef.h>

typedef struct {
#ifdef APX_CPYTHON_BUILD
    PyObject_HEAD
#endif
    long weight;
} Box;

#ifdef APX_CPYTHON_BUILD
#define BOX_PAYLOAD(self) ((Box *)(self))

static PyObject *Box_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    Box *self = (Box *)cls->tp_alloc(cls, 0);
    (void)args;
    (void)kwds;
    if (!self) {
        return NULL;
    }
    self->weight = 0;
    return (PyObject *)self;
}
#else
/* antipythony ABI: the RUNTIME allocates the tp_basicsize block at tp_new, so
 * tp_new returns the type and tp_init writes the payload. */
#define BOX_PAYLOAD(self) ((Box *)ApxInstancePayload(self))

static PyObject *Box_new(PyObject *cls, PyObject *args) {
    long w = 0;
    if (!PyArg_ParseTuple(args, "l", &w)) {
        return NULL;
    }
    (void)w;
    Py_IncRef(cls);
    return cls;
}
#endif

static int Box_init(PyObject *self, PyObject *args, PyObject *kwds) {
    long w = 0;
    Box *p;
    (void)kwds;
    if (!PyArg_ParseTuple(args, "l", &w)) {
        return -1;
    }
    p = BOX_PAYLOAD(self);
    if (!p) {
        PyErr_SetString(PyExc_SystemError, "g3: no payload block");
        return -1;
    }
    p->weight = w;
    return 0;
}

/* Every entry point below converts `self` through the handle -> Value path, i.e.
 * each one is a "conversion" for the double-conversion pin. */
static PyObject *Box_weight(PyObject *self, PyObject *args) {
    Box *p = BOX_PAYLOAD(self);
    (void)args;
    if (!p) {
        PyErr_SetString(PyExc_SystemError, "g3 weight: no payload block");
        return NULL;
    }
    return PyLong_FromLong(p->weight);
}

static PyObject *Box_me(PyObject *self, PyObject *args) {
    (void)args;
    Py_IncRef(self);
    return self;
}

/* self.weight through the ordinary attribute protocol (a distinct conversion of
 * the same handle inside one call). */
static PyObject *Box_selfattr(PyObject *self, PyObject *args) {
    PyObject *nm;
    PyObject *r;
    (void)args;
    nm = PyUnicode_FromString("weight");
    r = PyObject_GetAttr(self, nm);
    Py_DecRef(nm);
    return r;
}

/* Pass self as an ARGUMENT to a Python callable: the marshalling path that used
 * to lose the argument (nargs=0). */
static PyObject *Box_call_fn(PyObject *self, PyObject *args) {
    PyObject *fn = NULL;
    PyObject *a;
    PyObject *r;
    if (!PyArg_ParseTuple(args, "O", &fn)) {
        return NULL;
    }
    a = PyTuple_New(1);
    Py_IncRef(self);
    PyTuple_SetItem(a, 0, self);
    r = PyObject_Call(fn, a, NULL);
    Py_DecRef(a);
    return r;
}

static PyMethodDef Box_methods[] = {
    {"weight", Box_weight, 1, "payload weight"},
    {"me", Box_me, 1, "return self"},
    {"selfattr", Box_selfattr, 1, "self.weight via attribute protocol"},
    {"call_fn", Box_call_fn, 1, "call fn(self)"},
    {NULL, NULL, 0, NULL},
};

static PyType_Slot Box_slots[] = {
    {Py_tp_new, Box_new},
    {Py_tp_init, Box_init},
    {Py_tp_methods, Box_methods},
    {0, NULL},
};

static PyType_Spec Box_spec = {"g3_doubleconv.Box", sizeof(Box), 0, 0};

static PyModuleDef g3_module = {"g3_doubleconv", NULL, -1, NULL};

static PyObject *g3_init(void) {
    PyObject *m = PyModule_Create(&g3_module);
    if (!m) {
        return NULL;
    }
    if (PyType_FromSpec(&Box_spec, Box_slots) < 0) {
        return NULL;
    }
    return m;
}

PyObject *PyInit_g3_doubleconv(void) {
    apx_register_module_init("g3_doubleconv", g3_init);
    return g3_init();
}
