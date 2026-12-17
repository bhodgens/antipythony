/*
 * cefaces.c — probe-ce-1 idle-capacity sweep: ce/C-API face battery vs
 * CPython 3.14.7, same-source dual compile (the capsule.c/containers.c
 * differential-oracle pattern).
 *
 * Face groups probed:
 *   A. PyCapsule round-trip (Get/Set name/context/dtor, IsValid, CheckExact,
 *      null-pointer ctor, wrong-name GetPointer, invalid-object dialects).
 *   B. PyUnicode_Format family (%s %r %f %e %g %c %% + width/precision
 *      flags) — beyond the landed gh#404 %d/%x battery.
 *   C. List/Dict/Tuple C-API (SetItem/GetItem/Append/Insert: negative
 *      index, overwrite, wrong-type keys, OOB).
 *   D. PyErr_ family (Occurred/Clear/Fetch/Restore/NormalizeException,
 *      mismatched-type normalization).
 *
 * Every probe RETURNS a string/bool/int the DRIVER prints; error paths
 * return NULL and the driver prints the exception class + str(e).
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifdef APX_CPYTHON_BUILD
#include "apx_cpython_compat.h"
/* the probe reads fetched class tokens through apx_TypeName on BOTH arms
   (the apx_python.h macro maps it to apx_DisplayTypeName on ours); the
   compat header carries no such face — map it onto the CLASS OBJECT'S OWN
   tp_name (real Python.h: PyTypeObject is not opaque — the CPython read
   the issue rows pin; Py_TYPE(o)->tp_name would give the METATYPE name
   "type", not the class name). */
static inline const char *apx_TypeName(PyObject *o) {
    /* a CLASS object answers its OWN tp_name (Py_TYPE of a class is the
       metaclass "type"); an INSTANCE answers its class's tp_name. */
    if (o && PyType_Check(o)) return ((PyTypeObject *)o)->tp_name;
    return o ? Py_TYPE(o)->tp_name : "(null)";
}
#else
#include "apx_python.h"
#include <stdio.h>
#include <string.h>
#endif

/* ------------------------------------------------------------------ */
/* helpers                                                             */
/* ------------------------------------------------------------------ */

/* do(fn_name, callable): invoke a C probe callable stored as a capsule
   is overkill — instead each probe is exposed as its own module fn and
   the driver calls it; a shared `err_probe` helper renders exceptions. */

static char payload_buf[16];

/* Portability: PyTypeObject is an opaque void handle on the antipythony
   arm, so `((PyTypeObject*)cls)->tp_name` is illegal there. The header
   provides apx_TypeName(o) (a real tp_name read on the CPython arm via
   the compat header) — use it everywhere. */
static const char *exc_cls_name(PyObject *cls) {
    return cls ? apx_TypeName(cls) : "?";
}

/* =========== Face group A: PyCapsule =========== */

/* a_getctx: GetContext on a fresh capsule (default NULL). */
static PyObject *a_getctx(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, "A", 0);
    if (!c) return 0;
    void *ctx = PyCapsule_GetContext(c);
    int rc_set = PyCapsule_SetContext(c, (void *)0xBEEF);
    void *ctx2 = PyCapsule_GetContext(c);
    char msg[80];
    snprintf(msg, sizeof(msg), "default_null=%d set_rc=%d roundtrip=%d",
             ctx == 0, rc_set, ctx2 == (void *)0xBEEF);
    Py_DECREF(c);
    return PyUnicode_FromString(msg);
}

/* a_setctx_over: overwrite context twice. */
static PyObject *a_setctx_over(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, "A", 0);
    if (!c) return 0;
    PyCapsule_SetContext(c, (void *)0x1);
    PyCapsule_SetContext(c, (void *)0x2);
    void *ctx = PyCapsule_GetContext(c);
    char msg[40];
    snprintf(msg, sizeof(msg), "final=%d", ctx == (void *)0x2);
    Py_DECREF(c);
    return PyUnicode_FromString(msg);
}

