/*
 * antipythony C-API headers — S0 spike surface (Plan 10 leaf 10.02).
 *
 * SOURCE-compatible with the CPython subset extensions use; the LAYOUT is
 * OURS (PyTypeObject/PyObject are opaque handles — a rebuild-required ABI,
 * the locked v2 policy). Binary CPython extensions NEVER load (undefined
 * symbols / layout mismatch fail loudly).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifndef APX_PYTHON_H
#define APX_PYTHON_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque object handle (ob_refcnt first member — refcount emulation). */
typedef struct apx_object apx_PyObject;
typedef apx_PyObject PyObject;

typedef long Py_ssize_t_; /* placeholder kept for header readers */
#define Py_ssize_t long

/* Method-definition table walked by apx_PyModule_AddFunctions. */
typedef struct {
    const char *ml_name;
    apx_PyObject *(*ml_meth)(PyObject *self, PyObject *args);
    int ml_flags;
    const char *ml_doc;
} PyMethodDef;

/* Module-definition structure (m_name first — the layout contract). */
typedef struct {
    const char *m_name;
    const char *m_doc;
    Py_ssize_t m_size;
    PyMethodDef *m_methods;
} PyModuleDef;

/* Type-spec structures (PyType_FromSpec path — the measured PyO3 surface). */
typedef struct {
    const char *name;
    int basicsize;
    int itemsize;
    unsigned long flags;
} PyType_Spec;

typedef struct {
    int slot;
    void *pfunc;
} PyType_Slot;

/* Slot ids: CPython's typeslots.h values (the walker keys on them). */
#define Py_tp_dealloc 52
#define Py_tp_init    60
#define Py_tp_methods 64
#define Py_tp_new     65
#define Py_tp_getset  73
#define Py_tp_repr    75
#define Py_tp_str     76
#define Py_tp_getattr 3
/* --- leaf slice-A --- bf slot ids (CPython typeslots.h, probed 3.14). */
#define Py_bf_getbuffer     1
#define Py_bf_releasebuffer 2

typedef struct {
    const char *name;
    apx_PyObject *(*get)(PyObject *self, void *closure);
    int (*set)(PyObject *self, apx_PyObject *value, void *closure);
    void *doc;
    void *closure;
} PyGetSetDef;

/* ------------------------------------------------------------------ */
/* Singletons + refcount protocol                                      */
/* ------------------------------------------------------------------ */

apx_PyObject *apx_Py_None(void);
apx_PyObject *apx_Py_True(void);
apx_PyObject *apx_Py_False(void);

/* CPython macro compat: Py_None etc. expand to function calls on S0. */
#define Py_None   apx_Py_None()
#define Py_True   apx_Py_True()
#define Py_False  apx_Py_False()
#define Py_RETURN_NONE return Py_None
#define Py_RETURN_TRUE return Py_True
#define Py_RETURN_FALSE return Py_False

void Py_IncRef(PyObject *);
void Py_DecRef(PyObject *);
long Py_Refcnt(PyObject *);

#define Py_INCREF(o) Py_IncRef((PyObject *)(o))
#define Py_DECREF(o) Py_DecRef((PyObject *)(o))
#define Py_XINCREF(o) Py_IncRef((PyObject *)(o))
#define Py_XDECREF(o) Py_DecRef((PyObject *)(o))

/* Exception tokens (Str handles carrying the class name on S0). */
apx_PyObject *apx_PyExc_ValueError(void);
apx_PyObject *apx_PyExc_TypeError(void);
apx_PyObject *apx_PyExc_RuntimeError(void);
apx_PyObject *apx_PyExc_IndexError(void);
apx_PyObject *apx_PyExc_KeyError(void);
apx_PyObject *apx_PyExc_AttributeError(void);
apx_PyObject *apx_PyExc_NotImplementedError(void);
apx_PyObject *apx_PyExc_OverflowError(void);
apx_PyObject *apx_PyExc_ZeroDivisionError(void);
apx_PyObject *apx_PyExc_MemoryError(void);
apx_PyObject *apx_PyExc_SystemError(void);

#define PyExc_ValueError         apx_PyExc_ValueError()
#define PyExc_TypeError          apx_PyExc_TypeError()
#define PyExc_RuntimeError       apx_PyExc_RuntimeError()
#define PyExc_IndexError         apx_PyExc_IndexError()
#define PyExc_KeyError           apx_PyExc_KeyError()
#define PyExc_AttributeError     apx_PyExc_AttributeError()
#define PyExc_NotImplementedError apx_PyExc_NotImplementedError()
#define PyExc_OverflowError      apx_PyExc_OverflowError()
#define PyExc_ZeroDivisionError  apx_PyExc_ZeroDivisionError()
#define PyExc_MemoryError        apx_PyExc_MemoryError()
#define PyExc_BaseExceptionGroup apx_PyExc_BaseExceptionGroup()
#define PyExc_SystemError        apx_PyExc_SystemError()

/* ------------------------------------------------------------------ */
/* Constructors / converters                                           */
/* ------------------------------------------------------------------ */

PyObject *PyLong_FromLong(long);
PyObject *PyLong_FromString(const char *, char **, int);
PyObject *PyLong_FromLongLong(long long);
PyObject *PyLong_FromUnsignedLong(unsigned long);
/* leaf 1005a: the container band returns sizes as Python ints. */
PyObject *PyLong_FromSsize_t(Py_ssize_t v);
long PyLong_AsLong(PyObject *);
long long PyLong_AsLongLong(PyObject *);
PyObject *PyFloat_FromDouble(double);
double PyFloat_AsDouble(PyObject *);
PyObject *PyBool_FromLong(long);

PyObject *PyUnicode_FromString(const char *);
PyObject *PyUnicode_FromStringAndSize(const char *, Py_ssize_t);
const char *PyUnicode_AsUTF8AndSize(PyObject *, Py_ssize_t *);
#define PyUnicode_AsUTF8(o) PyUnicode_AsUTF8AndSize((o), (Py_ssize_t *)0)

PyObject *PyObject_Str(PyObject *);
PyObject *PyObject_Repr(PyObject *);
const char *apx_TypeName(PyObject *);

PyObject *PyTuple_New(Py_ssize_t);
Py_ssize_t PyTuple_Size(PyObject *);
int PyTuple_SetItem(PyObject *, Py_ssize_t, PyObject *);
PyObject *PyTuple_GetItem(PyObject *, Py_ssize_t);
PyObject *PyList_New(Py_ssize_t);
int PyList_Append(PyObject *, PyObject *);
PyObject *PyDict_New(void);
int PyDict_SetItemString(PyObject *, const char *, PyObject *);

/* ------------------------------------------------------------------ */
/* Module API                                                          */
/* ------------------------------------------------------------------ */

PyObject *PyModule_Create2(PyModuleDef *, int);
#define PyModule_Create(def) PyModule_Create2((def), 1013 /*API_VERSION*/)
int PyModule_AddObject(PyObject *m, const char *name, PyObject *v);
int apx_PyModule_AddFunctions(PyObject *m, PyMethodDef *table);

/* ------------------------------------------------------------------ */
/* Type API                                                            */
/* ------------------------------------------------------------------ */

int PyType_Ready(PyObject *);
/* Walk the spec slots + build the heap type; returns a new spec handle
   (usize index under the hood) or -1 with error set. */
long apx_PyType_FromSpec(PyType_Spec *spec, PyType_Slot *slots);
#define PyType_FromSpec(spec, slots) apx_PyType_FromSpec((spec), (slots))
/* GH #93 identity escape: the minted heaptype BLOCK address for a
   registered spec (0 = no block — the pre-#93 token-only shape). */
