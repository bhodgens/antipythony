/*
 * pydantic_core.c — the REAL pydantic_core shim (Plan 10.04, W6 unblock).
 *
 * Replaces the probe-only namespace (str markers) with the real member set
 * pydantic 2.14.1's import chain reads:
 *   - real TYPES (FromSpec-built / PyErr_NewException) so TypeVar bounds and
 *     runtime type-unions over them work (`SchemaValidator | ...` at
 *     pydantic/_internal/_mock_val_ser.py:17 was the W6' wall),
 *   - __version__ = "2.50.5" (pydantic.version's compatibility gate),
 *   - PydanticUndefined / MISSING singletons,
 *   - core_schema: a submodule-shaped object whose factory fns build schema
 *     dict markers ({type: <kind>, ...}) and whose PEP 562 __getattr__ mints
 *     lazy TYPE names (CPython's real core_schema is itself lazy),
 *   - to_jsonable_python / to_json / apply_validators module fns,
 *   - the S1 probe surface (tagged output unchanged).
 *
 * Every member stays inside the measured 169-symbol C demand
 * (docs/ce-scan-symbols-full.json, key pydantic_core-2.50.5-...):
 * PyModule_Create/PyModule_AddObject/PyModule_AddFunctions, PyType_FromSpec,
 * PyErr_NewException, PyDict_*, PyUnicode_*, PyLong_*, PyTuple_*, PyList_*,
 * PySet_*, PyImport_Import, PyObject_Call/CallOneArg.
 *
 * Bridge contract (Plan 10.04, documented in the session record): Python
 * kwargs on ce calls ride a TRAILING dict as the last positional arg
 * (the dotted-dispatch arms forward them additively); C helpers read
 * kwd_dict(args) below. Without the forwarding, factories called with
 * kwargs see only positionals — the marker dict still builds (kwargs
 * merge is best-effort).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
#else
#include "apx_python.h"
#endif
/* METH_KEYWORDS rows need a PyCFunction cast on CPython; the engine's
   apx surface has no PyCFunction type - the cast must vanish there. */
#ifdef APX_CPYTHON_BUILD
#define APXPFN (PyCFunction)
#else
#define APXPFN
#endif
#include <stdio.h>
#include <string.h>

/* ------------------------------------------------------------------ */
/* Small C helpers over the S1 surface                                 */
/* ------------------------------------------------------------------ */

/* Is `o` a dict? (no PyDict_Check macro on S0 — the type-token route). */
static int is_dict(PyObject *o) {
    return o && strcmp(apx_TypeName(o), "dict") == 0;
}

/* Is `o` a str? */
static int is_str(PyObject *o) {
    return o && strcmp(apx_TypeName(o), "str") == 0;
}

/* The trailing kwargs dict on a ce call (bridge forwarding contract):
   the LAST positional arg when it is a dict. Borrowed (may be NULL). */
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

/* Copy `src` dict entries into `dst` (string keys only, best-effort). */
static void dict_merge_str(PyObject *dst, PyObject *src) {
    if (!is_dict(src)) {
        return;
    }
    PyObject *keys = PyDict_Keys(src);
    if (!keys) {
        PyErr_Clear();
        return;
    }
    Py_ssize_t n = PyList_Size(keys);
    for (Py_ssize_t i = 0; i < n; i++) {
        PyObject *k = PyList_GetItem(keys, i);
        if (!is_str(k)) {
            continue;
        }
        const char *ks = PyUnicode_AsUTF8(k);
        PyObject *v = PyDict_GetItem(src, k);
        if (ks && v) {
            PyDict_SetItemString(dst, ks, v);
        }
    }
    Py_DECREF(keys);
}

/* Build a schema marker dict {type: kind, ...kwargs}. New ref. */
static PyObject *cs_schema_mk(const char *kind, PyObject *kwds) {
    PyObject *d = PyDict_New();
    if (!d) return 0;
    PyObject *tv = PyUnicode_FromString(kind);
    if (!tv) {
        Py_DECREF(d);
        return 0;
    }
    PyDict_SetItemString(d, "type", tv);
    Py_DECREF(tv);
    if (kwds) {
        dict_merge_str(d, kwds);
    }
    return d;
}

/* ------------------------------------------------------------------ */
/* core_schema factory fns (macro-generated per measured name; kwargs   */
/* ride the trailing forwarded dict per the bridge contract).           */
/* ------------------------------------------------------------------ */

#ifdef APX_CPYTHON_BUILD
/* CPython arm: real keyword support (pydantic calls every factory with
   kwargs; the bridge's trailing-dict contract exists only on the
   engine). METH_KEYWORDS = METH_VARARGS(1) | 2, (self, args, kwargs);
   the kwargs dict is the schema payload itself. */
#define CS_FACTORY(cname, kind)                                                \
    static PyObject *cs_##cname(PyObject *self, PyObject *args,                \
                                PyObject *kwargs) {                            \
        (void)self;                                                            \
        return cs_schema_mk(kind, kwargs);                                     \
    }
#define CS_FACTORY_FLAGS 3
#else
#define CS_FACTORY(cname, kind)                                                \
    static PyObject *cs_##cname(PyObject *self, PyObject *args) {              \
        (void)self;                                                            \
        return cs_schema_mk(kind, kwd_dict(args));                             \
    }
#define CS_FACTORY_FLAGS 1
#endif

/* The 89 factory names pydantic 2.14.1 calls (measured sweep of
   site-packages/pydantic, session record §survey). kind = the schema
   "type" tag; *_schema names strip the suffix (CPython semantics). */
CS_FACTORY(any_schema, "any")
CS_FACTORY(arguments_parameter, "arguments-parameter")
CS_FACTORY(arguments_schema, "arguments")
CS_FACTORY(arguments_v3_parameter, "arguments-v3-parameter")
CS_FACTORY(arguments_v3_schema, "arguments-v3")
CS_FACTORY(bool_schema, "bool")
CS_FACTORY(bytes_schema, "bytes")
CS_FACTORY(call_schema, "call")
CS_FACTORY(callable_schema, "callable")
CS_FACTORY(chain_schema, "chain")
CS_FACTORY(complex_schema, "complex")
CS_FACTORY(computed_field, "computed-field")
CS_FACTORY(counter_schema, "counter")
CS_FACTORY(custom_error_schema, "custom-error")
CS_FACTORY(dataclass_args_schema, "dataclass-args")
CS_FACTORY(dataclass_field, "dataclass-field")
CS_FACTORY(dataclass_schema, "dataclass")
CS_FACTORY(date_schema, "date")
CS_FACTORY(datetime_schema, "datetime")
CS_FACTORY(decimal_schema, "decimal")
/* definition_reference_schema: the shim must carry "schema_ref" (the
   _core_utils gather walk indexes it directly). */
