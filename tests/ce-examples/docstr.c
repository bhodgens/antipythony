/* docstr.c — T5-DOCSTR differential pin (gh #185).
 *
 * The pin: a FromSpec-created type object and a module-level C function
 * (a layout PyCFunctionObject) each receive add_docstring — the numpy
 * overrides.py / torch _torch_docs.py receiver postures — then the docs
 * are read back C-side AND Python-side.
 *
 * CPython contract (numpy _core/src/multiarray/compiled_base.c
 * arr_add_docstring): for a TYPE receiver the doc lands in tp_dict's
 * "__doc__" (the Ready-stored None slot) — so `T.__doc__` answers the exact
 * docstring. For a PyCFunction receiver the doc lands in m_ml->ml_doc — so
 * `fn.__doc__` answers it (the add_docstr(torch.abs, ...) shape whose miss
 * stopped the torch chain with "TypeError: don't know how to add docstring
 * to type ...").
 *
 * The driver carries its OWN dispatch-replica (my_add_docstring): the same
 * Py_TYPE-based arm selection numpy's arr_add_docstring performs, written
 * against raw ABI words so both arms run the identical logic. The FOREIGN
 * add_docstring faces (numpy's, torch's) are additionally covered by the
 * chain gate (t5_docstr: the old TypeError text must be gone).
 *
 * Byte-exact markers (all printed from C so ordering is runtime-independent;
 * the PY_* lines come from the probe):
 *
 *   DOCSTR-START                       (PyInit — import time)
 *   POST_TYPE_DOC doc_eq=1
 *   POST_FN_DOC doc_eq=1
 *   PY_TYPE_DOC Thing type docstring.
 *   PY_FN_DOC Thing fn docstring.
 *   DOCSTR-END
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
#include <string.h>

/* The foreign-static Ready+add face (exports_t5r4) — the genalloc pin's
   route; not in the slim header. */
int PyModule_AddType(PyObject *m, PyObject *t);
#endif

static const char g_type_doc[] = "Thing type docstring.";
static const char g_fn_doc[] = "Thing fn docstring.";

/* CPython 3.14 arm64 offsets (the table the runtime's faces use). */
#define OFF_ML_DOC      24 /* PyMethodDef { name, meth, flags, pad, doc } */
#define WORD(p, off) (*(unsigned long *)((char *)(p) + (off)))

/* Portable str check: ob_type->tp_name (+0x18 of the type) == "str". */
static int WordUnicodeCheck(PyObject *o) {
    if (o == NULL) return 0;
    unsigned long t = WORD(o, 0x8);
    if (t < 0x1000) return 0;
    unsigned long n = WORD(t, 0x18);
    if (n < 0x1000) return 0;
    return strcmp((const char *)n, "str") == 0;
}

/* The dispatch-replica: numpy arr_add_docstring's arm selection, written
   against raw ABI words so BOTH arms run the identical logic.
   TYPE receiver: ob_type is itself typed by the metatype
   (WORD(ob_type, 8) == ob_type). numpy writes tp_dict's "__doc__"; the
   portable C-API write of the same contract is the type setattr — a heap
   type's __doc__ lands in its tp_dict on CPython; on the antipythony arm
   the class-attr face parks it on the class Value. Idempotent: an equal
   doc is success (the arr_add_docstring "different docstring" contract).
   PyCFunction receiver: ob_type->tp_name == "builtin_function_or_method";
   the doc lands in m_ml->ml_doc (NULL until the first write). */
