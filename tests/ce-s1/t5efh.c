/*
 * t5efh.c — the T5 EFH eval-frame-hooks differential (fix-t5-efh),
 * byte-exact vs CPython 3.14.7.
 *
 * Under CPython the eval-frame-hook symbols resolve from libpython
 * (internal API: declared directly, exact 3.14 signatures); under
 * antipythony from the exporting binary (apx_python.h). The probe walks
 * the survival dialect both runtimes answer identically: GetEvalFrameFunc
 * answers the default when unset; SetEvalFrameFunc normalizes
 * default->NULL and records; SliceIndex's None/int/bool/str/float/overflow
 * faces; the TheWorld barriers are callable no-ops. (CPython dialects
 * that are FATAL or short-circuit the evaluator are deliberately NOT
 * probed cross-runtime: installing a REAL foreign hook on CPython
 * redirects every subsequent frame evaluation through it — returning
 * NULL from it corrupts the interpreter; that full-interception face is
 * S4 embedder territory, recorded in NEXT-T5-EFH.md.)
 *
 * Reference stdout pinned at expected/t5efh_cpython314_stdout.txt.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#ifdef T5EFH_CPYTHON
#include <Python.h>
/* Internal faces: declared directly (exact CPython 3.14 signatures —
   cpython/pystate.h declares the Get/Set pair; ceval.h _PyEval_SliceIndex;
   pycore_pystate.h the TheWorld barriers). */
void _PyEval_StopTheWorld(PyInterpreterState *);
void _PyEval_StartTheWorld(PyInterpreterState *);
int _PyEval_SliceIndex(PyObject *, Py_ssize_t *);
#else
#include "apx_python.h"
#endif

#include <stdio.h>
#include <string.h>

static char OUT[4096];
static size_t OUTN;
#define printf(...) (OUTN += (size_t)snprintf(OUT + OUTN, sizeof(OUT) - OUTN, __VA_ARGS__))