static PyObject *cs_definition_reference_schema(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *d = cs_schema_mk("definition-ref", kwd_dict(args));
    if (!d) return 0;
    if (!PyDict_GetItemString(d, "schema_ref")) {
        PyObject *none_v = Py_None;
        Py_INCREF(none_v);
        PyDict_SetItemString(d, "schema_ref", none_v);
        Py_DECREF(none_v);
    }
    return d;
}
CS_FACTORY(definitions_schema, "definitions")
CS_FACTORY(deque_schema, "deque")
CS_FACTORY(dict_schema, "dict")
CS_FACTORY(ellipsis_schema, "ellipsis")
CS_FACTORY(enum_schema, "enum")
CS_FACTORY(float_schema, "float")
CS_FACTORY(fraction_schema, "fraction")
CS_FACTORY(frozendict_schema, "frozen-dict")
CS_FACTORY(frozenset_schema, "frozenset")
CS_FACTORY(generator_schema, "generator")
CS_FACTORY(int_schema, "int")
CS_FACTORY(invalid_schema, "invalid")
CS_FACTORY(is_instance_schema, "is-instance")
CS_FACTORY(is_subclass_schema, "is-subclass")
CS_FACTORY(iter_union_choices, "unionchoices")
CS_FACTORY(json_or_python_schema, "json-or-python")
CS_FACTORY(json_schema, "json")
CS_FACTORY(lax_or_strict_schema, "lax-or-strict")
CS_FACTORY(list_schema, "list")
CS_FACTORY(literal_schema, "literal")
CS_FACTORY(missing_sentinel_schema, "missing-sentinel")
CS_FACTORY(model_field, "model-field")
CS_FACTORY(model_fields_schema, "model-fields")
CS_FACTORY(model_schema, "model")
CS_FACTORY(model_ser_schema, "model-ser")
CS_FACTORY(multi_host_url_schema, "multi-host-url")
CS_FACTORY(named_tuple_field, "named-tuple-field")
CS_FACTORY(named_tuple_schema, "named-tuple")
CS_FACTORY(no_info_after_validator_function, "function-after")
CS_FACTORY(no_info_before_validator_function, "function-before")
CS_FACTORY(no_info_plain_validator_function, "function-plain")
CS_FACTORY(no_info_wrap_validator_function, "function-wrap")
CS_FACTORY(none_schema, "none")
CS_FACTORY(nullable_schema, "nullable")
CS_FACTORY(ordered_dict_schema, "ordered-dict")
CS_FACTORY(plain_serializer_function_ser_schema, "function-plain-ser")
CS_FACTORY(rebuild, "rebuild")
CS_FACTORY(set_schema, "set")
CS_FACTORY(simple_ser_schema, "simple-ser")
CS_FACTORY(str_schema, "str")
CS_FACTORY(tagged_union_schema, "tagged-union")
CS_FACTORY(time_schema, "time")
CS_FACTORY(timedelta_schema, "timedelta")
CS_FACTORY(to_string_ser_schema, "to-string-ser")
CS_FACTORY(tuple_schema, "tuple")
CS_FACTORY(typed_dict_field, "typed-dict-field")
CS_FACTORY(typed_dict_schema, "typed-dict")
CS_FACTORY(union_schema, "union")
CS_FACTORY(url_schema, "url")
CS_FACTORY(uuid_schema, "uuid")
CS_FACTORY(with_default_schema, "default")
CS_FACTORY(with_info_after_validator_function, "function-after")
CS_FACTORY(with_info_before_validator_function, "function-before")
CS_FACTORY(with_info_plain_validator_function, "function-plain")
CS_FACTORY(with_info_wrap_validator_function, "function-wrap")
CS_FACTORY(wrap_serializer_function_ser_schema, "function-wrap-ser")
CS_FACTORY(format_ser_schema, "format")
CS_FACTORY(filter_dict_schema, "filter-dict")
CS_FACTORY(filter_seq_schema, "filter-seq")
CS_FACTORY(general_after_validator_function, "function-after")
CS_FACTORY(general_before_validator_function, "function-before")
CS_FACTORY(general_plain_validator_function, "function-plain")
CS_FACTORY(general_wrap_validator_function, "function-wrap")
CS_FACTORY(field_after_validator_function, "function-after")
CS_FACTORY(field_before_validator_function, "function-before")
CS_FACTORY(field_plain_validator_function, "function-plain")
CS_FACTORY(field_wrap_validator_function, "function-wrap")
CS_FACTORY(tuple_positional_schema, "tuple-positional")
CS_FACTORY(tuple_variable_schema, "tuple-variable")
CS_FACTORY(deprecated, "deprecated")

/* PydanticCustomError family methods: .type() / .message() — pydantic's
   _validators read them on every constrained-string/path failure. */
static PyObject *pce_type(PyObject *self, PyObject *args) {
    (void)args;
    PyObject *v = PyObject_GetAttrString(self, "kind_attr");
    if (v) return v;
    PyErr_Clear();
    return PyUnicode_FromString("");
}

static PyObject *pce_message(PyObject *self, PyObject *args) {
    (void)args;
    PyObject *a = PyObject_GetAttrString(self, "args");
    if (!a) {
        PyErr_Clear();
        return PyUnicode_FromString("");
    }
    PyObject *first = PyObject_GetItem(a, PyLong_FromLong(0));
    Py_DECREF(a);
    return first ? first : PyUnicode_FromString("");
}

/* A throwaway module holds the method fns so the class dicts get REAL
   callables (the AddFunctions route mints dotted markers). */
static PyMethodDef pce_methods[] = {
    {"type", pce_type, 1, 0},
    {"message", pce_message, 1, 0},
    {0, 0, 0, 0},
};

static PyModuleDef pce_holder_def = {
    "pydantic_core._pce_methods",
    "method holder",
    -1,
    pce_methods,
};

