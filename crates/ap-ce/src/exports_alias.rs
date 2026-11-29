//! The T5 R3 alias band: the alias-shaped members of the torch delta
//! (NEXT-T5 pricing refresh, delta 161) re-exported under their UNPREFIXED
//! CPython C symbols so BINARY wheels (torch's dlopen of
//! libtorch_python.dylib) resolve against the exporting antipythony
//! binary.
//!
//! Every symbol here FORWARDS to an existing apx_*-prefixed implementation
//! (one owner per C symbol is preserved — these are aliases, not
//! reimplementations):
//! - the 19 `_Type` identity tokens in the torch demand (the 1006 token
//!   pattern: the apx_Py<Name>_Type accessor fns own the mint);
//! - the 14 `PyExc_*` exception-object tokens in the demand (the
//!   apx_PyExc_<Name> Str-token accessors own the mint);
//! - PyIter_Check / PyModule_AddFunctions / PyTuple_Pack / PyType_FromSpec
//!   (forwarders; the shim's varargs/spec-walker routes stay the owners).
//!
//! Dialect contracts:
//! - In CPython the `_Type`/`PyExc_*` symbols are DATA (`PyObject`/
//!   `PyTypeObject` globals): a wheel's undefined reference binds to the
//!   SYMBOL and reads the pointer stored there. We therefore export
//!   #[no_mangle] statics of pointer width, populated by `resolve_all()`
//!   at ce-bridge install time — before any dlopen consumer can run (the
//!   runtime is fully initialized when a wheel loads). C reads
//!   `extern PyObject *PyExc_ValueError;` and gets the live minted token.
//! - The four functions are plain CPython-signature forwarders.
//!
//! [unsafe-ok: FFI alias shims over live minted ce handles; the static
//! writes are the documented one-time install (resolve_all), everything
//! else forwards with no derefs of its own]