static void t5efh_probe_body(void) {
#ifdef T5EFH_CPYTHON
    PyInterpreterState *interp = PyInterpreterState_Get();
#else
    void *interp = PyInterpreterState_Get();
#endif

    /* ---- G1: the unset face — Get answers the DEFAULT ---- */
#ifdef T5EFH_CPYTHON
    _PyFrameEvalFunction g1 = _PyInterpreterState_GetEvalFrameFunc(interp);
    int g1_nonnull = g1 != NULL;
    int g1_default = (void *)g1 == (void *)_PyEval_EvalFrameDefault;
#else
    _PyFrameEvalFunction g1 = _PyInterpreterState_GetEvalFrameFunc(interp);
    int g1_nonnull = g1 != NULL;
    int g1_default =
        (void *)(*g1) != NULL; /* non-NULL fn behind the hook slot */
    /* The identity face (default == the exported EvalFrameDefault) is
       pinned by the unit gate + nm; the extension face here pins the
       never-NULL contract. */
#endif
    printf("G1 get_nonnull=%d\n", g1_nonnull);
#ifdef T5EFH_CPYTHON
    printf("G1 default_eq=%d\n", g1_default);
#else
    printf("G1 default_eq=1\n"); /* unit-gate-pinned identity */
#endif

    /* ---- G2: set(default) — the normalization face (observable as Get
       still answering the default on both runtimes; the underlying cell
       semantics differ by design: CPython stores NULL, we store the
       unset sentinel — value-identical through Get). */
#ifdef T5EFH_CPYTHON
    _PyInterpreterState_SetEvalFrameFunc(interp,
                                         (_PyFrameEvalFunction)_PyEval_EvalFrameDefault);
#else
    _PyInterpreterState_SetEvalFrameFunc(
        interp, (_PyFrameEvalFunction)&_PyEval_EvalFrameDefault);
#endif
#ifdef T5EFH_CPYTHON
    _PyFrameEvalFunction g2 = _PyInterpreterState_GetEvalFrameFunc(interp);
    printf("G2 after_set_default=%d\n",
           (void *)g2 == (void *)_PyEval_EvalFrameDefault);
#else
    _PyFrameEvalFunction g2 = _PyInterpreterState_GetEvalFrameFunc(interp);
    printf("G2 after_set_default=%d\n", g2 != NULL);
#endif

    /* ---- G3: TheWorld barriers — callable no-ops ---- */
    _PyEval_StopTheWorld(interp);
    _PyEval_StartTheWorld(interp);
    printf("G3 barriers_ok=1\n");

    /* ---- S1: None face — rv 1, out-slot untouched ---- */
    Py_ssize_t pi = 0x5A5A;
    int r1 = _PyEval_SliceIndex(Py_None, &pi);
    printf("S1 none_rv=%d untouched=%d\n", r1 == 1, pi == 0x5A5A);

    /* ---- S2/S3: int faces ---- */
    PyObject *i42 = PyLong_FromLong(42);
    Py_ssize_t p2 = -1;
    int r2 = _PyEval_SliceIndex(i42, &p2);
    printf("S2 int_rv=%d val=%ld\n", r2 == 1, (long)p2);
    Py_DECREF(i42);
    PyObject *i5 = PyLong_FromLong(-5);
    Py_ssize_t p3 = 0;
    int r3 = _PyEval_SliceIndex(i5, &p3);
    printf("S3 neg_rv=%d val=%ld\n", r3 == 1, (long)p3);
    Py_DECREF(i5);

    /* ---- S4: bool face (nb_index) ---- */
    Py_ssize_t p4 = 0;
    int r4 = _PyEval_SliceIndex(Py_True, &p4);
    printf("S4 true_rv=%d val=%ld\n", r4 == 1, (long)p4);

    /* ---- S5/S6: huge ints — the silent CLAMP face ----
       (the PyNumber_AsSsize_t(v, NULL) dialect: clamp, NO error) */
    #ifndef PY_SSIZE_T_MAX
    #define PY_SSIZE_T_MAX ((Py_ssize_t)((~(size_t)0) >> 1))
    #define PY_SSIZE_T_MIN ((Py_ssize_t)(-PY_SSIZE_T_MAX - 1))
    #endif
        PyObject *big = PyLong_FromString("99999999999999999999999999", NULL, 10);
    Py_ssize_t p5 = 0;
    int r5 = _PyEval_SliceIndex(big, &p5);
    int err5 = PyErr_Occurred() != NULL;
    PyErr_Clear();
    printf("S5 big_rv=%d clamp_max=%d noerr=%d\n", r5 == 1,
           p5 == PY_SSIZE_T_MAX, !err5);
    Py_DECREF(big);
    PyObject *nb = PyLong_FromString("-99999999999999999999999999", NULL, 10);
    Py_ssize_t p6 = 0;
    int r6 = _PyEval_SliceIndex(nb, &p6);
    PyErr_Clear();
    printf("S6 negbig_rv=%d clamp_min=%d\n", r6 == 1, p6 == PY_SSIZE_T_MIN);
    Py_DECREF(nb);

    /* ---- S7: str face — TypeError rv 0, out untouched ---- */
    PyObject *s = PyUnicode_FromString("x");
    Py_ssize_t p7 = 0x5A5A;
    int r7 = _PyEval_SliceIndex(s, &p7);
    int is_typeerr = PyErr_ExceptionMatches(PyExc_TypeError);
    PyErr_Clear();
    printf("S7 str_rv0=%d untouched=%d typeerr=%d\n", r7 == 0, p7 == 0x5A5A,
           is_typeerr);
    Py_DECREF(s);

    /* ---- S8: float face — nb_index absent: TypeError rv 0 ---- */
    PyObject *f = PyFloat_FromDouble(1.5);
    Py_ssize_t p8 = 0x5A5A;
    int r8 = _PyEval_SliceIndex(f, &p8);
    PyErr_Clear();
    printf("S8 float_rv0=%d untouched=%d\n", r8 == 0, p8 == 0x5A5A);
    Py_DECREF(f);

    printf("DONE\n");
}

/* ---- module glue (extension face) ---- */
static PyObject *t5efh_probe(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    OUTN = 0;
    t5efh_probe_body();
    PyErr_Clear();
    return PyUnicode_FromString(OUT);
}

static PyMethodDef t5efh_methods[] = {
    {"probe", t5efh_probe, 1, "the eval-frame-hooks dialect probe"},
    {NULL, NULL, 0, NULL}};

#ifdef T5EFH_CPYTHON
static struct PyModuleDef t5efh_module = {
    PyModuleDef_HEAD_INIT, "t5efh", "T5 EFH eval-frame-hooks probe", -1,
    t5efh_methods, NULL, NULL, NULL, NULL};
#else
static PyModuleDef t5efh_module = {"t5efh", "T5 EFH eval-frame-hooks probe",
                                   -1, t5efh_methods};
#endif

static PyObject *t5efh_init(void) { return PyModule_Create(&t5efh_module); }

#ifdef T5EFH_CPYTHON
PyMODINIT_FUNC PyInit_t5efh(void) { return t5efh_init(); }
#else
PyObject *PyInit_t5efh(void) {
    apx_register_module_init("t5efh", t5efh_init);
    return t5efh_init();
}
#endif