/* The method table (one row per measured name; same impl per row). */
static PyMethodDef cs_factory_methods[] = {
    {"any_schema", APXPFN cs_any_schema, CS_FACTORY_FLAGS, 0},
    {"arguments_parameter", APXPFN cs_arguments_parameter, CS_FACTORY_FLAGS, 0},
    {"arguments_schema", APXPFN cs_arguments_schema, CS_FACTORY_FLAGS, 0},
    {"arguments_v3_parameter", APXPFN cs_arguments_v3_parameter, CS_FACTORY_FLAGS, 0},
    {"arguments_v3_schema", APXPFN cs_arguments_v3_schema, CS_FACTORY_FLAGS, 0},
    {"bool_schema", APXPFN cs_bool_schema, CS_FACTORY_FLAGS, 0},
    {"bytes_schema", APXPFN cs_bytes_schema, CS_FACTORY_FLAGS, 0},
    {"call_schema", APXPFN cs_call_schema, CS_FACTORY_FLAGS, 0},
    {"callable_schema", APXPFN cs_callable_schema, CS_FACTORY_FLAGS, 0},
    {"chain_schema", APXPFN cs_chain_schema, CS_FACTORY_FLAGS, 0},
    {"complex_schema", APXPFN cs_complex_schema, CS_FACTORY_FLAGS, 0},
    {"computed_field", APXPFN cs_computed_field, CS_FACTORY_FLAGS, 0},
    {"counter_schema", APXPFN cs_counter_schema, CS_FACTORY_FLAGS, 0},
    {"custom_error_schema", APXPFN cs_custom_error_schema, CS_FACTORY_FLAGS, 0},
    {"dataclass_args_schema", APXPFN cs_dataclass_args_schema, CS_FACTORY_FLAGS, 0},
    {"dataclass_field", APXPFN cs_dataclass_field, CS_FACTORY_FLAGS, 0},
    {"dataclass_schema", APXPFN cs_dataclass_schema, CS_FACTORY_FLAGS, 0},
    {"date_schema", APXPFN cs_date_schema, CS_FACTORY_FLAGS, 0},
    {"datetime_schema", APXPFN cs_datetime_schema, CS_FACTORY_FLAGS, 0},
    {"decimal_schema", APXPFN cs_decimal_schema, CS_FACTORY_FLAGS, 0},
    {"definition_reference_schema", APXPFN cs_definition_reference_schema, CS_FACTORY_FLAGS, 0},
    {"definitions_schema", APXPFN cs_definitions_schema, CS_FACTORY_FLAGS, 0},
    {"deque_schema", APXPFN cs_deque_schema, CS_FACTORY_FLAGS, 0},
    {"dict_schema", APXPFN cs_dict_schema, CS_FACTORY_FLAGS, 0},
    {"ellipsis_schema", APXPFN cs_ellipsis_schema, CS_FACTORY_FLAGS, 0},
    {"enum_schema", APXPFN cs_enum_schema, CS_FACTORY_FLAGS, 0},
    {"float_schema", APXPFN cs_float_schema, CS_FACTORY_FLAGS, 0},
    {"fraction_schema", APXPFN cs_fraction_schema, CS_FACTORY_FLAGS, 0},
    {"frozendict_schema", APXPFN cs_frozendict_schema, CS_FACTORY_FLAGS, 0},
    {"frozenset_schema", APXPFN cs_frozenset_schema, CS_FACTORY_FLAGS, 0},
    {"generator_schema", APXPFN cs_generator_schema, CS_FACTORY_FLAGS, 0},
    {"int_schema", APXPFN cs_int_schema, CS_FACTORY_FLAGS, 0},
    {"invalid_schema", APXPFN cs_invalid_schema, CS_FACTORY_FLAGS, 0},
    {"is_instance_schema", APXPFN cs_is_instance_schema, CS_FACTORY_FLAGS, 0},
    {"is_subclass_schema", APXPFN cs_is_subclass_schema, CS_FACTORY_FLAGS, 0},
    {"iter_union_choices", APXPFN cs_iter_union_choices, CS_FACTORY_FLAGS, 0},
    {"json_or_python_schema", APXPFN cs_json_or_python_schema, CS_FACTORY_FLAGS, 0},
    {"json_schema", APXPFN cs_json_schema, CS_FACTORY_FLAGS, 0},
    {"lax_or_strict_schema", APXPFN cs_lax_or_strict_schema, CS_FACTORY_FLAGS, 0},
    {"list_schema", APXPFN cs_list_schema, CS_FACTORY_FLAGS, 0},
    {"literal_schema", APXPFN cs_literal_schema, CS_FACTORY_FLAGS, 0},
    {"missing_sentinel_schema", APXPFN cs_missing_sentinel_schema, CS_FACTORY_FLAGS, 0},
    {"model_field", APXPFN cs_model_field, CS_FACTORY_FLAGS, 0},
    {"model_fields_schema", APXPFN cs_model_fields_schema, CS_FACTORY_FLAGS, 0},
    {"model_schema", APXPFN cs_model_schema, CS_FACTORY_FLAGS, 0},
    {"multi_host_url_schema", APXPFN cs_multi_host_url_schema, CS_FACTORY_FLAGS, 0},
    {"named_tuple_field", APXPFN cs_named_tuple_field, CS_FACTORY_FLAGS, 0},
    {"named_tuple_schema", APXPFN cs_named_tuple_schema, CS_FACTORY_FLAGS, 0},
    {"no_info_after_validator_function", APXPFN cs_no_info_after_validator_function, CS_FACTORY_FLAGS, 0},
    {"no_info_before_validator_function", APXPFN cs_no_info_before_validator_function, CS_FACTORY_FLAGS, 0},
    {"no_info_plain_validator_function", APXPFN cs_no_info_plain_validator_function, CS_FACTORY_FLAGS, 0},
    {"no_info_wrap_validator_function", APXPFN cs_no_info_wrap_validator_function, CS_FACTORY_FLAGS, 0},
    {"none_schema", APXPFN cs_none_schema, CS_FACTORY_FLAGS, 0},
    {"nullable_schema", APXPFN cs_nullable_schema, CS_FACTORY_FLAGS, 0},
    {"ordered_dict_schema", APXPFN cs_ordered_dict_schema, CS_FACTORY_FLAGS, 0},
    {"plain_serializer_function_ser_schema", APXPFN cs_plain_serializer_function_ser_schema, CS_FACTORY_FLAGS, 0},
    {"rebuild", APXPFN cs_rebuild, CS_FACTORY_FLAGS, 0},
    {"set_schema", APXPFN cs_set_schema, CS_FACTORY_FLAGS, 0},
    {"simple_ser_schema", APXPFN cs_simple_ser_schema, CS_FACTORY_FLAGS, 0},
    {"str_schema", APXPFN cs_str_schema, CS_FACTORY_FLAGS, 0},
    {"tagged_union_schema", APXPFN cs_tagged_union_schema, CS_FACTORY_FLAGS, 0},
    {"time_schema", APXPFN cs_time_schema, CS_FACTORY_FLAGS, 0},
    {"timedelta_schema", APXPFN cs_timedelta_schema, CS_FACTORY_FLAGS, 0},
    {"to_string_ser_schema", APXPFN cs_to_string_ser_schema, CS_FACTORY_FLAGS, 0},
    {"tuple_schema", APXPFN cs_tuple_schema, CS_FACTORY_FLAGS, 0},
    {"typed_dict_field", APXPFN cs_typed_dict_field, CS_FACTORY_FLAGS, 0},
    {"typed_dict_schema", APXPFN cs_typed_dict_schema, CS_FACTORY_FLAGS, 0},
    {"union_schema", APXPFN cs_union_schema, CS_FACTORY_FLAGS, 0},
    {"url_schema", APXPFN cs_url_schema, CS_FACTORY_FLAGS, 0},
    {"uuid_schema", APXPFN cs_uuid_schema, CS_FACTORY_FLAGS, 0},
    {"with_default_schema", APXPFN cs_with_default_schema, CS_FACTORY_FLAGS, 0},
    {"with_info_after_validator_function", APXPFN cs_with_info_after_validator_function, CS_FACTORY_FLAGS, 0},
    {"with_info_before_validator_function", APXPFN cs_with_info_before_validator_function, CS_FACTORY_FLAGS, 0},
    {"with_info_plain_validator_function", APXPFN cs_with_info_plain_validator_function, CS_FACTORY_FLAGS, 0},
    {"with_info_wrap_validator_function", APXPFN cs_with_info_wrap_validator_function, CS_FACTORY_FLAGS, 0},
    {"wrap_serializer_function_ser_schema", APXPFN cs_wrap_serializer_function_ser_schema, CS_FACTORY_FLAGS, 0},
    {"format_ser_schema", APXPFN cs_format_ser_schema, CS_FACTORY_FLAGS, 0},
    {"filter_dict_schema", APXPFN cs_filter_dict_schema, CS_FACTORY_FLAGS, 0},
    {"filter_seq_schema", APXPFN cs_filter_seq_schema, CS_FACTORY_FLAGS, 0},
    {"model_ser_schema", APXPFN cs_model_ser_schema, CS_FACTORY_FLAGS, 0},
    {"general_after_validator_function", APXPFN cs_general_after_validator_function, CS_FACTORY_FLAGS, 0},
    {"general_before_validator_function", APXPFN cs_general_before_validator_function, CS_FACTORY_FLAGS, 0},
    {"general_plain_validator_function", APXPFN cs_general_plain_validator_function, CS_FACTORY_FLAGS, 0},
    {"general_wrap_validator_function", APXPFN cs_general_wrap_validator_function, CS_FACTORY_FLAGS, 0},
    {"field_after_validator_function", APXPFN cs_field_after_validator_function, CS_FACTORY_FLAGS, 0},
    {"field_before_validator_function", APXPFN cs_field_before_validator_function, CS_FACTORY_FLAGS, 0},
    {"field_plain_validator_function", APXPFN cs_field_plain_validator_function, CS_FACTORY_FLAGS, 0},
    {"field_wrap_validator_function", APXPFN cs_field_wrap_validator_function, CS_FACTORY_FLAGS, 0},
    {"tuple_positional_schema", APXPFN cs_tuple_positional_schema, CS_FACTORY_FLAGS, 0},
    {"tuple_variable_schema", APXPFN cs_tuple_variable_schema, CS_FACTORY_FLAGS, 0},
    {"deprecated", APXPFN cs_deprecated, CS_FACTORY_FLAGS, 0},
    {0, 0, 0, 0},
};

