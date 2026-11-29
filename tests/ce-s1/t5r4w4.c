/*
 * t5r4w4.c — T5 chain R4 wave-4 differential extension: the call/unicode
 * + format-string parser slice, exercised THROUGH their unprefixed
 * CPython names. Same-source dual-compile; the reference rows were
 * captured first-hand from CPython 3.14.7 (/tmp/m4probe.c scratch).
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

#ifdef APX_CPYTHON_BUILD
#else
/* W4 band declarations not yet in the antipythony header. */
PyObject *PyImport_AddModule(const char *);
Py_ssize_t PyLong_AsSsize_t(PyObject *);
PyObject *PyObject_CallFunction(PyObject *, const char *, ...);
PyObject *PyObject_CallFunctionObjArgs(PyObject *, ...);
PyObject *PyObject_CallMethod(PyObject *, const char *, const char *, ...);
PyObject *PyObject_CallMethodObjArgs(PyObject *, PyObject *, ...);
PyObject *PyObject_CallObject(PyObject *, PyObject *);
PyObject *PyUnicode_AsUTF8String(PyObject *);
int PyUnicode_Compare(PyObject *, PyObject *);
PyObject *PyUnicode_DecodeUTF8(const char *, Py_ssize_t, const char *);
PyObject *PyUnicode_FromFormat(const char *, ...);
PyObject *PyUnicode_FromKindAndData(int, const void *, Py_ssize_t);
PyObject *PyUnicode_InternFromString(const char *);
PyObject *PyUnicode_Join(PyObject *, PyObject *);
PyObject *Py_BuildValue(const char *, ...);
PyObject *PyArg_ParseTupleAndKeywords(PyObject *, PyObject *, const char *,
                                      char **, ...);
#endif

static PyObject *probe(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *lst = PyList_New(2);
    PyList_SetItem(lst, 0, PyLong_FromLong(5));
    PyList_SetItem(lst, 1, PyLong_FromLong(1));
    PyObject *sfn = PyObject_GetAttrString(self, "triple");
    PyObject *r1 = sfn ? PyObject_CallFunction(sfn, "l", 14) : NULL;
    Py_XDECREF(sfn);
    PyObject *r1r = r1 ? PyObject_Repr(r1) : NULL;
    snprintf(msg, sizeof(msg), "C1 triple=%s", r1r ? PyUnicode_AsUTF8(r1r) : "ERR");
    Py_XDECREF(r1r);
    Py_XDECREF(r1);
    Py_DECREF(lst);
    return PyUnicode_FromString(msg);
}

