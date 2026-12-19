/*
 * bufferslot.c — leaf slice-A (gh #439 residual) differential extension:
 * the Py_bf_getbuffer/Py_bf_releasebuffer TYPE-SLOT path.
 *
 * The structural hole this pins: a PyType_FromSpec extension type that
 * DECLARES the two buffer slots must get a working exporter through
 * PyObject_GetBuffer — pre-fix the spec-walker dropped both slot ids, so
 * the minted type has no tp_as_buffer suite and every GetBuffer answers
 * "a bytes-like object is required". The pin type exports a fixed
 * module-static char buffer via PyBuffer_FillInfo (the canonical C
 * exporter shape); the releasebuffer slot only bumps a counter.
 *
 * Ordering discipline (the ce-s1 band's buffering lesson): the C side
 * NEVER printfs — every probe returns its field data as a Python tuple
 * and the driver prints, so the byte-exact pin has one deterministic
 * write order on both arms.
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h). Byte-exact stdout vs CPython 3.14.7 is THE gate.
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
#include <stdio.h>
#include <string.h>

/* The exported bytes: a fixed writable module-static buffer (slice A is
   the slot-plumbing pin; FillInfo hands out the pointer directly, so
   writes through the C-held view land on the static — the zero-copy
   proof on both arms). */
static char g_data[8] = {'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H'};
static long g_release_count = 0;
static long g_getbuffer_calls = 0;

/* The slot exporters (CPython getbufferproc/releasebufferproc ABI). */
static int bs_getbuffer(PyObject *self, Py_buffer *view, int flags) {
    g_getbuffer_calls++;
    return PyBuffer_FillInfo(view, self, (void *)g_data, 8, 0, flags);
}

static void bs_releasebuffer(PyObject *self, Py_buffer *view) {
    (void)self;
    (void)view;
    g_release_count++;
}

/* fmt_field(v): NULL -> "NULL", else the string. */
static PyObject *fmt_field(const char *s) {
    return PyUnicode_FromString(s ? s : "NULL");
}

/* probe(obj, flags) -> tuple: (rc, len, itemsize, readonly, ndim,
   format, shape-state, strides-state, first8, shape0, strides0).
   Releases the view afterwards. */
static PyObject *probe(PyObject *s, PyObject *a) {
    PyObject *obj = 0;
    long flags = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "Ol", &obj, &flags)) return 0;
    Py_buffer v;
    memset(&v, 0, sizeof(v));
    int rc = PyObject_GetBuffer(obj, &v, (int)flags);
    PyObject *first8 = PyUnicode_FromString("none");
    PyObject *shape0 = PyLong_FromLong(-1);
    PyObject *strides0 = PyLong_FromLong(-1);
    if (rc == 0) {
        Py_DECREF(first8);
        first8 = PyUnicode_FromStringAndSize((const char *)v.buf,
                                             v.len < 8 ? (Py_ssize_t)v.len : 8);
        if (v.shape) {
            Py_DECREF(shape0);
            shape0 = PyLong_FromSsize_t(v.shape[0]);
        }
        if (v.strides) {
            Py_DECREF(strides0);
            strides0 = PyLong_FromSsize_t(v.strides[0]);
        }
    }
    PyObject *t = PyTuple_New(11);
    if (!t) return 0;
    PyTuple_SetItem(t, 0, PyLong_FromLong(rc));
    PyTuple_SetItem(t, 1, PyLong_FromSsize_t(v.len));
    PyTuple_SetItem(t, 2, PyLong_FromSsize_t(v.itemsize));
    PyTuple_SetItem(t, 3, PyLong_FromLong(v.readonly));
    PyTuple_SetItem(t, 4, PyLong_FromLong(v.ndim));
    PyTuple_SetItem(t, 5, fmt_field(v.format));
    PyTuple_SetItem(t, 6, PyUnicode_FromString(v.shape ? "set" : "NULL"));
    PyTuple_SetItem(t, 7, PyUnicode_FromString(v.strides ? "set" : "NULL"));
    PyTuple_SetItem(t, 8, first8);
    PyTuple_SetItem(t, 9, shape0);
    PyTuple_SetItem(t, 10, strides0);
    if (rc == 0) PyBuffer_Release(&v);
    return t;
}

