/*
 * weakdict.c — the Plan 10 S2 slice-3 differential extension: the
 * weakref + dict-watcher + arena tier. Consumes the C-API surface via
 * PyWeakref_NewRef / PyWeakref_GetRef / PyObject_ClearWeakRefs,
 * PyDict_AddWatcher / PyDict_Watch / PyDict_Unwatch, and
 * PyObject_GetArenaAllocator / PyObject_SetArenaAllocator, and drives
 * the Python-visible lifecycle (a C-minted ref the driver drops).
 *
 * Compiled against BOTH apx_python.h (antipythony native, via
 * `antipythony build-ext`) and CPython's Python.h (via
 * apx_cpython_compat.h) — the same-source differential-oracle pattern.
 * Byte-exact stdout vs CPython 3.14.7 is THE gate.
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

/* W1: NewRef + GetRef live round-trip over a Python-supplied object.
   Identity: ptr identity holds on CPython; on the shim each GetRef mints
   a fresh handle (the containers.c borrow precedent), so identity is
   asserted via repr equality (value-level) — the same posture. */
static PyObject *wr_new(PyObject *self, PyObject *args) {
    PyObject *target = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &target)) {
        return 0;
    }
    PyObject *wr = PyWeakref_NewRef(target, 0);
    if (!wr) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    PyObject *got = 0;
    int rc = PyWeakref_GetRef(wr, &got);
    int same = 0;
    if (got) {
        if (got == target) {
            same = 1;
        } else {
            PyObject *rg = PyObject_Repr(got);
            PyObject *rs = PyObject_Repr(target);
            same = (rg && rs && strcmp(PyUnicode_AsUTF8(rg), PyUnicode_AsUTF8(rs)) == 0) ? 1 : 0;
            Py_XDECREF(rg);
            Py_XDECREF(rs);
        }
    }
    Py_XDECREF(got);
    char msg[96];
    snprintf(msg, sizeof(msg), "new rc_getref=%d same=%d", rc, same);
    return PyUnicode_FromString(msg);
}

/* W2: NewRef over a NON-weakrefable target (int) — the TypeError dialect
   (probed: `cannot create weak reference to 'int' object`). Prints the
   exception class + text via PyErr_Print. */
static PyObject *wr_new_int(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *one = PyLong_FromLong(1);
    PyObject *wr = PyWeakref_NewRef(one, 0);
    Py_DECREF(one);
    if (!wr) {
        PyErr_Print();
        Py_RETURN_FALSE;
    }
    Py_DECREF(wr);
    Py_RETURN_TRUE;
}

/* W3: GetRef over a NON-weakref — -1 + `TypeError: expected a weakref`. */
static PyObject *wr_getref_nonref(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *notwr = PyLong_FromLong(7);
    PyObject *got = 0;
    int rc = PyWeakref_GetRef(notwr, &got);
    int errset = PyErr_Occurred() ? 1 : 0;
    PyErr_Clear();
    Py_DECREF(notwr);
    char msg[64];
    snprintf(msg, sizeof(msg), "nonref rc=%d errset=%d", rc, errset);
    return PyUnicode_FromString(msg);
}

/* The callback log (the driver reads it back). */
static int cb_fired = 0;

static void wr_cb(PyObject *wr) {
    (void)wr;
    cb_fired++;
}

/* W4: NewRef over a weakrefable target with callback=None; the DRIVER
   drops the target (del + gc.collect()) and reads wr_cb_fired. The
   C-fn-pointer callback surface rides the SAME PyWeakref_NewRef entry
   on CPython (a real callable needed), so the pure lifecycle probe
   uses the Python-created ref instead (P-block in the driver). */
static PyObject *wr_new_cb(PyObject *self, PyObject *args) {
    PyObject *target = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &target)) {
        return 0;
    }
    cb_fired = 0;
    PyObject *wr = PyWeakref_NewRef(target, 0);
    if (!wr) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    (void)wr_cb;
    return wr;
}

