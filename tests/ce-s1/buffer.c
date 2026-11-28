/*
 * buffer.c — the Plan 10 S2 differential extension: the buffer protocol
 * tier. Consumes Py_buffer over the runtime's bytes/bytearray/memoryview
 * surfaces via PyObject_GetBuffer, walks the struct fields, releases,
 * checks contiguity, mints memoryviews from C (PyMemoryView_FromMemory /
 * FromBuffer / FromObject), and drives the PyStructSequence_* surface.
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h) — the same-source differential-oracle pattern of
 * the 10.03 gate. Byte-exact stdout vs CPython 3.14.7 is THE gate.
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

/* sum_bytes(obj) -> int: PyObject_GetBuffer + Py_buffer field walk +
   PyBuffer_Release (the canonical C-style consumer shape). */
static PyObject *buf_sum(PyObject *self, PyObject *args) {
    PyObject *obj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &obj)) {
        return 0;
    }
    Py_buffer view;
    if (PyObject_GetBuffer(obj, &view, PyBUF_SIMPLE) != 0) {
        return 0;
    }
    long total = 0;
    const unsigned char *p = (const unsigned char *)view.buf;
    for (Py_ssize_t k = 0; k < view.len; k++) {
        total += p[k];
    }
    /* Field dialect prints (itemsize/ndim/readonly/format) — byte-pinned. */
    printf("V len=%lld itemsize=%lld ro=%d nd=%d fmt=%s\n",
           (long long)view.len, (long long)view.itemsize, view.readonly,
           view.ndim, view.format);
    PyBuffer_Release(&view);
    return PyLong_FromLong(total);
}

/* buf_writable(obj) -> writable-flag probe: PyBUF_WRITABLE over the
   exporter (bytes raises BufferError; bytearray succeeds). */
static PyObject *buf_writable(PyObject *self, PyObject *args) {
    PyObject *obj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &obj)) {
        return 0;
    }
    Py_buffer view;
    if (PyObject_GetBuffer(obj, &view, PyBUF_WRITABLE) != 0) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    PyObject *out = PyLong_FromLong(view.readonly);
    PyBuffer_Release(&view);
    return out;
}

/* buf_contig(obj) -> IsContiguous for 'C' and 'A'. */
static PyObject *buf_contig(PyObject *self, PyObject *args) {
    PyObject *obj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &obj)) {
        return 0;
    }
    Py_buffer view;
    if (PyObject_GetBuffer(obj, &view, PyBUF_ND) != 0) {
        return 0;
    }
    int c = PyBuffer_IsContiguous(&view, 'C');
    int a = PyBuffer_IsContiguous(&view, 'A');
    PyBuffer_Release(&view);
    return PyLong_FromLong(c * 10 + a);
}

/* buf_check(obj) -> PyObject_CheckBuffer. */
static PyObject *buf_check(PyObject *self, PyObject *args) {
    PyObject *obj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &obj)) {
        return 0;
    }
    return PyLong_FromLong(PyObject_CheckBuffer(obj));
}

/* mv_from_object(obj) -> the type name + len of PyMemoryView_FromObject. */
static PyObject *mv_from_object(PyObject *self, PyObject *args) {
    PyObject *obj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &obj)) {
        return 0;
    }
    PyObject *mv = PyMemoryView_FromObject(obj);
    if (!mv) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    PyObject *r = PyLong_FromSsize_t(PyObject_Length(mv));
    Py_DECREF(mv);
    return r;
}

/* mv_from_memory(size, byte) -> len+checksum of PyMemoryView_FromMemory. */
static PyObject *mv_from_memory(PyObject *self, PyObject *args) {
    long size = 0, byte = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "ll", &size, &byte)) {
        return 0;
    }
    char tmp[64];
    memset(tmp, (int)byte, sizeof(tmp));
    PyObject *mv = PyMemoryView_FromMemory(tmp, (Py_ssize_t)size, PyBUF_READ);
    if (!mv) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    Py_buffer view;
    if (PyObject_GetBuffer(mv, &view, PyBUF_SIMPLE) != 0) {
        Py_DECREF(mv);
        return 0;
    }
    long total = 0;
    const unsigned char *p = (const unsigned char *)view.buf;
    for (Py_ssize_t k = 0; k < view.len; k++) {
        total += p[k];
    }
    long long len = (long long)view.len;
    PyBuffer_Release(&view);
    Py_DECREF(mv);
    char msg[128];
    snprintf(msg, sizeof(msg), "len=%lld sum=%ld", len, total);
    return PyUnicode_FromString(msg);
}

