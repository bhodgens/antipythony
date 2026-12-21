/*
 * _pydantic_core.c — the NESTED native-face shim (gh #438 stage 1).
 *
 * Real-package parity: pydantic_core on PyPI is a PURE-PYTHON package
 * (`__init__.py` + `core_schema.py`, staged pure at
 * t3chat/deps_pure/pydantic_core/) wrapping ONE native member
 * `_pydantic_core`. The trunk probe registered the WHOLE `pydantic_core`
 * as a single C extension, which SHADOWED the staged pure members
 * (pc.__file__ None, MISSING an exception class not a Sentinel instance —
 * the t4-prepwalls.md shadow finding). This source registers ONLY the
 * nested `pydantic_core._pydantic_core` via the ce dotted seam
 * (ce_bridge.rs ext_seam_exists / module_registered; the dotted import
 * walk's extension_candidate finds `_pydantic_core.so` INSIDE the package
 * dir and PEP-489-shortnames the init to PyInit__pydantic_core).
 *
 * Top-level `import pydantic_core` then executes the pure __init__.py,
 * which does `from ._pydantic_core import (...)` — the 21 names below —
 * and defines MISSING = typing_extensions.Sentinel('MISSING') for real.
 *
 * The .so MUST NOT be reachable as a bare top-level candidate
 * (APX_EXT_DIR/cwd/script_dir `libpydantic_core.so`/`pydantic_core.so`):
 * the importer's native_ce_module arm runs BEFORE the file finder and a
 * top-level registration would re-create the shadow. Staging ships it
 * inside the package dir only.
 *
 * Sentinel posture (carried from the top-level probe, stage-2 to fix):
 * PydanticUndefined rides as a once-minted exception CLASS — `is`
 * identity-compares correctly (the only import-chain use), type()/repr()
 * checks vs the real PydanticUndefinedType INSTANCE diverge. Documented,
 * not hidden.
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

/* ------------------------------------------------------------------ */
/* Small C helpers (same dialect as the top-level probe)               */
/* ------------------------------------------------------------------ */

#ifndef apx_TypeName
#define apx_TypeName(o) apx_DisplayTypeName((PyObject *)(o))
#endif

static int is_dict(PyObject *o) {
    return o && strcmp(apx_TypeName(o), "dict") == 0;
}

static int is_str(PyObject *o) {
    return o && strcmp(apx_TypeName(o), "str") == 0;
}

/* The trailing kwargs dict on a ce call (bridge forwarding contract). */
static PyObject *kwd_dict(PyObject *args) {
    Py_ssize_t n = PyTuple_Size(args);
    if (n >= 1) {
        PyObject *last = PyTuple_GetItem(args, n - 1);
        if (is_dict(last)) {
            return last;
        }
    }
    return 0;
}

/* ------------------------------------------------------------------ */
/* Module fns the pure __init__.py re-exports                          */
/* ------------------------------------------------------------------ */

static PyObject *fn_to_jsonable_python(PyObject *self, PyObject *args) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError,
                        "to_jsonable_python expected a value");
        return 0;
    }
    PyObject *value = PyTuple_GetItem(args, 0);
    Py_INCREF(value);
    return value;
}

static PyObject *pc_json_dumps(PyObject *value) {
    PyObject *jm = PyImport_Import(PyUnicode_FromString("json"));
    if (!jm) return 0;
    PyObject *dumps = PyObject_GetAttrString(jm, "dumps");
    Py_DECREF(jm);
    if (!dumps) return 0;
    PyObject *empty = PyTuple_New(0);
    if (!empty) {
        Py_DECREF(dumps);
        return 0;
    }
    PyObject *out = PyObject_Call(dumps, empty, 0);
    (void)value;
    Py_DECREF(dumps);
    Py_DECREF(empty);
    return out;
}

static PyObject *fn_to_json(PyObject *self, PyObject *args) {
    PyObject *v = fn_to_jsonable_python(self, args);
    if (!v) return 0;
    PyObject *out = pc_json_dumps(v);
    Py_DECREF(v);
    return out;
}

/* from_json(value, schema) — stage-3 owns real parsing; the import chain
   never calls it (pydantic wraps it behind validator objects). */
