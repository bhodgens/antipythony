/*
 * nd.c — leaf slice-B/C (gh #439 residual) differential extension:
 * N-D buffer fills via the hand-filling slot exporter, the real
 * PyBuffer_FillContiguousStrides ('C'/'F', multi-dim), PyBuffer_IsContiguous
 * for ndim>1 (the abstract.c _IsCContiguous/_IsFortranContiguous truth
 * table), the FillInfo NULL-view/READ/WRITE dialect, and the slice-C
 * helper tokens (PyMemoryView_Check, PyMemoryView_GET_BUFFER, legacy
 * PyWeakref_GetObject, PyStructSequence_UnnamedField).
 *
 * The RED posture this pins (pre-fix, antipythony arm only — CPython is
 * the oracle): FillContiguousStrides was a 1-D stub (ndims/'C'/'F'
 * ignored, strides[0]=itemsize only), IsContiguous answered 1-D semantics
 * (no 'F' loop, no suboffsets/len==0/strides-NULL arms), FillInfo's
 * NULL-view/READ/WRITE error texts diverged, and the helper tokens were
 * absent (link failure on THIS extension).
 *
 * The N-D EXPORTER is a PyType_FromSpec type with bf_getbuffer (slice-A
 * plumbing carries the slot): the exporter fills a 2-D {2,4}-of-'i' view
 * over a module-static int grid BY HAND via FillContiguousStrides +
 * IsContiguous demand checks — the canonical numpy-shape C idiom. One C
 * source, two arms: only the helper implementations differ, so any helper
 * divergence is a stdout diff.
 *
 * Ordering discipline (the ce-s1 band lesson): the C side NEVER printfs —
 * every probe returns tuple data, the driver prints; error paths return
 * NULL with the indicator set and the DRIVER catches (class + message are
 * then pinned from one deterministic write order on both arms).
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
#include <string.h>
#include <stdlib.h>

/* The exported 2-D region: 8 ints; value i*100+7 makes item reads
   recognizable. g_order selects the requested layout ('C'/'F'). */
static int g_grid[8];
static int g_order = 0; /* 0='C' 1='F' */

/* Module statics backing the hand-filled view (process-lifetime, the C
   exporter contract). */
static Py_ssize_t g_shape[2];
static Py_ssize_t g_strides[2];

/* --- the N-D slot exporter (slice-A plumbing carries the slots) --- */
static int nd_getbuffer(PyObject *self, Py_buffer *view, int flags) {
    Py_ssize_t item = (Py_ssize_t)sizeof(int);
    if ((flags & PyBUF_ND) != PyBUF_ND) {
        /* SIMPLE / FORMAT-only: the honest 1-D byte face (CPython's own
           FillInfo route). */
        return PyBuffer_FillInfo(view, self, (void *)g_grid, 32, 0, flags);
    }
    g_shape[0] = 2;
    g_shape[1] = 4;
    PyBuffer_FillContiguousStrides(2, g_shape, g_strides, (int)item,
                                   g_order == 1 ? 'F' : 'C');
    view->buf = (void *)g_grid;
    view->obj = self;
    Py_INCREF(self);
    view->len = 8; /* items */
    view->itemsize = item;
    view->readonly = 0;
    view->ndim = 2;
    view->shape = g_shape;
    view->strides = (flags & PyBUF_STRIDES) ? g_strides : NULL;
    view->suboffsets = NULL;
    view->internal = NULL;
    view->format = (flags & PyBUF_FORMAT) ? "i" : NULL;
    /* contiguity DEMANDS ride IsContiguous — the exporter-side idiom
       (numpy-style texts; identical source on both arms, so the raise/no-
       raise split pins OUR IsContiguous's answers, not the message). */
    if ((flags & PyBUF_C_CONTIGUOUS) == PyBUF_C_CONTIGUOUS &&
        !PyBuffer_IsContiguous(view, 'C')) {
        PyBuffer_Release(view);
        PyErr_SetString(PyExc_BufferError,
                        "memory view would not be C-contiguous");
        return -1;
    }
    if ((flags & PyBUF_F_CONTIGUOUS) == PyBUF_F_CONTIGUOUS &&
        !PyBuffer_IsContiguous(view, 'F')) {
        PyBuffer_Release(view);
        PyErr_SetString(PyExc_BufferError,
                        "memory view would not be F-contiguous");
        return -1;
    }
    if ((flags & PyBUF_ANY_CONTIGUOUS) == PyBUF_ANY_CONTIGUOUS &&
        !PyBuffer_IsContiguous(view, 'A')) {
        PyBuffer_Release(view);
        PyErr_SetString(PyExc_BufferError,
                        "memory view would not be contiguous");
        return -1;
    }
    return 0;
}