long apx_spec_heaptype_block(long spec_index);

/* ------------------------------------------------------------------ */
/* Call surface (leaf 10.04: REAL call-backs into the runtime)         */
/* ------------------------------------------------------------------ */

PyObject *PyObject_Call(PyObject *callable, PyObject *args, PyObject *kwds);
PyObject *PyObject_CallNoArgs(PyObject *callable);
PyObject *PyObject_CallOneArg(PyObject *callable, PyObject *arg);
PyObject *PyObject_Vectorcall(PyObject *callable, PyObject *const *args,
                              size_t nargsf, PyObject *kwnames);

/* The C payload block of a ce instance (tp_basicsize-sized; allocated by
   the runtime at tp_new, resolved through the side registry — the
   pydantic-core `&self` shape). NULL for non-payload objects. */
void *apx_InstancePayload(PyObject *o);
#define ApxInstancePayload(o) apx_InstancePayload((PyObject *)(o))

/* ------------------------------------------------------------------ */
/* Object protocol (leaf 1005b — the S1 wrapper band)                  */
/* ------------------------------------------------------------------ */

/* Rich-compare op codes (CPython object.h values). */
#define Py_LT 0
#define Py_LE 1
#define Py_EQ 2
#define Py_NE 3
#define Py_GT 4
#define Py_GE 5

/* PyMemberdef slot id for the FromSpec walker (pydantic probes it). */
#define Py_tp_members 68
/* Py_tp_descr_get / Py_tp_repr slots the probe's spec carries. */
#define Py_tp_doc 63

/* Attr: NEW reference on Get (NULL + AttributeError on miss); Set/Del
   return 0 ok / -1 error. SetAttr with a NULL value deletes (the C-API
   contract). GetOptionalAttr (3.13+ ABI): *result=NULL on miss, returns
   1 found / 0 miss (no error) / -1 error. */
PyObject *PyObject_GetAttr(PyObject *o, PyObject *name);
int PyObject_GetOptionalAttr(PyObject *o, PyObject *name, PyObject **result);
PyObject *PyObject_GetAttrString(PyObject *o, const char *name);
int PyObject_GetOptionalAttrString(PyObject *o, const char *name, PyObject **result);
int PyObject_SetAttr(PyObject *o, PyObject *name, PyObject *v);
int PyObject_SetAttrString(PyObject *o, const char *name, PyObject *v);
int PyObject_DelAttr(PyObject *o, PyObject *name);
int PyObject_DelAttrString(PyObject *o, const char *name);

/* Length: PyObject_Length is len() (-1 + TypeError when absent);
   PyObject_LengthHint is operator.length_hint (hint protocol, then len,
   then defaultvalue). */
Py_ssize_t PyObject_Length(PyObject *o);
Py_ssize_t PyObject_LengthHint(PyObject *o, Py_ssize_t defaultvalue);

/* Compare/truth: RichCompare returns a NEW Bool; RichCompareBool carries
   CPython's identity shortcut; IsTrue/Not honor __bool__/__len__. */
PyObject *PyObject_RichCompare(PyObject *o1, PyObject *o2, int op);
int PyObject_RichCompareBool(PyObject *o1, PyObject *o2, int op);
int PyObject_IsTrue(PyObject *o);
int PyObject_Not(PyObject *o);

/* Iter: GetIter returns a NEW iterator; IterNext returns a NEW item or
   NULL — NULL with NO error at exhaustion (CPython clears StopIteration
   before returning; check PyErr_Occurred() to distinguish error vs end).
   NOTE (CPython parity): PyIter_Next takes PyIter_Check as a CALLER
   precondition — a non-iterator is undefined behavior there (bpo-19005:
   the crash is BY DESIGN; CPython's own builtin next() guards first).
   apx_PyIter_Check gives extensions the same guard seam. */
PyObject *PyObject_GetIter(PyObject *o);
PyObject *PyObject_IterNext(PyObject *o);
int apx_PyIter_Check(PyObject *o);
#define PyIter_Check(o) apx_PyIter_Check((PyObject *)(o))

/* The CPython arm maps apx_DisplayTypeName onto the real type name. */
const char *apx_DisplayTypeName(PyObject *o);
#define apx_TypeName(o) apx_DisplayTypeName((PyObject *)(o))

/* Hash/Dir: Hash returns the CPython hash (-1 + TypeError unhashable);
   Dir returns a NEW sorted list. */
Py_ssize_t PyObject_Hash(PyObject *o);
PyObject *PyObject_Dir(PyObject *o);


/* ------------------------------------------------------------------ */
/* Error protocol                                                      */
/* ------------------------------------------------------------------ */

void PyErr_SetString(PyObject *exc, const char *msg);
void PyErr_Clear(void);
PyObject *PyErr_Occurred(void);

/* ------------------------------------------------------------------ */
/* Call surface (S0: parsing only — callbacks into Python are S1)      */
/* ------------------------------------------------------------------ */

/* Minimal PyArg_ParseTuple: format "ii" (two ints), "i" (one int),
   "s" (one str), "ss", "si", "d" (one float), "O" (any object).
   Returns 1 on success, 0 with error set. Implemented in apx_shim.c
   (varargs cannot cross the Rust boundary). */
int PyArg_ParseTuple(PyObject *args, const char *fmt, ...);

/* Extension-init registration: called from PyInit_<mod> before returning
   the module so the runtime can find it (the dlopen seam). */
void apx_register_module_init(const char *name, PyObject *(*init)(void));

/* --- leaf 1005a --- S1 container band: the residual PyDict_/PyList_/
   PyTuple_ surface. Unprefixed CPython-spelled symbols resolve against
   the running binary. Error dialect = CPython 3.14 (SystemError
   "Objects/<file>.c:<line>: bad argument to internal function" on
   wrong-typed receivers; IndexError/KeyError wording per the docs).
   Refcounts: SetItem STEALS; GetItem/Next BORROW (new ref handed out);
   Pop/GetItemRef/SetDefaultRef/GetItemStringRef/GetSlice/Copy return
   NEW references. */

/* PyDict lookups */
PyObject *PyDict_GetItem(PyObject *mp, PyObject *key);
PyObject *PyDict_GetItemWithError(PyObject *mp, PyObject *key);
int PyDict_GetItemRef(PyObject *mp, PyObject *key, PyObject **result);
PyObject *PyDict_GetItemString(PyObject *dp, const char *key);
int PyDict_GetItemStringRef(PyObject *mp, const char *key, PyObject **result);

/* PyDict mutation */
int PyDict_SetItem(PyObject *mp, PyObject *key, PyObject *item);
int PyDict_DelItem(PyObject *mp, PyObject *key);
int PyDict_DelItemString(PyObject *dp, const char *key);
void PyDict_Clear(PyObject *mp);
int PyDict_Contains(PyObject *mp, PyObject *key);
int PyDict_ContainsString(PyObject *mp, const char *key);
int PyDict_Pop(PyObject *dict, PyObject *key, PyObject **result);
int PyDict_PopString(PyObject *dict, const char *key, PyObject **result);
PyObject *PyDict_SetDefault(PyObject *mp, PyObject *key, PyObject *defaultobj);
int PyDict_SetDefaultRef(PyObject *mp, PyObject *key, PyObject *default_value,
                         PyObject **result);

