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

/// The layout-backed _Type symbols (R14 round-2): the symbol ITSELF is the
/// 416-byte PyTypeObject-shaped block. The lldb round-1 evidence (this
/// leaf) showed torch's ctors read `tp_as_sequence`/`tp_as_mapping`
/// THROUGH the dyld-bound symbol address (`ldr x8,[GOT]` then
/// `ldp x9,x10,[x8,#0x68]`) — no pointer hop — so the exported symbol must
/// BE the layout, not a cell holding a pointer.
macro_rules! alias_type_layout {
    ($($sym:ident;)*) => {
        $(
            // The layout-backed data symbol: the symbol ITSELF is the 416-
            // byte PyTypeObject-shaped block. Interior mutability via the
            // AtomicU64 words (Sync); resolve_all writes through the raw
            // addr (documented one-time install).
            #[no_mangle]
            pub static $sym: crate::exports_typelayout::TypeLayoutCell =
                crate::exports_typelayout::TypeLayoutCell::new();
        )*
    };
}

alias_type_layout! {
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
    // ---- T5-R8 down-payment + issue #42 secondary: the remaining _Type
    // tokens converted to layout-backed statics (same one-file pattern;
    // any static ctor that layout-derefs one of these faults exactly like
    // the R13 crash otherwise) ----
    PyCFunction_Type;
    PyCell_Type;
    PyCode_Type;
    PyFrame_Type;
    PyGen_Type;
    PyProperty_Type;
    PySlice_Type;
    PyCapsule_Type;
    PyMethod_Type;
    PyFunction_Type;
    PyClassMethod_Type;
    PyStaticMethod_Type;
    PyInstanceMethod_Type;
    // ---- T5 docstr (gh #185 sibling): the numpy _multiarray_umath dlopen
    // band (LAYOUT_NAMES order) ----
    PyDictProxy_Type;
    PyGetSetDescr_Type;
    PyMemberDescr_Type;
    PyMethodDescr_Type;
    // t5-scalar R40: CPython's PyObject_Type is a FUNCTION
    // (PyObject* PyObject_Type(PyObject*)) — the exported _PyObject_Type
    // symbol must be the function face (numpy's
    // install_logical_ufunc_promoter CALLS it). The type-cell the band
    // registered here is renamed below; it never served a bind.
    PyObject_Type_Cell;
    // ---- T5-R42 (the promoter-capsule band): numpy's PyUFunc_AddPromoter
    // binds _PyCapsule_Type from its literal pool and compares the promoter
    // object's ob_type word AGAINST IT (so+0x1c3eb4). The bind must resolve
    // to a layout-backed cell the macro compare can match (the same face
    // the PyTuple_Type bind serves for AddLoop's CheckExact).
    PyCapsule_Type_Public;
}

/// The populated layout-cell address for a _Type symbol name (the T5-mint
/// foreign-type face: foreign static type objects default their tp_base/
/// ob_type to these cells). Resolves AFTER resolve_all() — the words are
/// populated by the one-time install; the ADDRESS is stable from static
/// init. None for a non-layout name.
pub fn cell_address(name: &str) -> Option<usize> {
    let idx = crate::exports_typelayout::name_index_pub(name)?;
    Some(layout_cell_addrs()[idx] as usize)
}

/// Is `word` one of OUR exported layout-cell addresses? (gh #330: the
/// foreign-probe discriminator — a minted CeObject's ob_type word IS a cell
/// address, so the old pointer-shape probe alone misclassified every mint as
/// a foreign CPython type and PyModule_AddType ran foreign_type_ready_and_add
/// out-of-bounds over the 152-byte mint. The addresses are stable from static
/// init (no resolve_all install needed), so this holds in bare test binaries.)
pub fn is_cell_word(word: u64) -> bool {
    static CELL_SET: std::sync::OnceLock<std::collections::HashSet<usize>> =
        std::sync::OnceLock::new();
    let set = CELL_SET.get_or_init(|| {
        layout_cell_addrs()
            .iter()
            .map(|a| *a as usize)
            .collect::<std::collections::HashSet<usize>>()
    });
    word >= 0x1000 && set.contains(&(word as usize))
}

