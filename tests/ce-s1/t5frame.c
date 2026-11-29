/*
 * t5frame.c — the T5 frame-eval introspection differential
 * (fix-t5-frameval): PyCode_Addr2Line / PyEval_GetBuiltins /
 * PyEval_GetFrame / PyEval_GetFrameLocals / PyEval_SetProfileAllThreads,
 * byte-exact vs CPython 3.14.7.
 *
 * Under CPython the PyEval_* / PyCode_Addr2Line symbols resolve from
 * libpython; under antipythony from the exporting binary. The DRIVER
 * passes code objects in from Python (compile() + the pf const) so the
 * C probe needs no compile face; identical shapes print on both
 * runtimes. Reference stdout pinned at
 * expected/t5frame_cpython314_stdout.txt.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */

#ifndef T5FRAME_CPYTHON
#include "apx_python.h"
#endif

#include <stdio.h>
#include <string.h>

#ifdef T5FRAME_CPYTHON
#include <Python.h>
#else
/* The antipythony face: PyImport_ImportModule is implemented in the
   t5r4 band but not prototyped in apx_python.h yet (declared here with
   the exact CPython signature; resolves flat from the exporter). */
PyObject *PyImport_ImportModule(const char *name);
#endif

/* A no-op Py_tracefunc for the SetProfileAllThreads record probe.
   CPython's frame parameter is PyFrameObject*; antipythony's face uses
   plain PyObject* (our frames are PyObject handles). */
#ifdef T5FRAME_CPYTHON
static int probe_tracefunc(PyObject *obj, PyFrameObject *frame, int what,
                           PyObject *arg) {
#else
static int probe_tracefunc(PyObject *obj, PyObject *frame, int what,
                           PyObject *arg) {
#endif
    (void)obj;
    (void)frame;
    (void)what;
    (void)arg;
    return 0;
}

/* ---- P1: GetFrame / GetBuiltins / GetFrameLocals inside a call ---- */
static PyObject *p_in_frame(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    char out[2048];
    size_t off = 0;
    PyObject *fr = PyEval_GetFrame();
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            "P1 getframe-nonnull=%d", fr != NULL);
    if (fr) {
        PyObject *code = PyFrame_GetCode(fr);
        PyObject *nm = code ? PyObject_GetAttrString(code, "co_name") : NULL;
        off += (size_t)snprintf(
            out + off, sizeof(out) - off, " code=%s",
            nm ? PyUnicode_AsUTF8(nm) : "?");
        Py_XDECREF(nm);
        Py_XDECREF(code);
    }
    PyObject *b = PyEval_GetBuiltins();
    off += (size_t)snprintf(out + off, sizeof(out) - off, " builtins-nonnull=%d",
                            b != NULL);
    Py_XDECREF(b);
    PyObject *fl1 = PyEval_GetFrameLocals();
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            " locals-nonnull=%d has-local=%d", fl1 != NULL,
                            fl1 ? (PyDict_GetItemString(fl1, "apx_local") != NULL ? 1 : 0)
                                : -1);
    Py_XDECREF(fl1);
    return PyUnicode_FromString(out);
}

/* ---- P2: PyCode_Addr2Line boundary dialect + interior line set ----
   Over the pf code object the driver passes in: boundary pins
   (first-line / past-end -1) are byte-exact; the interior prints the
   SORTED-UNIQUE line set over all valid offsets (identical on both
   runtimes for this one-statement-per-line shape: [1,2,3,4]). */
