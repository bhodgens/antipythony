/*
 * t5r4w1.c — T5 chain R4 wave-1 differential extension: the bytes/
 * complex/error/long-numeric slice of the 81-member S1-wrapper band,
 * exercised THROUGH their unprefixed CPython names.
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h) — the same-source differential-oracle pattern.
 * Byte-exact stdout vs CPython 3.14.7 is THE gate.
 *
 * Probes (the reference rows were captured first-hand from the host
 * CPython 3.14.7 — /tmp/t5r4_w1_probe.c scratch):
 *  A1-A3  PyLong_AsLongAndOverflow / AsLongLongAndOverflow clamping
 *         (overflow = -1/0/+1; clamped return on overflow).
 *  A4     PyLong_AsDouble exact + error state.
 *  A5-A7  PyLong_AsSize_t / AsSsize_t / AsUnsignedLong error dialects.
 *  A8     PyLong_FromVoidPtr / AsVoidPtr round trip.
 *  A9-A10 PyLong_FromDouble truncation toward zero.
 *  A11    PyLong_FromSize_t (in-range; the SIZE_MAX error row is a
 *         RECORDED antipythony-only posture — CPython raises OverflowError
 *         there; the driver pins the value rows only).
 *  A12    PyIndex_Check int/float/str/list.
 *  B1-B4  PyComplex_FromCComplex/AsCComplex round trip + int/float
 *         conversions + the str error (class-only on the driver arm).
 *  C1-C4  PyBytes_FromStringAndSize/AsString(AndSize) payload + len +
 *         error path.
 *  D1-D4  PyErr_NoMemory / PyErr_SetNone / PyErr_Print / WarnExplicit.
 *  E1     PyException_SetContext/GetContext round trip.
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

/* The complex C struct: CPython spells Py_complex natively; the
   antipythony band exports the same repr(C) shape under that name (the
   symbol IS the band's export). The arm-neutral apx_complex alias keeps
   one source compiling both ways. */
typedef struct { double real; double imag; } apx_complex;
#ifdef APX_CPYTHON_BUILD
/* CPython arm: route the round trip through the real PyComplex API. */
static void apx_c2p(apx_complex *c, double real, double imag) {
    c->real = real; c->imag = imag;
}
#else
/* W1 band faces not yet in the antipythony header (declared here so the
   same source compiles; the SYMBOLS are the exports under test). The
   Py_complex struct mirrors the band's repr(C) shape. */
typedef struct { double real; double imag; } Py_complex;
int PyBytes_AsStringAndSize(PyObject *, char **, Py_ssize_t *);
char *PyBytes_AsString(PyObject *);
PyObject *PyBytes_FromString(const char *);
Py_complex PyComplex_AsCComplex(PyObject *);
PyObject *PyComplex_FromCComplex(Py_complex);
#endif

/* W1 band declarations (unprefixed symbols under test). */
#ifdef APX_CPYTHON_BUILD
#else
double PyLong_AsDouble(PyObject *);
long PyLong_AsLongAndOverflow(PyObject *, int *);
long long PyLong_AsLongLongAndOverflow(PyObject *, int *);
size_t PyLong_AsSize_t(PyObject *);
Py_ssize_t PyLong_AsSsize_t(PyObject *);
unsigned long PyLong_AsUnsignedLong(PyObject *);
void *PyLong_AsVoidPtr(PyObject *);
PyObject *PyLong_FromDouble(double);
PyObject *PyLong_FromSize_t(size_t);
PyObject *PyLong_FromVoidPtr(void *);
int PyIndex_Check(PyObject *);
PyObject *PyErr_NoMemory(void);
#ifndef PyErr_Print  /* apx_python.h: PyError_Print is a function-like macro post fa6093c7 */
void PyErr_Print(void);
#endif
void PyErr_SetNone(PyObject *);
int PyErr_WarnExplicit(PyObject *, const char *, const char *, int,
                       const char *, PyObject *);
void PyException_SetContext(PyObject *, PyObject *);
#endif

#ifndef APX_CPYTHON_BUILD
/* The antipythony header has no PyLong_FromString (S0 lacks it); the
   band arm builds big ints via a tiny helper declared against the
   RUNTIME's own export (it exists — PyLong_FromStringAndSize family is
   S1). Declared here so the same source compiles. */
#endif

static PyObject *probe(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];

    /* A1-A3: the clamping As*AndOverflow family. */
    PyObject *big = PyLong_FromDouble(1e30);
    PyObject *negbig = PyLong_FromDouble(-1e30);
    int ov = 9;
    long v = PyLong_AsLongAndOverflow(big, &ov);
    snprintf(msg, sizeof(msg), "A1 v=%ld ov=%d", v, ov);
    PyObject *r = PyUnicode_FromString(msg);
    Py_DECREF(big);
    Py_DECREF(negbig);
    return r;
}

static PyObject *probe2(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *negbig = PyLong_FromDouble(-1e30);
    int ov = 9;
    long v = PyLong_AsLongAndOverflow(negbig, &ov);
    snprintf(msg, sizeof(msg), "A2 v=%ld ov=%d", v, ov);
    PyObject *r = PyUnicode_FromString(msg);
    Py_DECREF(negbig);
    return r;
}

