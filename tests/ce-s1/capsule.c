/*
 * capsule.c — the Plan 10 S2 slice-2 differential extension: the capsule
 * tier. Consumes the PyCapsule C-API surface via PyCapsule_New /
 * GetPointer / IsValid / Get{Destructor,Context,Name} /
 * Set{Destructor,Context,Name}, and drives the Python-visible lifecycle
 * (IsValid truthiness, destructor-fired-on-GC via a C-minted capsule the
 * driver drops).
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

static char payload_buf[16];

/* cap_new(name) -> "ok <name>": PyCapsule_New over a static payload +
   the immediate IsValid/GetName/GetContext round-trip. */
static PyObject *cap_new(PyObject *self, PyObject *args) {
    PyObject *nameobj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &nameobj)) {
        return 0;
    }
    const char *name = 0;
    if (nameobj != Py_None && nameobj != 0) {
        name = PyUnicode_AsUTF8(nameobj);
        if (!name) {
            return 0;
        }
    }
    PyObject *c = PyCapsule_New((void *)payload_buf, name, 0);
    if (!c) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    char msg[128];
    snprintf(msg, sizeof(msg), "ok valid=%d name=%s ctx=%d dtor=%d",
             PyCapsule_IsValid(c, name), PyCapsule_GetName(c) ? PyCapsule_GetName(c) : "(null)",
             PyCapsule_GetContext(c) == 0, PyCapsule_GetDestructor(c) == 0);
    Py_DECREF(c);
    return PyUnicode_FromString(msg);
}

/* cap_null_name() -> the NULL-name capsule round-trip (GetName NULL,
   IsValid matches NULL only, GetPointer(NULL) works). */
static PyObject *cap_null_name(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, 0, 0);
    if (!c) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    const char *n = PyCapsule_GetName(c);
    void *p = PyCapsule_GetPointer(c, 0);
    char msg[128];
    snprintf(msg, sizeof(msg), "null valid_null=%d valid_named=%d name_null=%d ptr_ok=%d",
             PyCapsule_IsValid(c, 0), PyCapsule_IsValid(c, "any"), n == 0, p == (void *)payload_buf);
    Py_DECREF(c);
    return PyUnicode_FromString(msg);
}

/* cap_getptr(name, want) -> the GetPointer dialect probe (ok pointer /
   incorrect-name ValueError / invalid-object ValueError). */
static PyObject *cap_getptr(PyObject *self, PyObject *args) {
    PyObject *nameobj = 0;
    PyObject *wantobj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "OO", &nameobj, &wantobj)) {
        return 0;
    }
    const char *name = 0;
    const char *want = 0;
    if (nameobj != Py_None) {
        name = PyUnicode_AsUTF8(nameobj);
    }
    if (wantobj != Py_None) {
        want = PyUnicode_AsUTF8(wantobj);
    }
    PyObject *c = PyCapsule_New((void *)payload_buf, name, 0);
    if (!c) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    void *p = PyCapsule_GetPointer(c, want);
    PyObject *out;
    if (PyErr_Occurred()) {
        PyErr_Print();
        out = PyUnicode_FromString("err");
    } else {
        char msg[64];
        snprintf(msg, sizeof(msg), "ptr=%d", p == (void *)payload_buf);
        out = PyUnicode_FromString(msg);
    }
    Py_DECREF(c);
    return out;
}

/* cap_invalid_obj() -> the getter/setter dialects over a NON-capsule
   (probed CPython: ValueError 'PyCapsule_<op> called with invalid
   PyCapsule object', NOT TypeError). Prints 8 error classes. */
static PyObject *cap_invalid_obj(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *not_a_capsule = PyLong_FromLong(42);
    /* GetPointer */
    (void)PyCapsule_GetPointer(not_a_capsule, "x");
    PyObject *c1 = PyErr_Occurred() ? PyUnicode_FromString("") : 0;
    PyErr_Print();
    (void)c1;
    /* GetName */
    (void)PyCapsule_GetName(not_a_capsule);
    PyErr_Print();
    /* GetContext */
    (void)PyCapsule_GetContext(not_a_capsule);
    PyErr_Print();
    /* SetContext */
    (void)PyCapsule_SetContext(not_a_capsule, 0);
    PyErr_Print();
    /* GetDestructor */
    (void)PyCapsule_GetDestructor(not_a_capsule);
    PyErr_Print();
    /* SetDestructor */
    (void)PyCapsule_SetDestructor(not_a_capsule, 0);
    PyErr_Print();
    /* SetName */
    (void)PyCapsule_SetName(not_a_capsule, "x");
    PyErr_Print();
    /* IsValid never raises */
    int v = PyCapsule_IsValid(not_a_capsule, "x");
    Py_DECREF(not_a_capsule);
    return PyLong_FromLong(v);
}

/* cap_new_null() -> PyCapsule_New(NULL, ...) ValueError dialect. */
static PyObject *cap_new_null(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *c = PyCapsule_New(0, "n", 0);
    if (!c) {
        PyErr_Print();
        return PyBool_FromLong(0);
    }
    Py_DECREF(c);
    return PyBool_FromLong(1);
}

/* cap_context(name) -> SetContext/GetContext round-trip (probes a
   sentinel pointer value). */
