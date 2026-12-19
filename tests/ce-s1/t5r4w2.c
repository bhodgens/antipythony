/*
 * t5r4w2.c — T5 chain R4 wave-2 differential extension: the module/
 * import/function/iter/mapping slice of the S1-wrapper band, exercised
 * THROUGH their unprefixed CPython names. Same-source dual-compile; the
 * reference rows were captured first-hand from CPython 3.14.7
 * (/tmp/m2probe.c + /tmp/m2b_probe.c scratch).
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

/* W2 band declarations not yet in the antipythony header. */
#ifdef APX_CPYTHON_BUILD
#else
typedef struct { double real; double imag; } Py_complex;
PyObject *PyModule_New(const char *);
PyObject *PyImport_AddModule(const char *);
PyObject *PyImport_ImportModule(const char *);
const char *PyModule_GetName(PyObject *);
PyObject *PyModule_GetFilenameObject(PyObject *);
void *PyModule_GetState(PyObject *);
int PyModule_AddObjectRef(PyObject *, const char *, PyObject *);
int PyModule_AddType(PyObject *, PyObject *);
PyObject *PyFunction_GetCode(PyObject *);
PyObject *PyFunction_GetClosure(PyObject *);
PyObject *PyFunction_GetDefaults(PyObject *);
PyObject *PyFunction_GetKwDefaults(PyObject *);
PyObject *PyIter_Next(PyObject *);
PyObject *PyObject_SelfIter(PyObject *);
int PyMapping_Check(PyObject *);
PyObject *PyMapping_GetItemString(PyObject *, const char *);
PyObject *PyMapping_Keys(PyObject *);
Py_ssize_t PySet_Size(PyObject *);
PyObject *PyObject_GenericGetAttr(PyObject *, PyObject *);
int PyObject_HasAttr(PyObject *, PyObject *);
int PyObject_HasAttrString(PyObject *, const char *);
int PyObject_AsFileDescriptor(PyObject *);
void PyType_Modified(PyObject *);
#endif

static PyObject *probe(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *lst = PyList_New(1);
    PyList_SetItem(lst, 0, PyLong_FromLong(7));
    PyObject *d = PyDict_New();
    /* M1: mapping check dialects. */
    snprintf(msg, sizeof(msg), "M1 mapcheck list=%d dict=%d str=%d int=%d",
             PyMapping_Check(lst), PyMapping_Check(d),
             PyMapping_Check(PyUnicode_FromString("x")),
             PyMapping_Check(PyLong_FromLong(1)));
    PyObject *r = PyUnicode_FromString(msg);
    Py_DECREF(lst);
    Py_DECREF(d);
    return r;
}

static PyObject *probe2(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *d = PyDict_New();
    PyDict_SetItemString(d, "k", PyLong_FromLong(9));
    PyObject *v = PyMapping_GetItemString(d, "k");
    PyObject *miss = PyMapping_GetItemString(d, "zz");
    int miss_null = miss == NULL;
    int miss_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    PyObject *ks = PyMapping_Keys(d);
    PyObject *ksr = ks ? PyObject_Repr(ks) : NULL;
    snprintf(msg, sizeof(msg), "M2 item=%ld missnull=%d misserr=%d keys=%s",
             v ? PyLong_AsLong(v) : -99, miss_null, miss_err,
             ksr ? PyUnicode_AsUTF8(ksr) : "NULL");
    Py_XDECREF(ksr);
    Py_XDECREF(ks);
    Py_DECREF(d);
    return PyUnicode_FromString(msg);
}

static PyObject *probe3(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *m = PyModule_New("t5r4w2_mod");
    const char *nm = PyModule_GetName(m);
    PyObject *fn = PyModule_GetFilenameObject(m);
    int fn_null = fn == NULL;
    int fn_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    int st_null = PyModule_GetState(m) == NULL;
    int has_name = PyObject_HasAttrString(m, "__name__");
    snprintf(msg, sizeof(msg),
             "M3 name=%s filenull=%d fileerr=%d state=%d dundername=%d",
             nm ? nm : "NULL", fn_null, fn_err, st_null, has_name);
    Py_DECREF(m);
    return PyUnicode_FromString(msg);
}