/// C-face for the shim's foreign-object discriminator (apx_shim.c calls this
/// before classifying an image as foreign CPython memory). 1 = the word is
/// one of our layout cells (so the object is OURS), 0 = not a cell word.
///
/// # Safety
///
/// Pure table lookup; no dereference of caller memory.
#[no_mangle]
pub extern "C" fn apx_cell_word_is_ours(word: u64) -> i32 {
    if is_cell_word(word) {
        1
    } else {
        0
    }
}

/// The exported cell addresses, in exports_typelayout::LAYOUT_NAMES order
/// (the populate_all contract). SAFETY: addr_of_mut! on the exported
/// statics — Rust marks non-mut statics immutable in ITS type system, but
/// the CPython ABI these symbols implement has always been a mutable C
/// global (external consumers mutate type objects); the populate write is
/// the documented one-time install, same posture as the pub_cell stores.
fn layout_cell_addrs() -> Vec<*mut crate::exports_typelayout::TypeLayoutCell> {
    // Bind through addr_of_mut! which permits mutation of the pointed-to
    // memory (interior-mutable AtomicU64 words); the static itself is only
    // read for its address.
    [
        &PyTuple_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyType_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyBaseObject_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyList_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyDict_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyUnicode_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyLong_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyFloat_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyBool_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyBytes_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PySet_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyFrozenSet_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyComplex_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyByteArray_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyModule_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        // ---- issue #42 secondary additions (LAYOUT_NAMES order) ----
        &PyCFunction_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyCell_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyCode_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyFrame_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyGen_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyProperty_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PySlice_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyCapsule_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyMethod_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyFunction_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyClassMethod_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyStaticMethod_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyInstanceMethod_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        // ---- T5 docstr sibling band (LAYOUT_NAMES order) ----
        &PyDictProxy_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyGetSetDescr_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyMemberDescr_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyMethodDescr_Type as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        &PyObject_Type_Cell as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
        // ---- T5-R42 (the promoter-capsule band): the public capsule bind —
        // numpy's PyUFunc_AddPromoter ob_type macro compare must MATCH it.
        &PyCapsule_Type_Public as *const crate::exports_typelayout::TypeLayoutCell
            as *mut crate::exports_typelayout::TypeLayoutCell,
    ]
    .into_iter()
    .collect()
}

alias_data! {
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
    // ---- T5 R8 down-payment residual (the non-_Type tokens; the _Type
    // members moved to alias_type_layout! above) ----
    PyExc_BufferError;
    PyExc_FutureWarning;
    PyExc_ModuleNotFoundError;
    PyExc_StopIteration;
    PyExc_SyntaxError;
    // ---- T5 docstr (gh #185 sibling): the numpy _multiarray_umath dlopen
    // band (the wheel's undefined PyExc_* data symbols) ----
    PyExc_FloatingPointError;
    PyExc_ImportWarning;
    PyExc_IOError;
    PyExc_NameError;
    PyExc_OSError;
    PyExc_RuntimeWarning;
    PyExc_UnicodeDecodeError;
    PyExc_UnicodeEncodeError;
    // ---- gh #20: the pydantic_core wheel demand (the cp314
    // _pydantic_core.cpython-314-darwin.so undefined-symbol set resolved
    // 236/237 against the tip binary; this was the ONE missing alias) ----
    PyExc_BaseExceptionGroup;
}