/* a_getname_named / a_getname_null: name round-trip incl. rename. */
static PyObject *a_names(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, "first", 0);
    if (!c) return 0;
    const char *n1 = PyCapsule_GetName(c);
    int rc = PyCapsule_SetName(c, "second");
    const char *n2 = PyCapsule_GetName(c);
    int v2 = PyCapsule_IsValid(c, "second");
    int v1 = PyCapsule_IsValid(c, "first");
    char msg[128];
    snprintf(msg, sizeof(msg), "name1=%s rc=%d name2=%s valid2=%d valid_old=%d",
             n1 ? n1 : "(null)", rc, n2 ? n2 : "(null)", v2, v1);
    Py_DECREF(c);
    PyObject *c2 = PyCapsule_New((void *)payload_buf, 0, 0);
    if (!c2) return 0;
    const char *n3 = PyCapsule_GetName(c2);
    int rc2 = PyCapsule_SetName(c2, "adopt");
    const char *n4 = PyCapsule_GetName(c2);
    int vnull = PyCapsule_IsValid(c2, 0);
    size_t len = strlen(msg);
    snprintf(msg + len, sizeof(msg) - len, " | nullname=%s adopt_rc=%d adopted=%s valid_null=%d",
             n3 ? n3 : "(null)", rc2, n4 ? n4 : "(null)", vnull);
    Py_DECREF(c2);
    return PyUnicode_FromString(msg);
}

/* a_wrongname: GetPointer with wrong name -> error class + message. */
static PyObject *a_wrongname(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, "right", 0);
    if (!c) return 0;
    (void)PyCapsule_GetPointer(c, "wrong");
    int had_err = PyErr_Occurred() != 0;
    PyObject *cls = 0, *val = 0, *tb = 0;
    PyErr_Fetch(&cls, &val, &tb);
    const char *clsname = exc_cls_name(cls);
    PyObject *sval = val ? PyObject_Str(val) : 0;
    const char *utf8 = sval ? PyUnicode_AsUTF8(sval) : "?";
    char msg[256];
    snprintf(msg, sizeof(msg), "had_err=%d cls=%s msg=%s", had_err, clsname,
             utf8 ? utf8 : "?");
    Py_XDECREF(sval);
    Py_XDECREF(tb);
    Py_XDECREF(val);
    Py_XDECREF(cls);
    Py_DECREF(c);
    return PyUnicode_FromString(msg);
}

/* a_invalid: all getters/setters on a non-capsule (an int). */
static PyObject *a_invalid(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *bad = PyLong_FromLong(7);
    const char *names[7] = {"GetPointer", "GetName", "GetContext", "SetContext",
                            "GetDestructor", "SetDestructor", "SetName"};
    /* fire each; collect first error class + count */
    (void)PyCapsule_GetPointer(bad, "x");
    PyObject *cls0 = 0, *val0 = 0, *tb0 = 0;
    int any = PyErr_Occurred() != 0;
    PyErr_Fetch(&cls0, &val0, &tb0);
    const char *clsname = exc_cls_name(cls0);
    PyObject *sval = val0 ? PyObject_Str(val0) : 0;
    const char *utf8 = sval ? PyUnicode_AsUTF8(sval) : "?";
    PyErr_Clear();
    int fired = 1;
    (void)PyCapsule_GetName(bad);        if (PyErr_Occurred()) { PyErr_Clear(); fired++; }
    (void)PyCapsule_GetContext(bad);     if (PyErr_Occurred()) { PyErr_Clear(); fired++; }
    (void)PyCapsule_SetContext(bad, 0);  if (PyErr_Occurred()) { PyErr_Clear(); fired++; }
    (void)PyCapsule_GetDestructor(bad);  if (PyErr_Occurred()) { PyErr_Clear(); fired++; }
    (void)PyCapsule_SetDestructor(bad, 0); if (PyErr_Occurred()) { PyErr_Clear(); fired++; }
    (void)PyCapsule_SetName(bad, "x");   if (PyErr_Occurred()) { PyErr_Clear(); fired++; }
    int iv = PyCapsule_IsValid(bad, "x");
    int chk = PyCapsule_CheckExact(bad);
    Py_DECREF(bad);
    char msg[256];
    snprintf(msg, sizeof(msg), "any=%d cls=%s msg=%s raised=%d isvalid=%d checkexact=%d",
             any, clsname, utf8 ? utf8 : "?", fired, iv, chk);
    Py_XDECREF(sval);
    Py_XDECREF(tb0);
    Py_XDECREF(val0);
    Py_XDECREF(cls0);
    return PyUnicode_FromString(msg);
}