/* W5: the C callback-log count (read AFTER the driver's del +
   gc.collect()). */
static PyObject *wr_cb_fired(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyLong_FromLong(cb_fired);
}

/* W6: ClearWeakRefs over a LIVE weakrefable object — the probed CPython
   dialect is SystemError `Objects/weakrefobject.c:1015: bad argument to
   internal function` (PyErr_BadInternalCall on refcnt != 0). Prints via
   PyErr_Print. */
static PyObject *wr_clear_live(PyObject *self, PyObject *args) {
    PyObject *target = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &target)) {
        return 0;
    }
    PyObject_ClearWeakRefs(target);
    if (PyErr_Occurred()) {
        PyErr_Print();
        Py_RETURN_FALSE;
    }
    Py_RETURN_TRUE;
}

/* W7: the deallocation lifecycle — a C-minted ref over a target the
   DRIVER drops; GetRef then answers 0 with *out = NULL. Takes the
   target, mints the ref, stores it in a module global the driver reads
   back after the drop. */
static PyObject *g_stored_ref = 0;

static PyObject *wr_store(PyObject *self, PyObject *args) {
    PyObject *target = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &target)) {
        return 0;
    }
    Py_XDECREF(g_stored_ref);
    g_stored_ref = PyWeakref_NewRef(target, 0);
    if (!g_stored_ref) {
        PyErr_Print();
        Py_RETURN_FALSE;
    }
    Py_RETURN_TRUE;
}

static PyObject *wr_probe_stored(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    if (!g_stored_ref) {
        return PyUnicode_FromString("stored missing");
    }
    PyObject *got = 0;
    int rc = PyWeakref_GetRef(g_stored_ref, &got);
    char msg[64];
    snprintf(msg, sizeof(msg), "stored rc=%d null=%d", rc, got == 0);
    Py_XDECREF(got);
    return PyUnicode_FromString(msg);
}

/* D1: AddWatcher + Watch + mutation events. The callback logs
   event ids. */
static int watcher_events[16];
static int watcher_n = 0;
static int watcher_wid = -1;

static int on_dict_event(int event, PyObject *dict, PyObject *key,
                         PyObject *new_value) {
    (void)dict;
    (void)key;
    (void)new_value;
    if (watcher_n < 16) {
        watcher_events[watcher_n++] = event;
    }
    return 0;
}

static PyObject *dw_setup(PyObject *self, PyObject *args) {
    PyObject *d = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &d)) {
        return 0;
    }
    watcher_n = 0;
    watcher_wid = PyDict_AddWatcher((apx_PyDict_WatchCallback)on_dict_event);
    if (watcher_wid < 0) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    int rc = PyDict_Watch(watcher_wid, d);
    char msg[64];
    snprintf(msg, sizeof(msg), "setup wid_ok=%d watch_rc=%d", watcher_wid >= 0, rc);
    return PyUnicode_FromString(msg);
}

static PyObject *dw_events(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    char msg[160];
    size_t off = 0;
    for (int i = 0; i < watcher_n; i++) {
        off += (size_t)snprintf(msg + off, sizeof(msg) - off, "%s%d", i ? "," : "",
                                watcher_events[i]);
    }
    return PyUnicode_FromString(msg);
}

static PyObject *dw_unwatch(PyObject *self, PyObject *args) {
    PyObject *d = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &d)) {
        return 0;
    }
    PyDict_Unwatch(watcher_wid, d);
    int before = watcher_n;
    /* Post-unwatch mutations must NOT fire. */
    PyDict_SetItemString(d, "zz", PyLong_FromLong(9));
    char msg[64];
    snprintf(msg, sizeof(msg), "unwatch before=%d quiet=%d", before, watcher_n == before);
    return PyUnicode_FromString(msg);
}

/* D2: Watch over a BAD watcher id — -1 + ValueError `Invalid dict
   watcher ID -1` (probed). Prints via PyErr_Print. */