/* nd_set_order(s): driver picks 'C'/'F' per probe batch. */
static PyObject *nd_set_order(PyObject *s, PyObject *a) {
    (void)s;
    const char *o = 0;
    if (!PyArg_ParseTuple(a, "s", &o)) return 0;
    g_order = (o[0] == 'F' || o[0] == 'f') ? 1 : 0;
    Py_RETURN_NONE;
}

/* nd_probe(obj, flags) -> GetBuffer on the NdBuf instance, full view
   snapshot: (rc, ndim, len, itemsize, readonly, format, shape-state,
   shape0, shape1, strides-state, strides0, strides1, suboffsets-state,
   isC, isF, isA, isX, item2value); then Release. */
static PyObject *nd_probe(PyObject *s, PyObject *a) {
    (void)s;
    PyObject *obj = 0;
    long flags = 0;
    if (!PyArg_ParseTuple(a, "Ol", &obj, &flags)) return 0;
    Py_buffer v;
    memset(&v, 0, sizeof(v));
    int rc = PyObject_GetBuffer(obj, &v, (int)flags);
    if (rc != 0) return 0; /* the exporter's error rides to the driver */
    int isC = PyBuffer_IsContiguous(&v, 'C');
    int isF = PyBuffer_IsContiguous(&v, 'F');
    int isA = PyBuffer_IsContiguous(&v, 'A');
    int isX = PyBuffer_IsContiguous(&v, 'X');
    PyObject *item2 = PyLong_FromLong((long)((int *)v.buf)[2]);
    PyObject *t = PyTuple_New(18);
    if (!t) {
        PyBuffer_Release(&v);
        return 0;
    }
    PyTuple_SetItem(t, 0, PyLong_FromLong(rc));
    PyTuple_SetItem(t, 1, PyLong_FromLong(v.ndim));
    PyTuple_SetItem(t, 2, PyLong_FromSsize_t(v.len));
    PyTuple_SetItem(t, 3, PyLong_FromSsize_t(v.itemsize));
    PyTuple_SetItem(t, 4, PyLong_FromLong(v.readonly));
    PyTuple_SetItem(t, 5, PyUnicode_FromString(v.format ? v.format : "NULL"));
    PyTuple_SetItem(t, 6, PyUnicode_FromString(v.shape ? "set" : "NULL"));
    PyTuple_SetItem(t, 7, PyLong_FromSsize_t(v.shape ? v.shape[0] : -1));
    PyTuple_SetItem(t, 8, PyLong_FromSsize_t(v.ndim > 1 && v.shape ? v.shape[1] : -1));
    PyTuple_SetItem(t, 9, PyUnicode_FromString(v.strides ? "set" : "NULL"));
    PyTuple_SetItem(t, 10, PyLong_FromSsize_t(v.strides ? v.strides[0] : -1));
    PyTuple_SetItem(t, 11, PyLong_FromSsize_t(v.ndim > 1 && v.strides ? v.strides[1] : -1));
    PyTuple_SetItem(t, 12, PyUnicode_FromString(v.suboffsets ? "set" : "NULL"));
    PyTuple_SetItem(t, 13, PyLong_FromLong(isC));
    PyTuple_SetItem(t, 14, PyLong_FromLong(isF));
    PyTuple_SetItem(t, 15, PyLong_FromLong(isA));
    PyTuple_SetItem(t, 16, PyLong_FromLong(isX));
    PyTuple_SetItem(t, 17, item2);
    if (rc == 0) PyBuffer_Release(&v);
    return t;
}