/* a_null_ctor: PyCapsule_New(NULL) error dialect. */
static PyObject *a_null_ctor(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *c = PyCapsule_New(0, "n", 0);
    if (!c) {
        PyObject *cls = 0, *val = 0, *tb = 0;
        PyErr_Fetch(&cls, &val, &tb);
        const char *clsname = exc_cls_name(cls);
        PyObject *sval = val ? PyObject_Str(val) : 0;
        const char *utf8 = sval ? PyUnicode_AsUTF8(sval) : "?";
        char msg[200];
        snprintf(msg, sizeof(msg), "cls=%s msg=%s", clsname, utf8 ? utf8 : "?");
        Py_XDECREF(sval);
        Py_XDECREF(tb);
        Py_XDECREF(val);
        Py_XDECREF(cls);
        return PyUnicode_FromString(msg);
    }
    Py_DECREF(c);
    return PyUnicode_FromString("no-error");
}

/* a_dtor_swap: destructor get/set/overwrite (not fired in this probe). */
static int probe_dtor_a(PyObject *capsule) { (void)capsule; return 0; }
static PyObject *a_dtor_swap(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *c = PyCapsule_New((void *)payload_buf, "d", (void *)&probe_dtor_a);
    if (!c) return 0;
    int get1 = PyCapsule_GetDestructor(c) == (void *)&probe_dtor_a;
    int rc = PyCapsule_SetDestructor(c, 0);
    int get2 = PyCapsule_GetDestructor(c) == 0;
    char msg[80];
    snprintf(msg, sizeof(msg), "get1=%d set_rc=%d get2=%d", get1, rc, get2);
    Py_DECREF(c);
    return PyUnicode_FromString(msg);
}

/* =========== Face group B: PyUnicode_Format =========== */

/* b_fmt(fmt, arg): PyUnicode_Format with a one-arg (non-tuple) arg. */
static PyObject *b_fmt1(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *f, *a;
    if (!PyArg_ParseTuple(args, "OO", &f, &a)) return 0;
    PyObject *r = PyUnicode_Format(f, a);
    if (!r) return 0;
    return r;
}

/* b_fmtt(fmt, tuple): the tuple-args form. */
static PyObject *b_fmtt(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *f, *a;
    if (!PyArg_ParseTuple(args, "OO", &f, &a)) return 0;
    /* the driver passes a real tuple; use it directly (portable across
       both arms — PySequence_Tuple is not in the apx subset) */
    PyObject *r = PyUnicode_Format(f, a);
    return r;
}

/* b_mapping: dict-as-args (%(name)s form). */
static PyObject *b_mapping(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *f, *a;
    if (!PyArg_ParseTuple(args, "OO", &f, &a)) return 0;
    PyObject *r = PyUnicode_Format(f, a);
    if (!r) return 0;
    return r;
}

/* =========== Face group C: list/dict/tuple C-API =========== */