/* ss_make(name) -> a structseq instance via NewType + New + SetItem +
   GetItem round-trip. */
static PyObject *ss_make(PyObject *self, PyObject *args) {
    const char *name = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "s", &name)) {
        return 0;
    }
    static PyStructSequence_Field fields[3];
    fields[0].name = "tm_year";
    fields[0].doc = 0;
    fields[1].name = "tm_mon";
    fields[1].doc = 0;
    fields[2].name = 0;
    fields[2].doc = 0;
    PyStructSequence_Desc desc;
    desc.name = name;
    desc.n_in_sequence = 2;
    desc.fields = fields;
    PyObject *type_ = PyStructSequence_NewType(&desc);
    if (!type_) {
        return 0;
    }
    PyObject *inst = PyStructSequence_New(type_);
    if (!inst) {
        Py_DECREF(type_);
        return 0;
    }
    PyStructSequence_SetItem(inst, 0, PyLong_FromLong(2026));
    PyStructSequence_SetItem(inst, 1, PyLong_FromLong(11));
    PyObject *g0 = PyStructSequence_GetItem(inst, 0);
    PyObject *g1 = PyStructSequence_GetItem(inst, 1);
    PyObject *out = PyUnicode_FromString("");
    char msg[64];
    snprintf(msg, sizeof(msg), "%s %lld",
             PyUnicode_AsUTF8(g0 ? g0 : PyUnicode_FromString("?")),
             g1 ? (long long)PyLong_AsLongLong(g1) : -1LL);
    out = PyUnicode_FromString(msg);
    Py_DECREF(inst);
    Py_DECREF(type_);
    return out;
}

/* buf_from_mv(obj) -> GetBuffer over a memoryview object (the re-export
   surface): prints the released-err path when given a released view. */
static PyObject *buf_from_mv(PyObject *self, PyObject *args) {
    PyObject *obj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &obj)) {
        return 0;
    }
    Py_buffer view;
    if (PyObject_GetBuffer(obj, &view, PyBUF_SIMPLE) != 0) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    long total = 0;
    const unsigned char *p = (const unsigned char *)view.buf;
    for (Py_ssize_t k = 0; k < view.len; k++) {
        total += p[k];
    }
    PyBuffer_Release(&view);
    return PyLong_FromLong(total);
}

static PyMethodDef buffer_functions[] = {
    {"buf_sum", buf_sum, 1, "GetBuffer + field walk + Release"},
    {"buf_writable", buf_writable, 1, "PyBUF_WRITABLE probe"},
    {"buf_contig", buf_contig, 1, "IsContiguous C/A probe"},
    {"buf_check", buf_check, 1, "PyObject_CheckBuffer probe"},
    {"mv_from_object", mv_from_object, 1, "PyMemoryView_FromObject probe"},
    {"mv_from_memory", mv_from_memory, 1, "PyMemoryView_FromMemory probe"},
    {"ss_make", ss_make, 1, "structseq NewType/New/Set/Get probe"},
    {"buf_from_mv", buf_from_mv, 1, "GetBuffer over memoryview probe"},
    {0, 0, 0, 0},
};

static PyModuleDef buffer_module = {
    "buffer",
    "Plan 10 S2 buffer-protocol differential extension",
    -1,
    buffer_functions,
};

static PyObject *buffer_init(void) {
    return PyModule_Create(&buffer_module);
}

PyObject *PyInit_buffer(void) {
    apx_register_module_init("buffer", buffer_init);
    return buffer_init();
}