static int my_add_docstring(PyObject *obj, const char *doc) {
    unsigned long ob_type = WORD(obj, 0x8);
    if (ob_type < 0x1000) return -1;
    /* PyCFunction arm FIRST (numpy's order): ob_type->tp_name ==
       "builtin_function_or_method"; doc lands in m_ml->ml_doc (NULL until
       the first write; a different existing doc is the arr_add_docstring
       "already has a different docstring" error). */
    unsigned long tp_name_ptr = WORD(ob_type, 0x18);
    if (tp_name_ptr >= 0x1000
        && strcmp((const char *)tp_name_ptr, "builtin_function_or_method") == 0) {
        unsigned long m_ml = WORD(obj, 0x10);
        if (m_ml < 0x1000) return -1;
        unsigned long doc_word = WORD((void *)m_ml, OFF_ML_DOC);
        if (doc_word != 0) {
            return strcmp((const char *)doc_word, doc) == 0 ? 0 : -1;
        }
        WORD((void *)m_ml, OFF_ML_DOC) = (unsigned long)doc;
        return 0;
    }
    /* TYPE arm (PyObject_TypeCheck(obj, &PyType_Type)): the receiver's
       ob_type is `type` (self-typed) OR its metaclass's type is `type`.
       `type` is identified as the self-typed grand-metatype word. */
    unsigned long t1 = WORD(ob_type, 0x8);
    int is_type = 0;
    if (t1 >= 0x1000) {
        if (t1 == ob_type) {
            is_type = 1; /* Py_IS_TYPE(obj, type) */
        } else {
            unsigned long t2 = WORD(t1, 0x8);
            is_type = (t2 >= 0x1000 && WORD(t2, 0x8) == t2);
        }
    }
    if (is_type) {
        /* numpy writes tp_dict's "__doc__" None slot; the portable C-API
           write of the same contract is the type setattr — a heap type's
           __doc__ lands in its tp_dict on CPython; on the antipythony arm
           the class-attr face parks it on the class Value. Idempotent. */
        PyObject *cur = PyObject_GetAttrString(obj, "__doc__");
        if (cur != NULL && WordUnicodeCheck(cur)) {
            Py_ssize_t len = 0;
            const char *u = PyUnicode_AsUTF8AndSize(cur, &len);
            if (u != NULL && strcmp(u, doc) == 0) {
                Py_DECREF(cur);
                return 0;
            }
        }
        Py_XDECREF(cur);
        PyObject *s = PyUnicode_FromString(doc);
        if (s == NULL) return -1;
        int rc = PyObject_SetAttrString(obj, "__doc__", s);
        Py_DECREF(s);
        return rc;
    }
    return -1;
}

/* Both module fns share the body (flags 0 = the (self, args) 2-arg face;
   the fn arg is unused). */
static PyObject *mod_finish(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    printf("DOCSTR-END\n");
    fflush(stdout);
    Py_RETURN_NONE;
}

#ifdef APX_CPYTHON_BUILD
static PyMethodDef g_methods[] = {
    {"finish", mod_finish, 0x4 /* METH_NOARGS */, NULL},
    {"thing_fn", mod_finish, 0x4, NULL},
    {NULL, NULL, 0, NULL},
};

static PyType_Slot g_slots[] = {
    {0, 0},
};
/* apx_Spec4 shape (the compat rename): no embedded slots member; the
   compat FromSpec macro takes (spec, slots) and returns 0/-1, auto-
   installing the type into the current module under its bare name. */
static PyType_Spec g_spec = {
    "docstr.Thing", (int)sizeof(PyObject), 0, (unsigned long)(1u << 18),
};
static PyModuleDef g_def = {
    "docstr", NULL, -1, g_methods,
};

PyObject *PyInit_docstr(void) {
    PyObject *m = PyModule_Create(&g_def);
    if (m == NULL) return NULL;
    printf("DOCSTR-START\n");
    fflush(stdout);
    if (PyType_FromSpec(&g_spec, g_slots) != 0) {
        Py_DECREF(m);
        return NULL;
    }
    PyObject *t = PyObject_GetAttrString(m, "Thing");
    if (t == NULL) {
        Py_DECREF(m);
        return NULL;
    }
    if (PyModule_AddType(m, (PyTypeObject *)t) < 0) {
        Py_DECREF(m);
        return NULL;
    }
    /* The TYPE receiver. */
    if (my_add_docstring(t, g_type_doc) != 0) {
        Py_DECREF(m);
        return NULL;
    }
    PyObject *tdoc = PyObject_GetAttrString(t, "__doc__");
    int tdoc_eq = tdoc != NULL && WordUnicodeCheck(tdoc)
        && strcmp(PyUnicode_AsUTF8(tdoc), g_type_doc) == 0;
    Py_XDECREF(tdoc);
    printf("POST_TYPE_DOC doc_eq=%d\n", tdoc_eq);
    fflush(stdout);
    /* The PyCFunction receiver. */
    PyObject *fn = PyObject_GetAttrString(m, "thing_fn");
    if (fn == NULL) {
        Py_DECREF(m);
        return NULL;
    }
    if (my_add_docstring(fn, g_fn_doc) != 0) {
        Py_DECREF(m);
        return NULL;
    }
    PyObject *fdoc = PyObject_GetAttrString(fn, "__doc__");
    int fdoc_eq = fdoc != NULL && WordUnicodeCheck(fdoc)
        && strcmp(PyUnicode_AsUTF8(fdoc), g_fn_doc) == 0;
    Py_XDECREF(fdoc);
    Py_DECREF(fn);
    printf("POST_FN_DOC doc_eq=%d\n", fdoc_eq);
    fflush(stdout);
    Py_DECREF(t);
    return m;
}
#else /* antipythony arm */

