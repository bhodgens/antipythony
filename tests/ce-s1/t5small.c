/*
 * t5small.c — the T5 small-items differential probe: the
 * S1-unicode-private-classify classifiers (byte-exact vs CPython 3.14.7)
 * + the data-cell tokens (PyMemoryView_Type / the private singletons /
 * weakref types) + the sound object-core subset (New/GC_New/GetDictPtr/
 * Type_Lookup).
 *
 * Under CPython 3.14 the _PyUnicode_Is* / _Py*Struct / _PyWeakref_*Type
 * symbols resolve from libpython (3.14 ships them in the dylib); under
 * antipythony they resolve from the exporting binary. The DRIVER prints
 * identical shapes on both runtimes; reference stdout is captured from
 * /opt/homebrew/bin/python3.14.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#ifndef T5SMALL_CPYTHON
#include "apx_python.h"
#endif
#include "t5small_cpython_compat.h"

#include <stdio.h>
#include <string.h>

/* CPython data symbols ARE the objects (PyObject globals); antipythony
   cells are PyObject* pointers. ADDR_OK works on both: the address of an
   object global vs the pointer value of a cell — non-null either way. */
#ifdef T5SMALL_CPYTHON
#define CELL_OK(sym) (1)  /* linked => present (linker proves it) */
#else
#define CELL_OK(sym) ((sym) != NULL)
#endif

/* ------------------------------------------------------------------ */
/* P1: the four unicode classifiers over a CPython-exact case set      */
/* (incl. the known Rust-std divergence chars: U+216B roman numeral,   */
/* U+4E00 CJK ideograph, U+00B2 superscript two, U+00BD vulgar half,   */
/* U+0663 arabic-indic three, U+2463 circled four).                    */
/* ------------------------------------------------------------------ */

static const unsigned int CASES[] = {
    'a',      'Z',      '1',      '0',      0x0663, /* ٣ */
    0x00B2,  /* ² superscript two: digit, not decimal */
    0x00BD,  /* ½ numeric, not digit */
    0x216B,  /* Ⅻ roman twelve: numeric (NOT alpha — the Rust divergence) */
    0x2463,  /* ④ circled four: digit, not decimal */
    0x4E00,  /* 一 CJK ideograph: alpha + numeric (the Rust divergence) */
    0x03BB,  /* λ alpha only */
    0x00B7,  /* · none */
    0x00B0,  /* ° none */
    0x0660,  /* ٠ arabic-indic zero: decimal */
    0x1F600, /* 😀 none */
    '_',      0x0000,   0x10FFFF,
};
static const int NCASES = (int)(sizeof(CASES) / sizeof(CASES[0]));

static const char *b(int v) { return v ? "1" : "0"; }

const char *probe_classify(void) {
    static char out[4096];
    size_t off = 0;
    for (int i = 0; i < NCASES; i++) {
        unsigned int c = CASES[i];
        off += (size_t)snprintf(
            out + off, sizeof(out) - off, "U+%04X a%s d%s D%s n%s\n", c,
            b(_PyUnicode_IsAlpha(c)), b(_PyUnicode_IsDigit(c)),
            b(_PyUnicode_IsDecimalDigit(c)), b(_PyUnicode_IsNumeric(c)));
    }
    return out;
}

/* ------------------------------------------------------------------ */
/* P2: the data-cell tokens (identity + immortality)                   */
/* ------------------------------------------------------------------ */

const char *probe_tokens(void) {
    static char out[2048];
    /* The cells must be NON-NULL. (Identity-stability across reads is
     * the exporter's resolve_all contract; self-comparisons here would
     * be tautological, so the meaningful probe is nullness + the
     * macro-face identity below.) */
    int ok = CELL_OK(PyMemoryView_Type) && CELL_OK(_Py_NoneStruct) &&
             CELL_OK(_Py_TrueStruct) && CELL_OK(_Py_FalseStruct) &&
             CELL_OK(_Py_NotImplementedStruct) && CELL_OK(_Py_EllipsisObject) &&
             CELL_OK(_PyWeakref_RefType) && CELL_OK(_PyWeakref_ProxyType) &&
             CELL_OK(_PyWeakref_CallableProxyType);
#ifdef T5SMALL_CPYTHON
    int stable = ((PyObject *)&_Py_NoneStruct == Py_None &&
                  (PyObject *)&_Py_TrueStruct == Py_True &&
                  (PyObject *)&_Py_FalseStruct == Py_False);
#else
    int stable = (_Py_NoneStruct == Py_None && _Py_TrueStruct == Py_True &&
                  _Py_FalseStruct == Py_False);
#endif
    /* INCREF/DECREF on the immortal singleton must not move it (and must
     * not crash). */
    Py_INCREF(Py_None);
    Py_DECREF(Py_None);
#ifdef T5SMALL_CPYTHON
    int macroface = (PyObject *)&_Py_NoneStruct == Py_None;
#else
    int macroface = (_Py_NoneStruct == apx_Py_None());
#endif
    snprintf(out, sizeof(out), "tokens nonnull=%d stable=%d none-is-macro=%d",
             ok, stable, macroface);
    return out;
}