/* --- FCS: direct FillContiguousStrides probe ---
   fcs(ndims, shape-csv, itemsize, order) -> the strides array read back
   from an 8-slot stack buffer pre-filled with 23130 sentinels (CPython
   writes EXACTLY the first ndims entries; the untouched tail proves the
   loop bound on both arms). */
static PyObject *fcs_probe(PyObject *s, PyObject *a) {
    (void)s;
    long ndims = 0, itemsize = 0;
    const char *shape = 0, *order = 0;
    if (!PyArg_ParseTuple(a, "lsls", &ndims, &shape, &itemsize, &order)) return 0;
    Py_ssize_t sh[8], st[8];
    int i;
    for (i = 0; i < 8; i++) { sh[i] = 0; st[i] = 23130; }
    {
        const char *p = shape;
        i = 0;
        while (*p && i < 8) {
            sh[i++] = (Py_ssize_t)strtol(p, (char **)&p, 10);
            if (*p == ',') p++;
        }
    }
    PyBuffer_FillContiguousStrides((int)ndims, sh, st, (int)itemsize, order[0]);
    PyObject *t = PyTuple_New(8);
    if (!t) return 0;
    for (i = 0; i < 8; i++) PyTuple_SetItem(t, i, PyLong_FromSsize_t(st[i]));
    return t;
}

/* --- IsContiguous direct truth table ---
   ic(ndim, itemsize, len, shape-csv|NONE, strides-csv|NONE,
      suboffsets-csv|NONE) -> (C, F, A, X). */
static char g_icbuf[256];
static Py_ssize_t g_ish[8], g_ist[8], g_isb[8];
static Py_ssize_t *parse_csv(const char *p, Py_ssize_t *out) {
    int i = 0;
    if (strcmp(p, "NONE") == 0) return NULL;
    while (*p && i < 8) {
        out[i++] = (Py_ssize_t)strtol(p, (char **)&p, 10);
        if (*p == ',') p++;
    }
    return out;
}
static PyObject *ic_probe(PyObject *s, PyObject *a) {
    (void)s;
    long ndim = 0, itemsize = 0, len = 0;
    const char *shp = 0, *str = 0, *sub = 0;
    if (!PyArg_ParseTuple(a, "lllsss", &ndim, &itemsize, &len, &shp, &str, &sub))
        return 0;
    Py_buffer v;
    memset(&v, 0, sizeof(v));
    v.buf = g_icbuf;
    v.obj = NULL;
    v.len = len;
    v.itemsize = itemsize;
    v.readonly = 0;
    v.ndim = (int)ndim;
    v.format = NULL;
    v.internal = NULL;
    v.shape = parse_csv(shp, g_ish);
    v.strides = parse_csv(str, g_ist);
    v.suboffsets = parse_csv(sub, g_isb);
    PyObject *t = PyTuple_New(4);
    if (!t) return 0;
    PyTuple_SetItem(t, 0, PyLong_FromLong(PyBuffer_IsContiguous(&v, 'C')));
    PyTuple_SetItem(t, 1, PyLong_FromLong(PyBuffer_IsContiguous(&v, 'F')));
    PyTuple_SetItem(t, 2, PyLong_FromLong(PyBuffer_IsContiguous(&v, 'A')));
    PyTuple_SetItem(t, 3, PyLong_FromLong(PyBuffer_IsContiguous(&v, 'X')));
    return t;
}

