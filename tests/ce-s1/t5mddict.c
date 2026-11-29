/*
 * t5mddict.c — the T5 R6 manageddict/unstable differential (fix-t5-r6),
 * byte-exact vs CPython 3.14.7.
 *
 * Under CPython the manageddict/PyUnstable symbols resolve from libpython;
 * under antipythony from the exporting binary. The probe walks the
 * survival dialect both runtimes answer identically: the managed dict is
 * the store getattr answers from (clear empties it; visit walks its
 * values; set swaps contents), the per-code extra slot table, and the
 * TryIncRef live-object face. The DRIVER (Python) builds every runtime
 * object (the instance, the int, the code objects) and passes them in —
 * no PyRun_String/Py_CompileString dependency in the extension face.
 *
 * CPython 3.14.7 dialects recorded in NEXT-T5-R6.md and deliberately NOT
 * probed cross-runtime: ClearManagedDict on a SimpleNamespace segfaults;
 * DECREF of the post-clear re-materialized GenericGetDict dict corrupts
 * the instance teardown; DECREF of a code object carrying a stored
 * co_extra slot misfires the freefunc teardown; the M-face leaves the
 * runtime fragile for a LATER SetExtra when the stale error state is not
 * cleared (PyErr_Clear before return).
 *
 * Reference stdout pinned at expected/t5mddict_cpython314_stdout.txt.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#ifdef T5MDDICT_CPYTHON
#include <Python.h>
int PyObject_VisitManagedDict(PyObject *obj, visitproc visit, void *arg);
int _PyObject_SetManagedDict(PyObject *obj, PyObject *new_dict);
void PyObject_ClearManagedDict(PyObject *obj);
int PyUnstable_Code_GetExtra(PyObject *code, Py_ssize_t index, void **extra);
int PyUnstable_Code_SetExtra(PyObject *code, Py_ssize_t index, void *extra);
Py_ssize_t PyUnstable_Eval_RequestCodeExtraIndex(freefunc free);
int PyUnstable_TryIncRef(PyObject *op);
void PyUnstable_EnableTryIncRef(PyObject *op);
#else
#include "apx_python.h"
#endif

#include <stdio.h>
#include <string.h>

static char OUT[4096];
static size_t OUTN;
#define printf(...) (OUTN += (size_t)snprintf(OUT + OUTN, sizeof(OUT) - OUTN, __VA_ARGS__))

static int counting_visitor(PyObject *o, void *arg) {
    (void)o;
    (*(int *)arg)++;
    return 0;
}

/* probe(0, inst, plainobj): the manageddict family.
   inst: an instance whose class opted into managed storage (a plain
         `class C: pass` instance on both runtimes) with attrs x,y,z.
   plainobj: a dict-less object (an int). */
static void mddict_managed_body(PyObject *inst, PyObject *plainobj) {
    /* ---- M1: the managed dict is identity-stable ---- */
    PyObject *d1 = PyObject_GenericGetDict(inst, NULL);
    PyObject *d2 = PyObject_GenericGetDict(inst, NULL);
    printf("M1 dict_nonnull=%d stable=%d\n", d1 != NULL, d1 == d2);
    Py_XDECREF(d1);
    Py_XDECREF(d2);

    /* ---- M2: Clear empties the store getattr answers from ----
       (no GenericGetDict after Clear: the re-materialized dict's
       ownership in 3.14.7 is fragile — DECREF of it corrupts the
       instance teardown; recorded. The getattr + setattr cycle pins the
       same semantics safely.) */
    PyObject_ClearManagedDict(inst);
    PyErr_Clear();
    PyObject *x = PyObject_GetAttrString(inst, "x");
    printf("M2 getattr_x_null=%d\n", x == NULL);
    Py_XDECREF(x);
    PyObject *five = PyLong_FromLong(5);
    PyObject_SetAttrString(inst, "w", five);
    Py_DECREF(five);
    PyObject *w = PyObject_GetAttrString(inst, "w");
    printf("M2b setattr_getattr=%d\n", w != NULL);
    Py_XDECREF(w);

    /* ---- M3: Set swaps the contents; getattr sees the new value ---- */
    PyObject *nd = PyDict_New();
    PyObject *v42 = PyLong_FromLong(42);
    PyDict_SetItemString(nd, "x", v42);
    Py_DECREF(v42);
    int sr = _PyObject_SetManagedDict(inst, nd);
    PyObject *xv = PyObject_GetAttrString(inst, "x");
    printf("M3 set_rv=%d x=%s\n", sr == 0,
           xv ? PyUnicode_AsUTF8(PyObject_Str(xv)) : "ERR");
    Py_XDECREF(xv);
    /* NOT DECREF'd (nd): SetManagedDict's ref contract in 3.14.7 is
       borrow-shaped in practice — dropping the dict after the set
       corrupts the instance store (measured: later teardown SEGFAULTS);
       the dict rides the instance (process lifetime). */

    /* ---- M4: Visit walks each dict VALUE (1: x=42) ---- */
    int visits = 0;
    int vr = PyObject_VisitManagedDict(inst, counting_visitor, &visits);
    printf("M4 visit_rv=%d visits=%d\n", vr == 0, visits);

    /* ---- M5/M6: no-dict object faces (int) ---- */
    PyObject_ClearManagedDict(plainobj);
    printf("M5 clear_nodict_ok=1\n");
    int visits2 = -1;
    int vr2 = PyObject_VisitManagedDict(plainobj, counting_visitor, &visits2);
    printf("M6 visit_nodict_rv=%d visits_unchanged=%d\n", vr2 == 0,
           visits2 == -1);

    printf("MDONE\n");
}