static PyObject *probe4(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *val = PyLong_FromLong(5);
    int rc1 = PyModule_AddObjectRef(PyModule_New("t5r4w2_m2"), "five", val);
    Py_DECREF(val);
    /* The add landed on the fresh module: re-fetch by name via AddModule
       posture is the recorded divergence; read the rc only here. */
    PyObject *m = PyModule_New("t5r4w2_m3");
    int rc2 = PyModule_AddType(m, &PyLong_Type);
    int has_int = PyObject_HasAttrString(m, "int");
    snprintf(msg, sizeof(msg), "M4 addref_rc=%d addtype_rc=%d has_int=%d",
             rc1, rc2, has_int);
    Py_DECREF(m);
    return PyUnicode_FromString(msg);
}

static PyObject *probe5(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* Import through the runtime: a KNOWN module and a missing one. */
    PyObject *known = PyImport_ImportModule("string");
    int ok = known != NULL;
    int known_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    PyObject *missing = PyImport_ImportModule("no_such_mod_zz");
    int miss = missing == NULL;
    int miss_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    PyObject *add = PyImport_AddModule("whatever_zz");
    snprintf(msg, sizeof(msg), "I1 known=%d knownerr=%d miss=%d misserr=%d addmod_nonnull=%d",
             ok, known_err, miss, miss_err, add != NULL);
    Py_XDECREF(known);
    return PyUnicode_FromString(msg);
}

static PyObject *probe6(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* iter family: SelfIter identity + Iter_Next over a list + exhaustion. */
    PyObject *lst = PyList_New(2);
    PyList_SetItem(lst, 0, PyLong_FromLong(7));
    PyList_SetItem(lst, 1, PyLong_FromLong(8));
    PyObject *it = PyObject_GetIter(lst);
    PyObject *self_it = PyObject_SelfIter(lst);
    PyObject *a = PyIter_Next(it);
    PyObject *b = PyIter_Next(it);
    PyObject *c = PyIter_Next(it);
    int exh = c == NULL;
    int exh_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "I1 selfiter_is_list=%d a=%ld b=%ld exh=%d exherr=%d",
             self_it == lst, a ? PyLong_AsLong(a) : -1, b ? PyLong_AsLong(b) : -1,
             exh, exh_err);
    Py_XDECREF(a);
    Py_XDECREF(b);
    Py_DECREF(it);
    Py_DECREF(self_it);
    Py_DECREF(lst);
    return PyUnicode_FromString(msg);
}

static PyObject *probe7(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* set size + errors */
    PyObject *st = PySet_New(NULL);
    PySet_Add(st, PyLong_FromLong(1));
    PySet_Add(st, PyLong_FromLong(2));
    Py_ssize_t n = PySet_Size(st);
    Py_ssize_t bad = PySet_Size(PyDict_New());
    int bad_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "S1 size=%zd bad=%zd baderr=%d", n, bad, bad_err);
    Py_DECREF(st);
    return PyUnicode_FromString(msg);
}

static PyObject *probe8(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* attr family */
    PyObject *d = PyDict_New();
    int has = PyObject_HasAttr(d, PyUnicode_FromString("keys"));
    int hasnt = PyObject_HasAttrString(d, "nope_zz");
    PyObject *g = PyObject_GenericGetAttr(d, PyUnicode_FromString("keys"));
    snprintf(msg, sizeof(msg), "H1 has=%d hasnt=%d generic_nonnull=%d",
             has, hasnt, g != NULL);
    Py_XDECREF(g);
    Py_DECREF(d);
    return PyUnicode_FromString(msg);
}

