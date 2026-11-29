/*
 * g6_dynexc.c — G6 proof extension (leaf 04-capi-lifecycle).
 *
 * The finding: classes created by PyErr_NewException were registered ONLY in
 * the runtime's user_class_values table, while the `except`/isinstance
 * predicate reads interp.exc_classes. Two observable shapes:
 *
 *   shape A (name collision with a PyType_FromSpec type): `except mod.Box`
 *           raises "catching classes that do not inherit from BaseException
 *           is not allowed" (the module name resolves to the FromSpec marker).
 *   shape B (no collision): bare `except:` works, but `except Exception:`
 *           does NOT catch — the raised class name has no exc_classes entry,
 *           so ExceptionMatches misses and the exception escapes (rc 1).
 *
 * This extension creates both:
 *   mod.Dyn    — PyErr_NewException("othermod.Dyn", PyExc_ValueError, NULL),
 *                no collision (shape B)
 *   mod.Box    — a FromSpec type "g6_dynexc.Box" is installed FIRST, then
 *                PyErr_NewException("othermod.Box", PyExc_ValueError, NULL)
 *                overwrites the same module name (shape A)
 *
 * Baselines pin BOTH arms: the same source compiles against real CPython
 * (apx_cpython_compat.h, -DAPX_CPYTHON_BUILD), where both shapes are catchable.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif

static PyObject *g_dyn = 0; /* shape B: no name collision */
static PyObject *g_box = 0; /* shape A: collides with the FromSpec type name */

/* A FromSpec type named exactly like the NewException class below. Its only
 * job is to occupy the module name (it is never instantiated). */
static PyObject *Box_new(PyObject *cls, PyObject *args) {
    (void)args;
    Py_IncRef(cls);
    return cls;
}

static PyObject *mkshapes(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    if (!g_dyn) {
        g_dyn = PyErr_NewException("othermod.Dyn", PyExc_ValueError, 0);
        if (!g_dyn) return 0;
    }
    if (!g_box) {
        g_box = PyErr_NewException("othermod.Box", PyExc_ValueError, 0);
        if (!g_box) return 0;
    }
    Py_IncRef(g_dyn);
    Py_IncRef(g_box);
    return PyTuple_Pack(2, g_dyn, g_box);
}

static PyObject *raise_dyn(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyErr_SetObject(g_dyn, PyUnicode_FromString("dyn boom"));
    return 0;
}

static PyObject *raise_box(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyErr_SetObject(g_box, PyUnicode_FromString("box boom"));
    return 0;
}

/* Identity round trip: return the argument unchanged. In C this is a pure
 * pointer pass-through; on antipythony the bridge's Value->handle->Value
 * conversion is what actually runs, which is where the FromSpec name
 * collision used to substitute the WRONG class. CPython: same object out. */
static PyObject *rt(PyObject *s, PyObject *a) {
    PyObject *o = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "O", &o)) return 0;
    Py_IncRef(o);
    return o;
}

static PyMethodDef g6_methods[] = {
    {"mkshapes", mkshapes, 1, "create both dynamic exception classes"},
    {"raise_dyn", raise_dyn, 1, "raise the no-collision class"},
    {"raise_box", raise_box, 1, "raise the colliding class"},
    {"rt", rt, 1, "identity round trip through the C boundary"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g6_module = {"g6_dynexc", NULL, -1, g6_methods};

static PyType_Slot box_slots[] = {{Py_tp_new, Box_new}, {0, 0}};
static PyType_Spec box_spec = {"g6_dynexc.Box", 0, 0, 0};

static PyObject *g6_init(void) {
    PyObject *m = PyModule_Create(&g6_module);
    if (!m) return 0;
    /* The FromSpec type lands under the bare name "Box" (the walker's
     * contract; the CPython compat header does the same). */
    if (PyType_FromSpec(&box_spec, box_slots) < 0) return 0;
    return m;
}

PyObject *PyInit_g6_dynexc(void) {
    apx_register_module_init("g6_dynexc", g6_init);
    return g6_init();
}