use std::ffi::{c_int, c_long, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ffi_types::PyObjPtr;

// ---------------------------------------------------------------------------
// The exported data symbols. AtomicUsize is the pointer-width cell (Rust
// statics must be Sync; the ABI is a raw pointer-sized value either way).
// Populated exactly once by resolve_all().
// ---------------------------------------------------------------------------

macro_rules! alias_data {
    ($($sym:ident;)*) => {
        $(
            /// The CPython data symbol (e.g. `PyObject *PyExc_ValueError`).
            #[no_mangle]
            pub static $sym: AtomicUsize = AtomicUsize::new(0);
        )*
    };
}

alias_data! {
    // ---- _Type identity tokens (19 of the torch demand) ----
    PyType_Type;
    PyBaseObject_Type;
    PyBool_Type;
    PyByteArray_Type;
    PyBytes_Type;
    PyComplex_Type;
    PyDict_Type;
    PyFloat_Type;
    PyFrozenSet_Type;
    PyList_Type;
    PyLong_Type;
    PyModule_Type;
    PySet_Type;
    PyTuple_Type;
    PyUnicode_Type;
    PyMethod_Type;
    PyFunction_Type;
    PyClassMethod_Type;
    PyStaticMethod_Type;
    PyInstanceMethod_Type;
    // ---- PyExc_* exception-object tokens (14 of the torch demand) ----
    PyExc_ValueError;
    PyExc_TypeError;
    PyExc_RuntimeError;
    PyExc_IndexError;
    PyExc_KeyError;
    PyExc_AttributeError;
    PyExc_NotImplementedError;
    PyExc_OverflowError;
    PyExc_ZeroDivisionError;
    PyExc_MemoryError;
    PyExc_SystemError;
    PyExc_BaseException;
    PyExc_Exception;
    PyExc_AssertionError;
    PyExc_ImportError;
    PyExc_LookupError;
    PyExc_DeprecationWarning;
    PyExc_UserWarning;
    PyExc_RecursionError;
    // ---- T5 R8 down-payment (captured torch-delta tokens) ----
    PyCFunction_Type;
    PyCell_Type;
    PyCode_Type;
    PyFrame_Type;
    PyGen_Type;
    PyProperty_Type;
    PySlice_Type;
    PyCapsule_Type;
    PyExc_BufferError;
    PyExc_FutureWarning;
    PyExc_ModuleNotFoundError;
    PyExc_StopIteration;
    PyExc_SyntaxError;
}

/// Mint every data cell through its apx_ accessor (the ONE OWNER of the
/// mint) and publish the pointer into the exported static. Idempotent
/// (first wins; accessors mint fresh equal-valued tokens per call — the
/// published value is what C consumers see, the accessor face stays
/// untouched).
pub fn resolve_all() {
    macro_rules! pub_cell {
        ($sym:ident, $apx:path) => {{
            // SAFETY: the one-time install write; consumers cannot read
            // before ce-bridge install completes (the dlopen contract).
            let p = $apx() as usize;
            unsafe {
                let cell = &$sym as *const AtomicUsize as *mut AtomicUsize;
                (*cell).store(p, Ordering::SeqCst);
            }
        }};
    }
    pub_cell!(PyType_Type, crate::exports_pydantic::apx_PyType_Type);
    pub_cell!(
        PyBaseObject_Type,
        crate::exports_pydantic::apx_PyBaseObject_Type
    );
    pub_cell!(PyBool_Type, crate::exports_pydantic::apx_PyBool_Type);
    pub_cell!(
        PyByteArray_Type,
        crate::exports_pydantic::apx_PyByteArray_Type
    );
    pub_cell!(PyBytes_Type, crate::exports_pydantic::apx_PyBytes_Type);
    pub_cell!(PyComplex_Type, crate::exports_pydantic::apx_PyComplex_Type);
    pub_cell!(PyDict_Type, crate::exports_pydantic::apx_PyDict_Type);
    pub_cell!(PyFloat_Type, crate::exports_pydantic::apx_PyFloat_Type);
    pub_cell!(
        PyFrozenSet_Type,
        crate::exports_pydantic::apx_PyFrozenSet_Type
    );
    pub_cell!(PyList_Type, crate::exports_pydantic::apx_PyList_Type);
    pub_cell!(PyLong_Type, crate::exports_pydantic::apx_PyLong_Type);
    pub_cell!(PyModule_Type, crate::exports_pydantic::apx_PyModule_Type);
    pub_cell!(PySet_Type, crate::exports_pydantic::apx_PySet_Type);
    pub_cell!(PyTuple_Type, crate::exports_pydantic::apx_PyTuple_Type);
    pub_cell!(PyUnicode_Type, crate::exports_pydantic::apx_PyUnicode_Type);
    pub_cell!(PyMethod_Type, crate::exports_method_mem::apx_PyMethod_Type);
    pub_cell!(
        PyFunction_Type,
        crate::exports_method_mem::apx_PyFunction_Type
    );
    pub_cell!(
        PyClassMethod_Type,
        crate::exports_method_mem::apx_PyClassMethod_Type
    );
    pub_cell!(
        PyStaticMethod_Type,
        crate::exports_method_mem::apx_PyStaticMethod_Type
    );
    pub_cell!(
        PyInstanceMethod_Type,
        crate::exports_method_mem::apx_PyInstanceMethod_Type
    );
    pub_cell!(PyExc_ValueError, crate::exports::apx_PyExc_ValueError);
    pub_cell!(PyExc_TypeError, crate::exports::apx_PyExc_TypeError);
    pub_cell!(PyExc_RuntimeError, crate::exports::apx_PyExc_RuntimeError);
    pub_cell!(PyExc_IndexError, crate::exports::apx_PyExc_IndexError);
    pub_cell!(PyExc_KeyError, crate::exports::apx_PyExc_KeyError);
    pub_cell!(
        PyExc_AttributeError,
        crate::exports::apx_PyExc_AttributeError
    );
    pub_cell!(
        PyExc_NotImplementedError,
        crate::exports::apx_PyExc_NotImplementedError
    );
    pub_cell!(PyExc_OverflowError, crate::exports::apx_PyExc_OverflowError);
    pub_cell!(
        PyExc_ZeroDivisionError,
        crate::exports::apx_PyExc_ZeroDivisionError
    );
    pub_cell!(PyExc_MemoryError, crate::exports::apx_PyExc_MemoryError);
    pub_cell!(PyExc_SystemError, crate::exports::apx_PyExc_SystemError);
    pub_cell!(
        PyExc_BaseException,
        crate::exports_pydantic::apx_PyExc_BaseException
    );
    pub_cell!(
        PyExc_Exception,
        crate::exports_pydantic::apx_PyExc_Exception
    );
    pub_cell!(
        PyExc_AssertionError,
        crate::exports_pydantic::apx_PyExc_AssertionError
    );
    pub_cell!(
        PyExc_ImportError,
        crate::exports_pydantic::apx_PyExc_ImportError
    );
    pub_cell!(
        PyExc_LookupError,
        crate::exports_pydantic::apx_PyExc_LookupError
    );
    pub_cell!(
        PyExc_DeprecationWarning,
        crate::exports_pydantic::apx_PyExc_DeprecationWarning
    );
    pub_cell!(
        PyExc_UserWarning,
        crate::exports_pydantic::apx_PyExc_UserWarning
    );
    pub_cell!(
        PyExc_RecursionError,
        crate::exports_pydantic::apx_PyExc_RecursionError
    );
    // ---- T5 R8 down-payment wiring (NEXT-T5-R8 capture; the apx_ token
    // mint in exports_pydantic/exports is the ONE OWNER per symbol) ----
    pub_cell!(
        PyCFunction_Type,
        crate::exports_pydantic::apx_PyCFunction_Type
    );
    pub_cell!(PyCell_Type, crate::exports_pydantic::apx_PyCell_Type);
    pub_cell!(PyCode_Type, crate::exports_pydantic::apx_PyCode_Type);
    pub_cell!(PyFrame_Type, crate::exports_pydantic::apx_PyFrame_Type);
    pub_cell!(PyGen_Type, crate::exports_pydantic::apx_PyGen_Type);
    pub_cell!(
        PyProperty_Type,
        crate::exports_pydantic::apx_PyProperty_Type
    );
    pub_cell!(PySlice_Type, crate::exports_pydantic::apx_PySlice_Type);
    pub_cell!(PyCapsule_Type, crate::exports_pydantic::apx_PyCapsule_Type);
    pub_cell!(PyExc_BufferError, crate::exports::apx_PyExc_BufferError);
    pub_cell!(PyExc_FutureWarning, crate::exports::apx_PyExc_FutureWarning);
    pub_cell!(
        PyExc_ModuleNotFoundError,
        crate::exports::apx_PyExc_ModuleNotFoundError
    );
    pub_cell!(PyExc_StopIteration, crate::exports::apx_PyExc_StopIteration);
    pub_cell!(PyExc_SyntaxError, crate::exports::apx_PyExc_SyntaxError);
    // ---- T5 small-items band (NEXT-T5-SMALL): memoryview token +
    //      private singletons/weakref-type cells (owner accessors in
    //      exports_t5small) ----
    crate::exports_t5small::resolve_all();
}

// ---------------------------------------------------------------------------
// The 4 function aliases (exact CPython signatures; pure forwarders)
// ---------------------------------------------------------------------------

/// int PyIter_Check(PyObject *o)
#[no_mangle]
pub unsafe extern "C" fn PyIter_Check(o: PyObjPtr) -> c_int {
    crate::exports_objproto::apx_PyIter_Check(o)
}

/// int PyModule_AddFunctions(PyObject *m, PyMethodDef *table) — forwards
/// to the C shim's walker (the ONE OWNER; compiled into this binary).
#[no_mangle]
pub unsafe extern "C" fn PyModule_AddFunctions(m: PyObjPtr, table: *mut c_void) -> c_int {
    extern "C" {
        fn apx_PyModule_AddFunctions(m: PyObjPtr, table: *mut c_void) -> c_int;
    }
    apx_PyModule_AddFunctions(m, table)
}

/// PyObject *PyTuple_Pack(Py_ssize_t n, ...) — the varargs face. Rust
/// cannot declare C-variadic fns on stable 1.94 (c_variadic is nightly-
/// only and the repo pins no bootstrap), so the symbol is emitted in the
/// C shim (apx_shim.c: apx_tuple_pack_trampoline-backed `PyTuple_Pack`),
/// which walks the va_list and forwards to apx_PyTuple_Pack (the ONE
/// OWNER array-form mint in exports_containers).
// (No Rust fn here: see apx_shim.c — the C side owns the varargs alias.)

/// long PyType_FromSpec(PyType_Spec *spec, PyType_Slot *slots) — the
/// 2-arg CPython face; forwards to the shim's spec-walker (the ONE OWNER).
#[no_mangle]
pub unsafe extern "C" fn PyType_FromSpec(spec: *mut c_void, slots: *mut c_void) -> c_long {
    extern "C" {
        fn apx_PyType_FromSpec(spec: *mut c_void, slots: *mut c_void) -> c_long;
    }
    apx_PyType_FromSpec(spec, slots)
}
