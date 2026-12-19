/*
 * t5small_cpython_compat.h — the CPython 3.14 compile face for the
 * t5small differential probe. Under CPython, Python.h provides the
 * _PyUnicode_Is* prototypes (internal headers) and the _Py*Struct /
 * _PyWeakref_*Type / PyMemoryView_Type DATA symbols via the object
 * externs. Under antipythony, apx_python.h needs the same declarations
 * (data cells resolve flat from the exporting binary).
 *
 * SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
 */
#ifndef T5SMALL_CPYTHON_COMPAT_H
#define T5SMALL_CPYTHON_COMPAT_H

#ifndef APX_PYTHON_H  /* the CPython build: include the real headers */
#include <Python.h>
/* The four classifiers are exported by libpython but only prototyped in
   cpython/unicodeobject.h (which must not be included directly after
   Python.h). Declare them directly — exact CPython 3.14 signatures. */
int _PyUnicode_IsAlpha(Py_UCS4 ch);
int _PyUnicode_IsDecimalDigit(Py_UCS4 ch);
int _PyUnicode_IsDigit(Py_UCS4 ch);
int _PyUnicode_IsNumeric(Py_UCS4 ch);
/* The dealloc-order band (P4): _Py_Dealloc is libpython-exported
   (refcount.h:237, the Py_DECREF zero branch body). Py_Refcnt maps to
   the real REFCNT (the apx_cpython_compat.h face). apx_Lease_New maps
   to a dtor-carrying capsule — the CPython object whose registered C
   destructor fires synchronously at DECREF-zero (capsule_dealloc). */
void _Py_Dealloc(PyObject *);
static long Py_Refcnt(PyObject *o) { return Py_REFCNT(o); }
static PyObject *apx_Lease_New(void *dtor) {
    static char apx_lease_payload[16];
    return PyCapsule_New((void *)apx_lease_payload, "leased", dtor);
}
/* gh #480: the one object-pointer spelling for the three immortal
 * singleton symbols, valid on both arms: CPython derefs the struct
 * global (& gives the object). */
#define APX_NONE_OBJ ((PyObject *)&_Py_NoneStruct)
#define APX_TRUE_OBJ ((PyObject *)&_Py_TrueStruct)
#define APX_FALSE_OBJ ((PyObject *)&_Py_FalseStruct)
#else
/* The antipythony build: declare the unprefixed faces we probe. Data
 * cells are extern (flat-namespace resolution against the exporter). */
extern apx_PyObject *PyMemoryView_Type;
/* gh #480: _Py_NoneStruct/_Py_TrueStruct/_Py_FalseStruct are NOT pointer
 * cells any more — T5-RELSGV exported them as INLINE CeObject statics (the
 * CPython ABI contract: the symbol address IS the object, so
 * py_none() == &sym holds exactly as Py_None == &_Py_NoneStruct holds on
 * CPython). Declare them as byte-array symbols so the bare symbol name is
 * the object pointer on this arm; reading the old `PyObject *` cell value
 * yielded the refcnt word and broke the identity rows (stable=0/
 * none-is-macro=0). */
extern char _Py_NoneStruct[1];
extern char _Py_TrueStruct[1];
extern char _Py_FalseStruct[1];
#define APX_NONE_OBJ ((PyObject *)(void *)_Py_NoneStruct)
#define APX_TRUE_OBJ ((PyObject *)(void *)_Py_TrueStruct)
#define APX_FALSE_OBJ ((PyObject *)(void *)_Py_FalseStruct)
extern apx_PyObject *_Py_NotImplementedStruct;
extern apx_PyObject *_Py_EllipsisObject;
extern apx_PyObject *_PyWeakref_RefType;
extern apx_PyObject *_PyWeakref_ProxyType;
extern apx_PyObject *_PyWeakref_CallableProxyType;
int _PyUnicode_IsAlpha(unsigned int ch);
int _PyUnicode_IsDecimalDigit(unsigned int ch);
int _PyUnicode_IsDigit(unsigned int ch);
int _PyUnicode_IsNumeric(unsigned int ch);
apx_PyObject *_PyObject_New(apx_PyObject *type);
apx_PyObject *_PyObject_GC_New(apx_PyObject *type);
apx_PyObject **_PyObject_GetDictPtr(apx_PyObject *obj);
apx_PyObject *_PyType_Lookup(apx_PyObject *o, apx_PyObject *name);
/* The dealloc-order band (P4): the phase-2 export + the lease mint +
   the diagnostic refcount read (all antipythony exports). */
void _Py_Dealloc(apx_PyObject *o);
apx_PyObject *apx_Lease_New(void *dtor);
long Py_Refcnt(apx_PyObject *o);
#endif

#endif /* T5SMALL_CPYTHON_COMPAT_H */