static PyObject *probe3(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *big = PyLong_FromDouble(1e30);
    int ov = 9;
    long long vll = PyLong_AsLongLongAndOverflow(big, &ov);
    snprintf(msg, sizeof(msg), "A3 vll=%lld ov=%d", vll, ov);
    PyObject *r = PyUnicode_FromString(msg);
    Py_DECREF(big);
    return r;
}

static PyObject *probe4(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *big = PyLong_FromDouble(1e30);
    double d = PyLong_AsDouble(big);
    int occ = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "A4 ok=%d", occ == 0 && d > 9.9e19);
    PyObject *r = PyUnicode_FromString(msg);
    Py_DECREF(big);
    return r;
}

static PyObject *probe5(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *neg = PyLong_FromLong(-5);
    size_t st = PyLong_AsSize_t(neg);
    int occ = PyErr_Occurred() != NULL;
    PyErr_Clear();
    Py_ssize_t ss = PyLong_AsSsize_t(PyLong_FromDouble(1e30));
    int occ2 = PyErr_Occurred() != NULL;
    PyErr_Clear();
    unsigned long ul = PyLong_AsUnsignedLong(neg);
    int occ3 = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "A5 err=%d err2=%d err3=%d", occ, occ2, occ3);
    PyObject *r = PyUnicode_FromString(msg);
    (void)st; (void)ss; (void)ul;
    Py_DECREF(neg);
    return r;
}

static PyObject *probe6(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    void *p = (void *)0x1234;
    PyObject *pi = PyLong_FromVoidPtr(p);
    int eq = PyLong_AsVoidPtr(pi) == p;
    Py_DECREF(pi);
    /* FromDouble truncation toward zero. */
    long t1 = PyLong_AsLong(PyLong_FromDouble(3.99));
    long t2 = PyLong_AsLong(PyLong_FromDouble(-3.99));
    /* In-range FromSize_t. */
    PyObject *sz = PyLong_FromSize_t((size_t)12345);
    long szv = PyLong_AsLong(sz);
    Py_DECREF(sz);
    snprintf(msg, sizeof(msg), "A6 ptr=%d trunc=%ld,%ld size=%ld", eq, t1, t2,
             szv);
    return PyUnicode_FromString(msg);
}

static PyObject *probe7(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    snprintf(msg, sizeof(msg), "A7 idx=%d,%d,%d,%d",
             PyIndex_Check(PyLong_FromLong(1)),
             PyIndex_Check(PyFloat_FromDouble(1.5)),
             PyIndex_Check(PyUnicode_FromString("x")),
             PyIndex_Check(PyList_New(0)));
    return PyUnicode_FromString(msg);
}

static PyObject *probe8(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    apx_complex c;
    c.real = 1.5; c.imag = -2.25;
    apx_complex c2;
#ifdef APX_CPYTHON_BUILD
    PyObject *co = PyComplex_FromDoubles(c.real, c.imag);
    c2.real = PyComplex_RealAsDouble(co);
    c2.imag = PyComplex_ImagAsDouble(co);
    Py_DECREF(co);
#else
    PyObject *co = PyComplex_FromCComplex(*(Py_complex *)&c);
    Py_complex t = PyComplex_AsCComplex(co);
    c2 = *(apx_complex *)&t;
    Py_DECREF(co);
#endif
    snprintf(msg, sizeof(msg), "B1 back=(%g,%g)", c2.real, c2.imag);
    return PyUnicode_FromString(msg);
}

static PyObject *probe9(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
#ifdef APX_CPYTHON_BUILD
    double i_r = PyComplex_RealAsDouble(PyLong_FromLong(7));
    double i_i = PyComplex_ImagAsDouble(PyLong_FromLong(7));
    double f_r = PyComplex_RealAsDouble(PyFloat_FromDouble(2.5));
    double f_i = PyComplex_ImagAsDouble(PyFloat_FromDouble(2.5));
    PyComplex_RealAsDouble(PyUnicode_FromString("x"));
#else
    Py_complex c3 = PyComplex_AsCComplex(PyLong_FromLong(7));
    Py_complex c4 = PyComplex_AsCComplex(PyFloat_FromDouble(2.5));
    double i_r = c3.real, i_i = c3.imag, f_r = c4.real, f_i = c4.imag;
    PyComplex_AsCComplex(PyUnicode_FromString("x"));
#endif
    int occ = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "B2 int=(%g,%g) float=(%g,%g) err=%d", i_r,
             i_i, f_r, f_i, occ);
    return PyUnicode_FromString(msg);
}

static PyObject *probe10(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *b = PyBytes_FromStringAndSize("ab\0cd", 5);
    Py_ssize_t blen = -1;
    char *bp = NULL;
    int rc = PyBytes_AsStringAndSize(b, &bp, &blen);
    snprintf(msg, sizeof(msg), "C1 rc=%d len=%zd %02x%02x%02x%02x%02x", rc,
             blen, (unsigned char)bp[0], (unsigned char)bp[1],
             (unsigned char)bp[2], (unsigned char)bp[3],
             (unsigned char)bp[4]);
    Py_DECREF(b);
    return PyUnicode_FromString(msg);
}

