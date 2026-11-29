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
#else
/* The antipythony build: declare the unprefixed faces we probe. Data
 * cells are extern (flat-namespace resolution against the exporter). */
extern apx_PyObject *PyMemoryView_Type;
extern apx_PyObject *_Py_NoneStruct;
extern apx_PyObject *_Py_TrueStruct;
extern apx_PyObject *_Py_FalseStruct;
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
#endif

#endif /* T5SMALL_CPYTHON_COMPAT_H */
