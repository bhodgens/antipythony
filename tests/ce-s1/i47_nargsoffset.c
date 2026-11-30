/*
 * i47_nargsoffset.c — PyObject_Vectorcall / PyObject_VectorcallDict must mask
 * PY_VECTORCALL_ARGUMENTS_OFFSET out of nargsf (issue #47).
 *
 * The finding: CPython's calling convention OR-s
 *   PY_VECTORCALL_ARGUMENTS_OFFSET = 1 << (8 * sizeof(size_t) - 1)
 * into nargsf when the callee may overwrite args[-1]. Real extensions pass it
 * routinely (PyO3's `VectorcallArg` emission does). Both vectorcall entry
 * points in ap-ce read nargsf as a plain count, so a flag-bearing value is read
 * as a count near 2^63 and the shim walks a garbage argument vector.
 *
 * Contract this probe pins (CPython semantics):
 *   count   = nargsf & !PY_VECTORCALL_ARGUMENTS_OFFSET
 *   args[-1] is a writable backup slot (the CALLER already offset the pointer;
 *   the callee must neither re-offset nor write it)
 *
 * Every row calls the SAME callable twice — once unflagged (`vec`, n) and once
 * flagged (`vec + 1`, n | OFFSET) — and prints both results plus whether the
 * backup slot survived untouched. Both arms must print identical values, so
 * the probe is a differential: same source compiled against apx_python.h
 * (antipythony) and Python.h (CPython 3.14.7, via apx_cpython_compat.h).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <stddef.h>

/* CPython object.h value; the apx header does not define it, and a real
 * extension spells it out — which is exactly the ABI hazard under test. */
#ifndef PY_VECTORCALL_ARGUMENTS_OFFSET
#define PY_VECTORCALL_ARGUMENTS_OFFSET ((size_t)1 << (8 * sizeof(size_t) - 1))
#endif

/* The backup slot a callee is allowed to overwrite when the flag is set. It is
 * only ever a placeholder: no arm of this probe reads its type or value, both
 * sides only check that the POINTER in vec[0] was left alone. */
static PyObject *fresh_slot(void) {
    return PyUnicode_FromString("SLOT");
}

static PyObject *triple(PyObject *r1, PyObject *r2, int slot_ok) {
    return PyTuple_Pack(3, r1, r2, slot_ok ? Py_True : Py_False);
}

/* self.vc_pair(fn, a, b): Vectorcall with 2 positional args, unflagged vs
 * flagged. Returns (unflagged, flagged, slot_ok). */
static PyObject *vc_pair(PyObject *self, PyObject *args) {
    PyObject *fn = NULL;
    PyObject *a = NULL;
    PyObject *b = NULL;
    (void)self;
    if (!PyArg_ParseTuple(args, "OOO", &fn, &a, &b)) {
        return NULL;
    }
    PyObject *slot = fresh_slot();
    if (slot == NULL) {
        return NULL;
    }
    PyObject *vec[3];
    vec[0] = slot; /* args[-1] for the flagged form */
    vec[1] = a;
    vec[2] = b;

    /* Both arms index the SAME array from the same base (vec + 1, i.e. the
     * caller already applied the offset); the flag bit is the only difference,
     * which is exactly the ABI promise under test. */
    PyObject *r1 = PyObject_Vectorcall(fn, vec + 1, (size_t)2, NULL);
    PyObject *r2 = NULL;
    if (r1 != NULL) {
        r2 = PyObject_Vectorcall(fn, vec + 1,
                                 (size_t)2 | PY_VECTORCALL_ARGUMENTS_OFFSET, NULL);
    }
    int slot_ok = (vec[0] == slot);
    PyObject *r = NULL;
    if (r1 != NULL && r2 != NULL) {
        r = triple(r1, r2, slot_ok);
    }
    Py_DecRef(slot);
    if (r1 != NULL) {
        Py_DecRef(r1);
    }
    if (r2 != NULL) {
        Py_DecRef(r2);
    }
    return r;
}