/* PyDict views / bulk */
PyObject *PyDict_Keys(PyObject *mp);
PyObject *PyDict_Values(PyObject *mp);
PyObject *PyDict_Items(PyObject *mp);
Py_ssize_t PyDict_Size(PyObject *mp);
PyObject *PyDict_Copy(PyObject *mp);
int PyDict_Merge(PyObject *mp, PyObject *other, int override_);
int PyDict_Update(PyObject *mp, PyObject *other);
int PyDict_MergeFromSeq2(PyObject *d, PyObject *seq2, int override_);
int PyDict_Next(PyObject *mp, Py_ssize_t *ppos, PyObject **pkey,
                PyObject **pvalue);
/* Plan 10 S2 slice 3: the dict-watcher tier (crates/ap-ce/src/
   exports_weakdict.rs). The CPython 3.14 cpython/dictobject.h surface:
   the callback returns int, events ADDED=0 MODIFIED=1 DELETED=2 CLONED=3
   CLEARED=4 DEALLOCATED=5. */
typedef int (*apx_PyDict_WatchCallback)(int event, PyObject *dict,
                                        PyObject *key, PyObject *new_value);
int PyDict_AddWatcher(apx_PyDict_WatchCallback callback);
int PyDict_Watch(int watcher_id, PyObject *dict);
int PyDict_Unwatch(int watcher_id, PyObject *dict);

/* PyList residual */
Py_ssize_t PyList_Size(PyObject *);
PyObject *PyList_GetItem(PyObject *, Py_ssize_t);
PyObject *PyList_GetItemRef(PyObject *, Py_ssize_t);
int PyList_SetItem(PyObject *, Py_ssize_t, PyObject *);
PyObject *PyList_GetSlice(PyObject *, Py_ssize_t, Py_ssize_t);
int PyList_SetSlice(PyObject *, Py_ssize_t, Py_ssize_t, PyObject *);
int PyList_Insert(PyObject *, Py_ssize_t, PyObject *);
int PyList_Extend(PyObject *self, PyObject *iterable);
int PyList_Clear(PyObject *self);
int PyList_Sort(PyObject *);
int PyList_Reverse(PyObject *);
PyObject *PyList_AsTuple(PyObject *);

/* PyTuple residual (New/Size/SetItem/GetItem exist since S0) */
PyObject *PyTuple_GetSlice(PyObject *, Py_ssize_t, Py_ssize_t);
/* PyTuple_Pack: varargs cannot cross the Rust boundary; the macro routes
   through a C helper building the arg array (apx_shim.c). */
PyObject *apx_PyTuple_PackV(Py_ssize_t n, ...);
#define PyTuple_Pack(n, ...) apx_PyTuple_PackV((n), __VA_ARGS__)

/* --- leaf 1005c --- */
/* S1 error/traceback band: PyErr_Format (varargs — lives in apx_shim.c),
   the Fetch/Restore family, NewException, and the frame/code/gen
   projections. All differential-proven in tests/ce-s1/errtb.c. */

PyObject *PyErr_Format(PyObject *exc, const char *fmt, /* ... */ ...);

/* Attribute + bytes/unicode accessors the errtb band probes use
   (PyObject_GetAttrString / PyBytes_Size / PyUnicode_GetLength /
   PyLong_FromSsize_t). */
PyObject *PyObject_GetAttrString(PyObject *o, const char *name);
Py_ssize_t PyBytes_Size(PyObject *o);
/* leaf 1006: raw bytes view (PyBytes_AsString on CPython). */
const char *apx_BytesData(PyObject *o);
Py_ssize_t PyUnicode_GetLength(PyObject *o);
PyObject *PyLong_FromSsize_t(Py_ssize_t v);

void PyErr_NormalizeException(PyObject **exc, PyObject **val, PyObject **tb);
int PyErr_ExceptionMatches(PyObject *exc);
int PyErr_GivenExceptionMatches(PyObject *given, PyObject *exc);
void PyErr_Fetch(PyObject **exc, PyObject **val, PyObject **tb);
void PyErr_Restore(PyObject *exc, PyObject *val, PyObject *tb);
void PyErr_SetObject(PyObject *exc, PyObject *val);
PyObject *PyErr_GetRaisedException(void);
void PyErr_SetRaisedException(PyObject *exc);
/* Plan 10 S2 slice 3: the weakref tier (crates/ap-ce/src/
   exports_weakdict.rs) — the stable-abi3 weakref C-API surface.
   PyWeakref_GetRef: 1 live (strong ref out) / 0 dead (*out = NULL) /
   -1 error. PyObject_ClearWeakRefs: void (the dealloc-path helper). */
PyObject *PyWeakref_NewRef(PyObject *ob, PyObject *callback);
int PyWeakref_GetRef(PyObject *reference, PyObject **object);
void PyObject_ClearWeakRefs(PyObject *object);

/* Plan 10 S2 slice 3: the arena tier (cpython/objimpl.h face — ctx +
   alloc + free, NO realloc member on 3.14). Get/Set are void. */
typedef struct {
    void *ctx;
    void *(*alloc)(void *ctx, size_t size);
    void (*free)(void *ctx, void *ptr, size_t size);
} apx_PyObjectArenaAllocator;
#define PyObjectArenaAllocator apx_PyObjectArenaAllocator
void PyObject_GetArenaAllocator(PyObjectArenaAllocator *allocator);
void PyObject_SetArenaAllocator(PyObjectArenaAllocator *allocator);

PyObject *PyErr_NewException(const char *name, PyObject *base, PyObject *dict);
PyObject *PyErr_NewExceptionWithDoc(const char *name, const char *doc,
                                    PyObject *base, PyObject *dict);

/* Frame/code/gen projections (CPython 3.14 pyframe.h/cpython code.h
   spellings; each resolves through the LIVE runtime frame chain). Our
   code handles are ordinary PyObject handles (CPython's PyCodeObject is
   itself a PyObject subclass — source-compatible at this ABI). */
PyObject *PyFrame_GetCode(PyObject *frame);
PyObject *PyFrame_GetBack(PyObject *frame);
PyObject *PyFrame_GetLocals(PyObject *frame);
PyObject *PyFrame_GetGlobals(PyObject *frame);
PyObject *PyFrame_GetBuiltins(PyObject *frame);
PyObject *PyFrame_GetGenerator(PyObject *frame);
int PyFrame_GetLasti(PyObject *frame);
int PyFrame_GetLineNumber(PyObject *frame);
PyObject *PyFrame_GetVar(PyObject *frame, PyObject *name);
PyObject *PyFrame_GetVarString(PyObject *frame, const char *name);

PyObject *PyCode_GetCode(PyObject *code);
PyObject *PyCode_GetVarnames(PyObject *code);
PyObject *PyCode_GetCellvars(PyObject *code);
PyObject *PyCode_GetFreevars(PyObject *code);
PyObject *PyCode_NewEmpty(const char *filename, const char *funcname,
                          int lineno);

PyObject *PyGen_GetCode(PyObject *gen);

/* --- fix-t5-frameval: the frame-eval introspection band (CPython 3.14
   ceval.h / cpython/code.h exact signatures). PyTracefunc is CPython's
   (obj, frame, what, arg) -> int callback; SetProfileAllThreads records
   it (see NEXT-T5-FRAMEVAL.md). --- */
int PyCode_Addr2Line(PyObject *code, int byte_offset);
PyObject *PyEval_GetBuiltins(void);
PyObject *PyEval_GetFrame(void);
PyObject *PyEval_GetFrameLocals(void);
typedef int (*PyTracefunc)(PyObject *obj, PyObject *frame, int what,
                           PyObject *arg);
void PyEval_SetProfileAllThreads(PyTracefunc func, PyObject *arg);