/* --- FillInfo dialect: NULL view + READ/WRITE flag rejection ---
   Error arms return with the indicator set; the driver catches (class +
   text pinned). */
static char g_fibuf[4];
static PyObject *fi_nullview(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    PyBuffer_FillInfo(NULL, (PyObject *)s, g_fibuf, 4, 0, PyBUF_SIMPLE);
    if (PyErr_Occurred()) return 0; /* the BufferError rides to the driver */
    Py_RETURN_NONE;
}
static PyObject *fi_readflag(PyObject *s, PyObject *a) {
    (void)a;
    Py_buffer v;
    memset(&v, 0, sizeof(v));
    int rc = PyBuffer_FillInfo(&v, s, g_fibuf, 4, 0, PyBUF_READ);
    if (rc != 0) return 0; /* error rides */
    return PyLong_FromLong(rc);
}
static PyObject *fi_writeflag(PyObject *s, PyObject *a) {
    (void)a;
    Py_buffer v;
    memset(&v, 0, sizeof(v));
    int rc = PyBuffer_FillInfo(&v, s, g_fibuf, 4, 0, PyBUF_WRITE);
    if (rc != 0) return 0;
    return PyLong_FromLong(rc);
}

/* --- slice-C: the memoryview tokens --- */
static PyObject *mv_check(PyObject *s, PyObject *a) {
    (void)s;
    PyObject *o = 0;
    if (!PyArg_ParseTuple(a, "O", &o)) return 0;
    return PyLong_FromLong(PyMemoryView_Check(o));
}
/* mv_getbuf(mv): PyMemoryView_GET_BUFFER snapshot:
   (ndim, len, itemsize, readonly, shape-state, shape0, strides-state,
    strides0, suboff-state, format, first3-bytes-code). */
static PyObject *mv_getbuf(PyObject *s, PyObject *a) {
    (void)s;
    PyObject *o = 0;
    if (!PyArg_ParseTuple(a, "O", &o)) return 0;
    if (!PyMemoryView_Check(o)) {
        PyErr_SetString(PyExc_TypeError, "not a memoryview");
        return 0;
    }
    Py_buffer *v = PyMemoryView_GET_BUFFER(o);
    long first3 = v->buf ? (long)(((unsigned char *)v->buf)[0] * 65536 +
                                  ((unsigned char *)v->buf)[1] * 256 +
                                  ((unsigned char *)v->buf)[2]) : -1;
    PyObject *t = PyTuple_New(11);
    if (!t) return 0;
    PyTuple_SetItem(t, 0, PyLong_FromLong(v->ndim));
    PyTuple_SetItem(t, 1, PyLong_FromSsize_t(v->len));
    PyTuple_SetItem(t, 2, PyLong_FromSsize_t(v->itemsize));
    PyTuple_SetItem(t, 3, PyLong_FromLong(v->readonly));
    PyTuple_SetItem(t, 4, PyUnicode_FromString(v->shape ? "set" : "NULL"));
    PyTuple_SetItem(t, 5, PyLong_FromSsize_t(v->shape ? v->shape[0] : -1));
    PyTuple_SetItem(t, 6, PyUnicode_FromString(v->strides ? "set" : "NULL"));
    PyTuple_SetItem(t, 7, PyLong_FromSsize_t(v->strides ? v->strides[0] : -1));
    PyTuple_SetItem(t, 8, PyUnicode_FromString(v->suboffsets ? "set" : "NULL"));
    PyTuple_SetItem(t, 9, PyUnicode_FromString(v->format ? v->format : "NULL"));
    PyTuple_SetItem(t, 10, PyLong_FromLong(first3));
    return t;
}