static PyMethodDef g_methods[] = {
    {"finish", mod_finish, 0 /* (self, args) 2-arg face */, NULL},
    {"thing_fn", mod_finish, 0, NULL},
    {NULL, NULL, 0, NULL},
};

static PyType_Slot g_slots[] = {
    {0, 0},
};

/* PyType_Spec (apx header shape): name, basicsize, itemsize, flags. */
static PyType_Spec g_spec = {
    "docstr.Thing", 16, 0, (unsigned long)(1u << 18),
};

static PyModuleDef g_def = {
    "docstr", NULL, -1, g_methods,
};

PyObject *PyInit_docstr(void) {
    PyObject *m = PyModule_Create(&g_def);
    if (m == NULL) return NULL;
    printf("DOCSTR-START\n");
    fflush(stdout);
    /* The one-owner FromSpec face (macro: (spec, slots) -> long status;
       the dotted-name spec auto-installs the type into the module under
       its bare name — the same contract the compat header implements). */
    if (PyType_FromSpec(&g_spec, g_slots) < 0) {
        Py_DECREF(m);
        return NULL;
    }
    PyObject *t = PyObject_GetAttrString(m, "Thing");
    if (t == NULL) {
        printf("AP: GETATTR_THING_FAIL\n");
        fflush(stdout);
        Py_DECREF(m);
        return NULL;
    }
    if (PyModule_AddType(m, t) < 0) {
        printf("AP: ADDTYPE_FAIL\n");
        fflush(stdout);
        Py_DECREF(m);
        return NULL;
    }
    /* The TYPE receiver. */
    if (my_add_docstring(t, g_type_doc) != 0) {
        printf("AP: TYPE_DOC_FAIL\n");
        fflush(stdout);
        Py_DECREF(m);
        return NULL;
    }
    PyObject *tdoc = PyObject_GetAttrString(t, "__doc__");
    int tdoc_eq = 0;
    if (tdoc != NULL) {
        PyObject *s = PyObject_Str(tdoc);
        if (s != NULL) {
            Py_ssize_t len = 0;
            const char *u = PyUnicode_AsUTF8AndSize(s, &len);
            if (u != NULL) {
                tdoc_eq = (len == (Py_ssize_t)strlen(g_type_doc)
                           && memcmp(u, g_type_doc, (size_t)len) == 0);
            }
            Py_DECREF(s);
        }
    }
    Py_XDECREF(tdoc);
    printf("POST_TYPE_DOC doc_eq=%d\n", tdoc_eq);
    fflush(stdout);
    /* The PyCFunction receiver (the layout block from module_create). */
    PyObject *fn = PyObject_GetAttrString(m, "thing_fn");
    if (fn == NULL) {
        Py_DECREF(m);
        return NULL;
    }
    if (my_add_docstring(fn, g_fn_doc) != 0) {
        Py_DECREF(m);
        return NULL;
    }
    PyObject *fdoc = PyObject_GetAttrString(fn, "__doc__");
    int fdoc_eq = 0;
    if (fdoc != NULL) {
        PyObject *s = PyObject_Str(fdoc);
        if (s != NULL) {
            Py_ssize_t len = 0;
            const char *u = PyUnicode_AsUTF8AndSize(s, &len);
            if (u != NULL) {
                fdoc_eq = (len == (Py_ssize_t)strlen(g_fn_doc)
                           && memcmp(u, g_fn_doc, (size_t)len) == 0);
            }
            Py_DECREF(s);
        }
    }
    Py_XDECREF(fdoc);
    Py_DECREF(fn);
    printf("POST_FN_DOC doc_eq=%d\n", fdoc_eq);
    fflush(stdout);
    Py_DECREF(t);
    return m;
}
#endif
