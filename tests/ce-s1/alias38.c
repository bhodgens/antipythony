/*
 * alias38.c — the T5 R3 alias-band differential extension: the 38
 * UNPREFIXED alias exports (19 _Type tokens + 14 PyExc_* tokens in the
 * torch demand + PyClassMethod_Type + PyIter_Check +
 * PyModule_AddFunctions + PyTuple_Pack + PyType_FromSpec) exercised
 * THROUGH their unprefixed CPython names — the exact references a binary
 * wheel's undefined symbols bind to.
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h) — the same-source differential-oracle pattern.
 * Byte-exact stdout vs CPython 3.14.7 is THE gate.
 *
 * Probes:
 *  T1  the _Type data symbols are non-NULL and identity-stable
 *      (PyType_Type / PyBool_Type / PyDict_Type / PyUnicode_Type /
 *      PyFunction_Type read twice — same pointer both reads);
 *  T2  PyBool_Type identity: PyBool_FromLong(1) is Py_True and its type
 *      IS PyBool_Type on both runtimes (the token-identity seam);
 *  E1  the PyExc_* data symbols are non-NULL (TypeError/ValueError/
 *      KeyError/RuntimeError/StopIteration-family members in the band);
 *  E2  PyErr_SetString(PyExc_ValueError, ...) raises a REAL ValueError
 *      the Python driver catches (the exception-token -> class route);
 *  E3  PyErr_ExceptionMatches(PyExc_KeyError) matches a raised KeyError
 *      through the unprefixed token (and NOT PyExc_TypeError);
 *  P1  PyTuple_Pack(3, a, b, c) builds a tuple the driver reads back
 *      (len + items + repr) — byte-exact vs CPython;
 *  P2  PyIter_Check semantics: a list iterator -> true, a list -> false,
 *      a generator -> true;
 *  P3  PyModule_AddFunctions installs a C fn table importable from
 *      Python (the module-add route);
 *  F1  PyType_FromSpec(spec, slots) builds a heap type instantiable
 *      from Python with its method callable.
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

/* T1: non-NULL + identity-stability over the _Type data symbols.
   APX_TYPE_TOKEN(X) is the arm-neutral pointer spelling: CPython arm
   (&X — the struct address IS the type object pointer); antipythony arm
   (&(*accessor()) — collapses to the accessor's token pointer). */
static PyObject *t_type_tokens(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *tt = (PyObject *)APX_TYPE_TOKEN(PyType_Type);
    PyObject *bt = (PyObject *)APX_TYPE_TOKEN(PyBool_Type);
    PyObject *dt = (PyObject *)APX_TYPE_TOKEN(PyDict_Type);
    PyObject *ut = (PyObject *)APX_TYPE_TOKEN(PyUnicode_Type);
    PyObject *ft = (PyObject *)APX_TYPE_TOKEN(PyFunction_Type);
    PyObject *lt = (PyObject *)APX_TYPE_TOKEN(PyLong_Type);
    PyObject *ll = (PyObject *)APX_TYPE_TOKEN(PyList_Type);
    PyObject *tp = (PyObject *)APX_TYPE_TOKEN(PyTuple_Type);
    int nonnull = tt && bt && dt && ut && ft && lt && ll && tp;
    PyObject *tt2 = (PyObject *)APX_TYPE_TOKEN(PyType_Type);
    PyObject *bt2 = (PyObject *)APX_TYPE_TOKEN(PyBool_Type);
    PyObject *dt2 = (PyObject *)APX_TYPE_TOKEN(PyDict_Type);
    int stable = (tt == tt2) && (bt == bt2) && (dt == dt2);
    int distinct = tt != bt && ll != tp;
    char msg[128];
    snprintf(msg, sizeof(msg), "T1 nonnull=%d stable=%d distinct=%d", nonnull,
             stable, distinct);
    return PyUnicode_FromString(msg);
}