/* --- slice-C: legacy PyWeakref_GetObject ---
   /* wr_getobj(ref) -> the referent (live) / None (dead) / the BadInternal-
      Call path for non-weakrefs+NULL (driver catches). BORROWED on CPython —
      we INCREF for the tuple's ownership on both arms. */
   static PyObject *wr_getobj(PyObject *s, PyObject *a) {
       (void)s;
       PyObject *o = 0;
       if (!PyArg_ParseTuple(a, "O", &o)) return 0;
       PyObject *r = PyWeakref_GetObject(o);
       if (!r) return 0; /* error set */
       Py_INCREF(r);
       return r;
   }

/* --- slice-C: PyStructSequence_UnnamedField --- */
static PyObject *unnamed_field(PyObject *s, PyObject *a) {
    (void)s; (void)a;
    return PyUnicode_FromString(PyStructSequence_UnnamedField);
}

/* --- payload path (non-slot) honesty: bytes/bytearray with the full
   RECORDS mask stay 1-D-contig (no spurious BufferError). --- */
static PyObject *bytes_probe(PyObject *s, PyObject *a) {
    (void)s;
    PyObject *o = 0;
    long flags = 0;
    if (!PyArg_ParseTuple(a, "Ol", &o, &flags)) return 0;
    Py_buffer v;
    memset(&v, 0, sizeof(v));
    int rc = PyObject_GetBuffer(o, &v, (int)flags);
    if (rc != 0) return 0; /* error rides */
    PyObject *t = PyTuple_New(8);
    if (!t) {
        PyBuffer_Release(&v);
        return 0;
    }
    PyTuple_SetItem(t, 0, PyLong_FromLong(v.ndim));
    PyTuple_SetItem(t, 1, PyLong_FromSsize_t(v.len));
    PyTuple_SetItem(t, 2, PyLong_FromSsize_t(v.itemsize));
    PyTuple_SetItem(t, 3, PyUnicode_FromString(v.format ? v.format : "NULL"));
    PyTuple_SetItem(t, 4, PyUnicode_FromString(v.shape ? "set" : "NULL"));
    PyTuple_SetItem(t, 5, PyUnicode_FromString(v.strides ? "set" : "NULL"));
    PyTuple_SetItem(t, 6, PyLong_FromLong(PyBuffer_IsContiguous(&v, 'F')));
    PyTuple_SetItem(t, 7, PyLong_FromLong(PyBuffer_IsContiguous(&v, 'C')));
    PyBuffer_Release(&v);
    return t;
}

static PyMethodDef nd_methods[] = {
    {"nd_set_order", nd_set_order, 1, ""},
    {"nd_probe", nd_probe, 1, ""},
    {"fcs", fcs_probe, 1, ""},
    {"ic", ic_probe, 1, ""},
    {"fi_nullview", fi_nullview, 1, ""},
    {"fi_readflag", fi_readflag, 1, ""},
    {"fi_writeflag", fi_writeflag, 1, ""},
    {"mv_check", mv_check, 1, ""},
    {"mv_getbuf", mv_getbuf, 1, ""},
    {"wr_getobj", wr_getobj, 1, ""},
    {"unnamed_field", unnamed_field, 1, ""},
    {"bytes_probe", bytes_probe, 1, ""},
    {NULL, NULL, 0, NULL},
};

static PyType_Slot ND_slots[] = {
    {Py_bf_getbuffer, (void *)nd_getbuffer},
    {Py_tp_methods, (void *)nd_methods},
    {0, 0},
};
static PyType_Spec ND_spec = {"nd.NdBuf", 0, 0, 0};

static PyModuleDef nd_module = {"nd", NULL, -1, nd_methods};

static PyObject *nd_init(void) {
    PyObject *m = PyModule_Create(&nd_module);
    if (!m) return 0;
    int i;
    for (i = 0; i < 8; i++) g_grid[i] = i * 100 + 7;
    if (PyType_FromSpec(&ND_spec, ND_slots) < 0) return 0;
    return m;
}

PyObject *PyInit_nd(void) {
    apx_register_module_init("nd", nd_init);
    return nd_init();
}
