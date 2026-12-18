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
    int stable = (APX_NONE_OBJ == Py_None &&
                  APX_TRUE_OBJ == Py_True &&
                  APX_FALSE_OBJ == Py_False);
#endif
    /* INCREF/DECREF on the immortal singleton must not move it (and must
     * not crash). */
    Py_INCREF(Py_None);
    Py_DECREF(Py_None);
#ifdef T5SMALL_CPYTHON
    int macroface = (PyObject *)&_Py_NoneStruct == Py_None;
#else
    int macroface = APX_NONE_OBJ == apx_Py_None();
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
/* P4: the _Py_Dealloc dealloc-order band (DESIGN-PyDealloc.md         */
/* phase-2 gate). A LEASED object with a COUNTING destructor: INCREF/ */
/* DECREF pairs; the destructor must fire EXACTLY at the zero         */
/* crossing — not at the intermediate decref, not on the second       */
/* kill.                                                              */
/*                                                                    */
/* Cross-runtime face: on CPython 3.14.7 the leased object IS a       */
/* destructor-carrying PyCapsule (the CPython type whose registered C */
/* destructor fires synchronously at DECREF-zero — capsule_dealloc);  */
/* on antipythony it is apx_Lease_New's HandleLife-backed handle      */
/* (the phase-1 lease machinery; the t5small_cpython_compat.h maps    */
/* the face). The observable contract both runtimes answer: the count */
/* goes 0 -> 0 -> 1 -> 1, i.e. fire EXACTLY ONCE at the crossing.     */
/* ------------------------------------------------------------------ */

/* The destructor log (module static; read back in-probe). */
static int dealloc_dtor_fires = 0;
static int dealloc_alive_marker = 0; /* the dtor signals the teardown ran */

static void dealloc_counting_dtor(PyObject *o) {
    (void)o;
    dealloc_dtor_fires++;
    dealloc_alive_marker = 0; /* dead: the teardown ran */
}

const char *probe_dealloc(void) {
    static char out[2048];
    size_t off = 0;
#ifdef T5SMALL_CPYTHON
    /* CPython arm: a dtor-carrying capsule = the leased object. */
    PyObject *lo = PyCapsule_New((void *)&dealloc_alive_marker, "leased",
                                 (void *)&dealloc_counting_dtor);
#else
    /* antipythony arm: the HandleLife lease mint (dtor = the same
       counting ABI: void (*)(PyObject *) over the handle). */
    PyObject *lo = apx_Lease_New((void *)&dealloc_counting_dtor);
#endif
    dealloc_dtor_fires = 0;
    dealloc_alive_marker = 1; /* live */
    off += (size_t)snprintf(out + off, sizeof(out) - off, "dealloc mint_nonnull=%d\n",
                            lo != NULL);

    /* INCREF extends the lease (proof-of-life): the intermediate DECREF
       must NOT fire (refcount 2 -> 1, still alive). */
    Py_INCREF(lo);
    Py_DECREF(lo);
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            "dealloc after_pair fires=%d\n", dealloc_dtor_fires);

    /* The zero crossing: the mint baseline (1) dropped -> the destructor
       fires EXACTLY here, once. */
    Py_DECREF(lo);
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            "dealloc at_zero fires=%d alive=%d\n",
                            dealloc_dtor_fires, dealloc_alive_marker);

    /* POST-DEALLOC DECREF: recorded as the cross-runtime UB dialect and
       deliberately NOT probed (the t5thread fatal-dialect precedent) —
       on CPython a DECREF of an already-dead capsule decrements below 0
       and re-enters _Py_Dealloc: UB (SEGV measured first-hand on
       3.14.7); on antipythony the C-21 fired bit makes the same call the
       defined no-op. The use-after-dealloc-raises-SystemError posture is
       pinned by the ce_pydealloc_units gates instead. */

    /* A SECOND leased object killed via the EXPORTED face directly
       (_Py_Dealloc is CPython's Py_DECREF body): fire-at-call, once. */
    dealloc_dtor_fires = 0;
    dealloc_alive_marker = 1;
#ifdef T5SMALL_CPYTHON
    PyObject *lo2 = PyCapsule_New((void *)&dealloc_alive_marker, "leased2",
                                  (void *)&dealloc_counting_dtor);
#else
    PyObject *lo2 = apx_Lease_New((void *)&dealloc_counting_dtor);
#endif
    Py_INCREF(lo2); /* a live lease: the direct kill IS the dealloc call */
    _Py_Dealloc(lo2);
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            "dealloc direct_call fires=%d\n", dealloc_dtor_fires);
    /* Double kill: the fired-bit no-op (fires stays 1). CPython arm
       records the measured dialect WITHOUT executing it — the second
       _Py_Dealloc on an already-dead capsule is UB there (SEGV measured
       10/10 on 3.14.7, bisected against the single-kill row which is
       clean; the t5thread fatal-dialect precedent: survival dialect
       only). Our arm executes it: the C-21 fired bit makes the call the
       defined no-op (this exact shape is unit-gated in
       ce_pydealloc_units::export_face_tombstone_exactly_once). */
#ifndef T5SMALL_CPYTHON
    _Py_Dealloc(lo2);
#endif
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            "dealloc double_kill fires=%d\n", dealloc_dtor_fires);
    /* A PLAIN (non-leased) object through the exported face: inert (the
       never-free regression guard — an int stays fully alive). */
    PyObject *plain = PyLong_FromLong(7);
    long prc_before = Py_Refcnt(plain);
    _Py_Dealloc(plain);
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            "dealloc plain_inert rc_unchanged=%d\n",
                            Py_Refcnt(plain) == prc_before);
    Py_DECREF(plain);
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

static PyObject *p_dealloc(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyUnicode_FromString(probe_dealloc());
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
    {"probe_dealloc", p_dealloc, 1, "_Py_Dealloc dealloc-order band"},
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
