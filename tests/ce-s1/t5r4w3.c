/*
 * t5r4w3.c — T5 chain R4 wave-3 differential extension: the number/
 * sequence/slice slice of the S1-wrapper band, exercised THROUGH their
 * unprefixed CPython names. Same-source dual-compile; the reference rows
 * were captured first-hand from CPython 3.14.7 (/tmp/m3probe.c scratch).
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
PyObject *PyNumber_Add(PyObject *, PyObject *);
PyObject *PyNumber_And(PyObject *, PyObject *);
PyObject *PyNumber_Or(PyObject *, PyObject *);
PyObject *PyNumber_Xor(PyObject *, PyObject *);
PyObject *PyNumber_Invert(PyObject *);
PyObject *PyNumber_Float(PyObject *);
PyObject *PyNumber_Long(PyObject *);
int PyNumber_Check(PyObject *);
Py_ssize_t PySequence_Size(PyObject *);
PyObject *PySequence_GetItem(PyObject *, Py_ssize_t);
int PySequence_DelItem(PyObject *, Py_ssize_t);
Py_ssize_t PySequence_Index(PyObject *, PyObject *);
PyObject *PySequence_List(PyObject *);
PyObject *PySequence_Tuple(PyObject *);
PyObject *PySequence_Fast(PyObject *, const char *);
PyObject *PySlice_New(PyObject *, PyObject *, PyObject *);
int PySlice_Unpack(PyObject *, Py_ssize_t *, Py_ssize_t *, Py_ssize_t *);
Py_ssize_t PySlice_AdjustIndices(Py_ssize_t, Py_ssize_t *, Py_ssize_t *,
                                 Py_ssize_t);
PyObject *PyType_GenericNew(PyObject *, PyObject *, PyObject *);
PyObject *PyType_GetDict(PyObject *);
long PyType_GetFlags(PyObject *);
void *PyType_GetSlot(PyObject *, int);
void PyType_Modified(PyObject *);
#define Py_TPFLAGS_SEQUENCE (1L << 24)
#endif

/* Slot ids the GetSlot presence probe exercises. */
#ifndef Py_tp_dealloc
#define Py_tp_dealloc 52
#endif
#ifndef Py_tp_getattro
#define Py_tp_getattro 15
#endif

static PyObject *probe(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *a = PyLong_FromLong(6), *b = PyLong_FromLong(3);
    long add = PyLong_AsLong(PyNumber_Add(a, b));
    long and_ = PyLong_AsLong(PyNumber_And(a, b));
    long or_ = PyLong_AsLong(PyNumber_Or(a, b));
    long xor = PyLong_AsLong(PyNumber_Xor(a, b));
    long inv = PyLong_AsLong(PyNumber_Invert(a));
    double fl = PyFloat_AsDouble(PyNumber_Float(a));
    long lg = PyLong_AsLong(PyNumber_Long(PyFloat_FromDouble(2.9)));
    snprintf(msg, sizeof(msg),
             "N1 add=%ld and=%ld or=%ld xor=%ld inv=%ld fl=%g long=%ld", add,
             and_, or_, xor, inv, fl, lg);
    Py_DECREF(a);
    Py_DECREF(b);
    return PyUnicode_FromString(msg);
}

static PyObject *probe2(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    int ci = PyNumber_Check(PyLong_FromLong(1));
    int cs = PyNumber_Check(PyUnicode_FromString("x"));
    PyObject *bad = PyNumber_Add(PyLong_FromLong(6), PyUnicode_FromString("x"));
    int bad_null = bad == NULL;
    int bad_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "N2 check_int=%d check_str=%d addstr_null=%d err=%d",
             ci, cs, bad_null, bad_err);
    return PyUnicode_FromString(msg);
}

static PyObject *probe3(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *lst = PyList_New(3);
    PyList_SetItem(lst, 0, PyLong_FromLong(10));
    PyList_SetItem(lst, 1, PyLong_FromLong(20));
    PyList_SetItem(lst, 2, PyLong_FromLong(30));
    Py_ssize_t size = PySequence_Size(lst);
    long g1 = PyLong_AsLong(PySequence_GetItem(lst, 1));
    long gm1 = PyLong_AsLong(PySequence_GetItem(lst, -1));
    PyObject *oob = PySequence_GetItem(lst, 9);
    int oob_null = oob == NULL;
    int oob_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "S1 size=%zd g1=%ld gm1=%ld oob=%d err=%d",
             size, g1, gm1, oob_null, oob_err);
    Py_DECREF(lst);
    return PyUnicode_FromString(msg);
}

static PyObject *probe4(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *lst = PyList_New(3);
    PyList_SetItem(lst, 0, PyLong_FromLong(10));
    PyList_SetItem(lst, 1, PyLong_FromLong(20));
    PyList_SetItem(lst, 2, PyLong_FromLong(30));
    Py_ssize_t idx = PySequence_Index(lst, PyLong_FromLong(20));
    Py_ssize_t miss = PySequence_Index(lst, PyLong_FromLong(99));
    int miss_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    PyObject *tup = PySequence_Tuple(lst);
    PyObject *tr = PyObject_Repr(tup);
    PyObject *l2 = PySequence_List(tup);
    PyObject *l2r = PyObject_Repr(l2);
    PyObject *fast = PySequence_Fast(lst, "bad");
    int fast_nonnull = fast != NULL;
    snprintf(msg, sizeof(msg), "S2 idx=%zd miss=%zd misserr=%d tup=%s list=%s fast=%d",
             idx, miss, miss_err, PyUnicode_AsUTF8(tr), PyUnicode_AsUTF8(l2r),
             fast_nonnull);
    Py_XDECREF(tr);
    Py_XDECREF(l2r);
    Py_XDECREF(tup);
    Py_XDECREF(l2);
    Py_DECREF(lst);
    return PyUnicode_FromString(msg);
}