/* c_list_ops: GetItem/SetItem/Insert/Append edge battery. */
static PyObject *c_list_ops(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *out = PyList_New(0);
    PyObject *l = PyList_New(2);
    if (!l || !out) return 0;
    PyList_SetItem(l, 0, PyLong_FromLong(10));
    PyList_SetItem(l, 1, PyLong_FromLong(20));
    /* overwrite via SetItem */
    PyList_SetItem(l, 1, PyLong_FromLong(99));
    PyObject *g0 = PyList_GetItem(l, 1);
    Py_INCREF(g0);
    PyList_Append(out, g0);
    Py_DECREF(g0);
    /* Append */
    PyObject *v42 = PyLong_FromLong(42);
    PyList_Append(l, v42);
    Py_DECREF(v42);
    PyObject *cp = PyList_GetSlice(l, 0, PyList_Size(l));
    PyList_Append(out, cp ? cp : Py_None);
    Py_XDECREF(cp);
    /* Insert at head, tail, -1, big */
    PyObject *ins;
    ins = PyLong_FromLong(-7); PyList_Insert(l, 0, ins); Py_DECREF(ins);
    PyObject *cp2 = PyList_GetSlice(l, 0, PyList_Size(l));
    PyList_Append(out, cp2 ? cp2 : Py_None);
    Py_XDECREF(cp2);
    ins = PyLong_FromLong(77); PyList_Insert(l, -1, ins); Py_DECREF(ins);
    PyObject *cp3 = PyList_GetSlice(l, 0, PyList_Size(l));
    PyList_Append(out, cp3 ? cp3 : Py_None);
    Py_XDECREF(cp3);
    ins = PyLong_FromLong(88); PyList_Insert(l, 1000, ins); Py_DECREF(ins);
    PyObject *cp4 = PyList_GetSlice(l, 0, PyList_Size(l));
    PyList_Append(out, cp4 ? cp4 : Py_None);
    Py_XDECREF(cp4);
    Py_DECREF(l);
    return out;
}

/* c_list_getitem_neg: GetItem(-1) dialect (CPython: no negative index). */
static PyObject *c_list_getitem_neg(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *l = PyList_New(2);
    if (!l) return 0;
    PyList_SetItem(l, 0, PyLong_FromLong(1));
    PyList_SetItem(l, 1, PyLong_FromLong(2));
    PyObject *r = PyList_GetItem(l, -1);
    if (!r) {
        PyObject *cls = 0, *val = 0, *tb = 0;
        PyErr_Fetch(&cls, &val, &tb);
        PyObject *sval = val ? PyObject_Str(val) : 0;
        const char *utf8 = sval ? PyUnicode_AsUTF8(sval) : "?";
        PyObject *out = PyUnicode_FromString(utf8 ? utf8 : "?");
        Py_XDECREF(sval);
        Py_XDECREF(tb);
        Py_XDECREF(val);
        Py_XDECREF(cls);
        Py_DECREF(l);
        return out;
    }
    Py_INCREF(r);
    Py_DECREF(l);
    return r;
}

/* c_list_setitem_oob(l, i, v): SetItem out of bounds. */
static PyObject *c_list_setitem_oob(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *l, *v;
    long i;
    if (!PyArg_ParseTuple(args, "OlO", &l, &i, &v)) return 0;
    if (PyList_SetItem(l, (Py_ssize_t)i, v) < 0) return 0;
    Py_RETURN_NONE;
}

/* c_dict_wrongkey: SetItem/Contains/DelItem with a list (unhashable) key. */
static PyObject *c_dict_wrongkey(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *d = PyDict_New();
    if (!d) return 0;
    PyObject *badkey = PyList_New(1);
    PyList_SetItem(badkey, 0, PyLong_FromLong(1));
    const char *step = "?";
    /* SetItem with unhashable */
    step = "setitem";
    if (PyDict_SetItem(d, badkey, PyLong_FromLong(1)) < 0) goto err;
    /* Contains with unhashable */
    step = "contains";
    if (PyDict_Contains(d, badkey) < 0) goto err;
    /* DelItem with unhashable */
    step = "delitem";
    if (PyDict_DelItem(d, badkey) < 0) goto err;
    /* GetItemWithError with unhashable */
    step = "getitem_we";
    if (!PyDict_GetItemWithError(d, badkey) && PyErr_Occurred()) goto err;
    Py_DECREF(badkey);
    Py_DECREF(d);
    Py_RETURN_NONE;
err:
    {
        PyObject *cls = 0, *val = 0, *tb = 0;
        PyErr_Fetch(&cls, &val, &tb);
        PyObject *sval = val ? PyObject_Str(val) : 0;
        const char *utf8 = sval ? PyUnicode_AsUTF8(sval) : "?";
        char msg[256];
        snprintf(msg, sizeof(msg), "step=%s msg=%s", step, utf8 ? utf8 : "?");
        Py_XDECREF(sval);
        Py_XDECREF(tb);
        Py_XDECREF(val);
        Py_XDECREF(cls);
        Py_DECREF(badkey);
        Py_DECREF(d);
        return PyUnicode_FromString(msg);
    }
}