/* self.vc_one(fn, a): the smallest flag-bearing case (nargsf = 1). */
static PyObject *vc_one(PyObject *self, PyObject *args) {
    PyObject *fn = NULL;
    PyObject *a = NULL;
    (void)self;
    if (!PyArg_ParseTuple(args, "OO", &fn, &a)) {
        return NULL;
    }
    PyObject *slot = fresh_slot();
    if (slot == NULL) {
        return NULL;
    }
    PyObject *vec[2];
    vec[0] = slot;
    vec[1] = a;

    PyObject *r1 = PyObject_Vectorcall(fn, vec + 1, (size_t)1, NULL);
    PyObject *r2 = NULL;
    if (r1 != NULL) {
        r2 = PyObject_Vectorcall(fn, vec + 1,
                                 (size_t)1 | PY_VECTORCALL_ARGUMENTS_OFFSET, NULL);
    }
    int slot_ok = (vec[0] == slot);
    PyObject *r = NULL;
    if (r1 != NULL && r2 != NULL) {
        r = triple(r1, r2, slot_ok);
    }
    Py_DecRef(slot);
    if (r1 != NULL) {
        Py_DecRef(r1);
    }
    if (r2 != NULL) {
        Py_DecRef(r2);
    }
    return r;
}

/* self.vc_zero(fn): nargsf = 0, unflagged vs flagged (the count must mask to
 * 0, not to 2^63). */
static PyObject *vc_zero(PyObject *self, PyObject *args) {
    PyObject *fn = NULL;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &fn)) {
        return NULL;
    }
    PyObject *slot = fresh_slot();
    if (slot == NULL) {
        return NULL;
    }
    PyObject *vec[1];
    vec[0] = slot;

    PyObject *r1 = PyObject_Vectorcall(fn, vec + 1, (size_t)0, NULL);
    PyObject *r2 = NULL;
    if (r1 != NULL) {
        r2 = PyObject_Vectorcall(fn, vec + 1,
                                 (size_t)0 | PY_VECTORCALL_ARGUMENTS_OFFSET, NULL);
    }
    int slot_ok = (vec[0] == slot);
    PyObject *r = NULL;
    if (r1 != NULL && r2 != NULL) {
        r = triple(r1, r2, slot_ok);
    }
    Py_DecRef(slot);
    if (r1 != NULL) {
        Py_DecRef(r1);
    }
    if (r2 != NULL) {
        Py_DecRef(r2);
    }
    return r;
}

/* self.vcd_pair(fn, a, b, kw): VectorcallDict. `kw` is a dict or None (None is
 * passed through as the NULL kwdict of the C ABI). */
static PyObject *vcd_pair(PyObject *self, PyObject *args) {
    PyObject *fn = NULL;
    PyObject *a = NULL;
    PyObject *b = NULL;
    PyObject *kw = NULL;
    (void)self;
    if (!PyArg_ParseTuple(args, "OOOO", &fn, &a, &b, &kw)) {
        return NULL;
    }
    PyObject *kwdict = (kw == Py_None) ? NULL : kw;
    PyObject *slot = fresh_slot();
    if (slot == NULL) {
        return NULL;
    }
    PyObject *vec[3];
    vec[0] = slot;
    vec[1] = a;
    vec[2] = b;

    PyObject *r1 = PyObject_VectorcallDict(fn, vec + 1, (size_t)2, kwdict);
    PyObject *r2 = NULL;
    if (r1 != NULL) {
        r2 = PyObject_VectorcallDict(fn, vec + 1,
                                     (size_t)2 | PY_VECTORCALL_ARGUMENTS_OFFSET,
                                     kwdict);
    }
    int slot_ok = (vec[0] == slot);
    PyObject *r = NULL;
    if (r1 != NULL && r2 != NULL) {
        r = triple(r1, r2, slot_ok);
    }
    Py_DecRef(slot);
    if (r1 != NULL) {
        Py_DecRef(r1);
    }
    if (r2 != NULL) {
        Py_DecRef(r2);
    }
    return r;
}

static PyMethodDef i47_methods[] = {
    {"vc_pair", vc_pair, 1, "PyObject_Vectorcall nargsf=2 vs 2|OFFSET"},
    {"vc_one", vc_one, 1, "PyObject_Vectorcall nargsf=1 vs 1|OFFSET"},
    {"vc_zero", vc_zero, 1, "PyObject_Vectorcall nargsf=0 vs 0|OFFSET"},
    {"vcd_pair", vcd_pair, 1, "PyObject_VectorcallDict nargsf=2 vs 2|OFFSET"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef i47_module = {"i47_nargsoffset", NULL, -1, i47_methods};

static PyObject *i47_init(void) { return PyModule_Create(&i47_module); }

PyObject *PyInit_i47_nargsoffset(void) {
    apx_register_module_init("i47_nargsoffset", i47_init);
    return i47_init();
}
