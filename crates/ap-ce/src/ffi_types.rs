//! Raw FFI types shared by the dispatcher and the exported C-API symbols.

use std::ffi::c_void;

/// `PyObject*` in our ABI: pointer to the refcount-emulated handle.
pub type PyObjPtr = *mut c_void;

/// `PyCFunction`: (self, args tuple) -> PyObject* | NULL on error.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — every PyCFunction face (ml_meth) routes through it.
pub type PyCFunctionRaw = unsafe extern "C" fn(slf: PyObjPtr, args: PyObjPtr) -> PyObjPtr;

/// `_PyCFunctionFastWithKeywords` (METH_FASTCALL|METH_KEYWORDS — the pybind
/// dispatcher ABI): (self, args vector, nargs, kwnames) -> PyObject* | NULL.
/// T5 descfunc (gh #75): the ml_meth pointer is cast to this shape when the
/// def's flags carry METH_FASTCALL (0x80) — CPython itself casts ml_meth to
/// the flags-selected prototype.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — gated on METH_FASTCALL in the def's ml_flags before use.
pub type FastcallRaw = unsafe extern "C" fn(
    slf: PyObjPtr,
    args: *const PyObjPtr,
    nargs: isize,
    kwnames: PyObjPtr,
) -> PyObjPtr;

/// Getter/setter: (self, closure) -> PyObject* | NULL.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — getset tab members cast to it only when the slot was registered as a getter.
pub type GetterRaw = unsafe extern "C" fn(slf: PyObjPtr, closure: PyObjPtr) -> PyObjPtr;
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — getset tab members cast to it only when the slot was registered as a setter.
pub type SetterRaw =
    unsafe extern "C" fn(slf: PyObjPtr, value: PyObjPtr, closure: PyObjPtr) -> libc::c_int;

/// tp_init-style: (self, args, kwds) -> int.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — tp_init slot casts gated on the heaptype registration face.
pub type InitRaw =
    unsafe extern "C" fn(slf: PyObjPtr, args: PyObjPtr, kwds: PyObjPtr) -> libc::c_int;

/// Module init: returns the module handle (or NULL with error set).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — PyInit_* entry points resolved via dlsym run through it.
pub type ModuleInitRaw = unsafe extern "C" fn() -> PyObjPtr;