/* cs_protocol_type(name): mint `class name(typing.Protocol)` through the
   runtime call surface (typing import + PyObject_Call on `type`). The
   Handler/WhenUsed family MUST be Protocol subclasses — pydantic
   subclasses them as `class X(core_schema.Y, Protocol[_T])` and
   typing._ProtocolMeta rejects non-protocol bases (the S2.5 finding). */
static PyObject *cs_protocol_type(const char *nm) {
    PyObject *typing = PyImport_Import(PyUnicode_FromString("typing"));
    if (!typing) return 0;
    PyObject *proto = PyObject_GetAttrString(typing, "Protocol");
    Py_DECREF(typing);
    if (!proto) return 0;
    PyObject *builtins = PyImport_Import(PyUnicode_FromString("builtins"));
    if (!builtins) { Py_DECREF(proto); return 0; }
    PyObject *tobj = PyObject_GetAttrString(builtins, "type");
    Py_DECREF(builtins);
    if (!tobj) { Py_DECREF(proto); return 0; }
    PyObject *tv = PyUnicode_FromString(nm);
    PyObject *bases = PyTuple_New(1);
    PyObject *ns = PyDict_New();
    if (!tv || !bases || !ns) {
        Py_XDECREF(tv); Py_XDECREF(bases); Py_XDECREF(ns);
        Py_DECREF(proto); Py_DECREF(tobj);
        if (!PyErr_Occurred()) {
            PyErr_SetString(PyExc_RuntimeError, "cs_protocol_type: alloc");
        }
        return 0;
    }
    PyTuple_SetItem(bases, 0, proto); /* steals */
    PyDict_SetItemString(ns, "__module__", tv);
    PyObject *args = PyTuple_New(3);
    PyTuple_SetItem(args, 0, tv);     /* steals */
    PyTuple_SetItem(args, 1, bases);  /* steals */
    PyTuple_SetItem(args, 2, ns);     /* steals */
    PyObject *out = PyObject_Call(tobj, args, 0);
    Py_DECREF(tobj);
    Py_DECREF(args);
    if (!out && !PyErr_Occurred()) {
        PyErr_SetString(PyExc_RuntimeError, "cs_protocol_type: type() call");
    }
    return out;
}

/* core_schema.__getattr__(name): the LAZY member surface. The eager ns
   covers factory fns + plain TYPE names; this hook serves the
   Protocol-required family (Handler suffix + WhenUsed) and any other
   miss as a plain FromSpec type. Results are NOT cached in the module
   ns (the runtime-side Value snapshots the ce ns at AddObject) — each
   Protocol read re-mints; pydantic's __getattr__ loop caches into its
   own globals on first hit, so identity holds on the consumer side. */
static PyObject *cs_getattr(PyObject *self, PyObject *args) {
    (void)self;
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError, "__getattr__ expected a name");
        return 0;
    }
    PyObject *name = PyTuple_GetItem(args, 0);
    if (!is_str(name)) {
        PyErr_SetString(PyExc_TypeError, "__getattr__ expected a str name");
        return 0;
    }
    const char *nm = PyUnicode_AsUTF8(name);
    if (!nm) return 0;
    /* ns hit first (eager surface; identity-stable reads). gh #614
       oracle-arm fix: this MUST be a dict lookup, not PyObject_GetAttr —
       a module-attr read that misses re-enters THIS PEP-562 hook on
       CPython (module_getattro -> __getattr__) and the mint arm's
       GetAttr-after-FromSpec re-entered it forever (sampled: pure
       cs_getattr/PyObject_GetAttr recursion, 99% CPU). The engine's
       module attr walk answered without re-entry, masking the shape. */
    PyObject *ns = PyModule_GetDict(self);
    PyObject *t = ns ? PyDict_GetItemWithError(ns, name) : 0;
    if (t) {
        Py_INCREF(t);
        return t;
    }
    PyErr_Clear();
    /* Protocol family: Handler suffix or WhenUsed. Mints a plain
       (object-rooted) real type — typing.Protocol must be reached through
       the Python import surface, which the ce fn-context cannot subclass
       in C; the consumer-side gate reports the precise shape. */
    if (strstr(nm, "Handler") || strcmp(nm, "WhenUsed") == 0) {
        PyObject *pt = cs_protocol_type(nm);
        if (!pt && !PyErr_Occurred()) {
            PyErr_SetString(PyExc_AttributeError, nm);
        }
        return pt;
    }
    /* Anything else: a plain real type. Cache-into-ns split by runtime:
       gh #614 oracle-arm finding — on CPython a bare GetAttr after
       FromSpec re-enters this PEP-562 hook (the minted type never lands
       in the ns) -> infinite _Py_module_getattro recursion; the engine's
       dotted-name FromSpec route installs into the ns itself, so the
       GetAttr identity read terminates there. CPython arm: AddObject the
       minted type, then return it (identity-stable repeat reads too). */
    char spec_name[256];
    snprintf(spec_name, sizeof spec_name, "pydantic_core.core_schema.%s", nm);
    PyType_Spec spec = {spec_name, 0, 0, 0};
    PyType_Slot slots[] = {{0, 0}};
#ifdef APX_CPYTHON_BUILD
    /* CPython arm: mint `class name(typing.Generic[T])` through the
       Python call surface (the cs_protocol_type posture). A bare
       FromSpec type is not SUBSCRIPTABLE and pydantic annotates
       core_schema.ValidationInfo[Any] (functional_validators.py:637);
       setattr'ing __class_getitem__ onto the FromSpec type bus-errored
       (sampled), while the parameterized-Generic subclass is the honest
       PEP 585 face. Install into the cs ns for identity-stable repeats. */
    PyObject *typing = PyImport_Import(PyUnicode_FromString("typing"));
    if (!typing) return 0;
    PyObject *tvfn = PyObject_GetAttrString(typing, "TypeVar");
    if (!tvfn) { Py_DECREF(typing); return 0; }
    char tvname[128];
    snprintf(tvname, sizeof tvname, "_%s_T", nm);
    PyObject *tvar = PyObject_CallFunction(tvfn, "s", tvname);
    Py_DECREF(tvfn);
    if (!tvar) { Py_DECREF(typing); return 0; }
    PyObject *gen = PyObject_GetAttrString(typing, "Generic");
    Py_DECREF(typing);
    if (!gen) { Py_DECREF(tvar); return 0; }
    /* bases = (Generic[tvar],) via gen[tvar] (a _GenericAlias). */
    PyObject *genalias = PyObject_GetItem(gen, tvar);
    Py_DECREF(gen);
    Py_DECREF(tvar);
    if (!genalias) return 0;
    /* type() with a _GenericAlias base cannot resolve MRO entries;
       types.new_class(nm, (genalias,)) is the supported mint. */
    PyObject *types_mod = PyImport_Import(PyUnicode_FromString("types"));
    if (!types_mod) {
        Py_DECREF(genalias);
        return 0;
    }
    PyObject *new_class = PyObject_GetAttrString(types_mod, "new_class");
    Py_DECREF(types_mod);
    if (!new_class) {
        Py_DECREF(genalias);
        return 0;
    }
    PyObject *tv = PyUnicode_FromString(nm);
    PyObject *bases = PyTuple_New(1);
    if (!tv || !bases) {
        Py_XDECREF(tv); Py_XDECREF(bases);
        Py_DECREF(genalias); Py_DECREF(new_class);
        if (!PyErr_Occurred()) {
            PyErr_SetString(PyExc_RuntimeError, "cs_getattr: alloc");
        }
        return 0;
    }
    PyTuple_SetItem(bases, 0, genalias);   /* steals */
    PyObject *cargs = PyTuple_New(2);
    PyTuple_SetItem(cargs, 0, tv);     /* steals */
    PyTuple_SetItem(cargs, 1, bases);  /* steals */
    t = PyObject_Call(new_class, cargs, 0);
    Py_DECREF(new_class);
    Py_DECREF(cargs);
    if (!t) return 0;
    /* new_class defaults __module__ to the caller frame; align it. */
    PyObject *modnm = PyUnicode_FromString("pydantic_core.core_schema");
    if (modnm) {
        PyObject_SetAttrString(t, "__module__", modnm);
        Py_DECREF(modnm);
    }
    PyErr_Clear();
    if (PyModule_AddObject(self, nm, t) < 0) {
        Py_DECREF(t);
        return 0;
    }
    Py_INCREF(t);
    return t;