static PyObject *probe2(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *afn = PyObject_GetAttrString(self, "triple");
    PyObject *r2 = PyObject_CallFunctionObjArgs(afn, PyLong_FromLong(-7), NULL);
    snprintf(msg, sizeof(msg), "C2 triple=%ld", r2 ? PyLong_AsLong(r2) : -99);
    Py_XDECREF(r2);
    Py_XDECREF(afn);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *probe3(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *s = PyUnicode_FromString("hello world");
    PyObject *r3 = PyObject_CallMethod(s, "upper", NULL);
    snprintf(msg, sizeof(msg), "C3 upper=%s", r3 ? PyUnicode_AsUTF8(r3) : "ERR");
    Py_XDECREF(r3);
    Py_DECREF(s);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *probe4(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *lst = PyList_New(2);
    PyList_SetItem(lst, 0, PyLong_FromLong(5));
    PyList_SetItem(lst, 1, PyLong_FromLong(1));
    PyObject *r4 = PyObject_CallMethodObjArgs(lst, PyUnicode_FromString("index"),
                                              PyLong_FromLong(5), NULL);
    snprintf(msg, sizeof(msg), "C4 index=%zd", r4 ? PyLong_AsSsize_t(r4) : -1);
    Py_XDECREF(r4);
    Py_DECREF(lst);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *probe5(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *afn = PyObject_GetAttrString(self, "triple");
    PyObject *args_t = PyTuple_Pack(1, PyLong_FromLong(-3));
    PyObject *r5 = PyObject_CallObject(afn, args_t);
    snprintf(msg, sizeof(msg), "C5 call_object=%ld", r5 ? PyLong_AsLong(r5) : -99);
    Py_XDECREF(r5);
    Py_XDECREF(args_t);
    Py_XDECREF(afn);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *probe6(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *u = PyUnicode_FromString("abc");
    const char *utf8 = PyUnicode_AsUTF8(u);
    PyObject *enc = PyUnicode_AsUTF8String(u);
    int cmp_eq = PyUnicode_Compare(u, PyUnicode_FromString("abc")) == 0;
    int cmp_lt = PyUnicode_Compare(PyUnicode_FromString("aab"), u) < 0;
    PyObject *dec = PyUnicode_DecodeUTF8("h\xc3\xa9llo", 6, NULL);
    Py_ssize_t dlen = dec ? PyUnicode_GetLength(dec) : -1;
    snprintf(msg, sizeof(msg), "U1 utf8=%s enc=%d cmp_eq=%d cmp_lt=%d declen=%zd",
             utf8, enc ? (int)PyBytes_Size(enc) : -1, cmp_eq, cmp_lt, dlen);
    Py_XDECREF(enc);
    Py_XDECREF(dec);
    Py_DECREF(u);
    return PyUnicode_FromString(msg);
}

static PyObject *probe7(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *fmt = PyUnicode_FromFormat("x=%d s=%s", 42, "strval");
    PyObject *kind = PyUnicode_FromKindAndData(1, "xyz", 3);
    PyObject *in1 = PyUnicode_InternFromString("w4_interned");
    PyObject *in2 = PyUnicode_InternFromString("w4_interned");
    int ident = in1 == in2;
    snprintf(msg, sizeof(msg), "U2 fmt=%s kindlen=%zd intern_ident=%d",
             PyUnicode_AsUTF8(fmt), kind ? PyUnicode_GetLength(kind) : -1,
             ident);
    Py_XDECREF(fmt);
    Py_XDECREF(kind);
    Py_XDECREF(in1);
    Py_XDECREF(in2);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *probe8(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *parts = PyList_New(2);
    PyList_SetItem(parts, 0, PyUnicode_FromString("a"));
    PyList_SetItem(parts, 1, PyUnicode_FromString("b"));
    PyObject *j = PyUnicode_Join(PyUnicode_FromString("-"), parts);
    snprintf(msg, sizeof(msg), "U3 join=%s", j ? PyUnicode_AsUTF8(j) : "ERR");
    Py_XDECREF(j);
    Py_DECREF(parts);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *probe9(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *bt = Py_BuildValue("(ii)", 1, 2);
    PyObject *btr = bt ? PyObject_Repr(bt) : NULL;
    snprintf(msg, sizeof(msg), "B1 tuple=%s", btr ? PyUnicode_AsUTF8(btr) : "ERR");
    Py_XDECREF(btr);
    Py_XDECREF(bt);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *triple(PyObject *self, PyObject *args) {
    (void)self;
    long x = 0;
    PyArg_ParseTuple(args, "l", &x);
    return PyLong_FromLong(x * 3);
}

static PyMethodDef t5r4w4_functions[] = {
    {"triple", triple, 1, "x*3 (the call-family receiver)"},
    {"probe", probe, 1, "C1 CallFunction"},
    {"probe2", probe2, 1, "C2 CallFunctionObjArgs"},
    {"probe3", probe3, 1, "C3 CallMethod"},
    {"probe4", probe4, 1, "C4 CallMethodObjArgs"},
    {"probe5", probe5, 1, "C5 CallObject"},
    {"probe6", probe6, 1, "U1 utf8 family"},
    {"probe7", probe7, 1, "U2 fmt/kind/intern"},
    {"probe8", probe8, 1, "U3 join"},
    {"probe9", probe9, 1, "B1 buildvalue"},
    {0, 0, 0, 0},
};

static PyModuleDef t5r4w4_module = {
    "t5r4w4",
    "T5 R4 wave-4 differential extension (S1-wrapper band)",
    -1,
    t5r4w4_functions,
};

static PyObject *t5r4w4_init(void) {
    return PyModule_Create(&t5r4w4_module);
}

PyObject *PyInit_t5r4w4(void) {
    apx_register_module_init("t5r4w4", t5r4w4_init);
    return t5r4w4_init();
}
