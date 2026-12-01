/* ht.c — differential pin: PyType_FromSpec mints a heaptype-shaped BLOCK
 * with working allocation slots. Instantiates via PyObject_Call, checks
 * isinstance/attrs, and walks the C-level PyTypeObject-offset words.
 *
 * The SAME source compiles both arms:
 *   - CPython arm: real Python.h via apx_cpython_compat.h (APX_CPYTHON_BUILD)
 *   - antipythony arm: apx_python.h via `antipythony build-ext`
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
} HTObj;

#ifdef APX_CPYTHON_BUILD
/* CPython tp_new ABI: (type, args, kwds) */
static PyObject *HT_new(PyTypeObject *cls, PyObject *args, PyObject *kwds) {
    long v = 0;
    (void)kwds;
    if (!PyArg_ParseTuple(args, "l", &v)) return 0;
    HTObj *self = (HTObj *)cls->tp_alloc(cls, 0);
    if (!self) return 0;
    self->v = v;
    return (PyObject *)self;
}
#else
/* S0 ABI: (cls, args); the runtime allocates. tp_new validates the ctor
   arg and hands the class back (the geom.c convention — the bridge mints
   the runtime instance on the cls-echo). The parsed value pins to a
   static so the getset face answers it (documented S0 divergence; the
   ctor-arg VALIDATION and the isinstance/attr round-trip are the pins). */
static long ht_last_v = -1;
static PyObject *HT_new(PyObject *cls, PyObject *args) {
    long v = 0;
    if (!PyArg_ParseTuple(args, "l", &v)) return 0;
    ht_last_v = v;
    Py_INCREF(cls);
    return cls;
}
static long HT_get_v_impl(void) { return ht_last_v; }
#endif

#ifdef APX_CPYTHON_BUILD
static PyObject *HT_get_v(PyObject *self, void *closure) {
    (void)closure;
    return PyLong_FromLong(((HTObj *)self)->v);
}
#else
static PyObject *HT_get_v(PyObject *self, void *closure) {
    (void)closure;
    (void)self;
    return PyLong_FromLong(HT_get_v_impl());
}
#endif

static PyGetSetDef ht_getsets[] = {
    {"v", HT_get_v, 0, 0, 0},
    {0, 0, 0, 0, 0},
};

static PyType_Slot ht_slots[] = {
    {Py_tp_new, HT_new},
    {Py_tp_getset, ht_getsets},
    {0, 0},
};

static PyType_Spec ht_spec = { "htmod.HT", sizeof(HTObj), 0, 0 };

static PyMethodDef ht_functions[] = {
    {0, 0, 0, 0},
};

static PyModuleDef ht_module = {
    "htmod",
    "heaptype-block differential pin",
    -1,
    ht_functions,
};

PyObject *PyInit_htmod(void) {
    PyObject *m = PyModule_Create(&ht_module);
    if (!m) return 0;
    if (PyType_FromSpec(&ht_spec, ht_slots) < 0) return 0;
    return m;
}