static PyObject *probe5(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *lst = PyList_New(3);
    PyList_SetItem(lst, 0, PyLong_FromLong(10));
    PyList_SetItem(lst, 1, PyLong_FromLong(20));
    PyList_SetItem(lst, 2, PyLong_FromLong(30));
    PySequence_DelItem(lst, 0);
    PyObject *lr = PyObject_Repr(lst);
    int dr = PySequence_DelItem(lst, 9);
    int dr_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "S3 after_del=%s del_oob=%d err=%d",
             PyUnicode_AsUTF8(lr), dr, dr_err);
    Py_XDECREF(lr);
    Py_DECREF(lst);
    return PyUnicode_FromString(msg);
}

static PyObject *probe6(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *sl = PySlice_New(PyLong_FromLong(1), PyLong_FromLong(5),
                               PyLong_FromLong(2));
    Py_ssize_t s, t, st;
    int rc = PySlice_Unpack(sl, &s, &t, &st);
    Py_ssize_t len = PySlice_AdjustIndices(10, &s, &t, st);
    snprintf(msg, sizeof(msg), "P1 unpack rc=%d s=%zd t=%zd st=%zd adj=%zd",
             rc, s, t, st, len);
    Py_DECREF(sl);
    return PyUnicode_FromString(msg);
}

static PyObject *probe7(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *sl2 = PySlice_New(NULL, NULL, PyLong_FromLong(-1));
    Py_ssize_t s, t, st;
    int rc = PySlice_Unpack(sl2, &s, &t, &st);
    Py_ssize_t len = PySlice_AdjustIndices(10, &s, &t, st);
    /* step-0 error */
    PyObject *sl0 = PySlice_New(NULL, NULL, PyLong_FromLong(0));
    int rc0 = PySlice_Unpack(sl0, &s, &t, &st);
    int rc0_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg),
             "P2 neg rc=%d s=%zd t=%zd st=%zd adj=%zd zero_rc=%d err=%d", rc,
             s, t, st, len, rc0, rc0_err);
    Py_DECREF(sl2);
    Py_DECREF(sl0);
    return PyUnicode_FromString(msg);
}

static PyObject *probe8(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    long flags_list = PyType_GetFlags((PyObject *)&PyList_Type);
    int seq_set = (flags_list & Py_TPFLAGS_SEQUENCE) != 0;
    long flags_int = PyType_GetFlags((PyObject *)&PyLong_Type);
    PyObject *td = PyType_GetDict((PyObject *)&PyLong_Type);
    int td_is_dict = td != NULL;
    PyType_Modified((PyObject *)&PyLong_Type);
    snprintf(msg, sizeof(msg),
             "T1 list_seq_flag=%d int_flags_nonzero=%d getdict=%d modified_ok=1",
             seq_set, flags_int != 0, td_is_dict);
    Py_XDECREF(td);
    return PyUnicode_FromString(msg);
}

static PyObject *probe9(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    void *sl_d = PyType_GetSlot((PyObject *)&PyList_Type, Py_tp_dealloc);
    void *sl_g = PyType_GetSlot((PyObject *)&PyList_Type, Py_tp_getattro);
    void *sl_none = PyType_GetSlot((PyObject *)&PyList_Type, Py_tp_repr);
    snprintf(msg, sizeof(msg), "T2 dealloc=%d getattro=%d repr_nonnull=%d",
             sl_d != NULL, sl_g != NULL, sl_none != NULL);
    return PyUnicode_FromString(msg);
}

static PyMethodDef t5r4w3_functions[] = {
    {"probe", probe, 1, "N1 number ops"},
    {"probe2", probe2, 1, "N2 check + error"},
    {"probe3", probe3, 1, "S1 seq getitem"},
    {"probe4", probe4, 1, "S2 index/tuple/list/fast"},
    {"probe5", probe5, 1, "S3 delitem"},
    {"probe6", probe6, 1, "P1 slice unpack/adjust"},
    {"probe7", probe7, 1, "P2 negative slice + zero step"},
    {"probe8", probe8, 1, "T1 type flags/dict"},
    {"probe9", probe9, 1, "T2 getslot"},
    {0, 0, 0, 0},
};

static PyModuleDef t5r4w3_module = {
    "t5r4w3",
    "T5 R4 wave-3 differential extension (S1-wrapper band)",
    -1,
    t5r4w3_functions,
};

static PyObject *t5r4w3_init(void) {
    return PyModule_Create(&t5r4w3_module);
}

PyObject *PyInit_t5r4w3(void) {
    apx_register_module_init("t5r4w3", t5r4w3_init);
    return t5r4w3_init();
}