static PyObject *cap_context(PyObject *self, PyObject *args) {
    PyObject *nameobj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &nameobj)) {
        return 0;
    }
    const char *name = nameobj == Py_None ? 0 : PyUnicode_AsUTF8(nameobj);
    PyObject *c = PyCapsule_New((void *)payload_buf, name, 0);
    if (!c) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    int rc = PyCapsule_SetContext(c, (void *)0x1234);
    void *ctx = PyCapsule_GetContext(c);
    char msg[64];
    snprintf(msg, sizeof(msg), "ctx rc=%d got=%d", rc, ctx == (void *)0x1234);
    Py_DECREF(c);
    return PyUnicode_FromString(msg);
}

/* cap_setname() -> SetName over a NAMED capsule (rename) + over a
   NULL-name capsule (probed: legal — the capsule becomes named). */
static PyObject *cap_setname(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, "first", 0);
    if (!c) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    int rc1 = PyCapsule_SetName(c, "second");
    const char *n1 = PyCapsule_GetName(c);
    char msg[160];
    snprintf(msg, sizeof(msg), "rename rc=%d name=%s valid2=%d", rc1,
             n1 ? n1 : "(null)", PyCapsule_IsValid(c, "second"));
    Py_DECREF(c);
    PyObject *c2 = PyCapsule_New((void *)payload_buf, 0, 0);
    if (!c2) {
        PyErr_Print();
        return PyUnicode_FromString(msg);
    }
    int rc2 = PyCapsule_SetName(c2, "now-named");
    const char *n2 = PyCapsule_GetName(c2);
    size_t len = strlen(msg);
    snprintf(msg + len, sizeof(msg) - len, " | nullname rc=%d name=%s", rc2,
             n2 ? n2 : "(null)");
    Py_DECREF(c2);
    return PyUnicode_FromString(msg);
}

/* The destructor log (module static; the driver reads it via cap_dtor_fired). */
static int dtor_fired = 0;
static const char *dtor_seen_name = "(none)";

static void probe_dtor(PyObject *capsule) {
    (void)capsule;
    dtor_fired++;
}

/* cap_dtor(name) -> a capsule WITH a destructor; the DRIVER drops it
   (del c; gc.collect()) so the destructor lands on the runtime's dealloc
   path, not inside this C call. */
static PyObject *cap_dtor(PyObject *self, PyObject *args) {
    PyObject *nameobj = 0;
    (void)self;
    if (!PyArg_ParseTuple(args, "O", &nameobj)) {
        return 0;
    }
    const char *name = nameobj == Py_None ? 0 : PyUnicode_AsUTF8(nameobj);
    dtor_fired = 0;
    dtor_seen_name = name;
    PyObject *c = PyCapsule_New((void *)payload_buf, name, (void *)&probe_dtor);
    if (!c) {
        PyErr_Print();
        Py_RETURN_NONE;
    }
    int get_ok = PyCapsule_GetDestructor(c) == (void *)&probe_dtor;
    int rc = PyCapsule_SetDestructor(c, (void *)&probe_dtor);
    char msg[96];
    snprintf(msg, sizeof(msg), "dtor get=%d set_rc=%d fired_before=%d", get_ok, rc,
             dtor_fired);
    /* Return the capsule to Python (the driver owns the drop). */
    (void)dtor_seen_name;
    return c;
}

/* cap_dtor_fired() -> the destructor fire count (read AFTER the driver's
   del + gc.collect()). */
static PyObject *cap_dtor_fired(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyLong_FromLong(dtor_fired);
}

/* cap_check() -> CheckExact over a real capsule + an int. */
static PyObject *cap_check(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, "chk", 0);
    int a = PyCapsule_CheckExact(c);
    int b = PyCapsule_CheckExact(PyLong_FromLong(1));
    Py_DECREF(c);
    return PyLong_FromLong(a * 10 + b);
}

static PyMethodDef capsule_functions[] = {
    {"cap_new", cap_new, 1, "New + IsValid/GetName/GetContext round-trip"},
    {"cap_null_name", cap_null_name, 1, "NULL-name capsule surface"},
    {"cap_getptr", cap_getptr, 1, "GetPointer dialect probe"},
    {"cap_invalid_obj", cap_invalid_obj, 1, "getter/setter invalid-capsule dialects"},
    {"cap_new_null", cap_new_null, 1, "New(NULL) ValueError dialect"},
    {"cap_context", cap_context, 1, "SetContext/GetContext round-trip"},
    {"cap_setname", cap_setname, 1, "SetName rename + null-name adopt"},
    {"cap_dtor", cap_dtor, 1, "capsule WITH destructor (driver drops it)"},
    {"cap_dtor_fired", cap_dtor_fired, 1, "destructor fire count"},
    {"cap_check", cap_check, 1, "CheckExact probe"},
    {0, 0, 0, 0},
};

static PyModuleDef capsule_module = {
    "capsule",
    "Plan 10 S2 capsule-tier differential extension",
    -1,
    capsule_functions,
};

static PyObject *capsule_init(void) {
    return PyModule_Create(&capsule_module);
}

PyObject *PyInit_capsule(void) {
    apx_register_module_init("capsule", capsule_init);
    return capsule_init();
}