/* c_dict_overwrite: SetItem overwrite same key; SetItemString overwrite. */
static PyObject *c_dict_overwrite(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *d = PyDict_New();
    if (!d) return 0;
    PyObject *k = PyLong_FromLong(5);
    PyDict_SetItem(d, k, PyLong_FromLong(1));
    PyDict_SetItem(d, k, PyLong_FromLong(2));
    PyDict_SetItemString(d, "s", PyUnicode_FromString("a"));
    PyDict_SetItemString(d, "s", PyUnicode_FromString("b"));
    PyObject *items = PyDict_Items(d);
    Py_DECREF(k);
    Py_DECREF(d);
    return items ? items : Py_None;
}

/* c_tuple_oob: GetItem OOB + negative on a real tuple. */
static PyObject *c_tuple_oob(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *t;
    long i;
    if (!PyArg_ParseTuple(args, "Ol", &t, &i)) return 0;
    PyObject *r = PyTuple_GetItem(t, (Py_ssize_t)i);
    if (!r) return 0;
    Py_INCREF(r);
    return r;
}

/* c_tuple_setitem_rc: SetItem on a tuple already returned to Python
   (refcount > 1) -> CPython SystemError dialect. */
static PyObject *c_tuple_setitem_rc(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *t;
    if (!PyArg_ParseTuple(args, "O", &t)) return 0;
    if (PyTuple_SetItem(t, 0, PyLong_FromLong(1)) < 0) return 0;
    Py_RETURN_NONE;
}

/* c_list_wrongrecv: PyList_Size / PyList_GetItem on a dict. */
static PyObject *c_list_wrongrecv(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyObject *d = PyDict_New();
    if (!d) return 0;
    Py_ssize_t n = PyList_Size(d);
    if (n >= 0) { Py_DECREF(d); Py_RETURN_NONE; }
    PyObject *cls = 0, *val = 0, *tb = 0;
    PyErr_Fetch(&cls, &val, &tb);
    PyObject *sval = val ? PyObject_Str(val) : 0;
    const char *utf8 = sval ? PyUnicode_AsUTF8(sval) : "?";
    PyObject *out = PyUnicode_FromString(utf8 ? utf8 : "?");
    Py_XDECREF(sval);
    Py_XDECREF(tb);
    Py_XDECREF(val);
    Py_XDECREF(cls);
    Py_DECREF(d);
    return out;
}

/* =========== Face group D: PyErr_ family =========== */

/* d_set_fetch_restore: SetString -> Fetch -> Clear -> Restore -> Fetch
   again; report the round-tripped (class, value). */
static PyObject *d_roundtrip(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyErr_SetString(PyExc_ValueError, "orig-msg");
    PyObject *cls = 0, *val = 0, *tb = 0;
    PyErr_Fetch(&cls, &val, &tb);
    int cleared = PyErr_Occurred() == 0;
    PyErr_Restore(cls, val, tb); /* steals */
    int after = PyErr_Occurred() != 0;
    /* now fetch again and describe */
    PyObject *cls2 = 0, *val2 = 0, *tb2 = 0;
    PyErr_Fetch(&cls2, &val2, &tb2);
    const char *clsname = exc_cls_name(cls2);
    PyObject *sval = val2 ? PyObject_Str(val2) : 0;
    const char *utf8 = sval ? PyUnicode_AsUTF8(sval) : "?";
    char msg[200];
    snprintf(msg, sizeof(msg), "cleared=%d restored=%d cls=%s val=%s",
             cleared, after, clsname, utf8 ? utf8 : "?");
    Py_XDECREF(sval);
    Py_XDECREF(tb2);
    Py_XDECREF(val2);
    Py_XDECREF(cls2);
    return PyUnicode_FromString(msg);
}

/* d_norm_mismatch: SetString(ValueError) -> NormalizeException; then
   SetObject with a WRONG-TYPE instance (TypeError instance under a
   ValueError class) -> Normalize -> what class survives. */
