/* genalloc.c — T5-GENALLOC differential pin (gh #182).
 *
 * The pin: a module registers a STATIC CPython-layout type object (the
 * libtorch __DATA dialect — tp_alloc/tp_init/tp_free zeroed, exactly the
 * un-Ready'd torch._C.Generator posture) through PyModule_AddType, then
 * reads the allocation family back and allocates THROUGH the +0x130 slot
 * (the THPGenerator_initDefaultGenerator+40 `ldr x8,[x0,#0x130]; blr x8`
 * call shape).
 *
 * CPython 3.14 contract (Modules/moduleobject.c): PyModule_AddType runs
 * PyType_Ready FIRST, and Ready's slot inheritance fills tp_alloc/tp_init/
 * tp_free from tp_base. Byte-exact stdout (all markers printed from C so
 * the ordering is runtime-independent):
 *
 *   GENALLOC-START        (printed by PyInit — import time)
 *   POST_ADDTYPE ...      (printed by alloc_via_slot — the readback)
 *   TP_ALLOC_OK ...       (the through-slot allocation result)
 *   GENALLOC-END          (printed by finish)
 *
 * The SAME source compiles both arms:
 *   - CPython arm: real Python.h via apx_cpython_compat.h (APX_CPYTHON_BUILD)
 *   - antipythony arm: apx_python.h via `antipythony build-ext`
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#include <string.h>
#include <stdio.h>
#else
#include "apx_python.h"
#include <stdio.h>

/* PyModule_AddType — the foreign-static Ready+add face (exports_t5r4). */
int PyModule_AddType(PyObject *m, PyObject *t);
#endif

static PyObject *g_thing_type_ptr = NULL;
static const char g_tp_name[] = "genalloc.Thing";

#ifdef APX_CPYTHON_BUILD
/* The static type image (the compiled-in __DATA block dialect). */
static unsigned char g_static_type_image[1024];
#endif

static void print_start(void) {
    printf("GENALLOC-START\n");
    fflush(stdout);
}

#ifdef APX_CPYTHON_BUILD
/* Post-AddType readback + allocate through the seeded slot. */
static PyObject *mod_alloc_via_slot(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyTypeObject *t = (PyTypeObject *)g_thing_type_ptr;
    printf("POST_ADDTYPE alloc=%d new=%d init_nonnull=%d free_nonnull=%d\n",
           t->tp_alloc != NULL, t->tp_new != NULL,
           t->tp_init != NULL, t->tp_free != NULL);
    fflush(stdout);
    if (t->tp_alloc == NULL) {
        printf("TP_ALLOC_NULL\n");
        fflush(stdout);
        Py_RETURN_NONE;
    }
    PyObject *obj = t->tp_alloc(t, 0);
    if (obj == NULL) {
        printf("TP_ALLOC_FAILED\n");
        fflush(stdout);
        Py_RETURN_NONE;
    }
    printf("TP_ALLOC_OK ob_type_same=%d\n", Py_TYPE(obj) == (PyTypeObject *)g_thing_type_ptr);
    fflush(stdout);
    Py_DECREF(obj);
    Py_RETURN_NONE;
}

static PyObject *mod_finish(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    printf("GENALLOC-END\n");
    fflush(stdout);
    Py_RETURN_NONE;
}

static PyMethodDef g_methods[] = {
    {"alloc_via_slot", mod_alloc_via_slot, METH_NOARGS, NULL},
    {"finish", mod_finish, METH_NOARGS, NULL},
    {NULL, NULL, 0, NULL},
};

static PyTypeObject g_static_type_tpl;

static PyModuleDef g_def = {
    /* PyModuleDef_HEAD_INIT expands to the full object header (CPython);
       designated members keep the brace-count honest across both arms. */
    .m_name = "genalloc",
    .m_doc = NULL,
    .m_size = -1,
    .m_methods = g_methods,
};