static PyObject *probe9(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* file descriptor protocol: int passthrough + str error */
    int fd = PyObject_AsFileDescriptor(PyLong_FromLong(3));
    int fd2 = PyObject_AsFileDescriptor(PyUnicode_FromString("x"));
    int fd2_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "A1 fd=%d str_neg1=%d strerr=%d", fd, fd2 == -1,
             fd2_err);
    return PyUnicode_FromString(msg);
}

static PyObject *probe10(PyObject *self, PyObject *args) {
    (void)self;
    char msg[256];
    /* function getters on a DRIVER-built function (CPython's GetCode/
       GetClosure are caller-precondition UB on non-functions). The q
       function is `def q(a=3): pass` from the driver. */
    PyObject *q = NULL;
    if (!PyArg_ParseTuple(args, "O", &q)) {
        return 0;
    }
    int code_ok = PyFunction_GetCode(q) != NULL;
    int closure_null = PyFunction_GetClosure(q) == NULL;
    PyObject *defs = PyFunction_GetDefaults(q);
    char dbuf[64] = "NULL";
    if (defs) {
        PyObject *dr = PyObject_Repr(defs);
        snprintf(dbuf, sizeof(dbuf), "%s", PyUnicode_AsUTF8(dr));
        Py_DECREF(dr);
    }
    int kw_null = PyFunction_GetKwDefaults(q) == NULL;
    PyType_Modified(&PyLong_Type); /* void; must not crash */
    snprintf(msg, sizeof(msg),
             "T1 code=%d closure_null=%d defaults=%s kwdefaults_null=%d modified_ok=1",
             code_ok, closure_null, dbuf, kw_null);
    return PyUnicode_FromString(msg);
}

static PyObject *probe11(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* gh #478 (RED pin): PyMapping_Keys on NON-mapping block faces (the
       str/list layout blocks are PyDict-object heads, not payload slots —
       the pre-fix raw borrow parked the worker forever). CPython routes
       through getattr("keys") and answers AttributeError; both arms must
       see a NULL return + error set, never a hang. */
    PyObject *s = PyUnicode_FromString("abc");
    PyObject *ks = PyMapping_Keys(s);
    int s_null = ks == NULL;
    int s_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    PyObject *l = PyList_New(0);
    PyList_Append(l, PyLong_FromLong(1));
    PyObject *kl = PyMapping_Keys(l);
    int l_null = kl == NULL;
    int l_err = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "M3 keys_str_null=%d keys_str_err=%d keys_list_null=%d keys_list_err=%d",
             s_null, s_err, l_null, l_err);
    Py_XDECREF(kl);
    Py_XDECREF(ks);
    Py_DECREF(l);
    Py_DECREF(s);
    return PyUnicode_FromString(msg);
}

static PyMethodDef t5r4w2_functions[] = {
    {"probe", probe, 1, "M1 mapping check"},
    {"probe2", probe2, 1, "M2 getitem/keys"},
    {"probe3", probe3, 1, "M3 module_new family"},
    {"probe4", probe4, 1, "M4 addref/addtype"},
    {"probe5", probe5, 1, "I1 import family"},
    {"probe6", probe6, 1, "I2 iter family"},
    {"probe7", probe7, 1, "S1 set size"},
    {"probe8", probe8, 1, "H1 attr family"},
    {"probe9", probe9, 1, "A1 file descriptor"},
    {"probe10", probe10, 1, "T1 type modified"},
    {"probe11", probe11, 1, "M3 keys non-mapping"},
    {0, 0, 0, 0},
};

static PyModuleDef t5r4w2_module = {
    "t5r4w2",
    "T5 R4 wave-2 differential extension (S1-wrapper band)",
    -1,
    t5r4w2_functions,
};

static PyObject *t5r4w2_init(void) {
    return PyModule_Create(&t5r4w2_module);
}

PyObject *PyInit_t5r4w2(void) {
    apx_register_module_init("t5r4w2", t5r4w2_init);
    return t5r4w2_init();
}