/// Mint every data cell through its apx_ accessor (the ONE OWNER of the
/// mint) and publish the pointer into the exported static. Idempotent
/// (first wins; accessors mint fresh equal-valued tokens per call — the
/// published value is what C consumers see, the accessor face stays
/// untouched).
pub fn resolve_all() {
    // R14 round-2 FIRST: populate the layout-backed _Type symbols IN PLACE
    // (the symbol address IS the type object — see alias_type_layout!).
    //
    // gh #329 (the second GuardMalloc corruption): the pre-fix shape
    // populated a TEMP heap Vec<TypeLayoutCell> and copied the words over —
    // but populate() seeds ob_type/tp_base with the temp-Vec PyType_Type
    // address, so every exported static carried a DANGLING ob_type/tp_base
    // (freed when this fn returned; GuardMalloc faults the walk, plain
    // malloc silently reads freed pages). Populate the exported statics
    // IN PLACE: the metaclass/base words become the real symbol addresses.
    let mut addrs = layout_cell_addrs();
    // SAFETY: addrs are the exported TypeLayoutCell statics (the
    // layout_cell_addrs contract); the fn writes only in-bounds words of
    // those live regions (the body's unsafe blocks carry the per-store
    // bounds arguments). Net-new unsafe word count vs the pre-fix shape:
    // ZERO (one unsafe fn + one block REPLACING the two blocks the temp-Vec
    // populate+copy needed) — a re-location of the existing populate
    // writes, never a new raw op.
    unsafe {
        crate::exports_typelayout::populate_all_in_place(&addrs);
    }
    macro_rules! pub_cell {
        ($sym:ident, $value:expr) => {{
            // SAFETY: the one-time install write; consumers cannot read
            // before ce-bridge install completes (the dlopen contract).
            let p: usize = $value;
            // SAFETY: the pointer is &static-AtomicUsize cast to mutable for the one-time
            // install write inside resolve_all — no concurrent reader exists before the
            // ce-bridge install completes (the dlopen contract noted above).
            unsafe {
                let cell = &$sym as *const AtomicUsize as *mut AtomicUsize;
                (*cell).store(p, Ordering::SeqCst);
            }
        }};
    }

    pub_cell!(
        PyExc_ValueError,
        crate::exports::apx_PyExc_ValueError() as usize
    );
    pub_cell!(
        PyExc_TypeError,
        crate::exports::apx_PyExc_TypeError() as usize
    );
    pub_cell!(
        PyExc_RuntimeError,
        crate::exports::apx_PyExc_RuntimeError() as usize
    );
    pub_cell!(
        PyExc_IndexError,
        crate::exports::apx_PyExc_IndexError() as usize
    );
    pub_cell!(
        PyExc_KeyError,
        crate::exports::apx_PyExc_KeyError() as usize
    );
    pub_cell!(
        PyExc_AttributeError,
        crate::exports::apx_PyExc_AttributeError() as usize
    );
    pub_cell!(
        PyExc_NotImplementedError,
        crate::exports::apx_PyExc_NotImplementedError() as usize
    );
    pub_cell!(
        PyExc_OverflowError,
        crate::exports::apx_PyExc_OverflowError() as usize
    );
    pub_cell!(
        PyExc_ZeroDivisionError,
        crate::exports::apx_PyExc_ZeroDivisionError() as usize
    );
    pub_cell!(
        PyExc_MemoryError,
        crate::exports::apx_PyExc_MemoryError() as usize
    );
    pub_cell!(
        PyExc_SystemError,
        crate::exports::apx_PyExc_SystemError() as usize
    );
    pub_cell!(
        PyExc_BaseException,
        crate::exports_pydantic::apx_PyExc_BaseException() as usize
    );
    pub_cell!(
        PyExc_Exception,
        crate::exports_pydantic::apx_PyExc_Exception() as usize
    );
    pub_cell!(
        PyExc_AssertionError,
        crate::exports_pydantic::apx_PyExc_AssertionError() as usize
    );
    pub_cell!(
        PyExc_ImportError,
        crate::exports_pydantic::apx_PyExc_ImportError() as usize
    );
    pub_cell!(
        PyExc_LookupError,
        crate::exports_pydantic::apx_PyExc_LookupError() as usize
    );
    pub_cell!(
        PyExc_DeprecationWarning,
        crate::exports_pydantic::apx_PyExc_DeprecationWarning() as usize
    );
    pub_cell!(
        PyExc_UserWarning,
        crate::exports_pydantic::apx_PyExc_UserWarning() as usize
    );
    pub_cell!(
        PyExc_RecursionError,
        crate::exports_pydantic::apx_PyExc_RecursionError() as usize
    );
    // ---- T5 R8 down-payment wiring (NEXT-T5-R8 capture; the apx_ token
    // mint in exports_pydantic/exports is the ONE OWNER per symbol) ----

    pub_cell!(
        PyExc_BufferError,
        crate::exports::apx_PyExc_BufferError() as usize
    );
    pub_cell!(
        PyExc_FutureWarning,
        crate::exports::apx_PyExc_FutureWarning() as usize
    );
    pub_cell!(
        PyExc_ModuleNotFoundError,
        crate::exports::apx_PyExc_ModuleNotFoundError() as usize
    );
    pub_cell!(
        PyExc_StopIteration,
        crate::exports::apx_PyExc_StopIteration() as usize
    );
    pub_cell!(
        PyExc_SyntaxError,
        crate::exports::apx_PyExc_SyntaxError() as usize
    );
    // ---- T5 docstr (gh #185 sibling): the numpy _multiarray_umath dlopen
    // band ----
    pub_cell!(
        PyExc_FloatingPointError,
        crate::exports_pydantic::apx_PyExc_FloatingPointError() as usize
    );
    pub_cell!(
        PyExc_ImportWarning,
        crate::exports_pydantic::apx_PyExc_ImportWarning() as usize
    );
    pub_cell!(
        PyExc_IOError,
        crate::exports_pydantic::apx_PyExc_IOError() as usize
    );
    pub_cell!(
        PyExc_NameError,
        crate::exports_pydantic::apx_PyExc_NameError() as usize
    );
    pub_cell!(
        PyExc_OSError,
        crate::exports_pydantic::apx_PyExc_OSError() as usize
    );
    pub_cell!(
        PyExc_RuntimeWarning,
        crate::exports_pydantic::apx_PyExc_RuntimeWarning() as usize
    );
    pub_cell!(
        PyExc_UnicodeDecodeError,
        crate::exports_pydantic::apx_PyExc_UnicodeDecodeError() as usize
    );
    pub_cell!(
        PyExc_UnicodeEncodeError,
        crate::exports_pydantic::apx_PyExc_UnicodeEncodeError() as usize
    );
    // gh #20: the unprefixed alias cell forwards to the existing
    // apx_ accessor in exports_pydantic (the ONE OWNER of the mint).
    pub_cell!(
        PyExc_BaseExceptionGroup,
        crate::exports_pydantic::apx_PyExc_BaseExceptionGroup() as usize
    );
    // ---- T5 small-items band (NEXT-T5-SMALL): memoryview token +
    //      private singletons/weakref-type cells (owner accessors in
    //      exports_t5small) ----
    crate::exports_t5small::resolve_all();
}