PyMODINIT_FUNC PyInit_genalloc(void) {
    memset(g_static_type_image, 0, sizeof(g_static_type_image));
    memcpy(g_static_type_image, &g_static_type_tpl, sizeof(PyTypeObject));
    /* The un-Ready'd static posture: the allocation family is ZERO (the
       torch._C.Generator image before Ready). tp_name points at static
       storage. tp_basicsize: a plausible instance size. */
    PyTypeObject *t = (PyTypeObject *)g_static_type_image;
    t->tp_name = g_tp_name;
    t->tp_basicsize = sizeof(PyObject) + sizeof(long);
    t->tp_flags = Py_TPFLAGS_DEFAULT | Py_TPFLAGS_BASETYPE;
    t->tp_base = &PyBaseObject_Type;
    PyObject *type_obj = (PyObject *)t;
    Py_INCREF(type_obj);
    g_thing_type_ptr = type_obj;

    PyObject *m = PyModule_Create(&g_def);
    if (m == NULL) return NULL;
    /* CPython: AddType runs PyType_Ready FIRST — the contract under test. */
    if (PyModule_AddType(m, (PyTypeObject *)type_obj) < 0) {
        Py_DECREF(m);
        return NULL;
    }
    print_start();
    return m;
}
#else /* antipythony arm */

/* The CPython 3.14 arm64 PyTypeObject slot offsets (offsetof-probed; the
   same table the runtime's foreign-static face uses). */
#define OFF_TP_FLAGS    0xa8
#define OFF_TP_INIT     0x128
#define OFF_TP_ALLOC    0x130
#define OFF_TP_NEW      0x138
#define OFF_TP_FREE     0x140
#define TP_WORD(t, off) (*(unsigned long *)((char *)(t) + (off)))

static PyObject *mod_alloc_via_slot(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *t = g_thing_type_ptr;
    printf("POST_ADDTYPE alloc=%d new=%d init_nonnull=%d free_nonnull=%d\n",
           TP_WORD(t, OFF_TP_ALLOC) != 0,
           TP_WORD(t, OFF_TP_NEW) != 0,
           TP_WORD(t, OFF_TP_INIT) != 0,
           TP_WORD(t, OFF_TP_FREE) != 0);
    fflush(stdout);
    unsigned long alloc = TP_WORD(t, OFF_TP_ALLOC);
    if (alloc == 0) {
        printf("TP_ALLOC_NULL\n");
        fflush(stdout);
        Py_RETURN_NONE;
    }
    /* Call through the +0x130 slot — the THPGenerator_initDefaultGenerator
       call shape (type, 0). */
    PyObject *(*alloc_fn)(PyObject *, long) = (PyObject *(*)(PyObject *, long))alloc;
    PyObject *obj = alloc_fn(t, 0);
    if (obj == NULL) {
        printf("TP_ALLOC_FAILED\n");
        fflush(stdout);
        Py_RETURN_NONE;
    }
    /* The GenericAlloc contract: the block's ob_type (+0x8) is THE TYPE the
       slot was called with. */
    unsigned long ob_type = *(unsigned long *)((char *)obj + 0x8);
    printf("TP_ALLOC_OK ob_type_same=%d\n", ob_type == (unsigned long)t);
    fflush(stdout);
    Py_DECREF(obj);
    Py_RETURN_NONE;
}

static PyObject *mod_finish(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    printf("GENALLOC-END\n");
    fflush(stdout);
    Py_RETURN_NONE;
}

static PyMethodDef g_methods[] = {
    {"alloc_via_slot", mod_alloc_via_slot, 0 /* (self, args) 2-arg face */, NULL},
    {"finish", mod_finish, 0, NULL},
    {NULL, NULL, 0, NULL},
};

static PyModuleDef g_def = {
    "genalloc",
    NULL,
    -1,
    g_methods,
};

PyObject *PyInit_genalloc(void) {
    /* The STATIC type object: a zeroed CPython-layout block in this image's
       data segment (the libtorch __DATA dialect) — tp_name set, the
       allocation family zero. tp_base left zero: CPython's Ready defaults
       it to object; the runtime's foreign-static Ready face does the same. */
    static unsigned char image[512];
    for (int i = 0; i < 512; i++) image[i] = 0;
    *(const char **)(image + 0x18) = g_tp_name;         /* tp_name */
    *(unsigned long *)(image + 0x20) = 24;              /* tp_basicsize */
    *(unsigned long *)(image + OFF_TP_FLAGS) = (1UL << 18) | (1UL << 31);
    PyObject *type_obj = (PyObject *)image;
    g_thing_type_ptr = type_obj;

    PyObject *m = PyModule_Create(&g_def);
    if (m == NULL) return NULL;
    /* CPython: AddType runs PyType_Ready FIRST — the contract under test. */
    if (PyModule_AddType(m, (PyTypeObject *)type_obj) < 0) {
        Py_DECREF(m);
        return NULL;
    }
    print_start();
    return m;
}
#endif
