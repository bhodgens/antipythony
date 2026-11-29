/*
 * g9_excidentity.c — G9 VERIFY pin (leaf 03-capi-conversion, close-by-verification).
 *
 * G9 was: `apx_PyExc_ValueError()` minted a NEW exception token per call while
 * Py_None was stable. That was fixed on the base (commit cd57fd0: each token is
 * parked in a `OnceLock` — exports.rs apx_exc!). This probe does not re-fix it;
 * it pins the identity contract so a regression shows up immediately:
 *
 *   apx_PyExc_ValueError()  == apx_PyExc_ValueError()   (same address)
 *   apx_PyExc_TypeError()   == apx_PyExc_TypeError()
 *   Py_None                 == Py_None                  (control: stable since S0)
 *
 * CPython has no differential arm: on CPython these are data symbols and the
 * comparison is trivially true; the pin exists for OUR dynamic-token dialect.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#include "apx_python.h"
#include <stddef.h>
#include <stdio.h>

static PyObject *g9_identity(PyObject *self, PyObject *args) {
    char buf[192];
    PyObject *ve1, *ve2, *te1, *te2, *n1, *n2;
    (void)self;
    (void)args;
    ve1 = apx_PyExc_ValueError();
    ve2 = apx_PyExc_ValueError();
    te1 = apx_PyExc_TypeError();
    te2 = apx_PyExc_TypeError();
    n1 = Py_None;
    n2 = Py_None;
    snprintf(buf, sizeof(buf),
             "ValueError same=%d TypeError same=%d Py_None same=%d",
             ve1 == ve2, te1 == te2, n1 == n2);
    return PyUnicode_FromString(buf);
}

static PyMethodDef g9_methods[] = {
    {"identity", g9_identity, 1, "exception-token identity"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g9_module = {"g9_excidentity", NULL, -1, g9_methods};

static PyObject *g9_init(void) { return PyModule_Create(&g9_module); }

PyObject *PyInit_g9_excidentity(void) {
    apx_register_module_init("g9_excidentity", g9_init);
    return g9_init();
}