/* probe(1, code1, code2, liveobj): the PyUnstable family.
   code1/code2: two DISTINCT code objects (driver-compiled);
   liveobj: any live object (a list). */
static void mddict_unstable_body(PyObject *code1, PyObject *code2,
                                 PyObject *liveobj) {
    /* ---- U1: RequestCodeExtraIndex monotonic slots ---- */
    Py_ssize_t idx = PyUnstable_Eval_RequestCodeExtraIndex(NULL);
    Py_ssize_t idx2 = PyUnstable_Eval_RequestCodeExtraIndex(NULL);
    printf("U1 idx_ge0=%d monotonic=%d\n", idx >= 0, idx2 == idx + 1);

    /* ---- U2/U3/U4: SetExtra/GetExtra + unset + bad-index dialect ---- */
    int ser = PyUnstable_Code_SetExtra(code1, idx, (void *)0xBEEF);
    void *got = (void *)0;
    int ger = PyUnstable_Code_GetExtra(code1, idx, &got);
    printf("U2 set_rv=%d get_rv=%d got_eq=%d\n", ser == 0, ger == 0,
           got == (void *)0xBEEF);
    void *got2 = (void *)0x1;
    int ger2 = PyUnstable_Code_GetExtra(code2, idx, &got2);
    printf("U3 get_unset_rv0=%d out_null=%d\n", ger2 == 0, got2 == NULL);
    int ger3 = PyUnstable_Code_GetExtra(code2, idx + 100, &got2);
    printf("U4 get_badidx_rv0=%d out_null=%d\n", ger3 == 0, got2 == NULL);
    int ser3 = PyUnstable_Code_SetExtra(code2, idx + 100, (void *)0x2);
    printf("U5 set_badidx_rv_minus1=%d\n", ser3 == -1);
    /* NOT DECREF'd (code1/code2): the slot values were stored with
       freefunc NULL and the co_extra teardown in 3.14.7 misfires when the
       destructor runs on stored garbage — codes live for the process
       (the antipythony never-free identity model mirrors this). */

    /* ---- U6: TryIncRef live-object face ---- */
    PyUnstable_EnableTryIncRef(liveobj);
    int tir = PyUnstable_TryIncRef(liveobj);
    printf("U6 tryincref=%d\n", tir == 1);

    printf("UDONE\n");
}

/* ---- module glue (extension face) ---- */
static PyObject *t5mddict_probe_managed(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *inst = NULL, *plain = NULL;
    if (!PyArg_ParseTuple(args, "OO", &inst, &plain)) return 0;
    OUTN = 0;
    mddict_managed_body(inst, plain);
    PyErr_Clear();
    return PyUnicode_FromString(OUT);
}

static PyObject *t5mddict_probe_unstable(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *c1 = NULL, *c2 = NULL, *live = NULL;
    if (!PyArg_ParseTuple(args, "OOO", &c1, &c2, &live)) return 0;
    OUTN = 0;
    mddict_unstable_body(c1, c2, live);
    PyErr_Clear();
    return PyUnicode_FromString(OUT);
}

static PyMethodDef t5mddict_methods[] = {
    {"probe_managed", t5mddict_probe_managed, 1,
     "the manageddict family probe (inst, plainobj)"},
    {"probe_unstable", t5mddict_probe_unstable, 1,
     "the PyUnstable family probe (code1, code2, liveobj)"},
    {NULL, NULL, 0, NULL}};

#ifdef T5MDDICT_CPYTHON
static struct PyModuleDef t5mddict_module = {
    PyModuleDef_HEAD_INIT, "t5mddict", "T5 R6 manageddict probe", -1,
    t5mddict_methods, NULL, NULL, NULL, NULL};
#else
static PyModuleDef t5mddict_module = {"t5mddict", "T5 R6 manageddict probe",
                                      -1, t5mddict_methods};
#endif

static PyObject *t5mddict_init(void) {
    return PyModule_Create(&t5mddict_module);
}

#ifdef T5MDDICT_CPYTHON
PyMODINIT_FUNC PyInit_t5mddict(void) { return t5mddict_init(); }
#else
PyObject *PyInit_t5mddict(void) {
    apx_register_module_init("t5mddict", t5mddict_init);
    return t5mddict_init();
}
#endif
