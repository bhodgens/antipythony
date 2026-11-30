/*
 * g10new.c — G10 proof extension: tp_new return values that CPython HONORS.
 *
 * CPython's type_call uses whatever tp_new returns as the call result
 * (running tp_init only when the result is an instance of the type):
 *   - NoneRet_new returns Py_None   ->  NoneRet() is None  (NoneType)
 *   - Subst_new  returns its arg    ->  Subst("hello") is the str "hello"
 *
 * The S1 antipythony bridge discarded the tp_new return and always
 * allocated a fresh instance, so both produced a NoneRet/Subst instance.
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
    long marker;
} G10Obj;

#ifdef APX_CPYTHON_BUILD
static PyObject *NoneRet_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    (void)cls;
    (void)args;
    (void)kwds;
    Py_RETURN_NONE;
}
static PyObject *Subst_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    (void)cls;
    (void)kwds;
    if (PyTuple_Size(args) < 1) {
        PyErr_SetString(PyExc_TypeError, "Subst() missing argument");
        return 0;
    }
    PyObject *s = PyTuple_GetItem(args, 0);
    Py_INCREF(s);
    return s;
}
#else
/* antipythony S1 ABI: tp_new (cls, args) — validate, then hand back an
   object. These return a SUBSITUTE object (Py_None / the argument), not
   cls, which is CPython's "the return becomes the call result" contract. */
static PyObject *NoneRet_new(PyObject *cls, PyObject *args) {
    (void)cls;
    (void)args;
    Py_RETURN_NONE;
}
static PyObject *Subst_new(PyObject *cls, PyObject *args) {
    (void)cls;
    if (PyTuple_Size(args) < 1) {
        PyErr_SetString(PyExc_TypeError, "Subst() missing argument");
        return 0;
    }
    PyObject *s = PyTuple_GetItem(args, 0);
    Py_INCREF(s);
    return s;
}
#endif

static PyType_Slot noneret_slots[] = {
    {Py_tp_new, NoneRet_new},
    {0, 0},
};
static PyType_Spec noneret_spec = {"g10new.NoneRet", sizeof(G10Obj), 0, 0};

static PyType_Slot subst_slots[] = {
    {Py_tp_new, Subst_new},
    {0, 0},
};
static PyType_Spec subst_spec = {"g10new.Subst", sizeof(G10Obj), 0, 0};

static PyModuleDef g10new_module = {
    "g10new",
    "G10 tp_new return-honored proof",
    -1,
    0,
};

static PyObject *g10new_init(void) {
    PyObject *m = PyModule_Create(&g10new_module);
    if (!m) return 0;
    if (PyType_FromSpec(&noneret_spec, noneret_slots) < 0) return 0;
    if (PyType_FromSpec(&subst_spec, subst_slots) < 0) return 0;
    return m;
}

PyObject *PyInit_g10new(void) {
    apx_register_module_init("g10new", g10new_init);
    return g10new_init();
}