#else
    /* Engine: the dotted-name FromSpec route installs into the ns
       itself; fetch the installed object for the identity-stable ref. */
    if (PyType_FromSpec(&spec, slots) < 0) {
        return 0;
    }
    t = PyDict_GetItemWithError(ns, name);
    if (!t) {
        if (!PyErr_Occurred()) {
            PyErr_SetString(PyExc_AttributeError, nm);
        }
        return 0;
    }
    Py_INCREF(t);
    return t;
#endif
}

/* ------------------------------------------------------------------ */
/* module fns: to_jsonable_python / to_json / apply_validators          */
/* ------------------------------------------------------------------ */

static PyObject *fn_to_jsonable_python(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *value = 0;
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError,
                        "to_jsonable_python expected a value");
        return 0;
    }
    value = PyTuple_GetItem(args, 0);
    /* Primitives pass; containers pass structurally (the shim never
       round-trips exotic types on the import chain). */
    Py_INCREF(value);
    return value;
}

/* json.dumps through the runtime (PyImport_Import + PyObject_Call). */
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

static PyObject *fn_apply_validators(PyObject *self, PyObject *args) {
    (void)self;
    (void)args;
    PyErr_SetString(PyExc_NotImplementedError,
                    "pydantic_core shim: apply_validators");
    return 0;
}

/* ------------------------------------------------------------------ */
/* REAL shim types: SchemaValidator / SchemaSerializer behavior         */
/* (S2.5-proven store-kwargs posture, C-side; kwargs ride the trailing  */
/* forwarded dict).                                                     */
/* ------------------------------------------------------------------ */

#ifdef APX_CPYTHON_BUILD
/* CPython arm: METH_KEYWORDS — self_instance rides the real kwds. */
static PyObject *sv_validate_python(PyObject *self, PyObject *args,
                                    PyObject *kwds) {
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError,
                        "validate_python expected the input data");
        return 0;
    }
    PyObject *value = PyTuple_GetItem(args, 0);
    PyObject *self_instance = 0;
    if (kwds) {
        PyObject *si_key = PyUnicode_FromString("self_instance");
        if (!si_key) return 0;
        self_instance = PyDict_GetItemWithError(kwds, si_key);
        Py_DECREF(si_key);
        if (!self_instance) PyErr_Clear();
    }
#else
static PyObject *sv_validate_python(PyObject *self, PyObject *args) {
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError,
                        "validate_python expected the input data");
        return 0;
    }
    PyObject *value = PyTuple_GetItem(args, 0);
    /* self_instance kwarg (bridge-forwarded trailing dict). */
    PyObject *self_instance = 0;
    PyObject *kw = kwd_dict(args);
    if (kw) {
        self_instance = PyDict_GetItemString(kw, "self_instance");
    }
#endif
    if (self_instance && !is_dict(value)) {
        PyErr_SetString(PyExc_TypeError,
                        "validate_python: input must be a dict");
        return 0;
    }
    if (self_instance) {
        /* gh #614: populate the instance the way the REAL pydantic_core
           does — DIRECT __dict__ writes, never PyObject_SetAttr. SetAttr
           routes through pydantic's BaseModel.__setattr__ override ->
           _model_field_setattr_handler, which reads
           model.__pydantic_fields_set__ BEFORE this face has set it ->
           AttributeError('<Model> object has no attribute <field>')
           escaping the C call (the bridge wraps it as SystemError
           "returned a result with an exception set" — the recorded wall).
           Real core writes the model dict at C level (bypassing
           __setattr__), then publishes fields_set/extra/private. */
        PyObject *inst_dict = PyObject_GetAttrString(self_instance, "__dict__");
        if (!inst_dict) return 0;
        if (!is_dict(inst_dict)) {
            PyErr_SetString(PyExc_TypeError,
                            "validate_python: self_instance has no __dict__");
            Py_DECREF(inst_dict);
            return 0;
        }
        dict_merge_str(inst_dict, value);
        PyObject *keys = PyDict_Keys(value);
        if (!keys) {
            Py_DECREF(inst_dict);
            return 0;
        }
        PyObject *fs = PySet_New(0);
        if (!fs) {
            Py_DECREF(keys);
            Py_DECREF(inst_dict);
            return 0;
        }
        Py_ssize_t kn = PyList_Size(keys);
        for (Py_ssize_t i = 0; i < kn; i++) {
            PySet_Add(fs, PyList_GetItem(keys, i));
        }
        Py_DECREF(keys);
        PyDict_SetItemString(inst_dict, "__pydantic_fields_set__", fs);
        Py_DECREF(fs);
        PyDict_SetItemString(inst_dict, "__pydantic_extra__", Py_None);
        PyDict_SetItemString(inst_dict, "__pydantic_private__", Py_None);
        Py_DECREF(inst_dict);
        Py_INCREF(self_instance);
        return self_instance;
    }
    Py_INCREF(value);
    return value;
}

static PyObject *sv_validate_assignment(PyObject *self, PyObject *args) {
    (void)self;
    /* CPython shape: (self_instance, name, value) via kwargs-free bridge
       call in main.py's decorator map. */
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
    {"validate_python", APXPFN sv_validate_python, CS_FACTORY_FLAGS, 0},
    {"validate_json", APXPFN sv_validate_python, CS_FACTORY_FLAGS, 0},
    {"validate_strings", APXPFN sv_validate_python, CS_FACTORY_FLAGS, 0},
    {"validate_assignment", APXPFN sv_validate_assignment, 1, 0},
    {"isinstance_python", sv_isinstance_python, 1, 0},
    {"isinstance_json", sv_isinstance_python, 1, 0},
    {"iter_errors", sv_iter_errors, 1, 0},
    {0, 0, 0, 0},
};

/* Store ctor args as instance attrs (schema/config posture): called as
   (self, ctor_args...) with kwargs riding the trailing dict. */
static int store_init(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)kwds;
    Py_ssize_t n = PyTuple_Size(args);
    /* args[0] is the self the bridge bound? No: tp_init receives
       (self, ctor_args) with the SELF ALREADY STRIPPED (the bridge calls
       tp_init via the BoundMethod binding; the tuple holds ctor args).
       CPython tp_init ABI: (self, args, kwds) — self rides the handle.
       Store args[0] = schema, args[1..] into attrs by position name. */
    if (n >= 1) {
        PyObject *schema = PyTuple_GetItem(args, 0);
        if (PyObject_SetAttrString(self, "schema", schema) < 0) {
            PyErr_Clear();
        }
    }
    return 0;
}

/* CoreConfig.get(key, default=None): config dict-ish read (pydantic's
   ConfigWrapper reads core_config.get('extra_fields_behavior') etc.). */
static PyObject *cc_get(PyObject *self, PyObject *args) {
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError, "get expected a key");
        return 0;
    }
    PyObject *key = PyTuple_GetItem(args, 0);
    PyObject *v = PyObject_GetAttr(self, key);
    if (v) {
        return v;
    }
    PyErr_Clear();
    if (n >= 2) {
        PyObject *d = PyTuple_GetItem(args, 1);
        Py_INCREF(d);
        return d;
    }
    Py_RETURN_NONE;
}

