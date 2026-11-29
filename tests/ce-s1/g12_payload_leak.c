/*
 * g12_payload_leak.c — G12 proof extension (leaf 04-capi-lifecycle).
 *
 * The finding: the tp_basicsize-sized C payload block malloc'd by
 * payloads::payload_alloc was NEVER freed (payload_take had zero call sites),
 * and — after cluster 03 made value_conv READ the ce->runtime value map
 * instead of taking from it — the parked strong Value in value_map.rs was
 * never released either. Every instance therefore retained
 *   tp_basicsize bytes (C block) + one runtime object (value_map + registry)
 * forever, so RSS grew linearly with the instance count.
 *
 * Big: tp_basicsize 4096. Small: tp_basicsize 0 (value_map half only).
 * Both are the SAME runtime entity; only the C block differs (so
 * RSS(Big) - RSS(Small) isolates the block leak, and RSS(Small) - control
 * isolates the value-map retention).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#include "apx_python.h"

static PyObject *Big_new(PyObject *cls, PyObject *args) {
    (void)args;
    Py_IncRef(cls);
    return cls;
}
static int Big_init(PyObject *self, PyObject *args, PyObject *kwds) {
    char *p;
    (void)args;
    (void)kwds;
    p = (char *)ApxInstancePayload(self);
    if (!p) {
        PyErr_SetString(PyExc_SystemError, "no payload block");
        return -1;
    }
    p[0] = 1;
    return 0;
}
static PyObject *has_payload(PyObject *s, PyObject *a) {
    PyObject *o = 0;
    (void)s;
    if (!PyArg_ParseTuple(a, "O", &o)) return 0;
    return PyLong_FromLong(ApxInstancePayload(o) != 0);
}

/* Receiver-side probe: `self` is a minted CeInstance handle (mint_slf), so
 * ApxInstancePayload resolves the block the runtime allocated at tp_new. */
static PyObject *attached(PyObject *self, PyObject *a) {
    (void)a;
    return PyLong_FromLong(ApxInstancePayload(self) != 0);
}
static PyObject *Small_new(PyObject *cls, PyObject *args) {
    (void)args;
    Py_IncRef(cls);
    return cls;
}

static PyMethodDef g12_methods[] = {
    {"has_payload", has_payload, 1, "does this instance carry a C block?"},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g12_module = {"g12_payload_leak", NULL, -1, g12_methods};

static PyMethodDef big_methods[] = {
    {"attached", attached, 1, "payload block present?"},
    {NULL, NULL, 0, NULL},
};

static PyType_Slot big_slots[] = {
    {Py_tp_new, Big_new}, {Py_tp_init, Big_init}, {Py_tp_methods, big_methods}, {0, 0}};
static PyType_Slot small_slots[] = {{Py_tp_new, Small_new}, {0, 0}};
static PyType_Spec big_spec = {"g12_payload_leak.Big", 4096, 0, 0};
static PyType_Spec small_spec = {"g12_payload_leak.Small", 0, 0, 0};
/* Slope control: same construction path as Big with a small block, so the
 * per-instance cost can be attributed to tp_basicsize rather than to tp_init. */
static PyType_Slot mid_slots[] = {
    {Py_tp_new, Big_new}, {Py_tp_init, Big_init}, {Py_tp_methods, big_methods}, {0, 0}};
static PyType_Spec mid_spec = {"g12_payload_leak.Mid", 512, 0, 0};

static PyObject *g12_init(void) {
    PyObject *m = PyModule_Create(&g12_module);
    if (!m) return 0;
    if (PyType_FromSpec(&big_spec, big_slots) < 0) return 0;
    if (PyType_FromSpec(&small_spec, small_slots) < 0) return 0;
    if (PyType_FromSpec(&mid_spec, mid_slots) < 0) return 0;
    return m;
}

PyObject *PyInit_g12_payload_leak(void) {
    apx_register_module_init("g12_payload_leak", g12_init);
    return g12_init();
}