static PyObject *d_norm_mismatch(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *wrong_arg;
    if (!PyArg_ParseTuple(args, "O", &wrong_arg)) return 0;
    /* case 1: plain SetString normalize */
    PyErr_SetString(PyExc_ValueError, "plain");
    PyObject *c1 = 0, *v1 = 0, *t1 = 0;
    PyErr_Fetch(&c1, &v1, &t1);
    PyErr_NormalizeException(&c1, &v1, &t1);
    const char *cn1 = exc_cls_name(c1 );
    PyObject *s1 = v1 ? PyObject_Str(v1) : 0;
    const char *m1 = s1 ? PyUnicode_AsUTF8(s1) : "?";
    char msg[400];
    snprintf(msg, sizeof(msg), "plain cls=%s val=%s", cn1, m1 ? m1 : "?");
    Py_XDECREF(s1);
    Py_XDECREF(t1);
    Py_XDECREF(v1);
    Py_XDECREF(c1);
    PyErr_Clear();
    /* case 2: mismatched instance (TypeError instance raised as ValueError) */
    PyObject *wrong = wrong_arg; /* from the driver */
    PyErr_SetObject(PyExc_ValueError, wrong);
        PyObject *c2 = 0, *v2 = 0, *t2 = 0;
    PyErr_Fetch(&c2, &v2, &t2);
    PyErr_NormalizeException(&c2, &v2, &t2);
    const char *cn2 = exc_cls_name(c2 );
    PyObject *s2 = v2 ? PyObject_Str(v2) : 0;
    const char *m2 = s2 ? PyUnicode_AsUTF8(s2) : "?";
    size_t len = strlen(msg);
    snprintf(msg + len, sizeof(msg) - len, " | mismatch cls=%s val=%s", cn2,
             m2 ? m2 : "?");
    Py_XDECREF(s2);
    Py_XDECREF(t2);
    Py_XDECREF(v2);
    Py_XDECREF(c2);
    PyErr_Clear();
    /* case 3: normalize with a NON-exception instance as value */
    PyErr_SetObject(PyExc_ValueError, PyLong_FromLong(33));
    PyObject *c3 = 0, *v3 = 0, *t3 = 0;
    PyErr_Fetch(&c3, &v3, &t3);
    PyErr_NormalizeException(&c3, &v3, &t3);
    const char *cn3 = exc_cls_name(c3 );
    PyObject *s3 = v3 ? PyObject_Str(v3) : 0;
    const char *m3 = s3 ? PyUnicode_AsUTF8(s3) : "?";
    len = strlen(msg);
    snprintf(msg + len, sizeof(msg) - len, " | intval cls=%s val=%s", cn3,
             m3 ? m3 : "?");
    Py_XDECREF(s3);
    Py_XDECREF(t3);
    Py_XDECREF(v3);
    Py_XDECREF(c3);
    return PyUnicode_FromString(msg);
}

/* d_matches: ExceptionMatches on the LIVE error + Given variant. */
static PyObject *d_matches(PyObject *self, PyObject *args) {
    (void)self;
    PyObject *inst_arg;
    if (!PyArg_ParseTuple(args, "O", &inst_arg)) return 0;
    PyErr_SetString(PyExc_IndexError, "idx");
    int m1 = PyErr_ExceptionMatches(PyExc_LookupError);
    int m2 = PyErr_ExceptionMatches(PyExc_KeyError);
    int m3 = PyErr_ExceptionMatches(PyExc_IndexError);
    PyErr_Clear();
    /* the instance arrives from the driver (PyObject_CallFunction is not
       in the apx subset) */
    PyObject *inst = inst_arg;
    int g1 = PyErr_GivenExceptionMatches(inst, PyExc_LookupError);
    int g2 = PyErr_GivenExceptionMatches(inst, PyExc_ValueError);
    char msg[120];
    snprintf(msg, sizeof(msg), "live sub=%d nosub=%d exact=%d given sub=%d nosub=%d",
             m1, m2, m3, g1, g2);
    return PyUnicode_FromString(msg);
}