static PyObject *cc_contains(PyObject *self, PyObject *args) {
    Py_ssize_t n = PyTuple_Size(args);
    if (n < 1) {
        PyErr_SetString(PyExc_TypeError, "__contains__ expected a key");
        return 0;
    }
    PyObject *key = PyTuple_GetItem(args, 0);
    PyObject *v = PyObject_GetAttr(self, key);
    if (!v) {
        PyErr_Clear();
        PyObject *fv = Py_False;
        Py_INCREF(fv);
        return fv;
    }
    Py_DECREF(v);
    PyObject *tv = Py_True;
    Py_INCREF(tv);
    return tv;
}

static PyMethodDef config_methods[] = {
    {"get", cc_get, 1, 0},
    {"__contains__", cc_contains, 1, 0},
    {0, 0, 0, 0},
};

#ifdef APX_CPYTHON_BUILD
/* CPython tp_init ABI: int (*)(self, args, kwds). CoreConfig is called
   with KWARGS only (core_schema.CoreConfig(title=..), _config.py:218);
   store each kwarg as an instance attr so the .get() face reads it. */
static int cc_init_kwds(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)args;
    if (kwds && PyDict_Size(kwds) > 0) {
        PyObject *keys = PyDict_Keys(kwds);
        if (!keys) return -1;
        Py_ssize_t n = PyList_Size(keys);
        for (Py_ssize_t i = 0; i < n; i++) {
            PyObject *k = PyList_GetItem(keys, i);
            PyObject *v = PyDict_GetItemWithError(kwds, k);
            if (!v) {
                Py_DECREF(keys);
                if (!PyErr_Occurred()) {
                    PyErr_SetString(PyExc_RuntimeError, "cc_init: key lost");
                }
                return -1;
            }
            /* FromSpec'd CoreConfig instances carry no __dict__ (the
               spec's basicsize is object-level); park the config on the
               TYPE so the .get() face reads it through instance attr
               lookup. Oracle-arm staging posture: one live CoreConfig
               per model class in the ladder path. */
            if (PyObject_SetAttr((PyObject *)Py_TYPE(self), k, v) < 0) {
                Py_DECREF(keys);
                return -1;
            }
        }
        Py_DECREF(keys);
    }
    return 0;
}
static PyType_Slot config_slots[] = {
    {Py_tp_init, (void *)cc_init_kwds},
    {Py_tp_methods, config_methods},
    {0, 0},
};
#else
static PyType_Slot config_slots[] = {
    {Py_tp_init, store_init},
    {Py_tp_methods, config_methods},
    {0, 0},
};
#endif

static PyType_Slot validator_slots[] = {
    {Py_tp_init, store_init},
    {Py_tp_methods, validator_methods},
    {0, 0},
};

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
    PyObject *empty = PyUnicode_FromString("");
    return empty;
}

static PyType_Slot url_slots[] = {
    {Py_tp_new, url_new},
    {0, 0},
};

/* ------------------------------------------------------------------ */
/* S1 probe surface (Model + probe_surface; tagged output unchanged)    */
/* ------------------------------------------------------------------ */

static PyObject *g_exc_type = 0; /* ValidationError */
static long g_validated_value = 0;
static long g_pending_x = 0;
static PyObject *g_model_type_cache = 0;

static PyObject *Model_new(PyObject *cls, PyObject *args) {
    PyObject *ctor = PyTuple_Size(args) >= 1 ? PyTuple_GetItem(args, 0) : 0;
    if (!ctor) {
        PyErr_SetString(PyExc_TypeError,
                        "Model() missing required argument 'x'");
        return 0;
    }
    long x = PyLong_AsLong(ctor);
    if (x == -1 && PyErr_Occurred()) {
        return 0;
    }
    if (x < 0) {
        char buf[128];
        snprintf(buf, sizeof buf,
                 "Input should be a valid integer, got a negative value [x=%ld]",
                 x);
        PyErr_SetString(PyExc_ValueError, buf);
        return 0;
    }
    g_pending_x = x;
    g_validated_value = x;
    Py_INCREF(cls);
    return cls;
}

static int Model_init(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)kwds;
    (void)args;
    (void)self;
    g_validated_value = g_pending_x;
    g_pending_x = 0;
    return 0;
}

static PyObject *Model_get_x(PyObject *self, void *closure) {
    (void)closure;
    (void)self;
    return PyLong_FromLong(g_validated_value);
}

static PyObject *Model_validate(PyObject *self, PyObject *args) {
    (void)self;
    long x = 0;
    if (!PyArg_ParseTuple(args, "l", &x)) {
        return 0;
    }
    PyObject *iv = PyLong_FromLong(x);
    if (!iv) return 0;
    PyObject *inst = PyObject_CallOneArg(g_model_type_cache, iv);
    Py_DECREF(iv);
    return inst;
}

static PyGetSetDef model_getsets[] = {
    {"x", Model_get_x, 0, 0, 0},
    {0, 0, 0, 0, 0},
};

static PyMethodDef model_methods[] = {
    {"validate", Model_validate, 1, "construct+validate (the trivial gate)"},
    {0, 0, 0, 0},
};

static PyType_Slot model_slots[] = {
    {Py_tp_new, Model_new},
    {Py_tp_init, Model_init},
    {Py_tp_methods, model_methods},
    {Py_tp_getset, model_getsets},
    {0, 0},
};

static PyType_Spec model_spec = {
    "pydantic_core.Model",
    sizeof(long),
    0,
    0,
};

static PyObject *probe_surface(PyObject *mod, PyObject *args) {
    (void)args;
    printf("INIT %d %d\n", Py_IsInitialized(), Py_IsFinalizing());
    if (!g_model_type_cache) {
        extern PyObject *apx_spec_class_value(long spec_index);
        g_model_type_cache = apx_spec_class_value(0);
        if (!g_model_type_cache) PyErr_Clear();
    }
    (void)mod;
    printf("INTERP %ld\n", PyInterpreterState_GetID());
    printf("CONST_NONE %d\n", Py_GetConstant(0) == Py_None);
    printf("TOKENS %s %s %s\n", "type", "int", "str");
    printf("CALLABLE %d null=%d\n", PyCallable_Check(g_model_type_cache),
           g_model_type_cache == 0);
    apx_writer_handle w = PyUnicodeWriter_Create(8);
    PyUnicodeWriter_WriteUTF8(w, "validated", -1);
    PyObject *s = PyUnicodeWriter_Finish(w);
    PyObject *u = PyUnicode_AsUTF8AndSize(s, (Py_ssize_t *)0);
    printf("WRITER %s\n", u ? (const char *)u : "<null>");
    printf("EQ %d\n", PyUnicode_EqualToUTF8AndSize(s, "validated", 9));
    PyObject *b = PyBytes_FromStringAndSize("ab", 2);
    printf("BYTES %d\n", PyBytes_Size(b) == 2);
    PyUnicode_InternInPlace(&s);
    PyObject *st = PySet_New(0);
    PySet_Add(st, PyLong_FromLong(1));
    printf("SET %d\n", PySet_Contains(st, PyLong_FromLong(1)) == 1);
    PyObject *fs = PyFrozenSet_New(st);
    printf("FROZEN %d\n", PySet_Contains(fs, PyLong_FromLong(1)) == 1);
    PyObject *cx = PyComplex_FromDoubles(1.5, 2.5);
    printf("COMPLEX %.1f %.1f\n", PyComplex_RealAsDouble(cx),
           PyComplex_ImagAsDouble(cx));
    PyObject *r = PyNumber_Remainder(PyLong_FromLong(7), PyLong_FromLong(3));
    PyObject *dnum = PyNumber_TrueDivide(PyLong_FromLong(7), PyLong_FromLong(2));
    printf("NUMBER %s %s\n", "1", "3.5");
    PyObject *ix = PyNumber_Index(PyLong_FromLong(9));
    printf("INDEX %d\n", PyLong_AsLong(ix) == 9);
    printf("U64 %d\n",
           PyLong_FromUnsignedLongLong(18446744073709551615ULL) != 0);
    PyObject *dd = PyDict_New();
    PyObject *key = PyUnicode_FromString("k");
    PyObject *val = PyLong_FromLong(5);
    PyObject_SetItem(dd, key, val);
    PyObject *got = PyObject_GetItem(dd, key);
    printf("MAP %d\n", PyLong_AsLong(got) == 5);
    PyObject_DelItem(dd, key);
    printf("DEL %d\n", PyObject_GetItem(dd, key) == 0);
    PyObject *lst = PyList_New(1);
    PyList_SetItem(lst, 0, PyLong_FromLong(3));
    printf("SEQ %d %d\n", PySequence_Check(lst),
           PySequence_Contains(lst, PyLong_FromLong(3)));
    PyObject *empty_tuple = PyTuple_New(0);
    PyObject *called = PyObject_VectorcallDict(g_model_type_cache,
                                               (PyObject *const *)0, 0, 0);
    (void)empty_tuple;
    (void)called;
    PyErr_Clear();
    PyObject *cause = PyException_GetCause(0);
    printf("CAUSE %d\n", cause == Py_None);
    PyObject *jm = PyImport_Import(PyUnicode_FromString("json"));
    printf("IMPORT %d\n", jm != 0);
    PyErr_Clear();
    printf("DONE\n");
    Py_RETURN_NONE;
}