/* write_first(obj): GetBuffer(PyBUF_CONTIG), write 'Z' through the
   view, release. -> None */
static PyObject *write_first(PyObject *s, PyObject *a) {
    PyObject *obj = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "O", &obj)) return 0;
    Py_buffer v;
    if (PyObject_GetBuffer(obj, &v, PyBUF_CONTIG) != 0) return 0;
    ((char *)v.buf)[0] = 'Z';
    PyBuffer_Release(&v);
    Py_RETURN_NONE;
}

/* data0(): the exported buffer's first byte (proves the write rode the
   module static on both arms). */
static PyObject *data0(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    return PyLong_FromLong((unsigned char)g_data[0]);
}

/* check_buf(obj): PyObject_CheckBuffer — 1 for the slot type, 0 for int. */
static PyObject *check_buf(PyObject *s, PyObject *a) {
    PyObject *obj = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "O", &obj)) return 0;
    return PyLong_FromLong(PyObject_CheckBuffer(obj));
}

/* err_probe(obj): GetBuffer on a non-exporter; on failure return NULL
   with the indicator set — raises the CPython-exact TypeError in the
   driver (the buffer.c C17 pattern; never printfs). */
static PyObject *err_probe(PyObject *s, PyObject *a) {
    PyObject *obj = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "O", &obj)) return 0;
    Py_buffer v;
    if (PyObject_GetBuffer(obj, &v, PyBUF_SIMPLE) != 0) {
        return 0; /* the error rides to the Python caller */
    }
    PyBuffer_Release(&v);
    Py_RETURN_NONE;
}

/* release_view(obj): get + release, then report the post-release view
   state (CPython clears ONLY obj — len keeps its value). Returns the
   releasebuffer counter delta for the single cycle. */
static PyObject *release_view(PyObject *s, PyObject *a) {
    PyObject *obj = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "O", &obj)) return 0;
    Py_buffer v;
    if (PyObject_GetBuffer(obj, &v, PyBUF_SIMPLE) != 0) return 0;
    long before = g_release_count;
    PyBuffer_Release(&v);
    long first = g_release_count - before;
    PyBuffer_Release(&v); /* idempotent: obj NULL -> no slot call */
    PyObject *t = PyTuple_New(3);
    if (!t) return 0;
    PyTuple_SetItem(t, 0, PyLong_FromLong(first));
    PyTuple_SetItem(t, 1, PyLong_FromLong(v.obj ? 1 : 0));
    PyTuple_SetItem(t, 2, PyLong_FromSsize_t(v.len));
    return t;
}

/* counts(): (getbuffer_calls, release_count). */
static PyObject *counts(PyObject *s, PyObject *a) {
    (void)s;
    (void)a;
    PyObject *t = PyTuple_New(2);
    if (!t) return 0;
    PyTuple_SetItem(t, 0, PyLong_FromLong(g_getbuffer_calls));
    PyTuple_SetItem(t, 1, PyLong_FromLong(g_release_count));
    return t;
}

static PyMethodDef bs_methods[] = {
    {"probe", probe, 1, ""},
    {"write_first", write_first, 1, ""},
    {"data0", data0, 1, ""},
    {"check_buf", check_buf, 1, ""},
    {"err_probe", err_probe, 1, ""},
    {"release_view", release_view, 1, ""},
    {"counts", counts, 1, ""},
    {NULL, NULL, 0, NULL},
};

/* fn-pointer <-> void* puns through (void*) so the same source compiles
   under both C11 dialects (the spike/g10 precedent). */
static PyType_Slot BS_slots[] = {
    {Py_bf_getbuffer, (void *)bs_getbuffer},
    {Py_bf_releasebuffer, (void *)bs_releasebuffer},
    {Py_tp_methods, (void *)bs_methods},
    {0, 0},
};
static PyType_Spec BS_spec = {"bufferslot.BufSlot", 0, 0, 0};

static PyModuleDef bs_module = {"bufferslot", NULL, -1, bs_methods};

static PyObject *bs_init(void) {
    PyObject *m = PyModule_Create(&bs_module);
    if (!m) return 0;
    if (PyType_FromSpec(&BS_spec, BS_slots) < 0) return 0;
    return m;
}

PyObject *PyInit_bufferslot(void) {
    apx_register_module_init("bufferslot", bs_init);
    return bs_init();
}