static PyObject *fn_from_json(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyErr_SetString(PyExc_NotImplementedError,
                    "pydantic_core shim: from_json");
    return 0;
}

/* ------------------------------------------------------------------ */
/* SchemaValidator / SchemaSerializer (store-kwargs posture, carried    */
/* verbatim from the top-level probe; bands 2-3 deepen)                */
/* ------------------------------------------------------------------ */

static PyObject *sv_validate_python(PyObject *self, PyObject *args) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError,
                        "validate_python expected the input data");
        return 0;
    }
    PyObject *value = PyTuple_GetItem(args, 0);
    PyObject *self_instance = 0;
    PyObject *kw = kwd_dict(args);
    if (kw) {
        self_instance = PyDict_GetItemString(kw, "self_instance");
    }
    if (self_instance && !is_dict(value)) {
        PyErr_SetString(PyExc_TypeError,
                        "validate_python: input must be a dict");
        return 0;
    }
    if (self_instance) {
        PyObject *keys = PyDict_Keys(value);
        if (!keys) return 0;
        PyObject *fs = PySet_New(0);
        if (!fs) {
            Py_DECREF(keys);
            return 0;
        }
        Py_ssize_t kn = PyList_Size(keys);
        for (Py_ssize_t i = 0; i < kn; i++) {
            PyObject *k = PyList_GetItem(keys, i);
            PyObject *v = PyDict_GetItem(value, k);
            PySet_Add(fs, k);
            PyObject_SetAttr(self_instance, k, v);
        }
        Py_DECREF(keys);
        PyObject_SetAttrString(self_instance, "__pydantic_fields_set__", fs);
        Py_DECREF(fs);
        PyObject *none_v = Py_None;
        Py_INCREF(none_v);
        PyObject_SetAttrString(self_instance, "__pydantic_extra__", none_v);
        PyObject_SetAttrString(self_instance, "__pydantic_private__", none_v);
        Py_DECREF(none_v);
        Py_INCREF(self_instance);
        return self_instance;
    }
    Py_INCREF(value);
    return value;
}

static PyObject *sv_validate_assignment(PyObject *self, PyObject *args) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (n >= 3) {
        PyObject *inst = PyTuple_GetItem(args, 0);
        PyObject *name = PyTuple_GetItem(args, 1);
        PyObject *value = PyTuple_GetItem(args, 2);
        PyObject_SetAttr(inst, name, value);
        Py_INCREF(inst);
        return inst;
    }
    Py_RETURN_NONE;
}

static PyObject *sv_isinstance_python(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *tv = Py_True;
    Py_INCREF(tv);
    return tv;
}

static PyObject *sv_iter_errors(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    return PyList_New(0);
}

static PyMethodDef validator_methods[] = {
    {"validate_python", sv_validate_python, 1, 0},
    {"validate_json", sv_validate_python, 1, 0},
    {"validate_strings", sv_validate_python, 1, 0},
    {"validate_assignment", sv_validate_assignment, 1, 0},
    {"isinstance_python", sv_isinstance_python, 1, 0},
    {"isinstance_json", sv_isinstance_python, 1, 0},
    {"iter_errors", sv_iter_errors, 1, 0},
    {0, 0, 0, 0},
};

/* Store ctor args as instance attrs (schema/config posture). */
static int store_init(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)kwds;
    Py_ssize_t n = PyTuple_Size(args);
    if (n >= 1) {
        PyObject *schema = PyTuple_GetItem(args, 0);
        if (PyObject_SetAttrString(self, "schema", schema) < 0) {
            PyErr_Clear();
        }
    }
    return 0;
}

static PyObject *ser_to_python(PyObject *self, PyObject *args) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError, "to_python expected the model");
        return 0;
    }
    PyObject *value = PyTuple_GetItem(args, 0);
    PyObject *d = PyObject_GetAttrString(value, "__dict__");
    if (!d) {
        PyErr_Clear();
        Py_INCREF(value);
        return value;
    }
    return d;
}

static PyObject *ser_to_json(PyObject *self, PyObject *args) {
    PyObject *d = ser_to_python(self, args);
    if (!d) return 0;
    PyObject *out = pc_json_dumps(d);
    Py_DECREF(d);
    return out;
}

