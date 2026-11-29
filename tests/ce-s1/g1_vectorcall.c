/*
 * g1_vectorcall.c — G1 proof extension (leaf 03-capi-conversion).
 *
 * The finding: PyObject_VectorcallMethod aborted the process with
 *   "misaligned pointer dereference: address must be a multiple of 0x8 but is
 *    0x2"   (SIGABRT, rc -6)
 * on the FIRST call that carried a real argument (nargsf >= 2). The abort came
 * from OUR shim: ap-ce's PyObject_VectorcallMethod built an argument TUPLE
 * HANDLE and then forwarded it to crate::exports::PyObject_Vectorcall, which
 * reads `args` as a `PyObject *const *` ARRAY; element 0 was the tuple's
 * ob_refcnt word (2), dereferenced as an object -> alignment abort.
 *
 * Same source compiles against apx_python.h (antipythony) and Python.h (CPython
 * 3.14 differential oracle, via apx_cpython_compat.h): every argument here is
 * well-defined in CPython too, so stdout must be byte-identical.
 *
 * Output contract: the C functions RETURN the method result; the driver prints
 * its Python repr on both runtimes (the ce-s1 differential convention).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <stddef.h>
#include <stdint.h>

/* CPython object.h value: the top bit of nargsf is a promise that args[-1] is
 * writable, never a count. Our apx header does not define it, so a real
 * extension spells it out — that is exactly the ABI hazard the shim must
 * survive (it used to read it as a 2^63-element vector). */
#ifndef PY_VECTORCALL_ARGUMENTS_OFFSET
#define PY_VECTORCALL_ARGUMENTS_OFFSET ((size_t)1 << (8 * sizeof(size_t) - 1))
#endif

/* self.name() — nargsf = 1, args[0] = self (CPython VectorcallMethod contract). */
static PyObject *vm_noarg(PyObject *self, PyObject *args) {
    PyObject *obj = NULL;
    const char *name = NULL;
    (void)self;
    if (!PyArg_ParseTuple(args, "Os", &obj, &name)) {
        return NULL;
    }
    PyObject *nm = PyUnicode_FromString(name);
    PyObject *vec[1];
    vec[0] = obj;
    PyObject *r = PyObject_VectorcallMethod(nm, vec, 1, NULL);
    Py_DecRef(nm);
    return r;
}

/* self.name(arg) — nargsf = 2 (args[0] = self, args[1] = arg). */
static PyObject *vm_onearg(PyObject *self, PyObject *args) {
    PyObject *obj = NULL;
    PyObject *arg = NULL;
    const char *name = NULL;
    (void)self;
    if (!PyArg_ParseTuple(args, "OsO", &obj, &name, &arg)) {
        return NULL;
    }
    PyObject *nm = PyUnicode_FromString(name);
    PyObject *vec[2];
    vec[0] = obj;
    vec[1] = arg;
    PyObject *r = PyObject_VectorcallMethod(nm, vec, 2, NULL);
    Py_DecRef(nm);
    return r;
}

/* self.name(arg) with the PY_VECTORCALL_ARGUMENTS_OFFSET flag set — the flag
 * must be masked out of the count, not read as 2^63 arguments. */
static PyObject *vm_onearg_offset(PyObject *self, PyObject *args) {
    PyObject *obj = NULL;
    PyObject *arg = NULL;
    const char *name = NULL;
    (void)self;
    if (!PyArg_ParseTuple(args, "OsO", &obj, &name, &arg)) {
        return NULL;
    }
    PyObject *nm = PyUnicode_FromString(name);
    PyObject *vec[2];
    vec[0] = obj;
    vec[1] = arg;
    PyObject *r = PyObject_VectorcallMethod(nm, vec, (size_t)2 | PY_VECTORCALL_ARGUMENTS_OFFSET, NULL);
    Py_DecRef(nm);
    return r;
}

static PyMethodDef g1_methods[] = {
    {"vm_noarg", vm_noarg, 1, "self.name() via PyObject_VectorcallMethod, nargsf=1"},
    {"vm_onearg", vm_onearg, 1, "self.name(arg) via PyObject_VectorcallMethod, nargsf=2"},
    {"vm_onearg_offset", vm_onearg_offset, 1, "nargsf=2|PY_VECTORCALL_ARGUMENTS_OFFSET"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g1_module = {"g1_vectorcall", NULL, -1, g1_methods};

static PyObject *g1_init(void) { return PyModule_Create(&g1_module); }

PyObject *PyInit_g1_vectorcall(void) {
    apx_register_module_init("g1_vectorcall", g1_init);
    return g1_init();
}