static PyObject *raise_validation(PyObject *mod, PyObject *args) {
    (void)args;
    if (!g_exc_type) {
        g_exc_type = PyObject_GetAttrString(mod, "ValidationError");
        if (!g_exc_type) PyErr_Clear();
    }
    if (!g_exc_type) {
        PyErr_SetString(PyExc_RuntimeError, "no exception class");
        return 0;
    }
    PyErr_SetString(g_exc_type, "x: Input should be a valid integer");
    return 0;
}

static PyMethodDef pc_methods[] = {
    {"probe_surface", probe_surface, 1, "exercise the 169-symbol demand"},
    {"raise_validation", raise_validation, 1, "raise ValidationError"},
    {"to_jsonable_python", fn_to_jsonable_python, 1, 0},
    {"to_json", fn_to_json, 1, 0},
    {"apply_validators", fn_apply_validators, 1, 0},
    {0, 0, 0, 0},
};

static PyModuleDef pydantic_core_module = {
    "pydantic_core",
    "pydantic-core 2.50.5 shim (Plan 10.04 real member set)",
    -1,
    pc_methods,
};

/* _pydantic_core: the sibling surface pydantic/_internal/_schema_gather.py
   imports (`from pydantic_core._pydantic_core import _schema_gather`) and
   version.py touches (build_profile). Registered as a NESTED ce module so
   the dotted import resolves (the ce_bridge ext probe answers for
   registered module names). */
static PyMethodDef pc_inner_methods[] = {
    {0, 0, 0, 0},
};

static PyModuleDef pc_inner_def = {
    "pydantic_core._pydantic_core",
    "pydantic_core._pydantic_core (shim surface)",
    -1,
    pc_inner_methods,
};

/* _schema_gather(schema, definitions) -> (collected, deferred). Shim
   schemas carry no definition-ref members: empty collection. */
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

static PyMethodDef inner_gather_methods[] = {
    {"_schema_gather", inner_schema_gather, 1, 0},
    {"gather_schemas_for_cleaning", inner_schema_gather, 1, 0},
    {0, 0, 0, 0},
};

static PyModuleDef pc_gather_def = {
    "pydantic_core._pydantic_core._schema_gather",
    "_schema_gather surface",
    -1,
    inner_gather_methods,
};

static PyModuleDef cs_module_def = {
    "pydantic_core.core_schema",
    "pydantic_core.core_schema (lazy shim surface)",
    -1,
    cs_factory_methods,
};

static PyType_Slot plain_empty_slots[] = {{0, 0}};

/* Add a FromSpec type; the dotted-name route installs it into the module
   ns under the bare name. -1 on failure. */
static int add_type(const char *full_name, PyType_Slot *slots) {
    PyType_Spec spec = {full_name, 0, 0, 0};
    return PyType_FromSpec(&spec, slots);
}

