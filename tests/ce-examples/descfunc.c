/*
 * descfunc.c — the T5 descfunc leaf (gh #75) example extension: the
 * pybind-shaped descriptor mint-and-CALL surface the torch chain dies on.
 *
 * The pybind shape: a cpp_function mint = PyCMethod_New(def, capsule, NULL,
 * NULL) (the 3.14 methodobject.h macro expansion of PyCFunction_NewEx),
 * then PyInstanceMethod_New(pycfunc) for `is_method` bindings, then CALLS
 * through both faces (the dispatcher call + the instancemethod call). The
 * differential pins: result values AND exception behavior, byte-exact vs
 * CPython 3.14.7.
 *
 * RED pin history (this leaf): under antipythony, calling the
 * instancemethod-wrapped function previously died with
 * `TypeError: 'str' object is not callable` (the descriptor carried a Str
 * marker func). After the leaf: the calls must match CPython.
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h). Gated byte-exact vs CPython 3.14 by
 * crates/ap-cli/tests/t5_descfunc_differential.rs.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#include <stdio.h>
#endif

/* The "dispatcher": the pybind ml_meth shape — METH_FASTCALL | METH_KEYWORDS
   with m_self carrying a state capsule (here: the multiplier as a long
   parked via the capsule pointer). Returns self_scale * arg. */
static PyObject *desc_addtwo(PyObject *self, PyObject *const *args, Py_ssize_t nargs) {
    (void)self;
    if (nargs != 1) {
        PyErr_SetString(PyExc_TypeError, "addtwo() takes exactly one argument");
        return 0;
    }
    long v = PyLong_AsLong(args[0]);
    if (v == -1 && PyErr_Occurred()) {
        return 0;
    }
    return PyLong_FromLong(v + 2);
}

static PyObject *desc_boom(PyObject *self, PyObject *const *args, Py_ssize_t nargs) {
    (void)self;
    (void)args;
    (void)nargs;
    PyErr_SetString(PyExc_ValueError, "boom from C");
    return 0;
}

static PyMethodDef desc_defs[] = {
    {"addtwo", (void *)desc_addtwo, 0x0082 /* METH_FASTCALL|METH_KEYWORDS */, 0},
    {"boom", (void *)desc_boom, 0x0082, 0},
    {0, 0, 0, 0},
};

/* D1: mint the pybind shape and CALL it.
   Returns (r1, r2, r3, r4) where
     r1 = pycfunc(40)                     (the raw PyCFunctionObject call)
     r2 = instancemethod-wrapped fn (41)  (the im call: im -> func -> disp)
     r3 = apx_TypeNameOf(im)              ("instancemethod")
     r4 = the func recovered off the im   (GET_FUNCTION route: im's func
                                           CALLED with (42) -> 44)          */