static PyMethodDef serializer_methods[] = {
    {"to_python", ser_to_python, 1, 0},
    {"to_json", ser_to_json, 1, 0},
    {"to_python_with_info", ser_to_python, 1, 0},
    {0, 0, 0, 0},
};

static PyType_Slot validator_slots[] = {
    {Py_tp_init, store_init},
    {Py_tp_methods, validator_methods},
    {0, 0},
};

static PyType_Slot serializer_slots[] = {
    {Py_tp_init, store_init},
    {Py_tp_methods, serializer_methods},
    {0, 0},
};

/* Url/MultiHostUrl: identity posture (returns the input string). */
static PyObject *url_new(PyObject *cls, PyObject *args) {
    (void)cls;
    Py_ssize_t n = PyTuple_Size(args);
    if (n >= 1) {
        PyObject *s = PyTuple_GetItem(args, 0);
        Py_INCREF(s);
        return s;
    }
    return PyUnicode_FromString("");
}

static PyType_Slot url_slots[] = {
    {Py_tp_new, url_new},
    {0, 0},
};

static PyType_Slot plain_empty_slots[] = {{0, 0}};

/* Add a FromSpec type; the dotted-name route installs it into the
   REGISTERED pydantic_core._pydantic_core ns under the bare name. */
static int add_type(const char *full_name, PyType_Slot *slots) {
    PyType_Spec spec = {full_name, 0, 0, 0};
    return PyType_FromSpec(&spec, slots);
}

/* ------------------------------------------------------------------ */
/* _schema_gather: the module-shaped face pydantic/_internal reads     */
/* (_schema_gather.MissingDefinitionError / .gather_schemas_for_cleaning)*/
/* ------------------------------------------------------------------ */

static PyObject *inner_schema_gather(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyObject *collected = PyDict_New();
    PyObject *deferred = PyList_New(0);
    if (!collected || !deferred) return 0;
    PyObject *tup = PyTuple_New(2);
    if (!tup) return 0;
    PyTuple_SetItem(tup, 0, collected); /* steals */
    PyTuple_SetItem(tup, 1, deferred);  /* steals */
    return tup;
}

static PyMethodDef gather_methods[] = {
    {"_schema_gather", inner_schema_gather, 1, 0},
    {"gather_schemas_for_cleaning", inner_schema_gather, 1, 0},
    {0, 0, 0, 0},
};

static PyModuleDef gather_def = {
    "pydantic_core._pydantic_core._schema_gather",
    "_schema_gather surface",
    -1,
    gather_methods,
};

/* Method holder for PydanticCustomError/KnownError .type()/.message()
   (same trick as the top-level probe's _pce_methods holder). */
static PyObject *pce_type(PyObject *self, PyObject *args) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (n >= 2) {
        PyObject *v = PyTuple_GetItem(args, 1);
        Py_INCREF(v);
        return v;
    }
    Py_RETURN_NONE;
}
static PyObject *pce_message(PyObject *self, PyObject *args) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (n >= 3) {
        PyObject *v = PyTuple_GetItem(args, 2);
        Py_INCREF(v);
        return v;
    }
    Py_RETURN_NONE;
}
static PyMethodDef pce_methods[] = {
    {"type", pce_type, 1, 0},
    {"message", pce_message, 1, 0},
    {0, 0, 0, 0},
};
static PyModuleDef pce_holder_def = {
    "pydantic_core._pydantic_core._pce_holder",
    "method holder",
    -1,
    pce_methods,
};

/* ------------------------------------------------------------------ */
/* Module init                                                         */
/* ------------------------------------------------------------------ */

static PyMethodDef inner_methods[] = {
    {"to_jsonable_python", fn_to_jsonable_python, 1, 0},
    {"to_json", fn_to_json, 1, 0},
    {"from_json", fn_from_json, 1, 0},
    {0, 0, 0, 0},
};

static PyModuleDef inner_def = {
    "pydantic_core._pydantic_core",
    "pydantic_core._pydantic_core 2.50.5 shim (nested native face)",
    -1,
    inner_methods,
};