// ---------------------------------------------------------------------------
// The 4 function aliases (exact CPython signatures; pure forwarders)
// ---------------------------------------------------------------------------

/// int PyIter_Check(PyObject *o)
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyIter_Check`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyIter_Check(o: PyObjPtr) -> c_int {
    crate::exports_objproto::apx_PyIter_Check(o)
}

/// int PyModule_AddFunctions(PyObject *m, PyMethodDef *table) — forwards
/// to the C shim's walker (the ONE OWNER; compiled into this binary).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_AddFunctions`
/// must uphold the CPython contract this symbol implements.
/// m: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// table: opaque CPython void* payloads per the paired API contract.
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

/// PyObject *PyType_FromSpec(PyType_Spec *spec) — the
/// FLAT-NAMESPACE CPython face (the symbol binary wheels like
/// libtorch_python.dylib import). The registration itself stays with the
/// shim's spec-walker (apx_PyType_FromSpec — the ONE OWNER, whose
/// header-macro consumers keep the `long` index contract), but the RETURN
/// here is CPython's: a NON-NULL PyTypeObject-shaped token handle on
/// success, NULL only on failure WITH the indicator set.
///
/// CE-02 ABI: CPython's PyType_FromSpec takes ONE argument (PyType_Spec*).
/// The two-argument (spec, slots) shape is the header-macro DIALECT symbol
/// apx_PyType_FromSpec — reached only through the `#define` in
/// apx_python.h — never this unprefixed export. A wheel's one-register call
/// therefore recovers `slots` from the spec struct itself (below).
///
/// R10 (issue #54): the pre-R10 face returned the raw spec-table INDEX,
/// which CPython-ABI callers read as a PyObject* — index 0 is NULL, so
/// pybind's get_function_record_PyTypeObject saw FromSpec "fail" with no
/// pending error and its error_already_set ctor fired the
/// "error indicator not set" RuntimeError inside initTorchFunctions.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyType_FromSpec`
/// must uphold the CPython contract this symbol implements.
/// spec: opaque CPython void* payloads per the paired API contract.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyType_FromSpec(spec: *mut c_void) -> PyObjPtr {
    extern "C" {
        fn apx_PyType_FromSpec(spec: *mut c_void, slots: *mut c_void) -> c_long;
    }
    // T5-CPPFN (gh #63 band): the pybind function_record spec (name
    // "pybind11_builtins.pybind11_detail_function_record_*") demands a
    // REAL CPython-layout type block, not a CeKind::Type token — the
    // caller immediately PyObject_New()s against the returned pointer and
    // writes cpp_func_rec past its 16-byte head; Py_TYPE/GetFlags readers
    // and pointer-identity compares walk ob_type. Mint the layout-backed
    // type block (the TypeLayoutCell populate-in-place posture) and
    // register it in the funcrec face.
    //
    // SAFETY: spec is a live caller pointer (the PyType_FromSpec ABI);
    // the +0 name word is a static NUL-terminated C string per the
    // PyType_Spec contract; single word read, bounded CStr walk.
    let name_raw = unsafe { std::ptr::read_unaligned(spec as *const usize) };
    let spec_name = if name_raw >= 0x1000 {
        // SAFETY: spec->name is a live NUL-terminated C string per the
        // PyType_Spec ABI (bounded walk; type spec names are short).
        let mut bytes = Vec::new();
        // SAFETY: name_raw >= 0x1000 gate passed; the PyType_Spec ABI says spec->name
        // is a live NUL-terminated C string — the walk is bounded at 256 bytes.
        unsafe {
            let mut p = name_raw as *const u8;
            for _ in 0..256 {
                let b = *p;
                if b == 0 {
                    break;
                }
                bytes.push(b);
                p = p.add(1);
            }
        }
        String::from_utf8(bytes).unwrap_or_default()
    } else {
        String::new()
    };
    let is_funcrec = spec_name.contains("pybind11_detail_function_record");
    if is_funcrec {
        return crate::exports_pyfunc::mint_funcrec_type_block(&spec_name) as PyObjPtr;
    }
    // CPython ABI (object.h): PyType_FromSpec takes ONE argument; the slot
    // array is the SPEC's trailing member (name@0, basicsize@8, itemsize@12,
    // flags@16, slots@24 — 8-byte aligned after three 4-byte ints). The
    // two-argument shape belongs only to the dialect symbol
    // apx_PyType_FromSpec, reached through the apx_python.h macro; a
    // one-register wheel call must read the slots member instead.
    // SAFETY: spec is a live caller PyType_Spec*; word 3 (byte +24) is its
    // `slots` member per the CPython layout.
    let slots = unsafe { std::ptr::read_unaligned((spec as *const usize).add(3)) } as *mut c_void;
    // SAFETY: apx_PyType_FromSpec is the C ABI shim fn registered by
    // ap-ce; spec is a live caller pointer and slots its embedded member;
    // the negative return (with the indicator set by apx_type_register's
    // err_set) is handled below.
    let idx = unsafe { apx_PyType_FromSpec(spec, slots) };
    if idx < 0 {
        // apx_type_register already err_set() the SystemError — the
        // CPython-exact NULL-on-failure WITH indicator contract.
        return std::ptr::null_mut();
    }
    // T5 HEAPTYPE (gh #82): the return is a REAL PyTypeObject-shaped BLOCK,
    // not a CeKind::Type token. pybind's type_caster_generic::cast resolves
    // tinfo->type from this pointer and instance-creates through the C slot
    // words (make_new_instance: type->tp_alloc(type, 0); type_call before it
    // reads tp_new @0x138) — a token's slot words land in the zero tail
    // (NULL => pc=0 SIGSEGV, the torch enum-instance cast crash). The block
    // carries working tp_alloc/tp_new/tp_init/tp_free/tp_dealloc, tp_name,
    // clamped tp_basicsize, DEFAULT|HEAPTYPE|TYPE_SUBCLASS|MANAGED_DICT
    // flags, ob_type=&PyType_Type, tp_base=&object; the spec's registration
    // index maps to the block so to_value restores the REAL class Value.
    let ht_name = {
        // The spec name was already walked above (spec_name); fall back to
        // the registered record when the walk came up empty.
        if spec_name.is_empty() {
            crate::slots::record_clone(idx as usize)
                .map(|s| s.name)
                .unwrap_or_else(|| "apx.heaptype".to_string())
        } else {
            spec_name
        }
    };
    let ht_basicsize = crate::slots::record_clone(idx as usize)
        .map(|s| s.basicsize)
        .unwrap_or(0);
    return crate::exports_pyfunc::mint_fromspec_heaptype_block(idx as usize, &ht_name, ht_basicsize)
        as PyObjPtr;
}

/// Reverse: the layout-cell NAME for an address (trace diagnostics).
pub fn name_for_cell(addr: usize) -> Option<&'static str> {
    let addrs = layout_cell_addrs();
    addrs
        .iter()
        .position(|a| *a as usize == addr)
        .and_then(|i| crate::exports_typelayout::LAYOUT_NAMES.get(i).copied())
}