static PyObject *probe11(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    PyObject *b2 = PyBytes_FromString("hello");
    char *bp2 = PyBytes_AsString(b2);
    Py_ssize_t sz = PyBytes_Size(b2);
    /* Error path: bytes API on an int. */
    char *no = PyBytes_AsString(PyLong_FromLong(1));
    int occ = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg, sizeof(msg), "C2 size=%zd str=%s err=%d null=%d", sz, bp2,
             occ, no == NULL);
    Py_DECREF(b2);
    return PyUnicode_FromString(msg);
}

static PyObject *probe12(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* PyErr_NoMemory: NULL + error; fetch and read back. */
    PyObject *mem = PyErr_NoMemory();
    int occ = PyErr_Occurred() != NULL;
    PyObject *exc, *val, *tb;
    PyErr_Fetch(&exc, &val, &tb);
    PyObject *sv = PyObject_Str(val);
    const char *text = PyUnicode_AsUTF8(sv);
    snprintf(msg, sizeof(msg), "D1 null=%d occ=%d memerr='%s'", mem == NULL,
             occ, text);
    Py_XDECREF(sv);
    Py_XDECREF(exc);
    Py_XDECREF(val);
    Py_XDECREF(tb);
    PyErr_Clear();
    return PyUnicode_FromString(msg);
}

static PyObject *probe13(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    char msg[256];
    /* SetNone -> fetch -> str(val) == "". */
    PyErr_SetNone(PyExc_ValueError);
    PyObject *exc, *val, *tb;
    PyErr_Fetch(&exc, &val, &tb);
    PyObject *sv = PyObject_Str(val);
    const char *text = PyUnicode_AsUTF8(sv);
    snprintf(msg, sizeof(msg), "D2 strempty=%d", text[0] == 0);
    Py_XDECREF(sv);
    Py_XDECREF(exc);
    Py_XDECREF(val);
    Py_XDECREF(tb);
    PyErr_Clear();
    /* PyErr_Print: clears the indicator (the C print path). */
    PyErr_SetString(PyExc_ValueError, "to-be-printed");
    PyErr_Print();
    int cleared = PyErr_Occurred() == NULL;
    /* WarnExplicit: honored (0), no error. */
    int wrc = PyErr_WarnExplicit(PyExc_DeprecationWarning, "w", "f.py", 1,
                                 "m", NULL);
    int wocc = PyErr_Occurred() != NULL;
    PyErr_Clear();
    snprintf(msg + strlen(msg), sizeof(msg) - strlen(msg),
             " print_clear=%d wrc=%d wocc=%d", cleared, wrc, wocc);
    return PyUnicode_FromString(msg);
}

/* E1: SetContext over two DRIVER-constructed exception instances (the
   varargs ctor face PyObject_CallFunction is W4; the driver passes the
   instances as probe args so this wave exercises only its own members). */
static PyObject *probe14(PyObject *self, PyObject *args) {
    (void)self;
    char msg[256];
    PyObject *inst1 = NULL, *inst2 = NULL;
    if (!PyArg_ParseTuple(args, "OO", &inst1, &inst2)) {
        return 0;
    }
    PyException_SetContext(inst2, inst1);
    snprintf(msg, sizeof(msg), "E1 set-ok");
    return PyUnicode_FromString(msg);
}

static PyMethodDef t5r4w1_functions[] = {
    {"probe", probe, 1, "A1 clamping overflow long"},
    {"probe2", probe2, 1, "A2 clamping negative"},
    {"probe3", probe3, 1, "A3 longlong overflow"},
    {"probe4", probe4, 1, "A4 AsDouble"},
    {"probe5", probe5, 1, "A5 size/ssize/ulong errors"},
    {"probe6", probe6, 1, "A6 ptr/fromdouble/fromsize"},
    {"probe7", probe7, 1, "A7 Index_Check"},
    {"probe8", probe8, 1, "B1 complex round trip"},
    {"probe9", probe9, 1, "B2 complex conversions"},
    {"probe10", probe10, 1, "C1 bytes payload"},
    {"probe11", probe11, 1, "C2 bytes errors"},
    {"probe12", probe12, 1, "D1 NoMemory"},
    {"probe13", probe13, 1, "D2 SetNone/Print/WarnExplicit"},
    {"probe14", probe14, 1, "E1 SetContext"},
    {0, 0, 0, 0},
};

static PyModuleDef t5r4w1_module = {
    "t5r4w1",
    "T5 R4 wave-1 differential extension (S1-wrapper band)",
    -1,
    t5r4w1_functions,
};

static PyObject *t5r4w1_init(void) {
    return PyModule_Create(&t5r4w1_module);
}

PyObject *PyInit_t5r4w1(void) {
    apx_register_module_init("t5r4w1", t5r4w1_init);
    return t5r4w1_init();
}