static PyObject *inner_init(void) {
    PyObject *m = PyModule_Create(&inner_def);
    if (!m) {
        return 0;
    }
    /* Behavioral classes. Names are dotted so slots.rs:250's
       module_install_class auto-installs them into THIS module's ns. */
    if (add_type("pydantic_core._pydantic_core.SchemaValidator",
                 validator_slots) < 0)
        return 0;
    if (add_type("pydantic_core._pydantic_core.SchemaSerializer",
                 serializer_slots) < 0)
        return 0;
    if (add_type("pydantic_core._pydantic_core.Url", url_slots) < 0)
        return 0;
    if (add_type("pydantic_core._pydantic_core.MultiHostUrl", url_slots) < 0)
        return 0;
    static const char *plain_names[] = {
        "ArgsKwargs", "Some", "TzInfo", "PydanticUndefinedType", "CoreConfig",
    };
    char full[192];
    for (unsigned long i = 0;
         i < sizeof(plain_names) / sizeof(plain_names[0]); i++) {
        snprintf(full, sizeof full, "pydantic_core._pydantic_core.%s",
                 plain_names[i]);
        if (add_type(full, plain_empty_slots) < 0) return 0;
    }
    /* Exception family (pydantic catches these by identity across the
       chain; PydanticCustomError/KnownError carry type()/message()). */
    PyObject *holder = PyModule_Create(&pce_holder_def);
    if (!holder) return 0;
    PyObject *ty_fn = PyObject_GetAttrString(holder, "type");
    PyObject *msg_fn = PyObject_GetAttrString(holder, "message");
    if (!ty_fn || !msg_fn) return 0;
    static const char *exc_names[] = {
        "ValidationError", "PydanticCustomError", "PydanticKnownError",
        "PydanticOmit", "PydanticSerializationError",
        "PydanticSerializationUnexpectedValue", "PydanticUseDefault",
        "SchemaError",
    };
    for (unsigned long i = 0;
         i < sizeof(exc_names) / sizeof(exc_names[0]); i++) {
        snprintf(full, sizeof full, "pydantic_core._pydantic_core.%s",
                 exc_names[i]);
        PyObject *cd = PyDict_New();
        if (!cd) return 0;
        int with_methods = (strcmp(exc_names[i], "PydanticCustomError") == 0 ||
                            strcmp(exc_names[i], "PydanticKnownError") == 0);
        if (with_methods) {
            PyDict_SetItemString(cd, "type", ty_fn);
            PyDict_SetItemString(cd, "message", msg_fn);
        }
        PyObject *t = PyErr_NewException(full, 0, cd);
        if (!t) return 0;
        PyModule_AddObject(m, exc_names[i], t);
    }
    /* Sentinel: class-object identity posture (documented above). */
    PyObject *undef = PyErr_NewException(
        "pydantic_core._pydantic_core.PydanticUndefined", 0, 0);
    if (!undef) return 0;
    PyModule_AddObject(m, "PydanticUndefined", undef);
    /* Version surface: the pure __init__.py re-exports this and
       pydantic/version.py:22 pins it == '2.50.5' (SystemError else). */
    PyObject *ver = PyUnicode_FromString("2.50.5");
    if (!ver) return 0;
    PyModule_AddObject(m, "__version__", ver);
    PyObject *bp = PyUnicode_FromString("release");
    if (!bp) return 0;
    PyModule_AddObject(m, "build_profile", bp);
    /* _schema_gather module-shaped face (join BEFORE the parent ns is
       snapshotted — the to_value/AddObject conversion rule). */
    PyObject *gather = PyModule_Create(&gather_def);
    if (!gather) return 0;
    PyObject *mde = PyErr_NewException(
        "pydantic_core._pydantic_core.MissingDefinitionError", 0, 0);
    if (!mde) return 0;
    PyModule_AddObject(gather, "MissingDefinitionError", mde);
    PyModule_AddObject(m, "MissingDefinitionError", mde);
    PyModule_AddObject(m, "_schema_gather", gather);
    return m;
}

/* The loader dlsym's the PEP-489 short name (everything after the last
   dot) of `pydantic_core._pydantic_core` — exactly this symbol. */
PyObject *PyInit__pydantic_core(void) {
    apx_register_module_init("pydantic_core._pydantic_core", inner_init);
    return inner_init();
}