/* ------------------------------------------------------------------ */
/* P3: the sound object-core subset                                    */
/* ------------------------------------------------------------------ */

const char *probe_objcore(void) {
    static char out[2048];
#ifdef T5SMALL_CPYTHON
    /* CPython derefs the type arg — pass the real base object type. */
    PyObject *o1 = _PyObject_New(&PyBaseObject_Type);
    PyObject *o2 = _PyObject_GC_New(&PyBaseObject_Type);
    Py_XDECREF(o2); /* GC_New result is GC-tracked; drop it like C code would */
#else
    /* antipythony: NULL tolerated (the mint records no type pin). */
    PyObject *o1 = _PyObject_New(NULL);
    PyObject *o2 = _PyObject_GC_New(NULL);
#endif
    /* _PyObject_GetDictPtr: NULL for dict-less objects (contract). */
    PyObject **dp1 = _PyObject_GetDictPtr(o1);
#ifdef T5SMALL_CPYTHON
    /* CPython takes the TYPE (a real PyTypeObject*): Py_TYPE(o1). */
    PyObject *lk = _PyType_Lookup((PyTypeObject *)Py_TYPE(o1),
                                  PyUnicode_FromString("nope"));
    PyObject *lk2 = _PyType_Lookup((PyTypeObject *)Py_TYPE(o1),
                                   PyUnicode_FromString("__init__"));
#else
    /* antipythony takes the handle (class-or-instance resolved at the
       runtime layer — the documented S1 posture). */
    PyObject *lk = _PyType_Lookup(o1, PyUnicode_FromString("nope"));
    PyObject *lk2 = _PyType_Lookup(o1, PyUnicode_FromString("__init__"));
#endif
    snprintf(out, sizeof(out),
             "objcore new=%d gcnew=%d getdict-null=%d lookup-null=%d "
             "lookup-init-nonnull=%d",
             o1 != NULL, o2 != NULL, dp1 == NULL, lk == NULL,
             lk2 != NULL);
    return out;
}

/* ------------------------------------------------------------------ */
/* Module surface                                                      */
/* ------------------------------------------------------------------ */

static PyObject *p_classify(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyUnicode_FromString(probe_classify());
}

static PyObject *p_tokens(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyUnicode_FromString(probe_tokens());
}

static PyObject *p_objcore(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyUnicode_FromString(probe_objcore());
}

/* p_typelookup(cls) — the REAL _PyType_Lookup face over a live class:
   missing name -> NULL, present name -> the class-dict member (a
   method/attr object, borrowed-posture handle). Byte-exact probe:
   prints found/missing for a caller-supplied class. */
static PyObject *p_typelookup(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *cls = NULL;
    if (!PyArg_ParseTuple(args, "O", &cls)) return NULL;
    PyObject *missing = _PyType_Lookup(cls, PyUnicode_FromString("apx_no_such_member"));
    PyObject *present = _PyType_Lookup(cls, PyUnicode_FromString("the_member"));
    return PyUnicode_FromString(present != NULL ? "found" : "missing");
}

static PyMethodDef t5small_methods[] = {
    {"probe_classify", p_classify, 1, "classifiers"},
    {"probe_tokens", p_tokens, 1, "tokens"},
    {"probe_objcore", p_objcore, 1, "object core"},
    {"typelookup", p_typelookup, 1, "_PyType_Lookup over a live class"},
    {NULL, NULL, 0, NULL}};

#ifdef T5SMALL_CPYTHON
static struct PyModuleDef t5small_module = {
    PyModuleDef_HEAD_INIT,
    "t5small",
    "T5 small-items band probe",
    -1,
    t5small_methods,
    NULL, NULL, NULL, NULL,
};
#else
static PyModuleDef t5small_module = {
    "t5small",
    "T5 small-items band probe",
    -1,
    t5small_methods,
};
#endif

static PyObject *t5small_init(void) {
    return PyModule_Create(&t5small_module);
}

PyObject *PyInit_t5small(void) {
#ifndef T5SMALL_CPYTHON
    apx_register_module_init("t5small", t5small_init);
#endif
    return t5small_init();
}