/* --- leaf 1006 --- */
/* S1 hard-members band: PyLong import/export (CPython 3.14
   cpython/longintrepr.h shapes), GC bridging (tp_traverse -> collector
   edges; CONSERVATION-CRITICAL), method/class ctors + PyMutex/
   PyUnstable/Py_Version, PyMem allocator front, PyGILState bookkeeping.
   Error dialect = CPython 3.14 ("expect int, got %T", the
   longobject.c:1215 BadInternalCall line, "ndigits must be positive").
   Refcounts: the ctors return NEW references holding strong refs to
   their args; PyLong_Export's compact arm fills the struct in place;
   FreeExport is a no-op on our process-lifetime digit snapshots. */

/* PyLong import/export (the 3.14 layout: 30-bit digits, LSB first). */
typedef struct {
    uint8_t bits_per_digit;
    uint8_t digit_size;
    int8_t digits_order;
    int8_t digit_endianness;
} PyLongLayout;

typedef struct {
    int64_t value;
    uint8_t negative;
    Py_ssize_t ndigits;
    const void *digits;
    uintptr_t _reserved;
} PyLongExport;

const PyLongLayout *PyLong_GetNativeLayout(void);
int PyLong_Export(PyObject *obj, PyLongExport *export_long);
void PyLong_FreeExport(PyLongExport *export_long);

/* AsNativeBytes flag constants (CPython longobject.h values). */
#define Py_ASNATIVEBYTES_DEFAULTS -1
#define Py_ASNATIVEBYTES_BIG_ENDIAN 0
#define Py_ASNATIVEBYTES_LITTLE_ENDIAN 1
#define Py_ASNATIVEBYTES_NATIVE_ENDIAN 3
#define Py_ASNATIVEBYTES_UNSIGNED_BUFFER 4
#define Py_ASNATIVEBYTES_REJECT_NEGATIVE 8
#define Py_ASNATIVEBYTES_ALLOW_INDEX 16

Py_ssize_t PyLong_AsNativeBytes(PyObject *v, void *buffer, Py_ssize_t n_bytes,
                                int flags);
PyObject *PyLong_FromNativeBytes(const void *buffer, size_t n_bytes, int flags);
PyObject *PyLong_FromUnsignedNativeBytes(const void *buffer, size_t n_bytes,
                                         int flags);

/* PyLongWriter (the Import/Export block's third piece). The writer handle
   is an opaque usize index; digits is a u32 array (30-bit values, LSB
   first) the caller fills through *digits before Finish. */
typedef size_t apx_writer_handle;
typedef size_t apx_unicode_writer; /* the PyUnicodeWriter band (pydiff) */
apx_writer_handle PyLongWriter_Create(int negative, Py_ssize_t ndigits,
                                      void **digits);
PyObject *PyLongWriter_Finish(apx_writer_handle writer);
void PyLongWriter_Discard(apx_writer_handle writer);

/* GC bridging: the traverse fn ABI (CPython traverseproc) + the registry
   seam the collector drains. Py_VISIT-style visits carry PyObject*
   handles; the visitor converts to GC-registry addresses. */
typedef int (*apx_visitproc)(PyObject *, void *);
typedef int (*apx_traverseproc)(PyObject *, apx_visitproc, void *);
int apx_GC_TraverseRegister(size_t payload_key, apx_traverseproc traverse);
int apx_GC_TraverseUnregister(size_t payload_key);

/* PyObject_GC_ family (the handle layer: Track/UnTrack/Del are no-ops;
   edges flow through the traverse registry instead). */
PyObject *PyObject_GC_New(Py_ssize_t basicsize);
void PyObject_GC_Track(PyObject *);
void PyObject_GC_UnTrack(PyObject *);
void PyObject_GC_Del(PyObject *);

/* Method/class ctors (all return NEW references). */
PyObject *PyMethod_New(PyObject *callable, PyObject *self);
PyObject *PyClassMethod_New(PyObject *callable);
PyObject *PyStaticMethod_New(PyObject *callable);
PyObject *PyInstanceMethod_New(PyObject *callable);
PyObject *apx_PyMethod_Function(PyObject *m); /* m.__func__ (new ref) */
PyObject *apx_PyMethod_Self(PyObject *m);     /* m.__self__ (new ref) */
/* T5 descfunc (gh #75): the instancemethod GET_FUNCTION face (the raw +0x10
   word pybind's overload-chain sibling walk reads). Returns the wrapped
   callable (new reference); NULL on a non-instancemethod arg. */
PyObject *apx_PyInstanceMethod_Function(PyObject *im);

/* Type tokens (function-like on the source-shim model). The _name
   accessors answer the token's type NAME (the "method"/"function"/...
   strings the differential pins). */
const char *apx_TypeNameOf(PyObject *o);
const char *apx_PyFunction_Type_name(void);
const char *apx_PyMethod_Type_name(void);
const char *apx_PyClassMethod_Type_name(void);
const char *apx_PyStaticMethod_Type_name(void);
const char *apx_PyInstanceMethod_Type_name(void);
PyObject *apx_PyMethod_Type(void);
PyObject *apx_PyFunction_Type(void);
PyObject *apx_PyClassMethod_Type(void);
PyObject *apx_PyStaticMethod_Type(void);
PyObject *apx_PyInstanceMethod_Type(void);
#define PyMethod_Type        (*apx_PyMethod_Type())
#define PyFunction_Type      (*apx_PyFunction_Type())
#define PyClassMethod_Type   (*apx_PyClassMethod_Type())
#define PyStaticMethod_Type  (*apx_PyStaticMethod_Type())
#define PyInstanceMethod_Type (*apx_PyInstanceMethod_Type())

/* PyMutex: opaque 1-byte-of-state struct (layout OURS; the impl keeps
   per-address state in the runtime). */
typedef struct { char _apx_opaque; } PyMutex;
void PyMutex_Lock(PyMutex *m);
void PyMutex_Unlock(PyMutex *m);
int PyMutex_IsLocked(PyMutex *m);

/* Py_Version / Py_GetVersion. Py_Version rides the accessor fn (data
   symbols don't cross the source-shim model). */
unsigned long apx_Py_Version(void);
#define Py_Version (apx_Py_Version())
const char *Py_GetVersion(void);

/* PyUnstable markers (no-op-able on S1). */
long PyUnstable_InterpreterState_GetID(void);
int PyUnstable_Type_AssignVersionTag(PyObject *type);
int PyUnstable_Long_IsCompact(PyObject *op);
Py_ssize_t PyUnstable_Long_CompactValue(PyObject *op);
void PyUnstable_Object_ClearWeakRefsNoCallbacks(PyObject *);

/* PyMem allocator front (+ Raw). size 0 -> NON-NULL (CPython posture). */
void *PyMem_Malloc(size_t size);
void *PyMem_Calloc(size_t nelem, size_t elsize);
void *PyMem_Realloc(void *ptr, size_t new_size);
void PyMem_Free(void *ptr);
void *PyMem_RawMalloc(size_t size);
void *PyMem_RawCalloc(size_t nelem, size_t elsize);
void *PyMem_RawRealloc(void *ptr, size_t new_size);
void PyMem_RawFree(void *ptr);

/* PyGILState bookkeeping (the 02.09 no-GIL model: depth counter, no
   locks). Ensure/Release nest; Check answers the Ensure depth. */
typedef int PyGILState_STATE;
void PyGILState_Release(PyGILState_STATE);
int PyGILState_Check(void);
PyGILState_STATE PyGILState_Ensure(void);
void *PyEval_SaveThread(void);
void PyEval_RestoreThread(void *tstate);
int PyEval_ThreadsInitialized(void);