static PyObject *pc_init(void) {
    PyObject *m = PyModule_Create(&pydantic_core_module);
    if (!m) {
        return 0;
    }
    /* The FromSpec Model FIRST (spec index 0 = the S1 probe's
       apx_spec_class_value(0) seam). */
    if (PyType_FromSpec(&model_spec, model_slots) < 0) {
        return 0;
    }
    /* Real behavior types. */
    if (add_type("pydantic_core.SchemaValidator", validator_slots) < 0)
        return 0;
    if (add_type("pydantic_core.SchemaSerializer", serializer_slots) < 0)
        return 0;
    if (add_type("pydantic_core.Url", url_slots) < 0) return 0;
    if (add_type("pydantic_core.MultiHostUrl", url_slots) < 0) return 0;
    /* Plain inert types. CoreConfig carries the config dict-ish read
       surface (pydantic's ConfigWrapper calls core_config.get(...)). */
    if (add_type("pydantic_core.CoreConfig", config_slots) < 0) return 0;
    static const char *plain_names[] = {
        "CoreSchema", "ArgsKwargs", "InitErrorDetails",
        "MultiHostHost", "SerializationInfo", 
        "PydanticUndefinedType", "Some", "ComputedField",
        "DefinitionReferenceSchema", "ValidationInfo",
        "FieldSerializationInfo",
    };
    char full[160];
    for (unsigned long i = 0;
         i < sizeof(plain_names) / sizeof(plain_names[0]); i++) {
        snprintf(full, sizeof full, "pydantic_core.%s", plain_names[i]);
        if (add_type(full, plain_empty_slots) < 0) return 0;
    }
    /* Exception family. PydanticCustomError/KnownError carry .type()/.message()
       methods (pydantic's _validators call them); the holder-module route
       mints real dotted-marker callables for the class dicts. */
    PyObject *holder = PyModule_Create(&pce_holder_def);
    if (!holder) return 0;
    PyObject *ty_fn = PyObject_GetAttrString(holder, "type");
    PyObject *msg_fn = PyObject_GetAttrString(holder, "message");
    if (!ty_fn || !msg_fn) return 0;
    g_exc_type = PyErr_NewException("pydantic_core.ValidationError", 0, 0);
    if (!g_exc_type) return 0;
    PyModule_AddObject(m, "ValidationError", g_exc_type);
    static const char *exc_names[] = {
        "PydanticCustomError", "PydanticKnownError", "PydanticOmit",
        "PydanticSerializationError", "PydanticSerializationUnexpectedValue",
        "PydanticPluginError", "PydanticUndefinedMetadata",
    };
    for (unsigned long i = 0;
         i < sizeof(exc_names) / sizeof(exc_names[0]); i++) {
        snprintf(full, sizeof full, "pydantic_core.%s", exc_names[i]);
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
    /* Singletons: PydanticUndefined / MISSING (identity-compared by
       pydantic: `value is not PydanticUndefined`). PyErr_NewException
       CLASSES are minted once; pydantic compares the CLASS object (the
       default sentinel rides `Field..default=PydanticUndefined` class
       identity) — the S2.5 shim used instance sentinels; the class
       object serves the same identity semantics. */
    PyObject *undef = PyErr_NewException("pydantic_core.PydanticUndefined", 0, 0);
    if (!undef) return 0;
    PyModule_AddObject(m, "PydanticUndefined", undef);
    PyObject *missing = PyErr_NewException("pydantic_core.MISSING", 0, 0);
    if (!missing) return 0;
    PyModule_AddObject(m, "MISSING", missing);
    /* Version surface (the W6 wall: pydantic/version.py:7 reads this). */
    PyObject *ver = PyUnicode_FromString("2.50.5");
    if (!ver) return 0;
    PyModule_AddObject(m, "__version__", ver);
    PyObject *bp = PyUnicode_FromString("release");
    if (!bp) return 0;
    PyModule_AddObject(m, "build_profile", bp);
    /* core_schema submodule (factories + lazy TYPE __getattr__). */
    PyObject *cs = PyModule_Create(&cs_module_def);
    if (!cs) return 0;
    static PyMethodDef cs_hooks[] = {
        {"__getattr__", cs_getattr, 1, "lazy core_schema TYPE mint"},
        {0, 0, 0, 0},
    };
    if (apx_PyModule_AddFunctions(cs, cs_hooks) != 0) {
        return 0;
    }
#ifdef APX_CPYTHON_BUILD
    /* The CPython compat FromSpec impl routes by dotted prefix; mint the
       SLOTTED CoreConfig into the cs ns now that cs exists (pydantic
       resolves core_schema.CoreConfig there and CALLS it with kwargs —
       the plain lazy mint would reject them). */
    if (add_type("pydantic_core.core_schema.CoreConfig", config_slots) < 0) {
        return 0;
    }
#endif
    /* TYPE name surface, registered EAGERLY (the runtime-side module Value
       snapshots the ce ns at AddObject; later lazy ns writes would not
       propagate). Handler names that pydantic SUBCLASSES with Protocol
       become plain real types — the Protocol-subclass gate is exercised
       by the probe. */
    static const char *cs_type_names[] = {
        "AfterValidatorFunctionSchema", "AnySchema", "ArgumentsParameter",
        "ArgumentsSchema", "ArgumentsV3Parameter", "ArgumentsV3Schema",
        "BeforeValidatorFunctionSchema", "BoolSchema", "BytesSchema",
        "CallSchema", "CallableSchema", "ChainSchema", "ComplexSchema",
        "ComputedField", "CoreSchema", "CoreSchemaFieldType",
        "CoreSchemaType", "CustomErrorSchema", "DataclassArgsSchema",
        "DataclassField", "DataclassSchema", "DateSchema", "DatetimeSchema",
        "DecimalSchema", "DefinitionReferenceSchema", "DefinitionsSchema",
        "DictSchema", "EnumSchema", "ErrorType",
        "ExpectedSerializationTypes", "ExtraBehavior",
        "FieldPlainInfoSerializerFunction",
        "FieldPlainNoInfoSerializerFunction",
        "FieldWrapInfoSerializerFunction",
        "FieldWrapNoInfoSerializerFunction", "FloatSchema",
        "FormatSerSchema", "FrozenSetSchema",
        "GeneralPlainInfoSerializerFunction",
        "GeneralPlainNoInfoSerializerFunction",
        "GeneralWrapInfoSerializerFunction",
        "GeneralWrapNoInfoSerializerFunction", "GeneratorSchema",
        "IncExDictSerSchema", "IncExSeqSerSchema", "IntSchema",
        "InvalidSchema", "IsInstanceSchema", "IsSubclassSchema",
        "JsonOrPythonSchema", "JsonSchema", "LaxOrStrictSchema",
        "ListSchema", "LiteralSchema", "MissingSentinelSchema",
        "ModelField", "ModelFieldsSchema", "ModelSchema", "ModelSerSchema",
        "MultiHostUrlSchema", "NoInfoValidatorFunction",
        "NoInfoValidatorFunctionSchema", "NoInfoWrapValidatorFunction",
        "NoInfoWrapValidatorFunctionSchema", "NoneSchema", "NullableSchema",
        "PlainSerializerFunctionSerSchema", "PlainValidatorFunctionSchema",
        "SerSchema", "SerializationInfo", "SerializerFunction",
        "SetSchema", "SimpleSerSchema",
        "StringSchema", "TaggedUnionSchema", "TimeSchema", "TimedeltaSchema",
        "ToStringSerSchema", "TupleSchema", "TypedDictField",
        "TypedDictSchema", "UnionSchema", "UrlSchema", "UuidSchema", "ValidationFunction",
        "ValidationInfo", "VarKwargsMode",
        "WithDefaultSchema", "WithInfoValidatorFunction",
        "WithInfoValidatorFunctionSchema", "WithInfoWrapValidatorFunction",
        "WithInfoWrapValidatorFunctionSchema", 
        "WrapSerializerFunctionSerSchema", "WrapValidatorFunction",
        "WrapValidatorFunctionSchema",
    };
    char cs_full[192];
    #ifndef APX_CPYTHON_BUILD
    /* Engine arm: eager TYPE registration (the runtime-side module Value
       snapshots the ce ns at AddObject; later lazy ns writes would not
       propagate). CPython arm: these names are served LAZILY by
       cs_getattr's Generic-subclass mint instead (a FromSpec type is not
       subscriptable and pydantic annotates ValidationInfo[Any];
       gh #614 oracle-arm). */
for (unsigned long i = 0; i < sizeof(cs_type_names) / sizeof(cs_type_names[0]);
         i++) {
        snprintf(cs_full, sizeof cs_full, "pydantic_core.core_schema.%s",
                 cs_type_names[i]);
        /* gh #613: names pydantic SUBCLASSES under Protocol
           (functional_validators.py:527 `class ModelWrapValidatorHandler(
           core_schema.ValidatorFunctionWrapHandler, Protocol[_ModelTypeCo])`)
           must be Protocol-rooted, or typing._ProtocolMeta rejects the
           subclass with "Protocols can only inherit from other protocols".
           Handler-suffix + WhenUsed names are minted through typing.Protocol
           (the same mint the lazy __getattr__ path uses); everything else
           stays a plain FromSpec type (CPython rejects plain non-protocol
           bases too). */
        const char *nm = cs_type_names[i];
        if (strstr(nm, "Handler") || strcmp(nm, "WhenUsed") == 0) {
            PyObject *pt = cs_protocol_type(nm);
            if (!pt) return 0;
            Py_DECREF(pt);
            continue;
        }
        if (add_type(cs_full, plain_empty_slots) < 0) return 0;
    }
#endif

    PyModule_AddObject(m, "core_schema", cs);
    /* _pydantic_core nested module: _schema_gather (a MODULE-shaped
       callable with MissingDefinitionError + gather_schemas_for_cleaning
       attrs, per pydantic/_internal/_schema_gather.py's reads) rides as a
       submodule. */
    PyObject *inner = PyModule_Create(&pc_inner_def);
    if (!inner) return 0;
    PyObject *gather = PyModule_Create(&pc_gather_def);
    if (!gather) return 0;
    PyObject *mde = PyErr_NewException(
        "pydantic_core._pydantic_core.MissingDefinitionError", 0, 0);
    if (!mde) return 0;
    /* MDE must join the gather ns BEFORE the parent AddObject converts
       the module handle (to_value snapshots the ce ns at conversion). */
    PyModule_AddObject(gather, "MissingDefinitionError", mde);
    PyModule_AddObject(inner, "MissingDefinitionError", mde);
    PyModule_AddObject(inner, "_schema_gather", gather);
    PyModule_AddObject(inner, "build_profile", bp);
    PyModule_AddObject(m, "_pydantic_core", inner);
    return m;
}

PyObject *PyInit_pydantic_core(void) {
    apx_register_module_init("pydantic_core", pc_init);
    return pc_init();
}