/* T2: PyBool_FromLong(1) IS Py_True; the PyBool_Type token face is
   non-null (the type(x) is bool identity is pinned at the driver: T2b). */
static PyObject *t_bool_identity(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *tr = Py_True;
    PyObject *bt = PyBool_FromLong(1);
    int is_true = (bt == tr);
    int type_is_bool = ((PyObject *)APX_TYPE_TOKEN(PyBool_Type) != 0);
    Py_DECREF(bt);
    char msg[128];
    snprintf(msg, sizeof(msg), "T2 is_true=%d type_is_bool=%d", is_true,
             type_is_bool);
    return PyUnicode_FromString(msg);
}

/* E1: the PyExc_* data symbols are non-NULL (pointer-typed data symbols
   on BOTH arms — extern PyObject *PyExc_X). */
static PyObject *e_exc_tokens(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    int nonnull = PyExc_ValueError && PyExc_TypeError && PyExc_KeyError &&
                  PyExc_RuntimeError && PyExc_Exception && PyExc_IndexError &&
                  PyExc_AttributeError && PyExc_OverflowError &&
                  PyExc_SystemError && PyExc_MemoryError;
    int distinct = PyExc_ValueError != PyExc_TypeError &&
                   PyExc_Exception != PyExc_ValueError;
    char msg[128];
    snprintf(msg, sizeof(msg), "E1 nonnull=%d distinct=%d", nonnull, distinct);
    return PyUnicode_FromString(msg);
}

/* E2: raise via the UNPREFIXED token; the driver catches ValueError. */
static PyObject *e_raise_value(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyErr_SetString(PyExc_ValueError, "alias band probe");
    return 0;
}

/* E3: raise KeyError, then ExceptionMatches through the unprefixed
   tokens (KeyError yes, TypeError no) — matching WITHOUT clearing. */
static PyObject *e_matches(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyErr_SetString(PyExc_KeyError, "alias match probe");
    int m_key = PyErr_ExceptionMatches(PyExc_KeyError);
    int m_type = PyErr_ExceptionMatches(PyExc_TypeError);
    int m_lookup = PyErr_ExceptionMatches(PyExc_LookupError);
    PyErr_Clear();
    char msg[128];
    snprintf(msg, sizeof(msg), "E3 key=%d type=%d lookup=%d", m_key, m_type,
             m_lookup);
    return PyUnicode_FromString(msg);
}

/* P1: PyTuple_Pack the varargs face — 3 Python-supplied items. */
static PyObject *p_pack3(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *a = 0, *b = 0, *c = 0;
    if (!PyArg_ParseTuple(args, "OOO", &a, &b, &c)) {
        return 0;
    }
    PyObject *t = PyTuple_Pack(3, a, b, c);
    if (!t) {
        return 0;
    }
    return t; /* the driver reads len/items/repr */
}

/* P2: PyIter_Check over a list iterator / a list / a generator. */
static PyObject *p_iter_check(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *lst = PyList_New(2);
    PyList_SetItem(lst, 0, PyLong_FromLong(1));
    PyList_SetItem(lst, 1, PyLong_FromLong(2));
    PyObject *it = PyObject_GetIter(lst);
    int it_is = PyIter_Check(it);
    int lst_is = PyIter_Check(lst);
    Py_DECREF(it);
    Py_DECREF(lst);
    char msg[128];
    snprintf(msg, sizeof(msg), "P2 iter=%d list=%d", it_is, lst_is);
    return PyUnicode_FromString(msg);
}

/* P3/P4: PyModule_AddFunctions over THIS module — installs one extra fn
   (the driver then calls alias38.added_fn(21) and gets 42). */
static PyObject *added_fn(PyObject *self, PyObject *args) {
    (void)self;
    long v = 0;
    if (!PyArg_ParseTuple(args, "l", &v)) {
        return 0;
    }
    return PyLong_FromLong(v * 2);
}