/* T5 R7 threadstate/tss/interp band (fix-t5-r7): the bookkeeping model
   (single interpreter, no GIL — states are opaque identity tokens; the
   attach/detach bracket is a process-global cell flip). CPython 3.14.7
   signatures, exact spellings; opaque tokens ride as void*. */
void *PyThreadState_Get(void);
void *PyThreadState_GetUnchecked(void);
void *_PyThreadState_GetCurrent(void);
void PyEval_AcquireThread(void *tstate);
void PyEval_ReleaseThread(void *tstate);
void *PyGILState_GetThisThreadState(void);
void *PyInterpreterState_Get(void);
void *PyInterpreterState_GetDict(void *interp);
void *PyInterpreterState_ThreadHead(void *interp);
void *PyThreadState_New(void *interp);
void PyThreadState_Clear(void *tstate);
void PyThreadState_Delete(void *tstate);
void PyThreadState_DeleteCurrent(void);
void *PyThreadState_Swap(void *tstate);
void *PyThreadState_Next(void *tstate);
void *PyThreadState_GetDict(void);
void *PyThreadState_GetFrame(void *tstate);
/* The TSS keyed table. The key struct is opaque here; Py_tss_NEEDS_INIT
   is zero-initialization (declare the struct layout for the caller). */
typedef struct { unsigned long long _apx_key; } Py_tss_t;
int PyThread_tss_create(Py_tss_t *key);
int PyThread_tss_set(Py_tss_t *key, void *value);
void *PyThread_tss_get(Py_tss_t *key);
void PyThread_tss_delete(Py_tss_t *key);


/* T5 R6 manageddict/unstable band (fix-t5-r6): the CPython 3.14 unstable
   C-API tier the torch chain stops at (_PyObject_ClearManagedDict).
   Manageddict operates on the managed dict (the instance __dict__ store
   getattr answers from). Visitproc/freefunc: CPython typedefs. */
typedef int (*apx_visitproc)(PyObject *, void *);
typedef void (*apx_freefunc)(void *);
#define visitproc apx_visitproc
#define freefunc apx_freefunc
void PyObject_ClearManagedDict(PyObject *obj);
int PyObject_VisitManagedDict(PyObject *obj, visitproc visit, void *arg);
int _PyObject_SetManagedDict(PyObject *obj, PyObject *new_dict);
Py_ssize_t PyUnstable_Eval_RequestCodeExtraIndex(freefunc free);
int PyUnstable_Code_SetExtra(PyObject *code, Py_ssize_t index, void *extra);
int PyUnstable_Code_GetExtra(PyObject *code, Py_ssize_t index, void **extra);
int PyUnstable_TryIncRef(PyObject *op);
void PyUnstable_EnableTryIncRef(PyObject *op);

/* T5 EFH band (fix-t5-efh): the eval-frame-hook family the torch R10
   chain gates at (_PyEval_EvalFrameDefault). CPython 3.14.7 signatures
   (pystate.c / pycore_pystate.h / ceval.c). The hook type:
   PyObject *(*)(PyThreadState *, _PyInterpreterFrame *, int). */
typedef PyObject *(*apx_frame_eval_func)(void *, void *, int);
#define _PyFrameEvalFunction apx_frame_eval_func
PyObject *_PyEval_EvalFrameDefault(void *tstate, void *frame, int throwflag);
_PyFrameEvalFunction _PyInterpreterState_GetEvalFrameFunc(void *interp);
void _PyInterpreterState_SetEvalFrameFunc(void *interp,
                                          _PyFrameEvalFunction eval_frame);
void _PyEval_StopTheWorld(void *interp);
void _PyEval_StartTheWorld(void *interp);
int _PyEval_SliceIndex(PyObject *v, Py_ssize_t *pi);

#ifdef __cplusplus
}
#endif
#endif /* APX_PYTHON_H */
// --- leaf 1005b ---

/* ------------------------------------------------------------------ */
/* leaf pydantic-probe: pydantic-core's 110-member residual demand.    */
/* Wrapper members per the landed band patterns (one owner per C       */
/* symbol; CPython-spelled unprefixed exports). Structural members     */
/* (type tokens, PyExc_ data, FromSpec family) route through the       */
/* established accessors; behavior-bearing members route through the   */
/* runtime vtable (the 1005b model).                                   */
/* ------------------------------------------------------------------ */

/* PyExc_ data symbols -> accessor fn macros (the apx_PyExc_ pattern). */
apx_PyObject *apx_PyExc_BaseException(void);
apx_PyObject *apx_PyExc_Exception(void);
apx_PyObject *apx_PyExc_AssertionError(void);
apx_PyObject *apx_PyExc_ImportError(void);
apx_PyObject *apx_PyExc_LookupError(void);
apx_PyObject *apx_PyExc_DeprecationWarning(void);
apx_PyObject *apx_PyExc_BaseExceptionGroup(void);
apx_PyObject *apx_PyExc_UnicodeDecodeError(void);
apx_PyObject *apx_PyExc_UserWarning(void);
apx_PyObject *apx_PyExc_RecursionError(void);
#define PyExc_BaseException      apx_PyExc_BaseException()
#define PyExc_Exception          apx_PyExc_Exception()
#define PyExc_AssertionError     apx_PyExc_AssertionError()
#define PyExc_ImportError        apx_PyExc_ImportError()
#define PyExc_LookupError        apx_PyExc_LookupError()
#define PyExc_DeprecationWarning apx_PyExc_DeprecationWarning()
#define PyExc_BaseExceptionGroup apx_PyExc_BaseExceptionGroup()
#define PyExc_UnicodeDecodeError apx_PyExc_UnicodeDecodeError()
#define PyExc_UserWarning        apx_PyExc_UserWarning()
#define PyExc_RecursionError     apx_PyExc_RecursionError()

/* Type tokens (function-like; the 1006 PyMethod_Type pattern). */
apx_PyObject *apx_PyType_Type(void);
apx_PyObject *apx_PyBaseObject_Type(void);
apx_PyObject *apx_PyBool_Type(void);
apx_PyObject *apx_PyByteArray_Type(void);
apx_PyObject *apx_PyBytes_Type(void);
apx_PyObject *apx_PyComplex_Type(void);
apx_PyObject *apx_PyDict_Type(void);
apx_PyObject *apx_PyFloat_Type(void);
apx_PyObject *apx_PyFrozenSet_Type(void);
apx_PyObject *apx_PyList_Type(void);
apx_PyObject *apx_PyLong_Type(void);
apx_PyObject *apx_PyModule_Type(void);
apx_PyObject *apx_PySet_Type(void);
apx_PyObject *apx_PyTuple_Type(void);
apx_PyObject *apx_PyUnicode_Type(void);
#define PyType_Type        (*apx_PyType_Type())
#define PyBaseObject_Type  (*apx_PyBaseObject_Type())
#define PyBool_Type        (*apx_PyBool_Type())
#define PyByteArray_Type   (*apx_PyByteArray_Type())
#define PyBytes_Type       (*apx_PyBytes_Type())
#define PyComplex_Type     (*apx_PyComplex_Type())
#define PyDict_Type        (*apx_PyDict_Type())
#define PyFloat_Type       (*apx_PyFloat_Type())
#define PyFrozenSet_Type   (*apx_PyFrozenSet_Type())
#define PyList_Type        (*apx_PyList_Type())
#define PyLong_Type        (*apx_PyLong_Type())
#define PyModule_Type      (*apx_PyModule_Type())
#define PySet_Type         (*apx_PySet_Type())
#define PyTuple_Type       (*apx_PyTuple_Type())
#define PyUnicode_Type     (*apx_PyUnicode_Type())