/* d_getraised: GetRaisedException / SetRaisedException round trip. */
static PyObject *d_getraised(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyErr_SetString(PyExc_RuntimeError, "move");
    PyObject *inst = PyErr_GetRaisedException();
    int cleared_after_get = PyErr_Occurred() == 0;
    const char *cn = inst ? apx_TypeName(inst) : "(null)";
    /* restore it */
    PyErr_SetRaisedException(inst); /* steals */
    int back = PyErr_Occurred() != 0;
    /* consume again for cleanliness */
    PyObject *cls = 0, *val = 0, *tb = 0;
    PyErr_Fetch(&cls, &val, &tb);
    const char *cn2 = exc_cls_name(cls);
    Py_XDECREF(tb);
    Py_XDECREF(val);
    Py_XDECREF(cls);
    char msg[160];
    snprintf(msg, sizeof(msg), "got=%s cleared=%d back=%d cls2=%s", cn,
             cleared_after_get, back, cn2);
    return PyUnicode_FromString(msg);
}

/* d_noerr: Occurred with no error; Clear with no error. */
static PyObject *d_noerr(PyObject *self, PyObject *args) {
    (void)self; (void)args;
    PyErr_Clear();
    int none = PyErr_Occurred() == 0;
    PyErr_Clear();
    int still = PyErr_Occurred() == 0;
    char msg[40];
    snprintf(msg, sizeof(msg), "none=%d still_clear=%d", none, still);
    return PyUnicode_FromString(msg);
}

static PyMethodDef cefaces_functions[] = {
    {"a_getctx", a_getctx, 1, "capsule context default/set/get"},
    {"a_setctx_over", a_setctx_over, 1, "capsule context overwrite"},
    {"a_names", a_names, 1, "capsule name round-trip + rename + adopt"},
    {"a_wrongname", a_wrongname, 1, "GetPointer wrong-name error dialect"},
    {"a_invalid", a_invalid, 1, "capsule fns on a non-capsule"},
    {"a_null_ctor", a_null_ctor, 1, "PyCapsule_New(NULL) dialect"},
    {"a_dtor_swap", a_dtor_swap, 1, "destructor get/set/overwrite"},
    {"b_fmt1", b_fmt1, 1, "PyUnicode_Format one-arg"},
    {"b_fmtt", b_fmtt, 1, "PyUnicode_Format tuple-args"},
    {"b_mapping", b_mapping, 1, "PyUnicode_Format mapping-args"},
    {"c_list_ops", c_list_ops, 1, "list SetItem/Append/Insert battery"},
    {"c_list_getitem_neg", c_list_getitem_neg, 1, "GetItem(-1) dialect"},
    {"c_list_setitem_oob", c_list_setitem_oob, 1, "SetItem OOB"},
    {"c_dict_wrongkey", c_dict_wrongkey, 1, "unhashable key steps"},
    {"c_dict_overwrite", c_dict_overwrite, 1, "SetItem/SetItemString overwrite"},
    {"c_tuple_oob", c_tuple_oob, 1, "tuple GetItem OOB/negative"},
    {"c_tuple_setitem_rc", c_tuple_setitem_rc, 1, "SetItem on shared tuple"},
    {"c_list_wrongrecv", c_list_wrongrecv, 1, "list fn on dict receiver"},
    {"d_roundtrip", d_roundtrip, 1, "Set/Fetch/Clear/Restore/Fetch"},
    {"d_norm_mismatch", d_norm_mismatch, 1, "NormalizeException cases"},
    {"d_matches", d_matches, 1, "ExceptionMatches live + given"},
    {"d_getraised", d_getraised, 1, "Get/SetRaisedException round trip"},
    {"d_noerr", d_noerr, 1, "Occurred/Clear with no error"},
    {0, 0, 0, 0},
};

static PyModuleDef cefaces_module = {
    "cefaces",
    "probe-ce-1 ce/C-API face sweep",
    -1,
    cefaces_functions,
};

static PyObject *cefaces_init(void) {
    return PyModule_Create(&cefaces_module);
}

PyObject *PyInit_cefaces(void) {
    apx_register_module_init("cefaces", cefaces_init);
    return cefaces_init();
}
