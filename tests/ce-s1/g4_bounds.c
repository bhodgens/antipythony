/*
 * g4_bounds.c — G4 proof extension (leaf 04-capi-lifecycle).
 *
 * The finding: an EXTENSION-controlled length (negative or huge) reached the
 * allocator unchecked at five pattern sites. The huge half panicked or
 * faulted the process; the negative half was silently clamped to zero and
 * returned an EMPTY object with no error set. Both are wrong:
 *
 *   PyUnicode_FromStringAndSize(s, n)  exports.rs          (slice of n bytes)
 *   PyTuple_New(n)                     exports.rs          (with_capacity(n))
 *   PyList_New(n)                      exports.rs          (vec![None; n])
 *   apx_PyTuple_Pack(n, args)          exports_containers.rs (slice of n ptrs)
 *   PyLongWriter_Create(neg, n, out)   exports_long_gc.rs   (vec![0; n])
 *
 * CPython 3.14.7 (measured, ctypes.pythonapi on this host):
 *   PyTuple_New(-1)              SystemError 'Objects/tupleobject.c:40: bad argument
 *                                             to internal function'
 *   PyList_New(-1)               SystemError 'Objects/listobject.c:238: bad argument
 *                                             to internal function'
 *   PyUnicode_FromStringAndSize(_, -1) SystemError 'Negative size passed to
 *                                             PyUnicode_FromStringAndSize'
 *   PyTuple_New(1<<62)           MemoryError ''
 *   PyList_New(1<<62)            MemoryError ''
 *   PyUnicode_FromStringAndSize("abc", 1<<62) MemoryError ''
 *   PyLongWriter_Create(0, 0, &d)     ValueError 'ndigits must be positive'
 *   PyLongWriter_Create(0, 1<<62, &d) OverflowError 'too many digits in integer'
 *
 * Every row returns the API result straight to Python: a NULL+error surfaces
 * as the typed exception, a wrong non-NULL value prints its shape. Each row is
 * run in its OWN process (G4_ROW=<name>) because pre-fix the huge rows ABORT.
 *
 * The PyBytes_FromStringAndSize row is compiled but SKIPPED by default: that
 * site lives in exports_pydantic.rs (cluster 03's file) and is pinned as a
 * cross-cluster hand-off in ce04-lifecycle-probes.md.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#include "apx_python.h"
#include <stdio.h>

/* apx_PyTuple_Pack's C entry (the header macro routes the varargs shim here). */
extern PyObject *apx_PyTuple_Pack(Py_ssize_t n, PyObject *const *args);

#define HUGE_TUPLE ((Py_ssize_t)1 << 61)
#define HUGE_LIST ((Py_ssize_t)1 << 61)
#define HUGE_UNI ((Py_ssize_t)1 << 62)
#define HUGE_PACK ((Py_ssize_t)1 << 61)
#define HUGE_DIGITS ((Py_ssize_t)1 << 62)

/* --- PyUnicode_FromStringAndSize --- */
static PyObject *uni_neg(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyUnicode_FromStringAndSize("hello", -1);
}
static PyObject *uni_huge(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyUnicode_FromStringAndSize("hello", HUGE_UNI);
}

/* --- PyTuple_New --- */
static PyObject *tuple_neg(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyTuple_New(-1);
}
static PyObject *tuple_huge(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyTuple_New(HUGE_TUPLE);
}

/* --- PyList_New --- */
static PyObject *list_neg(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyList_New(-1);
}
static PyObject *list_huge(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyList_New(HUGE_LIST);
}

/* --- apx_PyTuple_Pack --- */
static PyObject *pack_neg(PyObject *s, PyObject *a) {
    PyObject *one = PyLong_FromLong(1);
    (void)s; (void)a;
    return apx_PyTuple_Pack(-1, (PyObject *const *)&one);
}
static PyObject *pack_huge(PyObject *s, PyObject *a) {
    PyObject *one = PyLong_FromLong(1);
    (void)s; (void)a;
    return apx_PyTuple_Pack(HUGE_PACK, (PyObject *const *)&one);
}

/* --- PyLongWriter_Create --- */
static PyObject *lw_neg(PyObject *s, PyObject *a) {
    void *digits = 0;
    apx_writer_handle w;
    (void)s; (void)a;
    w = PyLongWriter_Create(0, -1, &digits);
    if (!w) return 0; /* error set: ValueError */
    return PyLong_FromLong((long)w);
}
static PyObject *lw_huge(PyObject *s, PyObject *a) {
    void *digits = 0;
    apx_writer_handle w;
    (void)s; (void)a;
    w = PyLongWriter_Create(0, HUGE_DIGITS, &digits);
    if (!w) return 0; /* error set: OverflowError */
    return PyLong_FromLong((long)w);
}

/* --- PyBytes_FromStringAndSize (cross-cluster hand-off; see header) --- */
static PyObject *bytes_neg(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyBytes_FromStringAndSize("hello", -1);
}

static PyMethodDef g4_methods[] = {
    {"uni_neg", uni_neg, 1, "PyUnicode_FromStringAndSize(s, -1)"},
    {"uni_huge", uni_huge, 1, "PyUnicode_FromStringAndSize(s, 1<<62)"},
    {"tuple_neg", tuple_neg, 1, "PyTuple_New(-1)"},
    {"tuple_huge", tuple_huge, 1, "PyTuple_New(1<<61)"},
    {"list_neg", list_neg, 1, "PyList_New(-1)"},
    {"list_huge", list_huge, 1, "PyList_New(1<<61)"},
    {"pack_neg", pack_neg, 1, "apx_PyTuple_Pack(-1, ...)"},
    {"pack_huge", pack_huge, 1, "apx_PyTuple_Pack(1<<61, ...)"},
    {"lw_neg", lw_neg, 1, "PyLongWriter_Create(0, -1, &d)"},
    {"lw_huge", lw_huge, 1, "PyLongWriter_Create(0, 1<<62, &d)"},
    {"bytes_neg", bytes_neg, 1, "PyBytes_FromStringAndSize(s, -1)"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g4_module = {"g4_bounds", NULL, -1, g4_methods};

static PyObject *g4_init(void) { return PyModule_Create(&g4_module); }

PyObject *PyInit_g4_bounds(void) {
    apx_register_module_init("g4_bounds", g4_init);
    return g4_init();
}