/* T5 R3: the arm-neutral POINTER spelling of a _Type token (same-source
   differential sources). Here &(*accessor()) collapses to the accessor's
   token pointer. (The CPython compat header spells it (&X) — the struct
   address IS the type object pointer there.) */
#define APX_TYPE_TOKEN(t)  (&(t))

/* Behavior members (Rust side; CPython-spelled symbols). */
PyObject *PyByteArray_AsString(PyObject *);
Py_ssize_t PyByteArray_Size(PyObject *);
PyObject *PyBytes_FromStringAndSize(const char *, Py_ssize_t);
PyObject *PyCMethod_New(PyMethodDef *def, PyObject *self, PyObject *module,
                        PyObject *type_);
int PyCallable_Check(PyObject *);
void *PyCapsule_Import(const char *name, int no_block);
/* Plan 10 S2 slice 2: the capsule tier (crates/ap-ce/src/exports_capsule.rs).
   The stable-abi3 surface: New/GetPointer/IsValid/GetDestructor/SetDestructor/
   GetContext/SetContext/GetName/SetName + the PyCapsule_Type token fn. */
PyObject *PyCapsule_New(void *pointer, const char *name, void *destructor);
void *PyCapsule_GetPointer(PyObject *capsule, const char *name);
int PyCapsule_IsValid(PyObject *capsule, const char *name);
void *PyCapsule_GetDestructor(PyObject *capsule);
int PyCapsule_SetDestructor(PyObject *capsule, void *destructor);
void *PyCapsule_GetContext(PyObject *capsule);
int PyCapsule_SetContext(PyObject *capsule, void *context);
const char *PyCapsule_GetName(PyObject *capsule);
int PyCapsule_SetName(PyObject *capsule, const char *name);
int PyCapsule_CheckExact(PyObject *capsule);
#define PyCapsule_Type (*apx_PyCapsule_Type())
PyObject *apx_PyCapsule_Type(void);
PyObject *PyComplex_FromDoubles(double real, double imag);
double PyComplex_RealAsDouble(PyObject *);
double PyComplex_ImagAsDouble(PyObject *);
void PyErr_PrintEx(int exit_on_error);
#define PyErr_Print() PyErr_PrintEx(1)
int PyErr_WarnEx(PyObject *category, const char *message, Py_ssize_t stack_level);
void PyErr_WriteUnraisable(PyObject *exc);
PyObject *PyException_GetCause(PyObject *);
PyObject *PyException_GetTraceback(PyObject *);
void PyException_SetCause(PyObject *, PyObject *);
int PyException_SetTraceback(PyObject *, PyObject *);
/* gh #550: CPython's PyImport_Import takes a str OBJECT (PyObject *name);
   the historic `const char *` spelling made gcc reject CPython-style
   callers (pydantic_diff: PyImport_Import(PyUnicode_FromString(...))).
   The runtime keeps the dual-shape accept for legacy sources. */
PyObject *PyImport_Import(PyObject *name);
Py_ssize_t PyInterpreterState_GetID(void);
PyObject *PyIter_NextItem(PyObject *iter, int *has_next);
PyObject *PyLong_AsUnsignedLongLong(PyObject *);
PyObject *PyLong_FromInt32(int32_t v);
PyObject *PyLong_FromUInt32(uint32_t v);
PyObject *PyLong_FromUnsignedLongLong(unsigned long long v);
PyObject *PyMapping_Items(PyObject *o);
void PyModuleDef_Init(void *def);
int PyModule_ExecDef(PyObject *module, void *def);
PyObject *PyModule_FromDefAndSpec2(void *def, PyObject *spec,
                                   int module_api_version);
PyObject *PyModule_GetNameObject(PyObject *module);
PyObject *PyNumber_Index(PyObject *o);
PyObject *PyNumber_Remainder(PyObject *a, PyObject *b);
PyObject *PyNumber_TrueDivide(PyObject *a, PyObject *b);
int PyObject_DelItem(PyObject *o, PyObject *key);
void PyObject_Free(void *p);
PyObject *PyObject_GenericGetDict(PyObject *o, void *context);
int PyObject_GenericSetAttr(PyObject *o, PyObject *name, PyObject *v);
int PyObject_GenericSetDict(PyObject *o, PyObject *v, void *context);
PyObject *PyObject_GetItem(PyObject *o, PyObject *key);
int PyObject_HasAttrWithError(PyObject *o, PyObject *name);
PyObject *PyObject_Init(PyObject *self, PyObject *type_);
int PyObject_IsInstance(PyObject *inst, PyObject *cls);
int PyObject_IsSubclass(PyObject *derived, PyObject *cls);
int PyObject_SetItem(PyObject *o, PyObject *key, PyObject *v);
Py_ssize_t PyObject_Size(PyObject *o);
PyObject *PyObject_VectorcallDict(PyObject *callable, PyObject *const *args,
                                  size_t nargsf, PyObject *kwnames);
PyObject *PyObject_VectorcallMethod(PyObject *name, PyObject *const *args,
                                    size_t nargsf, PyObject *kwnames);
int PySequence_Check(PyObject *o);
int PySequence_Contains(PyObject *seq, PyObject *ob);
int PySet_Add(PyObject *set, PyObject *key);
int PySet_Contains(PyObject *set, PyObject *key);
PyObject *PySet_New(PyObject *iterable);
PyObject *PyFrozenSet_New(PyObject *iterable);
int PyTraceBack_Print(PyObject *tb, PyObject *f);
int PyType_Freeze(PyObject *type_);
PyObject *PyType_FromSpec_ExactStub(PyObject *spec); /* real FromSpec: macro below */
#define PyType_FromSpec_Real PyType_FromSpec
PyObject *PyType_GenericAlloc(PyObject *type_, Py_ssize_t nitems);
PyObject *PyType_GetModuleName(PyObject *type_);
PyObject *PyType_GetName(PyObject *type_);
PyObject *PyType_GetQualName(PyObject *type_);
int PyType_IsSubtype(PyObject *a, PyObject *b);
PyObject *PyUnicodeDecodeError_Create(const char *encoding,
                                      const char *object,
                                      Py_ssize_t length,
                                      Py_ssize_t start,
                                      Py_ssize_t end,
                                      const char *reason);
apx_writer_handle PyUnicodeWriter_Create(Py_ssize_t length);
int PyUnicodeWriter_Discard(apx_writer_handle writer);
PyObject *PyUnicodeWriter_Finish(apx_writer_handle writer);
int PyUnicodeWriter_WriteChar(apx_writer_handle writer, unsigned int ch);
int PyUnicodeWriter_WriteUTF8(apx_writer_handle writer, const char *value,
                              Py_ssize_t len);
PyObject *PyUnicode_AsEncodedString(PyObject *unicode, const char *encoding,
                                    const char *errors);
const char *PyUnicode_DATA(PyObject *o);
int PyUnicode_EqualToUTF8AndSize(PyObject *unicode, const char *utf8,
                                 Py_ssize_t size);
void PyUnicode_InternInPlace(PyObject **unicode);
PyObject *PyUnicode_New(Py_ssize_t size, PyObject *maxchar);
int Py_IsFinalizing(void);
int Py_IsInitialized(void);
PyObject *Py_GetConstant(unsigned int constant_id);

