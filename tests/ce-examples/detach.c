/*
 * t5_detach.c — RED-first differential pin for gh #188 (the torch
 * 'str' object has no attribute 'detach' wall).
 *
 * THE SHAPE: torch's THPVariableClass (torch._C.TensorBase) is a STATIC
 * PyTypeObject image in libtorch's __DATA whose metaclass ob_type is
 * _TensorMeta (another foreign static type) — NOT our PyType_Type cell.
 * Torch's init does PyModule_AddObject(m, "TensorBase",
 * (PyObject *)THPVariableClass); CPython installs THE TYPE OBJECT and
 * `class Tensor(TensorBase): detach = ...` resolves. Our pre-fix bridge
 * converted the unminted foreign address through the UNMINTED repr-Str
 * fallback and installed a plain str — the class body's later
 * `TensorBase.detach` read raised
 * AttributeError: 'str' object has no attribute 'detach'.
 *
 * This module reproduces the exact shape against CPython headers: a
 * statically-defined PyTypeObject named "_PinBase" whose ob_type is set
 * to a second static type "_PinMeta" (foreign-metaclass posture),
 * AddObject'd into the module under "PinBase". Python then reads
 * PinBase.pin_probe and prints the class-shape census.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#include <Python.h>
#include <string.h>

/* The metaclass image: a minimal static type. CPython static dialect:
 * tp_name is the one field always carried. */
static PyTypeObject PinMeta_type = {
    PyVarObject_HEAD_INIT(NULL, 0)
    "_PinMeta",
};

/* The base image: ob_type = the metaclass (the TensorBase posture —
 * NOT PyType_Type). tp_name dotted like torch's "torch._C.TensorBase". */
static PyTypeObject PinBase_type = {
    PyVarObject_HEAD_INIT(NULL, 0)
    "_pin.PinBase",
    .tp_flags = Py_TPFLAGS_DEFAULT,
    .tp_doc = "pin base",
};

static PyObject *
get_pinbase(PyObject *self, PyObject *args)
{
    (void)self; (void)args;
    Py_INCREF(&PinBase_type);
    return (PyObject *)&PinBase_type;
}

static PyMethodDef pin_methods[] = {
    {"get_pin_base", get_pinbase, METH_NOARGS,
     "Return the static PinBase type object (the AddObject source)."},
    {NULL, NULL, 0, NULL}
};

static struct PyModuleDef pinmodule = {
    PyModuleDef_HEAD_INIT,
    "_pin",
    "gh #188 detach pin module",
    -1,
    pin_methods,
};

PyMODINIT_FUNC
PyInit__pin(void)
{
    /* CPython contract: Ready the metaclass BEFORE the base (AddObject
       does not Ready; importing an un-Ready metaclass'd static image
       segfaults the real interpreter). Antipythony's foreign face
       performs the Ready semantics itself; an explicit Ready call is
       accepted by both. */
    if (PyType_Ready(&PinMeta_type) < 0) {
        return NULL;
    }
    if (PyType_Ready(&PinBase_type) < 0) {
        return NULL;
    }
    PyObject *m = PyModule_Create(&pinmodule);
    if (m == NULL) {
        return NULL;
    }
    /* AddObject the metaclass image first (torch adds _TensorMeta the
     * same way), then the base with the foreign metaclass ob_type. */
    if (PyModule_AddObject(m, "_PinMeta", (PyObject *)&PinMeta_type) < 0) {
        Py_DECREF(m);
        return NULL;
    }
    if (PyModule_AddObject(m, "PinBase", (PyObject *)&PinBase_type) < 0) {
        Py_DECREF(m);
        return NULL;
    }
    return m;
}