static PyObject *desc_mint_and_call(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    /* The capsule self: a real pointer identity (pybind's py_func_rec). */
    static int capsule_state = 7;
    PyObject *capsule = PyCapsule_New(&capsule_state, 0, 0);
    if (!capsule) {
        return 0;
    }
    /* LEAKED deliberately: the pycfunc's m_self word holds the capsule past
       this fn's lifetime (pybind's py_func_rec posture); a DECREF here makes
       CPython 3.14 crash at interpreter shutdown. */
    PyObject *pycfunc = PyCMethod_New((PyMethodDef *)&desc_defs[0], capsule, 0, 0);
    if (!pycfunc) {
        return 0;
    }
    PyObject *one_arg = PyLong_FromLong(40);
    PyObject *args1 = PyTuple_New(1);
    PyTuple_SetItem(args1, 0, one_arg);
    PyObject *r1 = PyObject_Call(pycfunc, args1, 0);
    Py_DECREF(args1);
    if (!r1) {
        return 0;
    }

    /* The instancemethod wrap (PYBIND11_INSTANCE_METHOD_NEW shape). */
    PyObject *im = PyInstanceMethod_New(pycfunc);
    if (!im) {
        Py_DECREF(r1);
        Py_DECREF(pycfunc);
        return 0;
    }
    PyObject *arg42 = PyLong_FromLong(41);
    PyObject *r2 = PyObject_CallOneArg(im, arg42);
    Py_DECREF(arg42);
    if (!r2) {
        Py_DECREF(r1);
        Py_DECREF(im);
        Py_DECREF(pycfunc);
        return 0;
    }

    /* The type-name face. (CPython arm: Py_TYPE(im)->tp_name == the real
       instancemethod type name; same string as apx_TypeNameOf answers.) */
#ifdef APX_CPYTHON_BUILD
    const char *tn = Py_TYPE(im)->tp_name;
#else
    const char *tn = apx_TypeNameOf(im);
#endif

    /* GET_FUNCTION route: PyInstanceMethod_GET_FUNCTION(im) = the raw +0x10
       load pybind's overload walk does; call the recovered func directly. */
#ifdef APX_CPYTHON_BUILD
    PyObject *uf = PyInstanceMethod_Function(im);
#else
    PyObject *uf = apx_PyInstanceMethod_Function(im);
#endif
    long r4 = -999;
    if (uf) {
        PyObject *arg44 = PyLong_FromLong(42);
        PyObject *call4 = PyObject_CallOneArg(uf, arg44);
        Py_DECREF(arg44);
        if (call4) {
            r4 = PyLong_AsLong(call4);
            Py_DECREF(call4);
        } else {
            PyErr_Clear();
        }
        /* PyInstanceMethod_Function returns a BORROWED func (CPython
           classobject.c) — no DECREF here; a DECREF made CPython 3.14 die
           at shutdown GC (_PyObject_ClearFreeLists dangling-ref). */
    }

    Py_DECREF(im);
    Py_DECREF(pycfunc);

    PyObject *out = PyTuple_New(4);
    PyTuple_SetItem(out, 0, r1);
    PyTuple_SetItem(out, 1, r2);
    PyTuple_SetItem(out, 2, PyUnicode_FromString(tn));
    PyTuple_SetItem(out, 3, PyLong_FromLong(r4));
    return out;
}

/* D2: the exception behavior — the im-wrapped C fn raises; the error text
   must survive the im -> func -> dispatcher hop byte-exact. */
static PyObject *desc_mint_and_raise(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    static int capsule_state = 8;
    PyObject *capsule = PyCapsule_New(&capsule_state, 0, 0);
    if (!capsule) {
        return 0;
    }
    PyObject *pycfunc = PyCMethod_New((PyMethodDef *)&desc_defs[1], capsule, 0, 0);
    if (!pycfunc) {
        return 0;
    }
    PyObject *im = PyInstanceMethod_New(pycfunc);
    if (!im) {
        Py_DECREF(pycfunc);
        return 0;
    }
    PyObject *none = PyLong_FromLong(0);
    PyObject *r = PyObject_CallOneArg(im, none);
    Py_DECREF(none);
    Py_DECREF(im);
    Py_DECREF(pycfunc);
    if (r) {
        Py_DECREF(r);
        PyErr_SetString(PyExc_AssertionError, "expected raise");
        return 0;
    }
    /* Error state in flight — the standard NULL-return propagation (a
       non-NULL return with the indicator set kills CPython 3.14). */
    return 0;
}

static PyMethodDef descfunc_functions[] = {
    {"mint_and_call", desc_mint_and_call, 1, "mint the pybind descriptor shape and call it"},
    {"mint_and_raise", desc_mint_and_raise, 1, "im-wrapped C fn raises; error surfaces"},
    {0, 0, 0, 0},
};

static PyModuleDef descfunc_module = {
    "descfunc",
    "gh #75 mint-and-call differential",
    -1,
    descfunc_functions,
};

static PyObject *descfunc_init(void) {
    return PyModule_Create(&descfunc_module);
}

PyObject *PyInit_descfunc(void) {
    apx_register_module_init("descfunc", descfunc_init);
    return descfunc_init();
}