/* --- Plan 10 S2: the buffer protocol tier ----------------------------
   The Py_buffer struct (CPython pybuffer.h field order — stable abi3
   shape), getbuffer/releasebuffer proc types, PyBUF flags, and the
   PyObject_GetBuffer / PyBuffer_* / PyMemoryView_* /
   PyStructSequence_* surface (crates/ap-ce/src/exports_buffer.rs). */

typedef struct {
    void *buf;
    PyObject *obj;        /* owned reference */
    Py_ssize_t len;
    Py_ssize_t itemsize;
    int readonly;
    int ndim;
    char *format;
    Py_ssize_t *shape;
    Py_ssize_t *strides;
    Py_ssize_t *suboffsets;
    void *internal;
} apx_Py_buffer;
#define Py_buffer apx_Py_buffer

typedef int (*getbufferproc)(PyObject *, apx_Py_buffer *, int);
typedef void (*releasebufferproc)(PyObject *, apx_Py_buffer *);

#define PyBUF_MAX_NDIM 64
#define PyBUF_SIMPLE 0
#define PyBUF_WRITABLE 0x0001
#define PyBUF_WRITEABLE PyBUF_WRITABLE
#define PyBUF_FORMAT 0x0004
#define PyBUF_ND 0x0008
#define PyBUF_STRIDES (0x0010 | PyBUF_ND)
#define PyBUF_C_CONTIGUOUS (0x0020 | PyBUF_STRIDES)
#define PyBUF_F_CONTIGUOUS (0x0040 | PyBUF_STRIDES)
#define PyBUF_ANY_CONTIGUOUS (0x0080 | PyBUF_STRIDES)
#define PyBUF_INDIRECT (0x0100 | PyBUF_STRIDES)
#define PyBUF_CONTIG (PyBUF_ND | PyBUF_WRITABLE)
#define PyBUF_CONTIG_RO (PyBUF_ND)
#define PyBUF_STRIDED (PyBUF_STRIDES | PyBUF_WRITABLE)
#define PyBUF_STRIDED_RO (PyBUF_STRIDES)
#define PyBUF_RECORDS (PyBUF_STRIDES | PyBUF_WRITABLE | PyBUF_FORMAT)
#define PyBUF_RECORDS_RO (PyBUF_STRIDES | PyBUF_FORMAT)
#define PyBUF_FULL (PyBUF_INDIRECT | PyBUF_WRITABLE | PyBUF_FORMAT)
#define PyBUF_FULL_RO (PyBUF_INDIRECT | PyBUF_FORMAT)
#define PyBUF_READ  0x100
#define PyBUF_WRITE 0x200

int PyObject_CheckBuffer(PyObject *obj);
int PyObject_GetBuffer(PyObject *obj, apx_Py_buffer *view, int flags);
void PyBuffer_Release(apx_Py_buffer *view);
int PyBuffer_IsContiguous(const apx_Py_buffer *view, char fort);
int PyBuffer_FillInfo(apx_Py_buffer *view, PyObject *o, void *buf,
                      Py_ssize_t len, int readonly, int flags);
void PyBuffer_FillContiguousStrides(int ndims, Py_ssize_t *shape,
                                    Py_ssize_t *strides, int itemsize,
                                    char fort);
PyObject *PyMemoryView_FromObject(PyObject *base);
PyObject *PyMemoryView_FromMemory(char *mem, Py_ssize_t size, int flags);
PyObject *PyMemoryView_FromBuffer(const apx_Py_buffer *info);
PyObject *PyMemoryView_GetContiguous(PyObject *base, int buffertype,
                                     char order);

/* The struct-sequence exposure (PyStructSequence_Field's name/doc pair
   flattened: the C consumers build a NULL-terminated char* array). */
typedef struct {
    const char *name;
    const char *doc;
} apx_PyStructSequence_Field;
#define PyStructSequence_Field apx_PyStructSequence_Field
typedef struct {
    const char *name;
    int n_in_sequence;
    apx_PyStructSequence_Field *fields;
} apx_PyStructSequence_Desc;
#define PyStructSequence_Desc apx_PyStructSequence_Desc

void PyStructSequence_InitType(PyObject *type_, const char *name,
                               apx_PyStructSequence_Field *fields);
PyObject *PyStructSequence_New(PyObject *type_);
void PyStructSequence_SetItem(PyObject *o, Py_ssize_t i, PyObject *v);
PyObject *PyStructSequence_GetItem(PyObject *o, Py_ssize_t i);
PyObject *PyStructSequence_NewType(apx_PyStructSequence_Desc *desc);

/* --- leaf slice-B/C (gh #439 residual) --- the buffer helper tier.
   Slice B: PyBuffer_FillContiguousStrides/PyBuffer_IsContiguous now
   implement the REAL multi-dimensional CPython loops (no signature
   change — the decls above already cover them). Slice C: the
   memoryview/weakref/structseq token helpers.

   PyMemoryView_Check / PyMemoryView_GET_BUFFER: CPython spells these as
   macros over &PyMemoryView_Type; the source-shim model cannot (no data
   symbol), so they are exported FN faces (crates/ap-ce/src/
   exports_buffer.rs) — GET_BUFFER answers a stable process-lifetime
   Py_buffer snapshot block, refreshed on every call.
   PyWeakref_GetObject: the LEGACY accessor (deprecated 3.13, still a
   real symbol on 3.14) — live referent / Py_None for dead / NULL +
   SystemError BadInternalCall for non-weakrefs (crates/ap-ce/src/
   exports_weakdict.rs).
   PyStructSequence_UnnamedField: CPython's `const char * const` data
   symbol — accessor-fn pattern like every other data token here. */
int PyMemoryView_Check(PyObject *op);
apx_Py_buffer *PyMemoryView_GET_BUFFER(PyObject *op);
PyObject *PyWeakref_GetObject(PyObject *ref);
/* gh #454/CI tail: the accessor RETURNS const char* (exports_buffer.rs
   apx_PyStructSequence_UnnamedField -> *const c_char, the CPython
   `const char * const` data-symbol value) - the old `apx_PyObject *`
   declaration here was a header/impl type mismatch that GCC 14+ rejects
   as an error (ubuntu-26 CI: nd.c PyUnicode_FromString(UnnamedField),
   -Wincompatible-pointer-types = hard error; clang merely warns). */
const char *apx_PyStructSequence_UnnamedField(void);
#define PyStructSequence_UnnamedField (apx_PyStructSequence_UnnamedField())
/* The BufferError exception token (PyExc_ accessor pattern; the Rust
   side is apx_exc!(apx_PyExc_BufferError, ...) in exports.rs — the
   demand the FillInfo NULL-view/READ/WRITE dialect rows raise). */
apx_PyObject *apx_PyExc_BufferError(void);
#define PyExc_BufferError apx_PyExc_BufferError()

/* --- leaf tier1-pydiff: arm-neutral aliases for the differential -----
   sources (tests/ce-s1/pydantic_diff.c). The CPython arm defines the
   SAME names in apx_cpython_compat.h so one source compiles both ways. */