static PyObject *dw_bad_id(PyObject *self, PyObject *args) {
    PyObject *d = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &d)) {
        return 0;
    }
    int rc = PyDict_Watch(-1, d);
    int errset = PyErr_Occurred() ? 1 : 0;
    PyErr_Clear();
    char msg[64];
    snprintf(msg, sizeof(msg), "badid rc=%d errset=%d", rc, errset);
    return PyUnicode_FromString(msg);
}

/* D3: Unwatch over a never-watched dict is SILENT (probed); Unwatch(-3)
   is -1 + the same ValueError dialect. */
static PyObject *dw_unwatch_silent(PyObject *self, PyObject *args) {
    PyObject *d = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &d)) {
        return 0;
    }
    int wid = PyDict_AddWatcher((apx_PyDict_WatchCallback)on_dict_event);
    PyDict_Unwatch(wid, d); /* never watched: silent */
    int silent_err = PyErr_Occurred() ? 1 : 0;
    PyErr_Clear();
    int rc = PyDict_Unwatch(-3, d);
    int bad_err = PyErr_Occurred() ? 1 : 0;
    PyErr_Clear();
    char msg[96];
    snprintf(msg, sizeof(msg), "silent err=%d bad rc=%d err=%d", silent_err, rc, bad_err);
    return PyUnicode_FromString(msg);
}

/* A1: the arena round-trip — get, set (the same allocator back), get
   again (same fn pointers). */
static PyObject *arena_roundtrip(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObjectArenaAllocator a;
    a.ctx = 0;
    PyObject_GetArenaAllocator(&a);
    int alloc_ok = a.alloc != 0;
    int free_ok = a.free != 0;
    PyObject_SetArenaAllocator(&a);
    PyObjectArenaAllocator b;
    PyObject_GetArenaAllocator(&b);
    char msg[128];
    snprintf(msg, sizeof(msg), "arena alloc=%d free=%d same=%d", alloc_ok, free_ok,
             b.alloc == a.alloc);
    return PyUnicode_FromString(msg);
}

static PyMethodDef weakdict_functions[] = {
    {"wr_new", wr_new, 1, "NewRef + GetRef live round-trip"},
    {"wr_new_int", wr_new_int, 1, "NewRef over an int (TypeError dialect)"},
    {"wr_getref_nonref", wr_getref_nonref, 1, "GetRef over a non-weakref"},
    {"wr_new_cb", wr_new_cb, 1, "NewRef with callback=None (driver drops target)"},
    {"wr_cb_fired", wr_cb_fired, 1, "the C callback fire count"},
    {"wr_clear_live", wr_clear_live, 1, "ClearWeakRefs over a LIVE object (SystemError)"},
    {"wr_store", wr_store, 1, "mint + store a ref over the target"},
    {"wr_probe_stored", wr_probe_stored, 1, "GetRef over the stored ref"},
    {"dw_setup", dw_setup, 1, "AddWatcher + Watch"},
    {"dw_events", dw_events, 1, "the watcher event log"},
    {"dw_unwatch", dw_unwatch, 1, "Unwatch + post-unwatch silence"},
    {"dw_bad_id", dw_bad_id, 1, "Watch(-1) ValueError dialect"},
    {"dw_unwatch_silent", dw_unwatch_silent, 1, "unwatch-unwatched silent + Unwatch(-3)"},
    {"arena_roundtrip", arena_roundtrip, 1, "GetArenaAllocator/SetArenaAllocator"},
    {0, 0, 0, 0},
};

static PyModuleDef weakdict_module = {
    "weakdict",
    "Plan 10 S2 slice-3 differential extension (weakref + dict-watchers + arena)",
    -1,
    weakdict_functions,
};

static PyObject *weakdict_init(void) {
    return PyModule_Create(&weakdict_module);
}

PyObject *PyInit_weakdict(void) {
    apx_register_module_init("weakdict", weakdict_init);
    return weakdict_init();
}