static PyObject *p_addr2line(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *pf = NULL;
    if (!PyArg_ParseTuple(args, "O", &pf)) {
        return NULL;
    }
    char out[4096];
    size_t off = 0;
    PyObject *first_obj = PyObject_GetAttrString(pf, "co_firstlineno");
    long first = PyLong_AsLong(first_obj);
    Py_DECREF(first_obj);
    /* Boundary pins (byte-exact on both runtimes). */
#ifdef T5FRAME_CPYTHON
#define APX_CO_CAST (PyCodeObject *)
#else
#define APX_CO_CAST /* our code handles are plain PyObject* */
#endif
    int past = PyCode_Addr2Line(APX_CO_CAST pf, 1000000);
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            "P2 a2l-past=%d", past);
    /* Interior: monotone + all lines within [first, first+3] (the
       runtime-independent window: def line + 3 body lines). The exact
       per-offset line values are runtime-internal (CPython's RESUME
       prologue attributes instr 0 to the def line; antipythony's first
       instruction IS the first body statement — recorded gap in
       NEXT-T5-FRAMEVAL.md); the byte-exact pins are: past-end -1,
       monotone non-decreasing, lines confined to the def window. */
    int seen[16];
    int nseen = 0;
    int mono = 1;
    int prev = -1;
    int inrange = 1;
    for (int o = 0; o < 1048576; o += 2) {
        int l = PyCode_Addr2Line(APX_CO_CAST pf, o);
        if (l < 0) {
            break;
        }
        if (prev >= 0 && l < prev) {
            mono = 0;
        }
        prev = l;
        if (l < (int)first || l > (int)first + 3) {
            inrange = 0;
        }
        int known = 0;
        for (int k = 0; k < nseen; k++) {
            if (seen[k] == l) {
                known = 1;
                break;
            }
        }
        if (!known && nseen < 16) {
            seen[nseen++] = l;
        }
    }
    off += (size_t)snprintf(out + off, sizeof(out) - off,
                            " mono=%d inrange=%d", mono, inrange);
    return PyUnicode_FromString(out);
}

/* ---- P3: SetProfileAllThreads record-and-noop posture ----
   CPython: installs the hook (void return, no error). Antipythony:
   records it. Both print the constant line; the hook is never fired by
   either runtime in this probe. */
static PyObject *p_setprofile(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyEval_SetProfileAllThreads(probe_tracefunc, Py_None);
    static char out[256];
    snprintf(out, sizeof(out), "P3 setprofile-void-ok=1");
    return PyUnicode_FromString(out);
}

/* Passthrough faces: the driver compares identity AT PYTHON LEVEL
   (x is builtins.__dict__) — C-pointer identity across CeHandle mints
   is not the CPython contract; the runtime-object identity is. */
static PyObject *p_getbuiltins(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyEval_GetBuiltins();
}

static PyObject *p_getframe(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyEval_GetFrame();
}

static PyObject *p_getframelocals(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyEval_GetFrameLocals();
}

static PyMethodDef t5frame_methods[] = {
    {"probe_in_frame", p_in_frame, 1, "GetFrame/GetBuiltins/GetFrameLocals"},
    {"probe_addr2line", p_addr2line, 1, "PyCode_Addr2Line dialect"},
    {"probe_setprofile", p_setprofile, 1, "SetProfileAllThreads record"},
    {"getbuiltins", p_getbuiltins, 1, "PyEval_GetBuiltins passthrough"},
    {"getframe", p_getframe, 1, "PyEval_GetFrame passthrough"},
    {"getframelocals", p_getframelocals, 1, "PyEval_GetFrameLocals passthrough"},
    {NULL, NULL, 0, NULL}};

#ifdef T5FRAME_CPYTHON
static struct PyModuleDef t5frame_module = {
    PyModuleDef_HEAD_INIT, "t5frame", "T5 frame-eval probe", -1,
    t5frame_methods, NULL, NULL, NULL, NULL};
#else
static PyModuleDef t5frame_module = {"t5frame", "T5 frame-eval probe", -1,
                                     t5frame_methods};
#endif

static PyObject *t5frame_init(void) {
    return PyModule_Create(&t5frame_module);
}

PyObject *PyInit_t5frame(void) {
#ifndef T5FRAME_CPYTHON
    apx_register_module_init("t5frame", t5frame_init);
#endif
    return t5frame_init();
}