static inline int apx_iter_next_impl(PyObject *it, PyObject **out) {
    /* This header's PyIter_NextItem stores has_next in the out-slot;
       fetch the item via the return and mirror CPython 3.14's rc contract
       for the diff driver: rc==1 with an item, rc==0 on exhaustion
       (probed live: r=1,1,0). gh #475 (pydantic_diff X3/X5/X7 rows): the
       previous (0=item, 1=done) mapping was INVERTED vs the oracle — the
       pins X3 0 / X5 0 / X7 "1 1" are the CPython rc values. */
    int has = 0;
    PyObject *v = PyIter_NextItem(it, &has);
    *out = v;
    return has == 1 ? 1 : 0;
}
#define apx_iter_next(it, out)   apx_iter_next_impl((it), (out))
#define apx_unicode_maxchar()    PyUnicode_FromString("") /* maxchar token */
#define apx_interp_id()          PyInterpreterState_GetID()
#define apx_empty_tuple_const()  4 /* this header's pycore-order guess */
#define apx_type_type()          (&PyType_Type)
#define apx_baseobject_type()    (&PyBaseObject_Type)
#define apx_bool_type()          (&PyBool_Type)
#define apx_bytearray_type()     (&PyByteArray_Type)
#define apx_bytes_type()         (&PyBytes_Type)
#define apx_complex_type()       (&PyComplex_Type)
#define apx_dict_type()          (&PyDict_Type)
#define apx_float_type()         (&PyFloat_Type)
#define apx_frozenset_type()     (&PyFrozenSet_Type)
#define apx_list_type()          (&PyList_Type)
#define apx_long_type()          (&PyLong_Type)
#define apx_module_type()        (&PyModule_Type)
#define apx_set_type()           (&PySet_Type)
#define apx_tuple_type()         (&PyTuple_Type)
#define apx_unicode_type()       (&PyUnicode_Type)
#define apx_modinit PyObject *

/* ------------------------------------------------------------------ */
/* gh #189 — the numpy band's _Py* FUNCTION faces. CPython spells      */
/* these with the leading underscore; the declarations ride here so    */
/* build-ext modules (and the wheel-compiled extensions) see the real  */
/* prototypes. The antipythony arm resolves them against the exporting */
/* binary (the band faces in exports_numpy.rs / apx_shim.c); the       */
/* CPython arm (APX_CPYTHON_BUILD) resolves against libpython.         */
/* ------------------------------------------------------------------ */
typedef unsigned int Py_UCS4;
typedef struct _apx_tstate_fwd PyThreadState;
typedef void PyVarObject;
typedef void PyTypeObject;
#include <stdarg.h>
#include <stdio.h>
/* helpers the family differential uses (existing S1 faces; declared here
 * for the build-ext consumer) */
char *PyBytes_AsString(PyObject *o);
PyObject *Py_BuildValue(const char *fmt, ...);
PyObject *PyImport_AddModule(const char *name);
PyObject *PyIter_Next(PyObject *iter);
Py_ssize_t PySequence_Size(PyObject *o);
PyObject *PyNumber_Absolute(PyObject *o);
Py_ssize_t PyNumber_AsSsize_t(PyObject *o, PyObject *exc);
PyObject *PyNumber_Divmod(PyObject *o1, PyObject *o2);
PyObject *PyNumber_FloorDivide(PyObject *o1, PyObject *o2);
PyObject *PyNumber_Lshift(PyObject *o1, PyObject *o2);
PyObject *PyNumber_Multiply(PyObject *o1, PyObject *o2);
PyObject *PyNumber_Negative(PyObject *o);
PyObject *PyNumber_Positive(PyObject *o);
PyObject *PyNumber_Power(PyObject *o1, PyObject *o2, PyObject *o3);
PyObject *PyNumber_Rshift(PyObject *o1, PyObject *o2);
PyObject *PyNumber_Subtract(PyObject *o1, PyObject *o2);
PyObject *PyUnicode_AsASCIIString(PyObject *u, const char *errors);
PyObject *PyUnicode_AsLatin1String(PyObject *u, const char *errors);
Py_UCS4 *PyUnicode_AsUCS4(PyObject *u, Py_UCS4 *buf, Py_ssize_t buflen, int copy_null);
Py_UCS4 *PyUnicode_AsUCS4Copy(PyObject *u);
int PyUnicode_CompareWithASCIIString(PyObject *u, const char *str);
PyObject *PyUnicode_Concat(PyObject *left, PyObject *right);
int PyUnicode_Contains(PyObject *u, PyObject *element);
PyObject *PyUnicode_Format(PyObject *fmt, PyObject *args);
PyObject *PyUnicode_FromEncodedObject(PyObject *o, const char *enc, const char *errors);
PyObject *PyUnicode_Replace(PyObject *s, PyObject *s1, PyObject *s2, Py_ssize_t n);
PyObject *PyUnicode_Substring(PyObject *s, Py_ssize_t start, Py_ssize_t end);
int PyUnicode_Tailmatch(PyObject *s, PyObject *substr, Py_ssize_t start, Py_ssize_t end, int dir);
PyObject *PySequence_Concat(PyObject *o1, PyObject *o2);
PyObject *PySequence_InPlaceConcat(PyObject *o1, PyObject *o2);
PyObject *PySequence_InPlaceRepeat(PyObject *o, Py_ssize_t n);
PyObject *PySequence_Repeat(PyObject *o, Py_ssize_t n);
PyObject *PySeqIter_New(PyObject *o);
int PyOS_snprintf(char *str, size_t size, const char *format, ...);
double PyOS_string_to_double(const char *s, char **endptr, PyObject *exc);
long PyOS_strtol(const char *s, char **endptr, int base);
unsigned long PyOS_strtoul(const char *s, char **endptr, int base);
PyObject *PyDictProxy_New(PyObject *dict);
int PyErr_CheckSignals(void);
PyObject *PyErr_FormatV(PyThreadState *tstate, PyObject *exc, const char *fmt, va_list vargs);
PyObject *PyErr_SetFromErrno(PyObject *exc);
int PyErr_WarnFormat(PyObject *cat, Py_ssize_t level, const char *fmt, ...);
PyObject *PyFloat_FromString(PyObject *v);
PyThreadState *PyInterpreterState_Main(void);
PyObject *PyLong_FromUnicodeObject(PyObject *s, int base);
int PyLong_IsZero(PyObject *o);
int PyModule_AddIntConstant(PyObject *m, const char *name, long value);
PyObject *PyModule_GetDict(PyObject *m);
PyObject *PyObject_Bytes(PyObject *o);
PyObject *PyObject_Format(PyObject *o, PyObject *spec);
int PyObject_InitVar(PyVarObject *op, PyTypeObject *t, Py_ssize_t size);
void *PyObject_Malloc(size_t size);
int PyObject_Print(PyObject *o, FILE *fp, int flags);
void *PyObject_Realloc(void *p, size_t n);
PyObject *PySys_GetObject(const char *name);
int PyTraceMalloc_Track(unsigned int domain, uintptr_t ptr, size_t size);
void PyTraceMalloc_Untrack(unsigned int domain, uintptr_t ptr);
int PyUnstable_Object_IsUniquelyReferenced(PyObject *o);
int PyUnstable_Object_IsUniqueReferencedTemporary(PyObject *o);
PyObject *PyVectorcall_Call(PyObject *callable, PyObject *tuple, PyObject *dict);
PyObject *PyContextVar_New(const char *name, PyObject *def);
int PyContextVar_Get(PyObject *var, PyObject *def, PyObject **value);
PyObject *PyContextVar_Set(PyObject *var, PyObject *value);
PyObject *Py_GenericAlias(PyObject *origin, PyObject *item);
int Py_EnterRecursiveCall(const char *where);
void Py_LeaveRecursiveCall(void);
int PyArg_UnpackTuple(PyObject *args, const char *name, Py_ssize_t min, Py_ssize_t max, ...);
int PyArg_VaParseTupleAndKeywords(PyObject *args, PyObject *kw, const char *fmt, char **kwlist, va_list va);
