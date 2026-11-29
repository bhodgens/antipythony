/*
 * vectorcall_method.c — the G1 pin (bughunt fixwave): the
 * PyObject_VectorcallMethod surface must resolve the method surface the
 * interpreter sees (str.upper/lower/find) and keep the CPython AttributeError
 * dialect on a genuine miss. The n-ary shape (find with an argument) pins the
 * tail-args-array forwarding fix; the 0-arg shape pins the attr-walk routing.
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h); gated byte-exact by
 * crates/ap-cli/tests/build_ext_gate.rs.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <stdio.h>

#ifdef APX_CPYTHON_BUILD
#define VCM_METHOD_FLAGS METH_VARARGS
#else
#define VCM_METHOD_FLAGS 0
#endif

static PyObject *vcm_run(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *out = PyList_New(0);
    char buf[192];
    PyObject *s = PyUnicode_FromString("abc");

    /* upper: 0-arg shape */
    PyObject *n1 = PyUnicode_FromString("upper");
    PyObject *a1[1];
    a1[0] = s;
    PyObject *r1 = PyObject_VectorcallMethod(n1, a1, (size_t)1, NULL);
    if (r1) {
        snprintf(buf, sizeof buf, "upper=%s", PyUnicode_AsUTF8(r1));
    } else {
        snprintf(buf, sizeof buf, "upper=FAIL");
    }
    PyList_Append(out, PyUnicode_FromString(buf));
    PyErr_Clear();

    /* lower: 0-arg shape */
    PyObject *n2 = PyUnicode_FromString("lower");
    PyObject *a2[1];
    a2[0] = s;
    PyObject *r2 = PyObject_VectorcallMethod(n2, a2, (size_t)1, NULL);
    if (r2) {
        snprintf(buf, sizeof buf, "lower=%s", PyUnicode_AsUTF8(r2));
    } else {
        snprintf(buf, sizeof buf, "lower=FAIL");
    }
    PyList_Append(out, PyUnicode_FromString(buf));
    PyErr_Clear();

    /* find: n-ary shape (self + 1 arg); result is an int (index of "b") */
    PyObject *n3 = PyUnicode_FromString("find");
    PyObject *arg = PyUnicode_FromString("b");
    PyObject *a3[2];
    a3[0] = s;
    a3[1] = arg;
    PyObject *r3 = PyObject_VectorcallMethod(n3, a3, (size_t)2, NULL);
    if (r3) {
        long idx = PyLong_AsLong(r3);
        snprintf(buf, sizeof buf, "find=%ld", idx);
    } else {
        snprintf(buf, sizeof buf, "find=FAIL");
    }
    PyList_Append(out, PyUnicode_FromString(buf));
    PyErr_Clear();

    /* genuine miss: AttributeError with the CPython dialect text */
    PyObject *n4 = PyUnicode_FromString("no_such_attr_xyz");
    PyObject *a4[1];
    a4[0] = s;
    PyObject *r4 = PyObject_VectorcallMethod(n4, a4, (size_t)1, NULL);
    if (r4) {
        PyList_Append(out, PyUnicode_FromString("miss=NO-RAISE"));
    } else if (PyErr_Occurred()) {
        PyObject *ty = NULL, *val = NULL, *tb = NULL;
        PyErr_Fetch(&ty, &val, &tb);
        const char *msg = val ? PyUnicode_AsUTF8(PyObject_Str(val)) : "?";
        snprintf(buf, sizeof buf, "miss=%s", msg ? msg : "?");
        PyList_Append(out, PyUnicode_FromString(buf));
        Py_XDECREF(ty);
        Py_XDECREF(val);
        Py_XDECREF(tb);
    } else {
        PyList_Append(out, PyUnicode_FromString("miss=NULL-NO-ERR"));
    }
    PyErr_Clear();
    return out;
}

static PyMethodDef VcmMethods[] = {
    {"vcm_run", vcm_run, VCM_METHOD_FLAGS, ""},
    {NULL, NULL, 0, NULL}
};
static PyModuleDef VcmModule = { "vectorcall_method", NULL, 0, VcmMethods };
#ifdef APX_CPYTHON_BUILD
static PyObject *vcm_init(void) { return PyModule_Create(&VcmModule); }
PyObject *PyInit_vectorcall_method(void) {
    apx_register_module_init("vectorcall_method", vcm_init);
    return vcm_init();
}
#else
PyObject *PyInit_vectorcall_method(void) { return PyModule_Create(&VcmModule); }
#endif
