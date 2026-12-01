/* entries.c — T5 __entries__ differential pin (gh #84).
 *
 * A C driver does the pybind enum_base::init shape against a PyType_FromSpec
 * type: PyObject_SetAttrString(cls, "__entries", dict), member attr writes,
 * then reads back dict entries = attr(__entries) and len()s it. The class
 * dict-attr face must round-trip byte-exact with CPython 3.14.7.
 *
 * The SAME source compiles both arms:
 *   - CPython arm: real Python.h via apx_cpython_compat.h (APX_CPYTHON_BUILD)
 *   - antipythony arm: apx_python.h via `antipythony build-ext`
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#include <stdio.h>
#endif

typedef struct {
#ifdef APX_CPYTHON_BUILD
    PyObject_HEAD
#endif
    long v;
} EOObj;

#ifdef APX_CPYTHON_BUILD
static PyObject *EO_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    (void)kwds;
    long v = 0;
    if (!PyArg_ParseTuple(args, "l", &v)) return 0;
    EOObj *self = (EOObj *)cls->tp_alloc(cls, 0);
    if (!self) return 0;
    self->v = v;
    return (PyObject *)self;
}
#else
/* S0 ABI: the bridge mints the instance on the cls-echo (heaptype.c
   convention). The ctor-arg VALIDATION is the pin. */
static PyObject *EO_new(PyObject *cls, PyObject *args) {
    long v = 0;
    if (!PyArg_ParseTuple(args, "l", &v)) return 0;
    Py_INCREF(cls);
    return cls;
}
#endif

static PyType_Slot eo_slots[] = {
    {Py_tp_new, EO_new},
    {0, 0},
};

static PyType_Spec eo_spec = { "entriesmod.EO", sizeof(EOObj), 0, 0 };

static PyMethodDef eo_functions[] = {
    {0, 0, 0, 0},
};

static PyModuleDef eo_module = { "entriesmod", "entries differential pin", -1, eo_functions };

PyObject *PyInit_entriesmod(void) {
    PyObject *m = PyModule_Create(&eo_module);
    if (!m) return 0;
    if (PyType_FromSpec(&eo_spec, eo_slots) < 0) return 0;
    PyObject *cls = PyObject_GetAttrString(m, "EO");
    if (!cls) return 0;

    /* pybind enum_base::init, verbatim shape:
       m_base.attr("__entries") = dict();  value(): entries[name] = pair */
    PyObject *d = PyDict_New();
    if (!d) return 0;
    if (PyObject_SetAttrString(cls, "__entries", d) < 0) {
        PyErr_Print();
        fprintf(stdout, "SET __entries FAILED\n");
    } else {
        fprintf(stdout, "SET __entries OK\n");
    }
    /* enum_base::value: entries[name] = (value, doc) + m_base.attr(name) = v */
    PyObject *v1 = PyLong_FromLong(1);
    PyObject *pair = PyTuple_Pack(2, v1, Py_None);
    PyObject *key1 = PyUnicode_FromString("RED");
    PyDict_SetItem(d, key1, pair);
    int setmem = PyObject_SetAttrString(cls, "RED", v1);
    fprintf(stdout, "SET member RED %s\n", setmem == 0 ? "FAILED" : "OK");
    if (setmem < 0) PyErr_Print();
    Py_DECREF(key1);
    Py_DECREF(pair);
    Py_DECREF(v1);

    /* enum_base::value read-back: dict entries = m_base.attr("__entries") */
    PyObject *back = PyObject_GetAttrString(cls, "__entries");
    if (!back) {
        PyErr_Print();
        fprintf(stdout, "GET __entries FAILED\n");
    } else {
        fprintf(stdout, "GET __entries OK len=%ld\n", (long)PyDict_Size(back));
        PyObject *k = PyUnicode_FromString("RED");
        PyObject *got = PyDict_GetItemWithError(back, k);
        Py_DECREF(k);
        if (got) {
            fprintf(stdout, "READBACK RED\n");
        } else {
            PyErr_Clear();
            fprintf(stdout, "READBACK MISS\n");
        }
        Py_DECREF(back);
    }

    /* the sibling class-attr names the same walk touches (gh #84 audit):
       __members__ is ABSENT until set — the miss dialect must match. */
    PyObject *mem = PyObject_GetAttrString(cls, "__members__");
    if (!mem) {
        PyObject *etype, *evalue, *etb;
        PyErr_Fetch(&etype, &evalue, &etb);
        const char *msg = "??";
        if (evalue) {
            msg = PyUnicode_AsUTF8(PyObject_Str(evalue));
        }
        fprintf(stdout, "GET __members__ FAILED: %s\n", msg ? msg : "??");
        Py_XDECREF(etype);
        Py_XDECREF(evalue);
        Py_XDECREF(etb);
    } else {
        fprintf(stdout, "GET __members__ OK\n");
        Py_DECREF(mem);
    }

    /* python-visible re-read happens in entries_probe.py after import. */
    Py_DECREF(cls);
    Py_DECREF(d);
    return m;
}