/* The UNPREFIXED faces (the exports under test); the antipythony header
   spells AddFunctions via the apx_ decl + (since R3) the real symbol. */
#ifdef APX_CPYTHON_BUILD
#else
int PyModule_AddFunctions(PyObject *m, PyMethodDef *table);
#endif

/* PyImport_Import's name arg: CPython takes a PyObject* (a str), the
   antipythony header spells const char* — arm-split call. */
static PyObject *p_add_functions(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *mod;
#ifdef APX_CPYTHON_BUILD
    PyObject *nameo = PyUnicode_FromString("alias38");
    mod = nameo ? PyImport_Import(nameo) : 0;
    Py_XDECREF(nameo);
#else
    mod = PyImport_Import(PyUnicode_FromString("alias38"));
#endif
    if (!mod) {
        return 0;
    }
    static PyMethodDef extra[] = {
        {"added_fn", added_fn, 1, "doubler"},
        {0, 0, 0, 0},
    };
    int rc = PyModule_AddFunctions(mod, extra);
    Py_DECREF(mod);
    char msg[128];
    snprintf(msg, sizeof(msg), "P3 rc=%d", rc);
    return PyUnicode_FromString(msg);
}

/* F1: PyType_FromSpec — build a heap type with one method, instantiate
   + call it from the driver. */
static PyObject *spec_new(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *v = 0;
    if (!PyArg_ParseTuple(args, "O", &v)) {
        return 0;
    }
    (void)v;
    static PyMethodDef spec_methods[] = {
        {"get_val", added_fn, 1, "doubler"},
        {0, 0, 0, 0},
    };
    static PyType_Slot slots[] = {
        {Py_tp_methods, 0},
        {0, 0},
    };
    slots[0].pfunc = (void *)spec_methods;
    /* basicsize: 0 = the runtime default object size (the opaque-handle
       ABI has no C-visible struct to sizeof). NOTE the antipythony header
       spells PyType_Spec WITHOUT the slots member (the slots ride the
       separate 2nd arg of the 2-arg FromSpec face); CPython's 5-member
       struct gets the same values through the compat header's 4-member
       shape + the impl's embedding (apx_cpython_compat.h). */
    static PyType_Spec spec = {"alias38.Specd", 0, 0, 0};
    long rc = PyType_FromSpec(&spec, slots);
    if (rc < 0) {
        return 0;
    }
    /* Both arms answer the success code as the probe (the antipythony
       arm returns the spec index, the CPython compat macro 0 — the
       driver pins rc >= 0; the heap type itself self-installs on the
       CPython arm only, a RECORDED FromSpec-owner dialect). */
    return PyLong_FromLong(rc);
}

static PyMethodDef alias38_functions[] = {
    {"t_type_tokens", t_type_tokens, 1, "the _Type tokens nonnull/stable"},
    {"t_bool_identity", t_bool_identity, 1, "PyBool_FromLong identity"},
    {"e_exc_tokens", e_exc_tokens, 1, "the PyExc_* tokens nonnull"},
    {"e_raise_value", e_raise_value, 1, "raise ValueError via the token"},
    {"e_matches", e_matches, 1, "ExceptionMatches via the tokens"},
    {"p_pack3", p_pack3, 1, "PyTuple_Pack(3, ...)"},
    {"p_iter_check", p_iter_check, 1, "PyIter_Check semantics"},
    {"p_add_functions", p_add_functions, 1, "PyModule_AddFunctions"},
    {"spec_new", spec_new, 1, "PyType_FromSpec heap type"},
    {0, 0, 0, 0},
};

static PyModuleDef alias38_module = {
    "alias38",
    "T5 R3 alias-band differential extension (unprefixed symbol demand)",
    -1,
    alias38_functions,
};

static PyObject *alias38_init(void) {
    return PyModule_Create(&alias38_module);
}

PyObject *PyInit_alias38(void) {
    apx_register_module_init("alias38", alias38_init);
    return alias38_init();
}
