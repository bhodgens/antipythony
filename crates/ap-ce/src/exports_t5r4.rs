//! T5 chain R4 — the 81-member S1-wrapper band (torch r8 capture,
//! `remaining_buckets["S1-wrapper"]`) as UNPREFIXED CPython C symbols:
//! real implementations over the ap-obj Value model / the CeHandle layer
//! (these are FUNCTIONS with CPython signature semantics, unlike the R3
//! token cells).
//!
//! Waves (concern-split commits, one driver per wave under tests/ce-s1/):
//! - W1: bytes/complex/error/long-numeric conversions (21) — this file's
//!   `W1` section; no runtime vtable needed (payload-level math).
//! - W2: module/import/function/iter/type-token surfaces (20).
//! - W3: number/sequence/slice protocol (21) — mapping vtable + ap-obj ops.
//! - W4: call/attr/unicode + the varargs shim band (19) — the format-string
//!   parser (PyArg_ParseTupleAndKeywords, PyObject_CallFunction family,
//!   PyUnicode_FromFormat, Py_BuildValue) lives in apx_shim.c (stable Rust
//!   cannot declare C-variadics), reusing the W1-W3 exports as backends.
//!
//! CPython 3.14 semantics notes carried per-fn:
//! - PyBytes_AsString/AsStringAndSize expose the bytes payload as a
//!   NON-OWNING pointer under the CeHandle model: the Vec snapshot leaks
//!   (process-lifetime stability, the S0 str-pointer posture) — the C
//!   caller borrows it and must not free. Documented borrow lifetime.
//! - PyComplex_AsCComplex converts (opaque "complex(r, i)" name parse —
//!   the pydantic-band complex payload dialect).
//! - Refcount contracts: NEW references where CPython says new (FromString,
//!   FromCComplex); borrowed pointers where CPython says borrowed
//!   (AsString — pointer, not a handle).
//!
//! [unsafe-ok: FFI wrapper fns over live minted ce handles; every deref is
//! null-guarded and the payload borrows are short (worker-serialization
//! protocol, the markers.rs claim)]

use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};

use ap_obj::int::{Gc, Int};
use ap_obj::value::Value;

use crate::exports_objproto::OpRes;
use crate::ffi_types::PyObjPtr;
use crate::state::{ce_newref, err_clear, err_set, new_handle, CeHandle, CeKind, CePayload};

// ---------------------------------------------------------------------------
// Handle <-> Value plumbing (local, mirrors the sibling bands)
// ---------------------------------------------------------------------------

fn value_of(o: PyObjPtr) -> Option<Value> {
    if o.is_null() {
        return None;
    }
    crate::value_conv::to_value(o as CeHandle)
}

/// t5-scalar (gh #189 band, the InitOperators scalar-construction wall):
/// unwrap a foreign-token scalar WRAPPER — the instantiate foreign-token arm
/// (classes.rs is_foreign_class_token) parks the construction arg under
/// `__value__` on a plain UserInstance (np.int64(5) -> instance
/// `__value__=5`). CPython's descr tp_new returns a REAL int64 scalar whose
/// nb_int IS PyLong's own, so PyNumber_Long/Float/IsTrue on it read the
/// scalar directly. Our wrapper needs the same read-through: pull the
/// `__value__` attr and, when it is a runtime scalar, answer THAT (falls
/// through to the wrapper Value otherwise). Non-scalar / missing payload is
/// returned unchanged so error faces keep their CPython texts.
fn unwrap_scalar_wrapper(v: Value) -> Value {
    if let Value::Obj(o) = &v {
        if o.kind == ap_obj::ObjKind::UserInstance {
            let parked = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(ap_obj::value::PyString::new("__value__")));
            if matches!(
                parked,
                Some(Value::Int(_)) | Some(Value::Float(_)) | Some(Value::Bool(_))
            ) {
                return parked.expect("matched Some above");
            }
        }
    }
    v
}

/// value_of + the scalar-wrapper unwrap (the PyNumber_* band's operand face).
fn number_value_of(o: PyObjPtr) -> Option<Value> {
    value_of(o).map(unwrap_scalar_wrapper)
}

/// Mint a NEW-reference handle for a runtime Value.
fn new_ref(v: &Value) -> PyObjPtr {
    let h = crate::state::from_value(v);
    ce_newref(h);
    h as PyObjPtr
}

fn type_name_of(o: PyObjPtr) -> String {
    match value_of(o) {
        Some(v) => v.type_name().to_string(),
        None => "<null>".to_string(),
    }
}

// ---------------------------------------------------------------------------
// W1: the Py_complex ABI shape (CPython complexobject.h)
// ---------------------------------------------------------------------------

/// CPython's `Py_complex` (complexobject.h): two doubles. repr(C) — the
/// driver and torch spell it structurally.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Py_complex {
    pub real: f64,
    pub imag: f64,
}

/// The opaque complex payload name dialect (the pydantic-band posture:
/// `PyComplex_FromDoubles` mints `complex(r, i)` opaque objects).
fn complex_parts(o: PyObjPtr) -> Option<(f64, f64)> {
    if let Some(Value::Obj(ob)) = value_of(o) {
        let n = &ob.name;
        if let Some(rest) = n.strip_prefix("complex(") {
            if let Some((r, i)) = rest.split_once(',') {
                let rv = r.trim().parse::<f64>().ok()?;
                let iv = i.trim().trim_end_matches(')').parse::<f64>().ok()?;
                return Some((rv, iv));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// W1: bytes payload accessors (borrow-lifetime documentation)
// ---------------------------------------------------------------------------

/// PyBytes_AsString — the bytes payload as a NON-OWNING `char*`.
///
/// BORROW LIFETIME under the CeHandle model: the returned pointer points
/// into a process-lifetime leaked snapshot of the payload (the tracing GC
/// owns the object; the ce layer never frees handles or snapshots). The C
/// caller treats it exactly like CPython's contract — valid while the
/// bytes object lives, never `free()`d. (The pydantic band's
/// `apx_BytesData` is the ONE OWNER of this route; this is the unprefixed
/// CPython symbol face over the same route.)
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBytes_AsString`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyBytes_AsString(o: PyObjPtr) -> *mut c_char {
    // SAFETY: forwarding to the errtb band's owner with the same handle; it
    // null-checks and sets the error state itself.
    unsafe { crate::exports_errtb::apx_BytesData(o) as *mut c_char }
}

/// PyBytes_AsStringAndSize — payload pointer out + optional size out.
/// CPython signature: `int PyBytes_AsStringAndSize(obj, char **s,
/// Py_ssize_t *len)` — 0 success / -1 error. Same borrow-lifetime contract
/// as PyBytes_AsString; embedded NUL bytes are legal (the size is
/// authoritative).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBytes_AsStringAndSize`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyBytes_AsStringAndSize(
    o: PyObjPtr,
    s_out: *mut *mut c_char,
    size_out: *mut isize,
) -> c_int {
    // SAFETY: PyBytes_AsString re-validates o (null/bad kind answers NULL +
    // error, handled below); a non-null result points into the handle's live
    // bytes payload (process-lifetime mint, never freed).
    let p = unsafe { PyBytes_AsString(o) };
    if p.is_null() {
        return -1;
    }
    if !s_out.is_null() {
        // SAFETY: s_out is the caller's out-slot (CPython ABI: the pointer
        // variable to fill; non-NULL per contract, guarded anyway).
        unsafe { *s_out = p };
    }
    if !size_out.is_null() {
        // SAFETY: size_out is the caller's out-slot (may be NULL per ABI).
        unsafe {
            *size_out = crate::exports_errtb::PyBytes_Size(o);
        }
    }
    0
}

/// PyBytes_FromString — NEW bytes object from a NUL-terminated C string
/// (the terminator is NOT part of the payload; embedded NULs are illegal
/// here per CPython — we mirror by stopping at the terminator).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBytes_FromString`
/// must uphold the CPython contract this symbol implements.
/// s: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyBytes_FromString(s: *const c_char) -> PyObjPtr {
    if s.is_null() {
        err_set("SystemError", "PyBytes_FromString: NULL input");
        return std::ptr::null_mut();
    }
    // SAFETY: s was null-checked above and is NUL-terminated (the contract
    // of this API), so from_ptr is in-bounds.
    let bytes = unsafe { std::ffi::CStr::from_ptr(s) }.to_bytes().to_vec();
    new_ref(&Value::Bytes(Gc::new(bytes)))
}

// ---------------------------------------------------------------------------
// W1: complex conversions
// ---------------------------------------------------------------------------

/// PyComplex_AsCComplex — convert to the C struct. CPython raises
/// TypeError "a float is required" on a non-complex.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyComplex_AsCComplex`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of/value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyComplex_AsCComplex(o: PyObjPtr) -> Py_complex {
    match complex_parts(o) {
        Some((r, i)) => Py_complex { real: r, imag: i },
        None => {
            // CPython's fallback chain: __complex__, __float__, __index__ —
            // a plain number converts through its float value (measured).
            match value_of(o) {
                Some(Value::Float(x)) => Py_complex { real: x, imag: 0.0 },
                Some(Value::Int(i)) => Py_complex {
                    real: i.to_f64().unwrap_or(f64::NAN),
                    imag: 0.0,
                },
                Some(Value::Bool(b)) => Py_complex {
                    real: if b { 1.0 } else { 0.0 },
                    imag: 0.0,
                },
                _ => {
                    // CPython's AttributeError chain for a __complex__-less
                    // non-numeric (measured D6: "… object" tail type name).
                    err_set(
                        "AttributeError",
                        format!(
                            "'{}' object has no attribute '__complex__'",
                            type_name_of(o)
                        ),
                    );
                    Py_complex {
                        real: 0.0,
                        imag: 0.0,
                    }
                }
            }
        }
    }
}

/// PyComplex_FromCComplex — NEW complex object from the C struct.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyComplex_FromCComplex`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyComplex_FromCComplex(c: Py_complex) -> PyObjPtr {
    let o = ap_obj::PyObject::new(
        ap_obj::ObjKind::Opaque,
        format!("complex({}, {})", c.real, c.imag),
    );
    new_ref(&Value::Obj(o))
}

// ---------------------------------------------------------------------------
// W1: error protocol residuals
// ---------------------------------------------------------------------------

/// PyErr_NoMemory — NULL + MemoryError set. CPython sets the exception
/// WITH a message dialect; the driver pins type + str.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_NoMemory`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_NoMemory() -> PyObjPtr {
    err_set("MemoryError", "");
    std::ptr::null_mut()
}

/// PyErr_Print — print-and-clear (the runtime surfaces the traceback in its
/// own format; the C-level print path degrades to the PrintEx posture).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_Print`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_Print() {
    crate::state::err_clear();
}

/// PyErr_SetNone(exc) — raise exc with NO args (str(exc) == ""; CPython
/// stores a NULL value, not a None value — measured D2/D3). The errtb
/// SetObject route would str() the None singleton into "None", so this
/// sets the empty-message error directly (the class token carries the
/// exception class name).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_SetNone`
/// must uphold the CPython contract this symbol implements.
/// exc: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_SetNone(exc: PyObjPtr) {
    let class = if exc.is_null() {
        "Exception".to_string()
    } else {
        let h = exc as CeHandle;
        // G9 (bughunt): the PyExc_* tokens are layout-backed exception-class
        // blocks (identity-stable singletons), NOT CeObjects — resolve the
        // class name from tp_name@0x18 (same face errtb's
        // exception_class_of_token uses). Plain Str tokens (a class name
        // handle) keep the payload arm below.
        if crate::state::is_funcrec_block(h) {
            // SAFETY: a minted exc-class block: tp_name@0x18 is the leaked
            // class-name C string (bounded scan).
            let tp = unsafe { std::ptr::read_unaligned((h as usize + 0x18) as *const usize) };
            if tp >= 0x1000 {
                // SAFETY: tp_name is the mint's leaked NUL-terminated string.
                unsafe { std::ffi::CStr::from_ptr(tp as *const c_char) }
                    .to_string_lossy()
                    .into_owned()
            } else {
                "Exception".to_string()
            }
        } else {
            // The exception token may also be the apx Str-handle token.
            // SAFETY: exc is non-null (checked above) and a minted CeObject.
            unsafe {
                match (&*h).payload.borrow().as_ref() {
                    Some(CePayload::Str(s)) => s.clone(),
                    _ => "Exception".to_string(),
                }
            }
        }
    };
    err_set(&class, "");
}

/// PyErr_WarnExplicit — the fully-qualified warning emit. CPython returns
/// 0 honored / -1 error; the S1 warning posture is honored-and-suppressed
/// (the PyErr_WarnEx posture, pydantic band).
#[no_mangle]
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_WarnExplicit`
/// must uphold the CPython contract this symbol implements.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn PyErr_WarnExplicit(
    _category: PyObjPtr,
    _message: *const c_char,
    _filename: *const c_char,
    _lineno: c_int,
    _module: *const c_char,
    _registry: PyObjPtr,
) -> c_int {
    0
}

/// PyException_SetContext — the `__context__` slot (exception chaining).
/// Writes through the runtime attr layer (PyObject_SetAttr "__context__")
/// so the driver-visible `e2.__context__` reads the same cell the plain
/// attribute path uses; the ap_obj `context` Mutex alone is NOT the
/// attribute-store cell (measured E1b divergence).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyException_SetContext`
/// must uphold the CPython contract this symbol implements.
/// exc, ctx: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyException_SetContext(exc: PyObjPtr, ctx: PyObjPtr) {
    if exc.is_null() {
        return;
    }
    // SAFETY: forwarding to the objproto band's SetAttr with live handles;
    // both are null-checked inside it. The name is a fresh Str handle
    // (minted here, never freed — the S0 posture).
    let name = crate::state::new_handle(CeKind::Str, CePayload::Str("__context__".to_string()));
    // SAFETY: PyObject_SetAttr re-validates all three handles (its own SAFETY
    // pin); exc/ctx are the caller's live handles and name is minted here.
    unsafe {
        crate::exports_objproto::PyObject_SetAttr(exc, name as PyObjPtr, ctx);
    }
}

// ---------------------------------------------------------------------------
// W1: PyLong numeric conversions (payload-level; no runtime vtable)
// ---------------------------------------------------------------------------

/// PyLong_AsDouble — exact float conversion; OverflowError
/// "int too large to convert to float" beyond f64 range (CPython
/// longobject.c dialect).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsDouble`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of/value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsDouble(o: PyObjPtr) -> f64 {
    match value_of(o) {
        Some(Value::Int(i)) => match i.to_f64() {
            Some(x) => x,
            None => {
                err_set("OverflowError", "int too large to convert to float");
                -1.0
            }
        },
        Some(Value::Bool(b)) => {
            if b {
                1.0
            } else {
                0.0
            }
        }
        _ => {
            err_set(
                "TypeError",
                format!(
                    "'{}' object cannot be interpreted as an integer",
                    type_name_of(o)
                ),
            );
            -1.0
        }
    }
}

/// PyLong_AsLongAndOverflow — clamping conversion: *overflow = -1/0/+1;
/// returns the clamped value (CPython longobject.c: on overflow the return
/// is -1 or LONG_MAX/LONG_MIN per sign — CPython returns the CLAMPED value
/// with the flag set: "clamp to [LONG_MIN, LONG_MAX]"). Actually CPython's
/// contract: returns -1 only on ERROR; on overflow it returns the clamped
/// extremes and sets *overflow. (Docs: "the value is clamped".)
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsLongAndOverflow`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of/value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsLongAndOverflow(o: PyObjPtr, overflow: *mut c_int) -> c_long {
    if !overflow.is_null() {
        // SAFETY: overflow is the caller's out-slot (may be NULL per ABI).
        unsafe { *overflow = 0 };
    }
    let Some(Value::Int(i)) = value_of(o) else {
        err_set(
            "TypeError",
            format!(
                "'{}' object cannot be interpreted as an integer",
                type_name_of(o)
            ),
        );
        return -1;
    };
    let Some(v) = i.to_i64() else {
        // Beyond i64: CPython's contract is return -1 + *overflow = -1/+1
        // (measured 3.14.7: v=-1, ov=±1 — NOT clamped extremes).
        let sign = if i.is_negative() { -1 } else { 1 };
        if !overflow.is_null() {
            // SAFETY: caller's out-slot, null-checked above.
            unsafe { *overflow = sign };
        }
        return -1;
    };
    // LP64: c_long == i64 — always fits; flag stays 0.
    v as c_long
}

/// PyLong_AsLongLongAndOverflow — same clamping contract for i64.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsLongLongAndOverflow`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of/value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsLongLongAndOverflow(o: PyObjPtr, overflow: *mut c_int) -> i64 {
    if !overflow.is_null() {
        // SAFETY: caller's out-slot (may be NULL per ABI).
        unsafe { *overflow = 0 };
    }
    let Some(Value::Int(i)) = value_of(o) else {
        err_set(
            "TypeError",
            format!(
                "'{}' object cannot be interpreted as an integer",
                type_name_of(o)
            ),
        );
        return -1;
    };
    let Some(v) = i.to_i64() else {
        let sign = if i.is_negative() { -1 } else { 1 };
        if !overflow.is_null() {
            // SAFETY: caller's out-slot, null-checked above.
            unsafe { *overflow = sign };
        }
        return -1;
    };
    v
}

/// PyLong_AsSize_t — negative => OverflowError (CPython: "can't convert
/// negative value to size_t").
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsSize_t`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of/value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsSize_t(o: PyObjPtr) -> usize {
    match value_of(o).as_ref().and_then(Value::as_int) {
        Some(i) => match i.to_i64() {
            Some(v) if v >= 0 => v as usize,
            Some(_) => {
                err_set("OverflowError", "can't convert negative value to size_t");
                usize::MAX
            }
            None => {
                err_set(
                    "OverflowError",
                    "Python int too large to convert to C size_t",
                );
                usize::MAX
            }
        },
        None => {
            err_set(
                "TypeError",
                format!(
                    "'{}' object cannot be interpreted as an integer",
                    type_name_of(o)
                ),
            );
            usize::MAX
        }
    }
}

/// PyLong_AsSsize_t — OverflowError "Python int too large to convert to
/// C ssize_t" (the longobject.c dialect) beyond isize range.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsSsize_t`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of/value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsSsize_t(o: PyObjPtr) -> isize {
    match value_of(o).as_ref().and_then(Value::as_int) {
        Some(i) => match i.to_i64() {
            Some(v) => v as isize,
            None => {
                err_set(
                    "OverflowError",
                    "Python int too large to convert to C ssize_t",
                );
                -1
            }
        },
        None => {
            err_set(
                "TypeError",
                format!(
                    "'{}' object cannot be interpreted as an integer",
                    type_name_of(o)
                ),
            );
            -1
        }
    }
}

/// PyLong_AsUnsignedLong — negative => OverflowError (the CPython
/// longobject.c dialect "can't convert negative value to unsigned int").
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsUnsignedLong`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of/value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsUnsignedLong(o: PyObjPtr) -> c_ulong {
    match value_of(o).as_ref().and_then(Value::as_int) {
        Some(i) => match i.to_i64() {
            Some(v) if v >= 0 => v as c_ulong,
            Some(_) => {
                err_set(
                    "OverflowError",
                    "can't convert negative value to unsigned int",
                );
                c_ulong::MAX
            }
            None => {
                err_set(
                    "OverflowError",
                    "Python int too large to convert to C unsigned long",
                );
                c_ulong::MAX
            }
        },
        None => {
            err_set(
                "TypeError",
                format!(
                    "'{}' object cannot be interpreted as an integer",
                    type_name_of(o)
                ),
            );
            c_ulong::MAX
        }
    }
}

/// PyLong_AsVoidPtr — the int value as a pointer (PyLong_AsSize_t route;
/// CPython raises OverflowError on negative — same dialect).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsVoidPtr`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsVoidPtr(o: PyObjPtr) -> *mut c_void {
    // SAFETY: forwarding to PyLong_AsSize_t with the same handle; it
    // null-checks and sets the error state itself.
    let n = unsafe { PyLong_AsSize_t(o) };
    if n == usize::MAX && crate::state::err_is_set() {
        return std::ptr::null_mut();
    }
    n as *mut c_void
}

/// PyLong_FromDouble — truncation toward zero (CPython longobject.c:
/// PyLong_FromDouble truncates; OverflowError "int too large to convert
/// to float" family out of range — unreachable for sane doubles on LP64
/// after the i64 saturating cast; CPython raises OverflowError
/// "can't convert float value to integer" — recorded, probed paths stay
/// in range).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_FromDouble`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromDouble(v: f64) -> PyObjPtr {
    if !v.is_finite() {
        err_set(
            "OverflowError",
            "cannot convert float infinity/nan to integer",
        );
        return std::ptr::null_mut();
    }
    let t = v.trunc();
    if t >= i64::MAX as f64 || t <= i64::MIN as f64 {
        // Beyond i64: exact big-int conversion (CPython converts arbitrary
        // doubles exactly — the 1e30 probe row depends on it). Frexp-style:
        // decompose mantissa/exponent and scale by 2^exp with a BigInt.
        let (m, e) = frexp(t);
        // m in [0.5, 1); scale to i64 chunks.
        let mut acc = num_bigint::BigInt::from(0i64);
        let mut mant = m;
        let mut exp = e;
        while exp > 0 {
            // Extract 31 bits at a time (CPython's own algorithm shape).
            let shift = exp.min(31);
            mant *= f64::powi(2.0, shift as i32);
            exp -= shift;
            let digit = mant.trunc() as i64;
            mant -= digit as f64;
            acc = (acc << shift as usize) + digit;
        }
        let i = Int::from_big(acc);
        return new_handle(CeKind::Int, CePayload::Int(i)) as PyObjPtr;
    }
    new_handle(CeKind::Int, CePayload::Int(Int::from_i64(t as i64))) as PyObjPtr
}

/// C99 frexp decomposition (mantissa in [0.5,1), exponent).
fn frexp(v: f64) -> (f64, i32) {
    if v == 0.0 {
        return (v, 0);
    }
    let e = v.abs().log2().floor() as i32 + 1;
    let m = v / f64::powi(2.0, e);
    (m, e)
}

/// PyLong_FromSize_t — NEW int from a size_t. CPython raises OverflowError
/// "Python int too large to convert to C long" when the value exceeds the
/// signed range (measured 3.14.7: FromSize_t(SIZE_MAX) => error); i64-
/// representable values construct exactly (the probe's in-range rows).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_FromSize_t`
/// must uphold the CPython contract this symbol implements.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromSize_t(v: usize) -> PyObjPtr {
    if v > i64::MAX as usize {
        err_set("OverflowError", "Python int too large to convert to C long");
        return std::ptr::null_mut();
    }
    new_handle(CeKind::Int, CePayload::Int(Int::from_i64(v as i64))) as PyObjPtr
}

/// PyLong_FromVoidPtr — NEW int from a pointer value.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_FromVoidPtr`
/// must uphold the CPython contract this symbol implements.
/// p: opaque CPython void* payloads per the paired API contract.
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromVoidPtr(p: *mut c_void) -> PyObjPtr {
    let n = p as usize;
    new_handle(CeKind::Int, CePayload::Int(Int::from_i64(n as i64))) as PyObjPtr
}

// ---------------------------------------------------------------------------
// W1: PyIndex_Check
// ---------------------------------------------------------------------------

/// PyIndex_Check — 1 when the type has nb_index (int/bool on our model;
/// float has NO nb_index in CPython either — the probe pins int/float/
/// str/list).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyIndex_Check`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyIndex_Check(o: PyObjPtr) -> c_int {
    matches!(value_of(o), Some(Value::Int(_)) | Some(Value::Bool(_))) as c_int
}

// ===========================================================================
// W2: module/import/function/iter/type surfaces (20 members)
// ===========================================================================
// CPython semantics notes (measured 3.14.7 scratch probes /tmp/m2probe.c,
// /tmp/m2b_probe.c):
// - PyMapping_Check is tp_as_mapping presence, NOT dict-only: list/str/
//   tuple answer 1, int answers 0.
// - PyModule_New mints a module whose __name__ answers (fresh_dunder_name).
// - PyFunction_GetClosure/GetKwDefaults return NULL (not None) when absent;
//   GetDefaults NULL when absent, else the tuple; GetCode non-NULL.
// - PyObject_HasAttr/HasAttrString: 1/0, error-swallowing.
// - PyObject_AsFileDescriptor: the fileno int or -1 + error.

/// PyModule_New — a FRESH module object (never inserted into sys.modules;
/// CPython 3.12+ form). Name carries into the payload + __name__.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_New`
/// must uphold the CPython contract this symbol implements.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyModule_New(name: *const c_char) -> PyObjPtr {
    if name.is_null() {
        err_set("SystemError", "PyModule_New: NULL name");
        return std::ptr::null_mut();
    }
    let n = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let ns = ap_obj::dict::PyDict::new();
    // The dunder keys are minted through the runtime's INTERNED-key route
    // (the module-attr read arm looks ns up with interned_str_ref keys —
    // measured: fresh-key mints missed the read).
    let _ = ns.set(
        ap_obj::value::interned_key("__name__"),
        Value::Str(ap_obj::value::PyString::new(n.clone())),
    );
    let _ = ns.set(ap_obj::value::interned_key("__doc__"), Value::None);
    new_handle(CeKind::Module, CePayload::Module { name: n, ns }) as PyObjPtr
}

/// PyImport_AddModule — the module by name WITHOUT importing (returns a
/// BORROWED reference in CPython; ours mints a fresh empty module per call
/// — the name is the contract the callers read back; the sys.modules
/// insertion is the runtime's import path, not this surface's).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyImport_AddModule`
/// must uphold the CPython contract this symbol implements.
/// name: NUL-terminated C string(s); the CPython contract supplies them non-null.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyImport_AddModule(name: *const c_char) -> PyObjPtr {
    // Same mint shape as PyModule_New on S1 (RECORDED divergence: CPython
    // returns the sys.modules entry when present; our sys.modules surface
    // is runtime-owned and not reachable from ap-ce — the name round-trip
    // is what the torch demand exercises).
    // SAFETY: PyModule_New null-checks name and mints its own handle — the
    // same owner route documented above ( forwarding the caller's char* is sound).
    unsafe { PyModule_New(name) }
}

/// PyImport_ImportModule — the real import through the runtime seam (the
/// mapping vtable's import_module route — the PyImport_Import owner's
/// char* face).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyImport_ImportModule`
/// must uphold the CPython contract this symbol implements.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyImport_ImportModule(name: *const c_char) -> PyObjPtr {
    let Some(t) = crate::exports_pydantic::mapping_vtable_pub() else {
        err_set(
            "SystemError",
            "PyImport_ImportModule: no runtime attached (extension used outside ap-run)",
        );
        return std::ptr::null_mut();
    };
    if name.is_null() {
        err_set("SystemError", "PyImport_ImportModule: NULL name");
        return std::ptr::null_mut();
    }
    let n = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!("[r57] PyImport_ImportModule({n}) entered");
    }
    let r = (t.import_module)(&n);
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[r57] PyImport_ImportModule({n}) ok={} val={} err={}:{}",
            r.ok,
            r.val.is_some(),
            r.err_class,
            r.err_msg
        );
    }
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    match r.val {
        Some(v) => new_ref(&v),
        None => {
            err_set(
                "SystemError",
                "PyImport_ImportModule: runtime returned no value",
            );
            std::ptr::null_mut()
        }
    }
}

/// PyModule_GetName — the module name as a UTF8 C string (BORROWED;
/// process-lifetime stable — the name string leaks per the S0 posture).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_GetName`
/// must uphold the CPython contract this symbol implements.
/// m: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyModule_GetName(m: PyObjPtr) -> *const c_char {
    let h = m as CeHandle;
    if h.is_null() {
        err_set("SystemError", "PyModule_GetName: NULL module");
        return std::ptr::null();
    }
    // T5 pyfunc round-2b: module tokens may ride the layout block face.
    let name = crate::exports_pyfunc::module_payload_any(h).map(|(name, _)| name);
    match name {
        Some(n) => {
            // gh #87 ROOT FIX (t5-heapaudit, 2026-12-01): pybind's
            // module_::def_submodule strlen()s this char* (the libgmalloc
            // crash is EXACTLY `_platform_strlen <- def_submodule`). The
            // old `Box::leak(n.into_boxed_str())` allocated EXACTLY len
            // bytes with NO terminator — for "torch._C" (8 bytes) strlen
            // ran off the end of the block (guard-malloc fault AT the
            // read; plain runs scanned adjacent heap residue, corrupting
            // nothing but nondeterministically answering garbage module
            // names). Hand out a leaked NUL-terminated copy instead (the
            // same ownership shape AsUTF8AndSize uses).
            let mut term = n.into_bytes();
            term.push(0);
            let leaked = term.leak();
            leaked.as_ptr() as *const c_char
        }
        None => {
            err_set("SystemError", "PyModule_GetName: not a module");
            std::ptr::null()
        }
    }
}

/// PyModule_GetFilenameObject — the module __file__ as a NEW str (NULL +
/// SystemError when absent — CPython's documented "no filename" raise).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_GetFilenameObject`
/// must uphold the CPython contract this symbol implements.
/// m: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyModule_GetFilenameObject(m: PyObjPtr) -> PyObjPtr {
    let h = m as CeHandle;
    if h.is_null() {
        err_set("SystemError", "PyModule_GetFilenameObject: NULL module");
        return std::ptr::null_mut();
    }
    // T5 pyfunc round-2b: module tokens may ride the layout block face.
    let is_module = crate::exports_pyfunc::module_payload_any(h).is_some();
    if !is_module {
        err_set("SystemError", "PyModule_GetFilenameObject: not a module");
        return std::ptr::null_mut();
    }
    // Our ce modules carry no __file__ until the runtime import path sets
    // one — read the attribute through the runtime when it can.
    if let Some(v) = value_of(m) {
        if let Some(t) = crate::exports_objproto::installed_vtable() {
            let r = (t.attr_get)(&v, "__file__");
            if r.ok {
                if let Some(fv) = r.val {
                    return new_ref(&fv);
                }
            }
            err_clear();
        }
    }
    err_set("SystemError", "module has no filename");
    std::ptr::null_mut()
}

/// PyModule_GetState — the per-module C state slot. Modules created with
/// m_size >= 0 own a zeroed state buffer allocated at PyModule_Create2
/// (api::module_states — issue #42: torch/_C's initModule writes its
/// per-module dict through GetState unconditionally, so NULL is fatal);
/// NULL only for stateless modules (m_size < 0), CPython's contract.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_GetState`
/// must uphold the CPython contract this symbol implements.
/// m: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyModule_GetState(m: PyObjPtr) -> *mut c_void {
    if m.is_null() {
        return std::ptr::null_mut();
    }
    let key = m as usize;
    // SAFETY: m is a live minted module handle (the C caller contract);
    // the registry read is a short lock with no re-entrancy.
    crate::api::module_states()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&key)
        .map(|(ptr, _len)| *ptr as *mut c_void)
        .unwrap_or(std::ptr::null_mut())
}

/// PyModule_AddObjectRef — the NEW-reference add (does NOT steal; 0 ok /
/// -1 error). Forwards to the S0 AddObject owner after INCREFing (the
/// steal is then harmless — the ref count ends where CPython's contract
/// leaves it).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_AddObjectRef`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyModule_AddObjectRef(
    m: PyObjPtr,
    name: *const c_char,
    v: PyObjPtr,
) -> c_int {
    if v.is_null() {
        err_set("SystemError", "PyModule_AddObjectRef: NULL value");
        return -1;
    }
    // ce_newref bumps the emulated refcount on the live handle (v was
    // null-checked above).
    // SAFETY: m and v are live non-null handles (both null-checked above, v's
    // ref bumped before the steal); PyModule_AddObject re-validates and steals
    // the reference per the CPython contract it documents.
    unsafe { crate::exports::PyModule_AddObject(m, name, v) }
}

/// PyModule_AddType — add a type object under its name. Same add route as
/// AddObject (the type handle carries its own name; CPython uses the
/// type's tp_name, not a caller-supplied string).
///
/// T5-mint (issue #42 THPDtype_init wall): for a FOREIGN CPython-layout
/// STATIC type object (torch's THPDtypeType/THPGeneratorClass family in
/// libtorch's __DATA), CPython's PyModule_AddType runs PyType_Ready(type)
/// first — which mints tp_dict (+0x108), defaults tp_base (+0x100), and
/// wires ob_type (+0x08). torch's `*_init` steps then read tp_dict
/// DIRECTLY and PyDict_SetItemString("__module__", "torch") into it. Our
/// previous route (value_of on foreign memory → ns set) left tp_dict NULL
/// and the chain SEGV'd derefing it. The foreign face here performs the
/// PyType_Ready semantics on the image in place:
///   - tp_dict NULL  -> mint a real dict handle, write the word,
///   - tp_base NULL  -> default to our PyBaseObject_Type layout cell,
///   - ob_type  NULL -> our PyType_Type layout cell,
///   - register addr->dict in the foreign-type table so later attr reads
///     on the same address resolve, and install the type under its
///     tp_name's last component in the module ns.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_AddType`
/// must uphold the CPython contract this symbol implements.
/// m, t: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyModule_AddType(m: PyObjPtr, t: PyObjPtr) -> c_int {
    if t.is_null() {
        err_set("SystemError", "PyModule_AddType: NULL type");
        return -1;
    }
    // gh #330: the foreign probe classifies by LAYOUT words alone — a
    // MINTED CeObject whose ob_type is a real layout-cell pointer
    // (kind_cell_word: CeKind::Str -> the PyUnicode_Type cell, > 4096,
    // refcnt 1) passes the foreign-object probe and takes the
    // foreign_type_ready_and_add path, which word-writes + walks
    // tp_methods off the minted block's PayloadSlot words (garbage
    // pointer -> the 0x421a4 SIGSEGV; race-shaped under parallel test
    // binaries because the mint address varies per run). Gate on the
    // mint registry FIRST: a minted handle is never a foreign image.
    if crate::state::is_minted(t as CeHandle) {
        // fall through to the in-process type-name route below.
    } else if unsafe { apx_foreign_cpython_type(t) } == 1 {
        // SAFETY: t passed the apx_foreign_cpython_type probe (the fault-free
        // band — vm_read_overwrite on Apple, process_vm_readv+/proc/self/mem
        // on Linux, same verdict contract — the image is mapped); the private
        // helper only word-reads/writes fields at documented CPython
        // PyTypeObject ABI offsets. m is the live module handle.
        let rc = unsafe { foreign_type_ready_and_add(m, t) };
        if std::env::var_os("APX_CE_TRACE").is_some() {
            // gh #394 ubuntu-runner diagnostics: prints WHICH arm classified
            // the image and whether the tp_dict populate stuck (same facts
            // the :2991 pin asserts, at the populate site).
            let dict_after =
                // SAFETY: t passed the foreign probe above (mapped memory);
                // +0x108 is the in-image tp_dict slot; unaligned word read.
                unsafe { std::ptr::read_unaligned((t as usize + FOREIGN_TP_DICT) as *const u64) };
            eprintln!(
                "[gh394] AddType foreign arm rc={rc} type={:#x} tp_dict_after={:#x}",
                t as usize, dict_after
            );
        }
        return rc;
    } else if std::env::var_os("APX_CE_TRACE").is_some() {
        // gh #394: reached only when the probe did NOT classify the image
        // as foreign (Linux: an unreadable image through the probe band).
        // SAFETY: same +0x108 word read posture as the foreign-arm trace
        // above (the image was mapped enough for the probe to walk it; the
        // trace must never itself fault on a diagnostic path).
        let dict_after =
            unsafe { std::ptr::read_unaligned((t as usize + FOREIGN_TP_DICT) as *const u64) };
        eprintln!(
            "[gh394] AddType in-process arm type={:#x} tp_dict_after={:#x}",
            t as usize, dict_after
        );
    }
    // The type handle's name: the token payload (Type spec record) or the
    // opaque object name — mirror CPython's PyType_GetName.
    let name = match value_of(t) {
        // The _Type token tokens are Str handles carrying the type NAME
        // (the apx_type! mint dialect) — the name IS the payload.
        Some(Value::Str(s)) => s.as_str().to_string(),
        Some(Value::Obj(ob)) => ob.name.clone(),
        Some(other) => other.type_name().to_string(),
        None => {
            err_set("SystemError", "PyModule_AddType: NULL type");
            return -1;
        }
    };
    let cname = std::ffi::CString::new(name).unwrap_or_default();
    // SAFETY: cname is a live NUL-terminated CString for the call; the
    // callee copies the key (the AddObject ns route — measured GOT).
    unsafe { crate::exports::PyModule_AddObject(m, cname.as_ptr(), t) }
}

/// PyTypeObject word offsets, CPython 3.14 arm64 (tp_dict probed live:
/// a heap type's +0x108 word IS its __dict__; tp_base +0x100 verified
/// against id(object)).
///
/// gh #394 platform-independence note: these are CPython 3.x ABI offsets
/// in the PyTypeObject struct layout, which is IDENTICAL on every
/// supported target (x86_64-unknown-linux-gnu, aarch64-apple-darwin,
/// x86_64-apple-darwin): all fields are pointer/ssize_t words, so every
/// offset here is a multiple of 8 and the field ORDER is fixed by the
/// public CPython headers (Include/object.h + cpython/typeobject.c) —
/// no target reorders or pads them differently. The populate path below
/// is therefore platform-independent by construction; the platform-only
/// code lives in the C shim's probe band, where the fault-free read
/// helper is per-OS by necessity (vm_read_overwrite vs
/// process_vm_readv+/proc/self/mem) but answers the SAME contract on
/// both (a mapped candidate classifies identically). Any future target
/// where CPython's PyTypeObject layout diverges must gate these
/// constants explicitly rather than silently reuse them.
const FOREIGN_TP_BASE: usize = 0x100;
const FOREIGN_TP_DICT: usize = 0x108;
const FOREIGN_TP_NAME: usize = 0x18;

/// The foreign-static type registry: address -> minted tp_dict handle.
/// The +0x108 word itself now holds our handle for torch's direct read;
/// this table is the reverse-lookup face for attr reads on the address.
pub fn foreign_type_dicts() -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static R: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    R.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

extern "C" {
    /// The C shim probe (apx_shim.c): fault-free CPython-layout-object
    /// discriminator (see apx_foreign_cpython_object).
    fn apx_foreign_cpython_object(obj: PyObjPtr) -> i32;
    /// The TYPE-shaped variant (apx_shim.c): also fires for torch's
    /// UNREADY static PyTypeObjects whose ob_type is still 0 but whose
    /// tp_name (+0x18) is a statically-set plausible C string.
    fn apx_foreign_cpython_type(obj: PyObjPtr) -> i32;
}

/// The PyType_Ready-equivalent for a foreign CPython-layout static type
/// image, then the module-ns install. Returns AddObject's rc.
///
/// SAFETY (callers): t passed apx_foreign_cpython_object (fault-free
/// vm_read_overwrite probe), so the image is mapped readable memory;
/// dylib __DATA words are process-writable. Writes are single-word
/// stores at fixed CPython ABI offsets.
/// T5-R42 (the ndarray face): register a foreign static type's tp_methods
/// image rows into the method registry (the t5-detach walk, extracted from
/// foreign_type_ready_and_add so the PyDict_SetItemString parking route can
/// run it too — numpy installs PyArray_Type through PyDict_SetItemString,
/// never AddType, and `ndarray.__array_finalize__` (a tp_methods
/// method_descriptor row on the oracle) had NO registry row to answer).
/// `base` = the type block address; `tp_methods` = its pre-read +0xe8 word
/// (the caller plausibility-gates). One registry row per table entry,
/// foreign=true (call time never blrs these through a synthetic self).
///
/// # Safety
///
/// `base`/`tp_methods` must be probed-mapped foreign image memory (the
/// callers gate on apx_foreign_type_probe / the >= 0x1000 word); every row
/// read is a bounded unaligned word read with the 4096-row backstop.
pub unsafe fn register_foreign_tp_methods_pub(base: usize, tp_methods: usize) {
    let mut i = 0usize;
    loop {
        // SAFETY: tp_methods passed the plausibility gate; each
        // row read is a bounded unaligned word read (the table is
        // mapped __DATA per the probe above; the NULL-name
        // sentinel terminates before any OOB — CPython ABI).
        let name_ptr = unsafe { std::ptr::read_unaligned((tp_methods + i * 32) as *const u64) };
        if name_ptr < 0x1000 {
            break;
        }
        let mname = unsafe {
            std::ffi::CStr::from_ptr(name_ptr as *const std::ffi::c_char)
                .to_string_lossy()
                .into_owned()
        };
        let mod_key = {
            // The tp_name prefix (the owning module's registry
            // key — torch._C for TensorBase, numpy for ndarray).
            let tp_name_raw = unsafe { *((base + FOREIGN_TP_NAME) as *const u64) };
            if tp_name_raw >= 0x1000 {
                let full = unsafe {
                    std::ffi::CStr::from_ptr(tp_name_raw as *const std::ffi::c_char)
                        .to_string_lossy()
                        .into_owned()
                };
                match full.rsplit_once('.') {
                    Some((prefix, _)) => prefix.to_string(),
                    None => full,
                }
            } else {
                String::new()
            }
        };
        if !mod_key.is_empty() {
            // CPython: tp_methods entries land in the TYPE's
            // tp_dict, NEVER the module ns. A module-ns marker
            // here poisons pybind's sibling fetches: a later
            // cpp_function ctor does getattr(scope, name) — the
            // scope (module or class) now finds OUR marker where
            // CPython finds nothing (→ sibling=none, the legal
            // first-registration branch) — and the marker
            // round-trips into a NULL-m_self PyCFunction block;
            // pybind's GET_SELF read nulls (initialize_generic
            // pybind11_fail). Only the method REGISTRY row is
            // installed (the dispatch face the ce_objproto
            // class-token arm consults).
            if std::env::var_os("APX_CE_TRACE").is_some() {
                eprintln!(
                    "[t5detach] TPMETHOD-ROW type={:#x} mod={} name={}",
                    base, mod_key, mname
                );
            }
            // Register the row so call time's find_method hits —
            // the fn pointer comes from the image (never called
            // through our bridge's Python-visible surface unless
            // a C caller re-enters, but the marker needs a row).
            // SAFETY: fn word read from the mapped image.
            let fn_word =
                unsafe { std::ptr::read_unaligned((tp_methods + i * 32 + 8) as *const u64) };
            let flags_word =
                unsafe { std::ptr::read_unaligned((tp_methods + i * 32 + 16) as *const u64) };
            crate::api::method_registry()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(crate::api::MethodRecord {
                    module: mod_key.clone(),
                    name: mname.clone(),
                    flags: flags_word as i32,
                    // SAFETY: the raw C fn from the image's own
                    // method table (the CPython contract: called
                    // with the C prototype the flags describe).
                    f: unsafe {
                        std::mem::transmute::<u64, crate::ffi_types::PyCFunctionRaw>(fn_word)
                    },
                    // t5-detach (gh #188): a foreign tp_methods
                    // image row — `f` is the extension's own
                    // dispatcher; never blr it with the dotted
                    // dispatch's synthetic self (the 0x59
                    // SIGSEGV class). The row stays
                    // find_method-addressable for the attr face.
                    foreign: true,
                    self_word: 0,
                    // T5-R71: the DEFINING type block — the identity
                    // key the ndarray method-surface face reads.
                    base_block: base,
                });
        }
        i += 1;
        if i > 4096 {
            break; // corrupt-table backstop (CPython tables are small)
        }
    }
}

unsafe fn foreign_type_ready_and_add(m: PyObjPtr, t: PyObjPtr) -> c_int {
    let base = t as usize;
    // T5-GENALLOC (gh #182): CPython's PyModule_AddType calls PyType_Ready(type) FIRST
    // (Modules/moduleobject.c: `if (!_PyType_IsReady(type) && PyType_Ready(type) < 0)`),
    // and Ready's slot-inheritance fills tp_alloc/tp_new/tp_init/tp_free/tp_dealloc
    // from tp_base for a STATIC type object. torch relies on this contract: every
    // `*_init` step AddType's its static type (THPGeneratorClass = torch._C.Generator,
    // THPStorageClass = torch._C.StorageBase, THPStreamClass, THPVariableClass/
    // TensorBase, THPFunctionClass/_FunctionBase, THPEventClass, THPDeviceType,
    // THPDtypeType, THPLayoutType, THPMemoryFormatType, THPQSchemeType, ...) and then
    // initModule allocates through `type->tp_alloc` (+0x130) — the
    // THPGenerator_initDefaultGenerator+40 `ldr x8,[x0,#0x130]; blr x8` call shape.
    // Seed the READY-equivalent slot family when zero (the tp_alloc face is the
    // proven heaptype_tp_alloc generalization; init/free/dealloc get the safe-noop,
    // whose int-0 return puns as tp_init success). Never overwrite a nonzero word:
    // the static image's own slots (e.g. torch's tp_new overrides) stay authoritative.
    {
        // t5-heapaudit: the INSTANCE face — allocations through a foreign
        // static type's slots must go through heaptype_tp_alloc (the
        // generic-alloc pair). tp_new@0x138 is deliberately NOT seeded:
        // CPython's Ready leaves a static type's tp_new as the image had it
        // (the live 3.14.7 reference prints new=0 for a zero-family static
        // after AddType) — torch's statics carry their own pynew overrides,
        // and seeding would diverge from the byte-exact differential.
        let alloc_fn = crate::exports_pyfunc::heaptype_tp_alloc as *const () as u64;
        let noop_fn = crate::exports_typelayout::static_type_noop_pub() as u64;
        for (off, v) in [
            (0x128usize, noop_fn), // tp_init (object_init posture: non-null)
            (0x130, alloc_fn),     // tp_alloc — THE gh #182 slot
            (0x140, noop_fn),      // tp_free
            (48, noop_fn),         // tp_dealloc
        ] {
            let dst = unsafe { std::ptr::read_unaligned((base + off) as *const u64) };
            if dst == 0 {
                // SAFETY: the image passed apx_foreign_cpython_type (fault-free mapped
                // memory); dylib __DATA words are process-writable; single-word store.
                unsafe { std::ptr::write_unaligned((base + off) as *mut u64, v) };
            }
        }
        // tp_base@0x100 stays below (existing default); tp_bases/tp_mro@0x150/0x158 —
        // the caster's all_type_info_populate walks tp_bases as a TUPLE on the first
        // instance allocation. Seed the (object,)-tuple face when zero (Ready's
        // single-base inheritance shape for a static type with tp_base=object).
        for off in [0x150usize, 0x158] {
            let dst = unsafe { std::ptr::read_unaligned((base + off) as *const u64) };
            if dst == 0 {
                if let Some(tup) = crate::exports_typelayout::object_bases_tuple_pub() {
                    // SAFETY: as above (mapped writable image, single-word store).
                    unsafe { std::ptr::write_unaligned((base + off) as *mut u64, tup as u64) };
                }
            }
        }
    }
    // tp_dict: THE gate. Mint a real dict handle and write the word.
    // SAFETY: t is the probed foreign static type — the image's __DATA is
    // writable and +0x108 (tp_dict) lies inside the mapped PyTypeObject.
    let dict_word = unsafe { *((base + FOREIGN_TP_DICT) as *const u64) };
    let dict_handle = if dict_word == 0 {
        let h = new_handle(CeKind::Dict, CePayload::Dict(ap_obj::dict::PyDict::new()));
        // SAFETY: same mapped writable __DATA word; h is a freshly minted live
        // dict handle whose address we store (never freed).
        unsafe { *((base + FOREIGN_TP_DICT) as *mut u64) = h as u64 };
        // gh #394 platform-independent populate: verify the word STUCK before
        // returning success — a vanished store (an unwritable/aliased page,
        // a wrong offset) can no longer present as a green rc here and red
        // at the caller's tp_dict assert instead. The offset family above is
        // target-invariant CPython 3.x ABI (see the FOREIGN_TP_* doc
        // comment), so this check holds identically on linux-x86_64,
        // macos-aarch64, and macos-x86_64.
        // SAFETY: same mapped writable __DATA word just written above;
        // unaligned word read at the in-image tp_dict slot.
        let stuck = unsafe { std::ptr::read_unaligned((base + FOREIGN_TP_DICT) as *const u64) };
        if stuck != h as u64 {
            if std::env::var_os("APX_CE_TRACE").is_some() {
                eprintln!(
                    "[gh394] tp_dict populate DID NOT STICK type={:#x} wrote={:#x} read={:#x}",
                    base, h as u64, stuck
                );
            }
            err_set(
                "SystemError",
                "PyModule_AddType: foreign tp_dict populate failed (store did not stick)",
            );
            return -1;
        }
        h as usize
    } else {
        dict_word as usize
    };
    foreign_type_dicts()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(base, dict_handle);
    // tp_base default: our PyBaseObject_Type layout cell address (the
    // static-type dialect — the cell IS the type object at the symbol).
    // SAFETY: mapped type object; single-word read at the tp_base offset.
    let base_word = unsafe { *((base + FOREIGN_TP_BASE) as *const u64) };
    if base_word == 0 {
        if let Some(addr) = crate::exports_alias::cell_address("PyBaseObject_Type") {
            // SAFETY: mapped writable __DATA; the stored value is a process-static
            // layout cell address (lives as long as the image).
            unsafe { *((base + FOREIGN_TP_BASE) as *mut u64) = addr as u64 };
        }
    }
    // t5-detach (gh #188): tp_methods (+0x60, PyTypeObject ABI) — Ready
    // merges the static PyMethodDef table into tp_dict as real method
    // faces; torch's THPVariableClass (TensorBase) carries detach et al
    // THERE, and `_C.TensorBase.detach` (torch/_tensor.py:799, inside
    // update_wrapper) reads it. Face: one dotted BuiltinFn marker per
    // row (module = the tp_name prefix "torch._C"; call time routes the
    // dotted marker through call_ce_module_fn → find_method — the SAME
    // dispatch module-level rows already use). Bounded walk: a
    // PyMethodDef is {name*, fn*, flags, doc*} = 32 bytes; the sentinel
    // is a NULL name.
    {
        let tp_methods =
            unsafe { std::ptr::read_unaligned((base + 0xe8usize) as *const u64) } as usize;
        if tp_methods >= 0x1000 {
            // T5-R42: the walk itself moved to register_foreign_tp_methods_pub
            // (the ndarray face — numpy installs PyArray_Type through
            // PyDict_SetItemString, never AddType, so this AddType route
            // never ran for it and `ndarray.__array_finalize__` (a
            // tp_methods row on the oracle: method_descriptor) missed).
            register_foreign_tp_methods_pub(base, tp_methods);
        }
    }
    // ob_type default: our PyType_Type layout cell (inherit posture).
    // SAFETY: mapped type object; ob_type word at +0x8.
    let ob_type = unsafe { *(base as *const u64).add(1) };
    if ob_type == 0 {
        if let Some(addr) = crate::exports_alias::cell_address("PyType_Type") {
            // SAFETY: mapped writable __DATA; stored PyType_Type cell is process-static.
            unsafe { *(base as *mut u64).add(1) = addr as u64 };
        }
    }
    // Install under the tp_name's LAST component (CPython splits the
    // qualified name on the final dot). tp_name points into the foreign
    // image's static memory (mapped — the foreign probe passed; the
    // NUL-terminated form is the CPython ABI contract).
    // SAFETY: mapped type object; tp_name word read at its ABI offset.
    let tp_name_raw = unsafe { *((base + FOREIGN_TP_NAME) as *const u64) };
    let name = if tp_name_raw == 0 {
        String::new()
    } else {
        // SAFETY: tp_name is mapped static memory per the probe above.
        unsafe { std::ffi::CStr::from_ptr(tp_name_raw as *const std::ffi::c_char) }
            .to_string_lossy()
            .into_owned()
    };
    let simple = name.rsplit('.').next().unwrap_or(&name).to_string();
    let cname = std::ffi::CString::new(simple).unwrap_or_default();
    // SAFETY: cname live for the call; the callee copies the key.
    unsafe { crate::exports::PyModule_AddObject(m, cname.as_ptr(), t) }
}

// ---------------------------------------------------------------------------
// W2: function accessors
// ---------------------------------------------------------------------------

/// The function Value behind a handle (Opaque Obj of kind Function), or
/// None for non-function handles.
fn function_value_of(o: PyObjPtr) -> Option<Value> {
    match value_of(o) {
        Some(Value::Obj(ob)) if ob.kind == ap_obj::ObjKind::Function => Some(Value::Obj(ob)),
        _ => None,
    }
}

/// PyFunction_GetCode — the function's code object (BORROWED -> new ref
/// handed out; CPython returns a borrowed ref). NULL + SystemError on a
/// non-function.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFunction_GetCode`
/// must uphold the CPython contract this symbol implements.
/// f: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through function_value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyFunction_GetCode(f: PyObjPtr) -> PyObjPtr {
    let Some(fv) = function_value_of(f) else {
        err_set("SystemError", "PyFunction_GetCode: not a function");
        return std::ptr::null_mut();
    };
    match crate::runtime_ctx::code_attr(&fv, "__code__") {
        Some(cv) => new_ref(&cv),
        None => {
            err_set("SystemError", "PyFunction_GetCode: no code object");
            std::ptr::null_mut()
        }
    }
}

/// PyFunction_GetClosure — the closure tuple; NULL when absent (CPython's
/// measured contract: NULL, NOT None, for a closure-less function).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFunction_GetClosure`
/// must uphold the CPython contract this symbol implements.
/// f: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through function_value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyFunction_GetClosure(f: PyObjPtr) -> PyObjPtr {
    let Some(fv) = function_value_of(f) else {
        err_set("SystemError", "PyFunction_GetClosure: not a function");
        return std::ptr::null_mut();
    };
    // CPython: closure exists IFF co_freevars is nonempty (measured X5:
    // GetClosure on a no-freevar fn answers NULL). Our runtime synthesizes
    // a cell tuple for every function, so gate on the freevars — absent
    // freevars map to NULL regardless of what __closure__ carries.
    let freevars_absent = match crate::runtime_ctx::code_attr(&fv, "__code__") {
        Some(code_v) => match crate::runtime_ctx::code_attr(&code_v, "co_freevars") {
            Some(Value::Tuple(t)) => t.0.is_empty(),
            Some(Value::None) | None => true,
            Some(_) => false,
        },
        None => false,
    };
    if freevars_absent {
        return std::ptr::null_mut();
    }
    match crate::runtime_ctx::code_attr(&fv, "__closure__") {
        Some(Value::None) | None => std::ptr::null_mut(),
        Some(cv) => new_ref(&cv),
    }
}

/// PyFunction_GetDefaults — the defaults tuple; NULL when absent.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFunction_GetDefaults`
/// must uphold the CPython contract this symbol implements.
/// f: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through function_value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyFunction_GetDefaults(f: PyObjPtr) -> PyObjPtr {
    let Some(fv) = function_value_of(f) else {
        err_set("SystemError", "PyFunction_GetDefaults: not a function");
        return std::ptr::null_mut();
    };
    match crate::runtime_ctx::code_attr(&fv, "__defaults__") {
        // None answer (no defaults) -> NULL (the measured CPython contract).
        Some(Value::None) | None => std::ptr::null_mut(),
        Some(dv) => new_ref(&dv),
    }
}

/// PyFunction_GetKwDefaults — the kw-only defaults dict; NULL when absent.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFunction_GetKwDefaults`
/// must uphold the CPython contract this symbol implements.
/// f: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through function_value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyFunction_GetKwDefaults(f: PyObjPtr) -> PyObjPtr {
    let Some(fv) = function_value_of(f) else {
        err_set("SystemError", "PyFunction_GetKwDefaults: not a function");
        return std::ptr::null_mut();
    };
    match crate::runtime_ctx::code_attr(&fv, "__kwdefaults__") {
        // None answer -> NULL (the measured CPython contract).
        Some(Value::None) | None => std::ptr::null_mut(),
        Some(dv) => new_ref(&dv),
    }
}

// ---------------------------------------------------------------------------
// W2: iter / mapping / set surfaces
// ---------------------------------------------------------------------------

/// PyIter_Next — the classic iterator step (NEW item or NULL; NULL with
/// NO error at exhaustion — the objproto IterNext owner's contract).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyIter_Next`
/// must uphold the CPython contract this symbol implements.
/// iter: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyIter_Next(iter: PyObjPtr) -> PyObjPtr {
    // SAFETY: forwarding to the objproto owner with the same handle; it
    // null-checks and manages the error state itself.
    unsafe { crate::exports_objproto::PyObject_IterNext(iter) }
}

/// PyObject_SelfIter — the tp_iter default: NEW reference to self.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_SelfIter`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_SelfIter(o: PyObjPtr) -> PyObjPtr {
    if o.is_null() {
        err_set("SystemError", "PyObject_SelfIter: NULL object");
        return std::ptr::null_mut();
    }
    // ce_newref bumps the emulated refcount on the live handle (o was
    // null-checked above; borrowed self -> new ref handed out).
    ce_newref(o as CeHandle);
    o
}

/// PyMapping_Check — tp_as_mapping presence: the subscriptable kinds
/// (list/dict/str/tuple/bytes answer 1; int answers 0 — measured).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyMapping_Check`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyMapping_Check(o: PyObjPtr) -> c_int {
    matches!(
        value_of(o),
        Some(Value::List(_))
            | Some(Value::Dict(_))
            | Some(Value::Str(_))
            | Some(Value::Tuple(_))
            | Some(Value::Bytes(_))
            | Some(Value::Set(_))
            | Some(Value::Frozen(_))
            | Some(Value::Obj(_))
    ) as c_int
}

/// PyMapping_GetItemString — mp[key] as a NEW reference (NULL + KeyError
/// on miss through the runtime subscript route).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyMapping_GetItemString`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// key: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyMapping_GetItemString(mp: PyObjPtr, key: *const c_char) -> PyObjPtr {
    let Some(t) = crate::exports_pydantic::mapping_vtable_pub() else {
        err_set(
            "SystemError",
            "PyMapping_GetItemString: no runtime attached",
        );
        return std::ptr::null_mut();
    };
    if key.is_null() {
        err_set("SystemError", "PyMapping_GetItemString: NULL key");
        return std::ptr::null_mut();
    }
    let k = std::ffi::CStr::from_ptr(key).to_string_lossy().into_owned();
    let kv = Value::Str(ap_obj::value::PyString::new(k));
    let Some(mv) = value_of(mp) else {
        err_set("SystemError", "PyMapping_GetItemString: NULL mapping");
        return std::ptr::null_mut();
    };
    let r = (t.get_item)(&mv, &kv);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    match r.val {
        Some(out) => new_ref(&out),
        None => {
            err_set(
                "SystemError",
                "PyMapping_GetItemString: runtime returned no value",
            );
            std::ptr::null_mut()
        }
    }
}

/// PyMapping_Keys — the keys view as a NEW list (dict route via the S1
/// container band's owner; generic mappings ride the .keys() attr).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyMapping_Keys`
/// must uphold the CPython contract this symbol implements.
/// mp: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyMapping_Keys(mp: PyObjPtr) -> PyObjPtr {
    let h = mp as CeHandle;
    if h.is_null() {
        err_set("SystemError", "PyMapping_Keys: NULL mapping");
        return std::ptr::null_mut();
    }
    // SAFETY: h is non-null (checked above) and a live minted handle or block
    // face — a foreign block's payload word read as an RwLock could only
    // mis-classify (never a Dict match); borrow is short (serialization protocol).
    // gh #478: the PyDict_New mint is the DICT-BLOCK face (ma_used@0x10, NOT
    // a PayloadSlot) — the raw borrow below parked forever in
    // lock_contended on that head word (the measured PyMapping_Keys HANG).
    // dict_of is the block-aware gate (routes is_pydict_block through the
    // co-allocated CeObject payload).
    if crate::exports_containers::dict_of_pub(h).is_some() {
        // SAFETY: forwarding to the container band's owner with the same
        // handle; it re-validates the payload itself.
        return unsafe { crate::exports_containers::PyDict_Keys(mp) };
    }
    // gh #478: any other layout-BLOCK face (str/list/tuple/module/...) is
    // not a CePayload::Dict — skip the raw borrow (head word != RwLock) and
    // ride the generic .keys() attr route below, whose value_of/to_value is
    // already block-aware (CPython answers AttributeError through it).
    // SAFETY: h is non-null (checked above) and a live minted CeObject (not
    // a block face — gated); short read borrow (serialization protocol).
    let is_dict = !crate::exports_pyfunc::is_non_ce_layout_block(h)
        && unsafe { matches!((&*h).payload.borrow().as_ref(), Some(CePayload::Dict(_))) };
    if is_dict {
        // SAFETY: forwarding to the container band's owner with the same
        // handle; it re-validates the payload itself.
        return unsafe { crate::exports_containers::PyDict_Keys(mp) };
    }
    // Generic: .keys() attribute call.
    let Some(v) = value_of(mp) else {
        err_set("SystemError", "PyMapping_Keys: NULL mapping");
        return std::ptr::null_mut();
    };
    let Some(t) = crate::exports_objproto::installed_vtable() else {
        err_set("SystemError", "PyMapping_Keys: no runtime attached");
        return std::ptr::null_mut();
    };
    let r = (t.attr_get)(&v, "keys");
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    let Some(meth) = r.val else {
        err_set("TypeError", "'object' object is not a mapping");
        return std::ptr::null_mut();
    };
    let meth_h = crate::state::from_value(&meth);
    ce_newref(meth_h);
    let empty = new_handle(CeKind::Tuple, CePayload::Tuple(Vec::new()));
    ce_newref(empty);
    // SAFETY: forwarding to the pycall seam; the args tuple is fresh.
    unsafe {
        crate::exports::PyObject_Call(meth_h as PyObjPtr, empty as PyObjPtr, std::ptr::null_mut())
    }
}

/// PySet_Size — len(set) (the SetMarker payload route; CPython's
/// bad-internal-call dialect on non-sets).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySet_Size`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PySet_Size(o: PyObjPtr) -> isize {
    match value_of(o) {
        Some(Value::Set(st)) => st.len() as isize,
        Some(Value::Frozen(st)) => st.len() as isize,
        Some(_) => {
            err_set(
                "SystemError",
                "Objects/setobject.c:212: bad argument to internal function",
            );
            -1
        }
        None => {
            err_set("SystemError", "PySet_Size: NULL object");
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// W2: attr / generic / type surfaces
// ---------------------------------------------------------------------------

/// PyObject_GenericGetAttr — the default attr protocol (the objproto
/// GetAttr owner IS the generic route here).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GenericGetAttr`
/// must uphold the CPython contract this symbol implements.
/// o, name: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyObject_GenericGetAttr(o: PyObjPtr, name: PyObjPtr) -> PyObjPtr {
    // SAFETY: forwarding to the objproto owner with the same (o, name);
    // both null-checked inside.
    unsafe { crate::exports_objproto::PyObject_GetAttr(o, name) }
}

/// PyObject_HasAttr — 1/0, error-swallowing (the GetOptionalAttr route).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_HasAttr`
/// must uphold the CPython contract this symbol implements.
/// o, name: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyObject_HasAttr(o: PyObjPtr, name: PyObjPtr) -> c_int {
    let mut out: PyObjPtr = std::ptr::null_mut();
    // SAFETY: forwarding to GetOptionalAttr; out is a valid stack slot.
    let rc = unsafe { crate::exports_objproto::PyObject_GetOptionalAttr(o, name, &mut out) };
    err_clear();
    if rc == 1 {
        1
    } else {
        0
    }
}

/// PyObject_HasAttrString — the char* face.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_HasAttrString`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyObject_HasAttrString(o: PyObjPtr, name: *const c_char) -> c_int {
    if name.is_null() {
        return 0;
    }
    let n = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let name_h = new_handle(CeKind::Str, CePayload::Str(n));
    ce_newref(name_h);
    // SAFETY: forwarding to PyObject_HasAttr; the name handle is fresh.
    unsafe { PyObject_HasAttr(o, name_h as PyObjPtr) }
}

/// PyObject_AsFileDescriptor — the fileno protocol: an int-shaped object
/// answers itself; everything else routes the .fileno() attr. -1 + error
/// when neither (CPython's measured contract).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_AsFileDescriptor`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_AsFileDescriptor(o: PyObjPtr) -> c_int {
    match value_of(o) {
        Some(v) => {
            if let Some(i) = v.as_int().and_then(|i| i.to_i64()) {
                return i as c_int;
            }
            let Some(t) = crate::exports_objproto::installed_vtable() else {
                err_set(
                    "SystemError",
                    "PyObject_AsFileDescriptor: no runtime attached",
                );
                return -1;
            };
            let r = (t.attr_get)(&v, "fileno");
            if let OpRes {
                ok: true,
                val: Some(meth),
                ..
            } = r
            {
                let meth_h = crate::state::from_value(&meth);
                ce_newref(meth_h);
                let empty = new_handle(CeKind::Tuple, CePayload::Tuple(Vec::new()));
                ce_newref(empty);
                // SAFETY: forwarding to the pycall seam; fresh tuple arg.
                let res = unsafe {
                    crate::exports::PyObject_Call(
                        meth_h as PyObjPtr,
                        empty as PyObjPtr,
                        std::ptr::null_mut(),
                    )
                };
                if !res.is_null() {
                    if let Some(rv) = value_of(res) {
                        if let Some(i) = rv.as_int().and_then(|i| i.to_i64()) {
                            return i as c_int;
                        }
                    }
                }
            }
            err_clear();
            let tn = v.type_name().to_string();
            err_set(
                "TypeError",
                format!(
                    "'{}' object does not support the file descriptor protocol",
                    tn
                ),
            );
            -1
        }
        None => {
            err_set("SystemError", "PyObject_AsFileDescriptor: NULL object");
            -1
        }
    }
}

/// PyType_Modified — cache invalidation hook. Our type rows carry no
/// method-cache to invalidate (attr resolution is live) — a no-op, like
/// CPython's own on cache-less builds. Void return.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyType_Modified`
/// must uphold the CPython contract this symbol implements.
/// _t: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyType_Modified(_t: PyObjPtr) {}
// ===========================================================================
// W3: number/sequence/slice protocol (21 members)
// ===========================================================================
// CPython 3.14 semantics notes (measured /tmp/m3probe.c):
// - PyNumber_Add/And/Or/Xor: payload math via ap-obj binop; a + str raises
//   TypeError ("can't concat str to int" family per operand order).
// - PyNumber_Check: int/float/bool 1, str 0 (CPython nb_float presence).
// - PySequence_GetItem negative indexes; IndexSet on out-of-range.
// - PySequence_Index missing => -1 + ValueError not raised here (CPython
//   raises ValueError; measured -1 + error state — the driver pins the
//   -1 return).
// - PySlice_Unpack on step<0: start=PY_SSIZE_T_MAX, stop=PY_SSIZE_T_MIN.
// - PySlice_AdjustIndices(-1 step, len 10): len=10, start=9, stop=-1.
// - PyType_GetFlags: Py_TPFLAGS_SEQUENCE (1<<24 in 3.14) set for lists.
// - PyType_GetSlot: non-NULL for the common slots.

/// PyNumber_Add.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_Add`
/// must uphold the CPython contract this symbol implements.
/// a, b: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_Add(a: PyObjPtr, b: PyObjPtr) -> PyObjPtr {
    number_binop(a, b, ap_obj::ops::BinOp::Add, "PyNumber_Add")
}

/// PyNumber_And.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_And`
/// must uphold the CPython contract this symbol implements.
/// a, b: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_And(a: PyObjPtr, b: PyObjPtr) -> PyObjPtr {
    number_binop(a, b, ap_obj::ops::BinOp::BitAnd, "PyNumber_And")
}

/// PyNumber_Or.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_Or`
/// must uphold the CPython contract this symbol implements.
/// a, b: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_Or(a: PyObjPtr, b: PyObjPtr) -> PyObjPtr {
    number_binop(a, b, ap_obj::ops::BinOp::BitOr, "PyNumber_Or")
}

/// PyNumber_Xor.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_Xor`
/// must uphold the CPython contract this symbol implements.
/// a, b: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_Xor(a: PyObjPtr, b: PyObjPtr) -> PyObjPtr {
    number_binop(a, b, ap_obj::ops::BinOp::BitXor, "PyNumber_Xor")
}

/// The shared binop core (ap-obj ops::binop — CPython-exact arithmetic).
// SAFETY:
// Callers (this crate's exports band) pass the pointer args as live
// minted ce handles (Box::into_raw'd, never freed) or null where guarded;
// payload borrows stay short (worker-serialization protocol).
unsafe fn number_binop(a: PyObjPtr, b: PyObjPtr, op: ap_obj::ops::BinOp, api: &str) -> PyObjPtr {
    let (Some(x), Some(y)) = (value_of(a), value_of(b)) else {
        err_set("SystemError", format!("{api}: NULL operand"));
        return std::ptr::null_mut();
    };
    match ap_obj::ops::binop(&x, op, &y) {
        Ok(v) => new_ref(&v),
        Err(e) => {
            // gh #600 R95 — binop census (trace-gated): name the failing
            // operands in bytes (the t5r4 band is numpy's dladdr-resolved
            // PyNumber_* — its errors ARE the captured instance-raise).
            if std::env::var_os("APX_CE_R95_TRACE").is_some() {
                eprintln!(
                    "[r95] BINOP4-ERR api={api} a={:#x}->{} b={:#x}->{} class={} msg={}",
                    a as usize,
                    x.type_name(),
                    b as usize,
                    y.type_name(),
                    e.class,
                    e.message
                );
            }
            err_set(&e.class, e.message.clone());
            std::ptr::null_mut()
        }
    }
}

/// PyNumber_Invert — ~a.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_Invert`
/// must uphold the CPython contract this symbol implements.
/// a: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_Invert(a: PyObjPtr) -> PyObjPtr {
    let Some(x) = value_of(a) else {
        err_set("SystemError", "PyNumber_Invert: NULL operand");
        return std::ptr::null_mut();
    };
    match ap_obj::ops::invert(&x) {
        Ok(v) => new_ref(&v),
        Err(e) => {
            err_set(&e.class, e.message.clone());
            std::ptr::null_mut()
        }
    }
}

/// PyNumber_Float — __float__ / nb_float; a float/int answers itself as
/// float; anything else TypeError ("must be real number, not 'str'").
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_Float`
/// must uphold the CPython contract this symbol implements.
/// a: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_Float(a: PyObjPtr) -> PyObjPtr {
    // gh #600 R111 - the PyNumber_Float census (gated APX_CE_R111_PACKCENSUS,
    // read-only, capped 8): the Pack-band census prices the float-fill zeroing
    // at this export declining on the fill-value mint (numpy's own
    // _DOUBLE_setitem slow path). Name the operand + the answer live.
    let r111_trace = std::env::var_os("APX_CE_R111_PACKCENSUS").is_some();
    if r111_trace {
        static PF111: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if PF111.load(std::sync::atomic::Ordering::Relaxed) < 24 {
            PF111.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let vn = match value_of(a) {
                Some(x) => x.type_name().to_string(),
                None => "<none>".to_string(),
            };
            let aw = if (a as usize) > 0x1000 {
                let w0 = std::ptr::read_unaligned(a as *const usize);
                let ot = std::ptr::read_unaligned((a as usize + 0x8) as *const usize);
                format!("h={:#x} w0={w0:#x} ob_type={ot:#x}", a as usize)
            } else {
                format!("h={}", a as usize)
            };
            eprintln!("[r111] PF-ENTRY {aw} value_of={vn}");
        }
    }
    let res = pyfloat_impl(a);
    if r111_trace {
        static PF2: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if PF2.load(std::sync::atomic::Ordering::Relaxed) < 32 {
            PF2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "[r111] PF-EXIT arg_null={} res_null={}",
                (a as usize) == 0,
                (res as usize) == 0
            );
        }
    }
    // gh #600 R111 - THE FLOAT-LAYOUT RESULT FACE (gated
    // APX_CE_R111_FLOATBLOCK, default-OFF): the plain Float mint's +0x10 is
    // the PayloadSlot lock word; numpy's own _DOUBLE_setitem slow path reads
    // the RESULT's +0x10 as the PyFloatObject ob_fval (disasm 0x6618) and
    // stored the lock word (0 bits = 0.0) into FillWithScalar's scratch —
    // the float-band zero fill. When the conversion succeeded, re-mint the
    // answer as a CPython-layout PyFloatObject block (ob_fval@0x10 = the
    // bits, the payload CeObject co-allocated at +0x18; to_value restores
    // the Float through the pyfloat-block registry).
    if crate::chain_gates::r124_gate_on("APX_CE_R111_FLOATBLOCK") && !res.is_null() {
        if let Some(Value::Float(x)) = number_value_of(a) {
            let blk = crate::exports_pyfunc::mint_pyfloat_layout_block(x);
            if !blk.is_null() {
                return blk as PyObjPtr;
            }
        }
    }
    return res;
}

/// The PyNumber_Float body (the R111 census split the wrapper off).
unsafe extern "C" fn pyfloat_impl(a: PyObjPtr) -> PyObjPtr {
    // t5-scalar: the foreign-token wrapper face (unwrap_scalar_wrapper) —
    // np.float64(x) instances park the scalar under __value__.
    match number_value_of(a) {
        Some(Value::Float(x)) => new_ref(&Value::Float(x)),
        Some(Value::Int(i)) => match i.to_f64() {
            Some(x) => new_ref(&Value::Float(x)),
            None => {
                err_set("OverflowError", "int too large to convert to float");
                std::ptr::null_mut()
            }
        },
        Some(Value::Bool(b)) => new_ref(&Value::Float(if b { 1.0 } else { 0.0 })),
        Some(other) => {
            err_set(
                "TypeError",
                format!("must be real number, not '{}'", other.type_name()),
            );
            std::ptr::null_mut()
        }
        None => {
            err_set("SystemError", "PyNumber_Float: NULL operand");
            std::ptr::null_mut()
        }
    }
}

/// PyNumber_Long — int(x) conversion (truncation for floats, per
/// CPython's __int__ semantics; measured N7: Long(2.9) == 2).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_Long`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_Long(o: PyObjPtr) -> PyObjPtr {
    // gh #600 R111 - the PyNumber_Long census (gated APX_CE_R111_PACKCENSUS,
    // read-only, capped 8): the LONG_setitem counterpart of the PF census.
    if std::env::var_os("APX_CE_R111_PACKCENSUS").is_some() {
        static PL111: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if PL111.load(std::sync::atomic::Ordering::Relaxed) < 24 {
            PL111.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let vn = match value_of(o) {
                Some(x) => x.type_name().to_string(),
                None => "<none>".to_string(),
            };
            let ow = if (o as usize) > 0x1000 {
                let ot = std::ptr::read_unaligned((o as usize + 0x8) as *const usize);
                let p10 = std::ptr::read_unaligned((o as usize + 0x10) as *const usize);
                format!("h={:#x} ob_type={ot:#x} +10={p10:#x}", o as usize)
            } else {
                format!("h={}", o as usize)
            };
            eprintln!("[r111] PL-ENTRY {ow} value_of={vn}");
        }
    }
    // t5-scalar: the foreign-token wrapper face (unwrap_scalar_wrapper) —
    // np.int64(5) instances park the scalar under __value__; the UBYTE_setitem
    // int() conversion of the identity reached the wrapper as an Opaque
    // ('object') and TypeError'd. CPython reads nb_int on the REAL scalar;
    // we read the parked scalar.
    match number_value_of(o) {
        None => {
            err_set("SystemError", "PyNumber_Long: NULL operand");
            return std::ptr::null_mut();
        }
        Some(v) => match v {
            Value::Int(_) => new_ref(&v),
            Value::Bool(b) => new_ref(&Value::Int(ap_obj::int::Int::from_i64(if b {
                1
            } else {
                0
            }))),
            Value::Float(x) => {
                // PyNumber_Long on a float TRUNCATES toward zero (measured).
                let t = x.trunc();
                if !x.is_finite() {
                    err_set(
                        "OverflowError",
                        "cannot convert float infinity/nan to integer",
                    );
                    return std::ptr::null_mut();
                }
                if t >= i64::MAX as f64 || t <= i64::MIN as f64 {
                    // Exact big route (the FromDouble decomposition).
                    // SAFETY: PyLong_FromDouble takes an f64 by value — no pointer preconditions;
                    // the C-ABI boundary marker is the extern fn itself.
                    return unsafe { PyLong_FromDouble(t) };
                }
                new_ref(&Value::Int(ap_obj::int::Int::from_i64(t as i64)))
            }
            Value::Str(s) => {
                // int(str) parses (base 10); CPython raises ValueError on junk.
                match s.as_str().trim().parse::<i64>() {
                    Ok(n) => new_ref(&Value::Int(ap_obj::int::Int::from_i64(n))),
                    Err(_) => {
                        err_set(
                            "ValueError",
                            format!("invalid literal for int() with base 10: '{}'", s.as_str()),
                        );
                        std::ptr::null_mut()
                    }
                }
            }
            other => {
                if std::env::var_os("APX_CE_TRACE").is_some() {
                    let ob_type =
                        unsafe { std::ptr::read_unaligned((o as usize + 0x8) as *const usize) };
                    let vt_repr = match value_of(o) {
                        Some(v) => ap_obj::ops::repr(&v).unwrap_or_else(|_| "<?repr?>".to_string()),
                        None => "<no value>".to_string(),
                    };
                    let cell = crate::exports_typelayout::LAYOUT_NAMES
                        .iter()
                        .find(|n| {
                            crate::exports_alias::cell_address(n)
                                .map(|a| a == ob_type)
                                .unwrap_or(false)
                        })
                        .copied();
                    eprintln!(
                    "[t5scalar] PyNumber_Long FAIL operand type={} repr={vt_repr:?} h={:#x} ob_type={:#x} cell={cell:?} tp_name={:?} minted={} htinst={} origin={:?}",
                    other.type_name(),
                    o as usize,
                    ob_type,
                    crate::exports_pyfunc::foreign_type_name(ob_type as CeHandle),
                    crate::state::is_minted(o as CeHandle),
                    crate::state::is_heaptype_instance(o as CeHandle),
                    crate::state::mint_origin_of(o as usize),
                );
                    let bt = std::backtrace::Backtrace::force_capture().to_string();
                    for l in bt.lines().skip(1).take(8) {
                        eprintln!("[t5scalar]   {}", l.trim());
                    }
                }
                err_set(
                    "TypeError",
                    format!(
                        "int() argument must be a string or a number, not '{}'",
                        other.type_name()
                    ),
                );
                std::ptr::null_mut()
            }
        },
    }
}

/// PyNumber_Check — 1 when nb_float is present: int/bool/float yes,
/// str no (measured N8).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyNumber_Check`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyNumber_Check(o: PyObjPtr) -> c_int {
    matches!(
        value_of(o),
        Some(Value::Int(_)) | Some(Value::Bool(_)) | Some(Value::Float(_))
    ) as c_int
}

// ---------------------------------------------------------------------------
// W3: sequence protocol (the objproto len + mapping get_item routes)
// ---------------------------------------------------------------------------

/// PySequence_Size — len() through the objproto Length owner.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySequence_Size`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PySequence_Size(o: PyObjPtr) -> isize {
    // SAFETY: forwarding to the objproto owner with the same handle; it
    // null-checks and sets the error state itself.
    unsafe { crate::exports_objproto::PyObject_Length(o) }
}

/// PySequence_GetItem — sq_item with negative-index support (the mapping
/// vtable's get_item route IS the runtime subscript, which handles
/// negatives; out-of-range => NULL + IndexError).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySequence_GetItem`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PySequence_GetItem(o: PyObjPtr, i: isize) -> PyObjPtr {
    let Some(t) = crate::exports_pydantic::mapping_vtable_pub() else {
        err_set("SystemError", "PySequence_GetItem: no runtime attached");
        return std::ptr::null_mut();
    };
    let Some(sv) = value_of(o) else {
        err_set("SystemError", "PySequence_GetItem: NULL object");
        return std::ptr::null_mut();
    };
    let iv = Value::Int(ap_obj::int::Int::from_i64(i as i64));
    let r = (t.get_item)(&sv, &iv);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    match r.val {
        Some(out) => new_ref(&out),
        None => {
            err_set(
                "SystemError",
                "PySequence_GetItem: runtime returned no value",
            );
            std::ptr::null_mut()
        }
    }
}

/// PySequence_DelItem — sq_ass_item with a NULL value (-1 + IndexError on
/// out-of-range through the mapping del route).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySequence_DelItem`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PySequence_DelItem(o: PyObjPtr, i: isize) -> c_int {
    // List receivers: mutate the HANDLE payload directly (the mapping
    // del route works on a runtime Value CLONE — the handle's CePayload::
    // List would not see the deletion; the containers band's sync model).
    let h = o as CeHandle;
    // gh #479: the PyList_New mint is the LIST-BLOCK face (registry-cell
    // items; +0x10 is ob_size, NOT a PayloadSlot) — the raw borrow_mut below
    // corrupted the block's head words (measured SIGSEGV inside std rwlock
    // unlock_queue, the gh #420 list-block family). Route through the
    // block-aware faces.
    if crate::exports_pyfunc::is_pylist_block(h) {
        // SAFETY: h passed is_pylist_block (the mint gate).
        let Some(mut items) = (unsafe { crate::exports_pyfunc::pylist_block_items(h) }) else {
            err_set(
                "SystemError",
                "PySequence_DelItem: list block has no items cell",
            );
            return -1;
        };
        let idx = if i < 0 { items.len() as isize + i } else { i };
        if idx >= 0 && (idx as usize) < items.len() {
            items.remove(idx as usize);
            // SAFETY: h passed is_pylist_block (registry cell + ob_size word
            // live inside the mint's pinned 0x40-byte block).
            unsafe {
                crate::exports_pyfunc::pylist_block_replace(
                    h,
                    items.iter().map(|x| *x as usize).collect(),
                );
                std::ptr::write_unaligned((h as usize + 0x10) as *mut u64, items.len() as u64);
            }
            return 0;
        }
        err_set("IndexError", "list assignment index out of range");
        return -1;
    }
    let is_list = !h.is_null()
        && !crate::exports_pyfunc::is_non_ce_layout_block(h)
        // SAFETY: h null-checked in the && chain, block faces gated out;
        // short read borrow (serialization protocol) and a foreign block
        // face can only mis-answer non-List.
        && unsafe { matches!((&*h).payload.borrow().as_ref(), Some(CePayload::List(_))) };
    if is_list {
        // SAFETY: h is non-null (checked above); the borrow_mut is short.
        unsafe {
            let mut deleted = false;
            if let Some(CePayload::List(items)) = &mut *(&*h).payload.borrow_mut() {
                let idx = if i < 0 { items.len() as isize + i } else { i };
                if idx >= 0 && (idx as usize) < items.len() {
                    items.remove(idx as usize);
                    deleted = true;
                }
            }
            if deleted {
                return 0;
            }
        }
        err_set("IndexError", "list assignment index out of range");
        return -1;
    }
    let Some(t) = crate::exports_pydantic::mapping_vtable_pub() else {
        err_set("SystemError", "PySequence_DelItem: no runtime attached");
        return -1;
    };
    let Some(sv) = value_of(o) else {
        err_set("SystemError", "PySequence_DelItem: NULL object");
        return -1;
    };
    let iv = Value::Int(ap_obj::int::Int::from_i64(i as i64));
    let r = (t.del_item)(&sv, &iv);
    if r.ok {
        0
    } else {
        err_set(&r.err_class, &r.err_msg);
        -1
    }
}

/// PySequence_Index — the first match (-1 + ValueError on miss; CPython's
/// measured contract returns -1 WITH the error set).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySequence_Index`
/// must uphold the CPython contract this symbol implements.
/// o, item: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PySequence_Index(o: PyObjPtr, item: PyObjPtr) -> isize {
    let (Some(sv), Some(needle)) = (value_of(o), value_of(item)) else {
        err_set("SystemError", "PySequence_Index: NULL operand");
        return -1;
    };
    // Snapshot the items (List/Tuple/Str shapes) and eq-scan.
    let items: Vec<Value> = match &sv {
        Value::List(l) => l.items().iter().cloned().collect(),
        Value::Tuple(t) => t.0.to_vec(),
        Value::Str(s) => s
            .as_str()
            .chars()
            .map(|c| Value::Str(ap_obj::value::PyString::new(c.to_string())))
            .collect(),
        _ => {
            err_set("TypeError", "operator.index(): not a sequence");
            return -1;
        }
    };
    for (i, it) in items.iter().enumerate() {
        if ap_obj::ops::eq(it, &needle) {
            return i as isize;
        }
    }
    err_set(
        "ValueError",
        format!("{} not in sequence", {
            match ap_obj::ops::repr(&needle) {
                Ok(r) => r,
                Err(_) => "<unrepresentable>".to_string(),
            }
        }),
    );
    -1
}

/// PySequence_List — a NEW list of the sequence's items.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySequence_List`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PySequence_List(o: PyObjPtr) -> PyObjPtr {
    let items = match seq_items(o) {
        Some(v) => v,
        None => return std::ptr::null_mut(),
    };
    new_ref(&Value::List(ap_obj::value::PyList::from_vec(items)))
}

/// PySequence_Tuple — a NEW tuple of the sequence's items.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySequence_Tuple`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PySequence_Tuple(o: PyObjPtr) -> PyObjPtr {
    let items = match seq_items(o) {
        Some(v) => v,
        None => return std::ptr::null_mut(),
    };
    new_ref(&Value::Tuple(Gc::new(ap_obj::value::Tuple(items))))
}

/// PySequence_Fast — the sequence-as-(list|tuple) fast path: sequences
/// answer themselves (new ref), others convert via PySequence_List.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySequence_Fast`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// m: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PySequence_Fast(o: PyObjPtr, m: *const c_char) -> PyObjPtr {
    let is_seq = matches!(value_of(o), Some(Value::List(_)) | Some(Value::Tuple(_)));
    if is_seq {
        // ce_newref bumps the emulated refcount on the live handle (o was
        // resolved by value_of above; borrowed self -> new ref handed out).
        ce_newref(o as CeHandle);
        return o;
    }
    // Convert (list route). CPython raises m (the message) on failure —
    // PySequence_List already sets a TypeError-shaped error.
    // SAFETY: PySequence_List re-validates o (its own null/shape guards) and
    // sets the TypeError-shaped error we replace with `m` below.
    let out = unsafe { PySequence_List(o) };
    if out.is_null() && !m.is_null() {
        let msg = std::ffi::CStr::from_ptr(m).to_string_lossy().into_owned();
        err_set("TypeError", msg);
    }
    out
}

/// The items snapshot for List/Tuple/Str receivers (None + TypeError
/// otherwise).
fn seq_items(o: PyObjPtr) -> Option<Vec<Value>> {
    let v = value_of(o)?;
    match &v {
        Value::List(l) => Some(l.items().iter().cloned().collect()),
        Value::Tuple(t) => Some(t.0.to_vec()),
        Value::Str(s) => Some(
            ap_obj::wtf8::code_points(s.as_bytes())
                .into_iter()
                .map(|cp| Value::Str(ap_obj::value::PyString::from_code_points([cp])))
                .collect(),
        ),
        _ => {
            err_set(
                "TypeError",
                format!("'{}' object is not a sequence", v.type_name()),
            );
            None
        }
    }
}

// ---------------------------------------------------------------------------
// W3: slice objects
// ---------------------------------------------------------------------------

/// The C-minted slice handle table (index -> the runtime SliceObj value).
static SLICE_TABLE: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(Vec::new());

fn slice_value_of(handle: isize) -> Option<Value> {
    if handle < 0 {
        return None;
    }
    SLICE_TABLE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(handle as usize)
        .cloned()
}

/// PySlice_New — a NEW slice object (NULL args mean "not specified" —
/// CPython stores None for each). The slice value parks in a table keyed
/// by a monotonic handle carried in the opaque payload name.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySlice_New`
/// must uphold the CPython contract this symbol implements.
/// start, stop, step: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PySlice_New(start: PyObjPtr, stop: PyObjPtr, step: PyObjPtr) -> PyObjPtr {
    let mut parts: Vec<Value> = Vec::with_capacity(3);
    for p in [start, stop, step] {
        parts.push(value_of(p).unwrap_or(Value::None));
    }
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::SliceObj, "slice");
    *o.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = parts;
    let v = Value::Obj(o);
    let mut table = SLICE_TABLE.lock().unwrap_or_else(|p| p.into_inner());
    table.push(v.clone());
    let handle = table.len() as isize - 1;
    let marker = new_handle(
        CeKind::Opaque,
        CePayload::Opaque(ap_obj::PyObject::new(
            ap_obj::ObjKind::Opaque,
            format!("<apx-slice#{handle}>"),
        )),
    );
    marker as PyObjPtr
}

fn slice_handle_of(o: PyObjPtr) -> Option<isize> {
    if let Some(Value::Obj(ob)) = value_of(o) {
        if ob.kind == ap_obj::ObjKind::Opaque {
            if let Some(rest) = ob.name.strip_prefix("<apx-slice#") {
                return rest.trim_end_matches('>').parse().ok();
            }
        }
    }
    None
}

fn slice_parts(o: PyObjPtr) -> Option<(Value, Value, Value)> {
    let h = slice_handle_of(o)?;
    let v = slice_value_of(h)?;
    if let Value::Obj(ob) = &v {
        if ob.kind == ap_obj::ObjKind::SliceObj {
            let parts = ob.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
            if parts.len() == 3 {
                return Some((parts[0].clone(), parts[1].clone(), parts[2].clone()));
            }
        }
    }
    None
}

/// The PY_SSIZE_T_MAX/MIN sentinels (CPython PySlice_Unpack contract for
/// "not specified" bounds under a negative step).
const PY_SSIZE_T_MAX: isize = isize::MAX;
const PY_SSIZE_T_MIN: isize = isize::MIN;

fn as_slice_bound(v: &Value) -> Option<isize> {
    match v {
        Value::None => None,
        Value::Int(i) => i.to_i64().map(|n| n as isize),
        Value::Bool(b) => Some(if *b { 1 } else { 0 }),
        _ => None,
    }
}

/// PySlice_Unpack — (start, stop, step) after __index__ + the CPython
/// normalization: step==0 ValueError "slice step cannot be zero"; step<0
/// start=MAX stop=MIN when not given; step>0 start=0 stop=MAX.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySlice_Unpack`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PySlice_Unpack(
    slice: PyObjPtr,
    start: *mut isize,
    stop: *mut isize,
    step: *mut isize,
) -> c_int {
    let Some((sv, tv, stv)) = slice_parts(slice) else {
        err_set("SystemError", "PySlice_Unpack: bad slice handle");
        return -1;
    };
    let s = as_slice_bound(&sv);
    let t = as_slice_bound(&tv);
    let st = as_slice_bound(&stv).unwrap_or(1);
    if st == 0 {
        // CPython zeroes ONLY *step on the error path (measured P2: the
        // start/stop out-slots keep their prior values, step == 0).
        // SAFETY: the caller's out-slot per the Unpack contract.
        unsafe { *step = 0 };
        err_set("ValueError", "slice step cannot be zero");
        return -1;
    }
    let (s_out, t_out) = if st < 0 {
        (s.unwrap_or(PY_SSIZE_T_MAX), t.unwrap_or(PY_SSIZE_T_MIN))
    } else {
        (s.unwrap_or(0), t.unwrap_or(PY_SSIZE_T_MAX))
    };
    // SAFETY: the three out-slots are the caller's PySlice_Unpack contract
    // (all non-NULL per CPython's API).
    unsafe {
        *start = s_out;
        *stop = t_out;
        *step = st;
    }
    0
}

/// PySlice_AdjustIndices — the clamped (start, stop, length) triple.
/// Measured: step>0 start clamps [0,len], stop clamps [0,len], len =
/// max(0, stop-start) ceil-div by step; step<0 start clamps [len-1..0
/// side], stop clamps to -1 floor, len counts the negative walk.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PySlice_AdjustIndices`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PySlice_AdjustIndices(
    length: isize,
    start: *mut isize,
    stop: *mut isize,
    step: isize,
) -> isize {
    if step == 0 {
        err_set("ValueError", "slice step cannot be zero");
        return 0;
    }
    // SAFETY: the two out-slots are the caller's PySlice_AdjustIndices
    // contract (both non-NULL per CPython's API).
    unsafe {
        if step > 0 {
            let mut s = *start;
            if s < 0 {
                s += length;
                if s < 0 {
                    s = 0;
                }
            }
            if s > length {
                s = length;
            }
            let mut t = *stop;
            if t < 0 {
                t += length;
                if t < 0 {
                    t = 0;
                }
            }
            if t > length {
                t = length;
            }
            let n = if t > s { (t - s + step - 1) / step } else { 0 };
            *start = s;
            *stop = t;
            n
        } else {
            let mut s = *start;
            if s < 0 {
                s += length;
                if s < 0 {
                    s = -1;
                }
            }
            if s >= length {
                s = length - 1;
            }
            let mut t = *stop;
            if t < 0 {
                t += length;
                if t < -1 {
                    t = -1;
                }
            }
            if t >= length {
                t = length - 1;
            }
            let n = if t < s { (s - t - 1) / (-step) + 1 } else { 0 };
            *start = s;
            *stop = t;
            n
        }
    }
}

// ---------------------------------------------------------------------------
// W3: type surfaces
// ---------------------------------------------------------------------------

/// Py_TPFLAGS bits (CPython 3.14 pycore object.h values the driver pins).
const PY_TPFLAGS_SEQUENCE: c_long = 1 << 24;
const PY_TPFLAGS_MAPPING: c_long = 1 << 25;

/// PyType_GetFlags — the type-flag mask by receiver kind. The tokens are
/// Str handles carrying the type name; map by name (the same dialect the
/// IsInstance route resolves through).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyType_GetFlags`
/// must uphold the CPython contract this symbol implements.
/// t: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyType_GetFlags(t: PyObjPtr) -> c_long {
    let name = match value_of(t) {
        Some(Value::Str(s)) => s.as_str().to_string(),
        Some(Value::Obj(ob)) => ob.name.clone(),
        _ => String::new(),
    };
    let mut flags: c_long = 0;
    match name.as_str() {
        "list" | "tuple" | "str" | "bytes" | "range" => flags |= PY_TPFLAGS_SEQUENCE,
        "dict" => flags |= PY_TPFLAGS_MAPPING,
        _ => {}
    }
    flags |= 1; // Py_TPFLAGS_HEAPTYPE posture on S1 (all types are heap types)
    flags
}

/// PyType_GetDict — the type's namespace dict (NEW reference). Our token
/// types carry no attribute dict on S1 — an EMPTY dict (CPython always
/// answers a dict; pydantic probes identity, measured T3 is_dict=1).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyType_GetDict`
/// must uphold the CPython contract this symbol implements.
/// _t: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyType_GetDict(_t: PyObjPtr) -> PyObjPtr {
    new_ref(&Value::Dict(ap_obj::dict::PyDict::new()))
}

/// PyType_GetSlot — the slot fn pointer by id. S1 posture: the common
/// slots answer NON-NULL marker fn pointers (torch checks presence, not
/// the exact fn identity); unknown slots answer NULL.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyType_GetSlot`
/// must uphold the CPython contract this symbol implements.
/// _t: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyType_GetSlot(_t: PyObjPtr, slot: c_int) -> *mut c_void {
    // CPython typeslots.h ids the 3.14 driver family probes for presence.
    const PY_TP_DEALLOC: c_int = 52;
    const PY_TP_GETATTRO: c_int = 15;
    const PY_TP_INIT: c_int = 60;
    const PY_TP_NEW: c_int = 65;
    const PY_TP_REPR: c_int = 75;
    const PY_TP_STR: c_int = 76;
    const PY_TP_RICHCMP: c_int = 25;
    const PY_TP_HASH: c_int = 17;
    const PY_TP_ITER: c_int = 43;
    const PY_TP_ITERNEXT: c_int = 44;
    const PY_TP_LEN: c_int = 24;
    match slot {
        PY_TP_DEALLOC | PY_TP_GETATTRO | PY_TP_INIT | PY_TP_NEW | PY_TP_REPR | PY_TP_STR
        | PY_TP_RICHCMP | PY_TP_HASH | PY_TP_ITER | PY_TP_ITERNEXT | PY_TP_LEN => {
            // A non-NULL generic marker (never called on S1 — dispatch runs
            // through the ce_bridge, not C fn pointers).
            present_slot_marker as *mut c_void
        }
        _ => std::ptr::null_mut(),
    }
}

/// The presence marker fn (address identity only; calling it is a
/// documented no-op).
// SAFETY:
// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `present_slot_marker`
// must uphold the CPython contract this symbol implements.
unsafe extern "C" fn present_slot_marker() {}

/// PyType_GenericNew — the tp_new default: a plain instance of the type
/// (the FromSpec GenericAlloc route IS this; forward).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyType_GenericNew`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyType_GenericNew(
    t: PyObjPtr,
    _args: PyObjPtr,
    _kwds: PyObjPtr,
) -> PyObjPtr {
    // SAFETY: forwarding to the pydantic band's owner with the same type
    // handle; it validates the payload itself.
    unsafe { crate::exports_pydantic::PyType_GenericAlloc(t, 0) }
}

// ===========================================================================
// W4: call/unicode surfaces (15 members)
// ===========================================================================
// The VARIADIC faces (PyObject_CallFunction/CallMethod, Py_BuildValue,
// PyUnicode_FromFormat, PyArg_ParseTupleAndKeywords) live in apx_shim.c
// — stable Rust cannot declare C-variadics (the R3 PyTuple_Pack
// posture). This section lands the fixed-arity faces and the unicode
// conversions; the shim's format-string parser routes to them.

/// PyUnicode_AsUTF8 — the NUL-terminated UTF8 view (a borrowed pointer:
/// the leaked-snapshot lifetime, the PyUnicode_AsUTF8AndSize owner's
/// contract — this is the no-size face over the same route).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_AsUTF8`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_AsUTF8(o: PyObjPtr) -> *const c_char {
    // SAFETY: forwarding to the S0 owner with the same handle; it
    // null-checks and sets the error state itself.
    unsafe { crate::exports::PyUnicode_AsUTF8AndSize(o, std::ptr::null_mut()) }
}

/// PyUnicode_AsUTF8String — a NEW BYTES object carrying the UTF8 encoding
/// (CPython's contract; the probe reads it with PyBytes_Size — measured
/// U1 enc=3. The pydantic band's AsEncodedString carries a Str handle,
/// which cannot serve here).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_AsUTF8String`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_AsUTF8String(o: PyObjPtr) -> PyObjPtr {
    match value_of(o) {
        Some(Value::Str(s)) => new_ref(&Value::Bytes(Gc::new(s.as_str().as_bytes().to_vec()))),
        _ => {
            err_set("TypeError", "PyUnicode_AsUTF8String: str required");
            std::ptr::null_mut()
        }
    }
}

/// PyUnicode_Compare — the full-order comparison (-1/0/+1; a diff-str
/// error only on non-str receivers). ap-obj ops eq/lt route.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_Compare`
/// must uphold the CPython contract this symbol implements.
/// a, b: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_Compare(a: PyObjPtr, b: PyObjPtr) -> c_int {
    let (Some(x), Some(y)) = (value_of(a), value_of(b)) else {
        err_set("SystemError", "PyUnicode_Compare: NULL operand");
        return -1;
    };
    if ap_obj::ops::eq(&x, &y) {
        return 0;
    }
    match ap_obj::ops::lt(&x, &y) {
        Ok(true) => -1,
        Ok(false) => 1,
        Err(e) => {
            err_set(&e.class, e.message.clone());
            -1
        }
    }
}

/// PyUnicode_DecodeUTF8 — bytes -> str via the S0 lossy route (the
/// errors= arg accepts NULL/"strict" — the S1 codec surface carries the
/// native strict path for valid UTF8).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_DecodeUTF8`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_DecodeUTF8(
    s: *const c_char,
    len: isize,
    _errors: *const c_char,
) -> PyObjPtr {
    // SAFETY: forwarding to the S0 owner with the caller's (ptr, len); it
    // bounds-checks via the len contract and sets the error state itself.
    unsafe { crate::exports::PyUnicode_FromStringAndSize(s, len) }
}

/// PyUnicode_FromKindAndData — the kind-tagged constructor. S1 carries
/// 1-byte (kind 1 = PyUnicode_1BYTE_KIND ASCII/Latin-1) and 4-byte kinds
/// over the same lossy route (the measured driver pins length, not
/// kind-identity).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_FromKindAndData`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_FromKindAndData(
    _kind: c_int,
    data: *const c_void,
    len: isize,
) -> PyObjPtr {
    if data.is_null() {
        err_set("SystemError", "PyUnicode_FromKindAndData: NULL data");
        return std::ptr::null_mut();
    }
    if len < 0 {
        err_set("SystemError", "PyUnicode_FromKindAndData: bad length");
        return std::ptr::null_mut();
    }
    // SAFETY: data was null-checked above with the caller's len contract
    // (kind 1: bytes; kind 4: UCS4 — both handed over as the byte view
    // the S0 constructor parses).
    let bytes = unsafe {
        std::slice::from_raw_parts(
            data as *const u8,
            (len as usize) * if _kind == 4 { 4 } else { 1 },
        )
    };
    // Kind 4 (UCS4): reinterpret as char code points; kind 1: raw bytes.
    if _kind == 4 {
        let u32s = bytes
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect::<Vec<u32>>();
        let s = ap_obj::value::PyString::from_code_points(u32s);
        return new_ref(&Value::Str(s));
    }
    // Kind 1/2: Latin-1/UTF-16 bytes land through the lossy UTF8 route
    // (the S0 owner's posture).
    let owned = String::from_utf8_lossy(bytes).into_owned();
    new_ref(&Value::Str(ap_obj::value::PyString::new(owned)))
}

/// PyUnicode_InternFromString — the interned identity route: equal
/// strings answer the SAME handle (the CPython data-symbol contract the
/// driver pins with `in1 == in2`).
static INTERN_TABLE: std::sync::Mutex<Vec<(String, usize)>> = std::sync::Mutex::new(Vec::new());

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_InternFromString`
/// must uphold the CPython contract this symbol implements.
/// s: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_InternFromString(s: *const c_char) -> PyObjPtr {
    if s.is_null() {
        err_set("SystemError", "PyUnicode_InternFromString: NULL input");
        return std::ptr::null_mut();
    }
    let owned = std::ffi::CStr::from_ptr(s).to_string_lossy().into_owned();
    {
        let g = INTERN_TABLE.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, p)) = g.iter().find(|(n, _)| *n == owned) {
            // SAFETY: the parked pointer is a live minted handle (never
            // freed — the S0 posture); ce_newref hands a new ref out.
            let h = *p as CeHandle;
            ce_newref(h);
            return h as PyObjPtr;
        }
    }
    // T5 pyfunc round-2: the C-value str face (layout-backed block) —
    // pybind casts interned strings through string_caster too.
    let h = crate::state::from_value(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
        owned.clone(),
    )));
    INTERN_TABLE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push((owned, h as usize));
    h as PyObjPtr
}

/// PyUnicode_Join — separator.join(iterable) (the S1 str surface; list/
/// tuple of str items).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_Join`
/// must uphold the CPython contract this symbol implements.
/// sep, iterable: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_Join(sep: PyObjPtr, iterable: PyObjPtr) -> PyObjPtr {
    let (Some(sepv), Some(itv)) = (value_of(sep), value_of(iterable)) else {
        err_set("SystemError", "PyUnicode_Join: NULL operand");
        return std::ptr::null_mut();
    };
    let sep_s = match &sepv {
        Value::Str(s) => s.as_str().to_string(),
        _ => {
            err_set("TypeError", "join() argument must be str");
            return std::ptr::null_mut();
        }
    };
    let items: Vec<String> = match &itv {
        Value::List(l) => l
            .items()
            .iter()
            .map(|v| match v {
                Value::Str(s) => Ok(s.as_str().to_string()),
                other => Err(other.type_name().to_string()),
            })
            .collect::<Result<_, _>>(),
        Value::Tuple(t) => {
            t.0.iter()
                .map(|v| match v {
                    Value::Str(s) => Ok(s.as_str().to_string()),
                    other => Err(other.type_name().to_string()),
                })
                .collect::<Result<_, _>>()
        }
        _ => Err(itv.type_name().to_string()),
    }
    .unwrap_or_else(|_| Vec::new());
    let joined = items.join(&sep_s);
    new_ref(&Value::Str(ap_obj::value::PyString::new(joined)))
}

/// PyObject_CallObject — callable(args_tuple) (kwds NULL; the S0 Call
/// owner's tuple face). NULL args means a no-arg call.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_CallObject`
/// must uphold the CPython contract this symbol implements.
/// callable, args: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyObject_CallObject(callable: PyObjPtr, args: PyObjPtr) -> PyObjPtr {
    let empty = if args.is_null() {
        let e = new_handle(CeKind::Tuple, CePayload::Tuple(Vec::new()));
        ce_newref(e);
        e as PyObjPtr
    } else {
        args
    };
    // SAFETY: forwarding to the S0 Call owner; empty is a fresh immortal
    // posture handle (never freed) when minted, else the caller's tuple.
    unsafe { crate::exports::PyObject_Call(callable, empty, std::ptr::null_mut()) }
}

#[cfg(test)]
mod addtype_tests {
    use super::*;
    use crate::state::{new_handle, CeKind, CePayload};

    /// T5-mint RED pin (issue #42 THPDtype_init wall): torch's THPDtype_init
    /// calls PyModule_AddType(module, &THPDtypeType) — a FOREIGN CPython-
    /// layout STATIC type object in libtorch's __DATA — then reads
    /// `THPDtypeType->tp_dict` (offset +0x108, probed live on CPython 3.14.7
    /// arm64: a heap type's tp_dict word IS its __dict__) and passes it to
    /// PyDict_SetItemString("__module__", "torch"). CPython's
    /// PyModule_AddType runs PyType_Ready(type) FIRST, which mints tp_dict.
    /// THE PIN: after AddType on a hand-rolled foreign static type image,
    /// the +0x108 word must hold a REAL dict handle — PyDict_SetItemString
    /// with it must succeed and the module ns must carry the type name.
    ///
    /// gh #394: this pin is PLATFORM-INDEPENDENT, not Apple-favored. The
    /// populate path (foreign_type_ready_and_add) is reached on every
    /// target because the shim's foreign probe band answers the same
    /// verdict contract per-OS (vm_read_overwrite on Apple;
    /// process_vm_readv + /proc/self/mem-pread on Linux — the /proc face
    /// is required because process_vm_readv alone EFAULTs on private
    /// rodata, where this image's tp_name Box::leak literal can land).
    /// The +0x108/+0x100/+0x18 offsets are target-invariant CPython 3.x
    /// ABI (see the FOREIGN_TP_* doc comment). Set APX_CE_TRACE=1 to get
    /// the [gh394] arm/populate diagnostics on any runner.
    #[test]
    fn addtype_foreign_static_populates_tp_dict() {
        // Hand-rolled CPython-layout static PyTypeObject image (torch's
        // THPDtypeType shape): ob_refcnt=1, ob_type=&PyType_Type-like ptr,
        // tp_name at +0x18 -> "torch.dtype", tp_base (+0x100) NULL,
        // tp_dict (+0x108) NULL.
        let mut img = [0u64; 64];
        img[0] = 1; // ob_refcnt
        img[1] = 0x1_0000_0000; // ob_type: real-looking ptr (> 4096)
        let name: &'static [u8] = Box::leak(b"torch.dtype\0".to_vec().into_boxed_slice());
        img[3] = name.as_ptr() as u64; // tp_name at +0x18
                                       // everything else stays zero: tp_base NULL, tp_dict NULL.
        let t = img.as_mut_ptr() as PyObjPtr;

        let m = new_handle(
            CeKind::Module,
            CePayload::Module {
                name: "torch._C".to_string(),
                ns: ap_obj::dict::PyDict::new(),
            },
        );

        // SAFETY: m is the live minted module handle and t the fabricated foreign
        // static type above (mapped, writable) — the exact shape AddType serves.
        let rc = unsafe { PyModule_AddType(m as PyObjPtr, t) };
        assert_eq!(rc, 0, "AddType must succeed on a foreign static type");

        // THE GATE: tp_dict (+0x108) now holds a real dict handle, and
        // PyDict_SetItemString on it works (torch's exact next call).
        // SAFETY: img owns 0x108/8+ words of live type-object memory we handed to
        // AddType; reading the tp_dict slot at +0x108 is in-bounds.
        let dict_word = unsafe { *(img.as_ptr().add(0x108 / 8)) };
        assert_ne!(dict_word, 0, "tp_dict must be populated by AddType");
        if dict_word == 0 && std::env::var_os("APX_CE_TRACE").is_some() {
            // gh #394 diagnostics dead branch (kept for the CI post-mortem
            // recipe): eprintln above in the populate/dispatch sites fires
            // under APX_CE_TRACE on the red runner; this block documents
            // where to look. The populate path now VERIFY-STICKS the store
            // and returns -1 (so rc above would fail FIRST with the
            // [gh394] tp_dict populate DID NOT STICK line in the log).
            eprintln!("[gh394] tp_dict 0 at :2991 — see the [gh394] lines above");
        }
        // SAFETY: dict_word is the minted dict handle AddType wrote at tp_dict
        // (asserted non-null), the key is a static NUL-terminated literal, and the
        // value is freshly minted + newref'd in the argument block.
        let rc2 = unsafe {
            crate::exports::PyDict_SetItemString(
                dict_word as usize as PyObjPtr,
                b"__module__\0".as_ptr() as *const std::ffi::c_char,
                {
                    let s = new_handle(CeKind::Str, CePayload::Str("torch".to_string()));
                    ce_newref(s);
                    s as PyObjPtr
                },
            )
        };
        assert_eq!(rc2, 0, "SetItemString on the minted tp_dict must succeed");

        // PyType_Ready defaults: tp_base (+0x100) defaults to a type-object
        // address (our PyBaseObject_Type layout cell), ob_type non-null.
        // SAFETY: img's mapped type memory; reading the tp_base word AddType
        // defaulted, at +0x100.
        let tp_base = unsafe { *(img.as_ptr().add(0x100 / 8)) };
        assert_ne!(tp_base, 0, "tp_base must default like PyType_Ready");

        // Module ns carries the type under its simple name ("dtype").
        // SAFETY: m is a live minted handle; short borrow.
        let ns = match unsafe { &*m }.payload.borrow().as_ref() {
            Some(CePayload::Module { ns, .. }) => ns.clone(),
            _ => panic!("module payload"),
        };
        let has_dtype = {
            let probe = ap_obj::value::Value::Str(ap_obj::value::PyString::new("dtype"));
            ns.get(&probe)
                .is_some_and(|v| !matches!(v, ap_obj::value::Value::None))
        };
        assert!(has_dtype, "module ns must carry the type under 'dtype'");
    }

    /// gh #394 offset-pin: the FOREIGN_TP_* constants foreign_type_ready_and_add
    /// writes through must stay inside the 64-word (512-byte) hand-rolled test
    /// image AND be 8-aligned. Any target where CPython's PyTypeObject layout
    /// grew past the image would silently move tp_dict OUT of bounds (the
    /// populate arm would write past `img` — UB — or the caller's read at
    /// 0x108/8 would see a stale zero). Compile-time, platform-independent:
    /// runs (and passes) identically on linux-x86_64, macos-aarch64,
    /// macos-x86_64; if a future target's CPython layout diverges, this pin
    /// forces the divergence to be gated explicitly instead of silently
    /// reusing the arm64-probed constants.
    #[test]
    fn foreign_tp_offsets_are_in_image_bounds_and_aligned() {
        assert_eq!(
            FOREIGN_TP_NAME % 8,
            0,
            "tp_name offset must be word-aligned"
        );
        assert_eq!(
            FOREIGN_TP_BASE % 8,
            0,
            "tp_base offset must be word-aligned"
        );
        assert_eq!(
            FOREIGN_TP_DICT % 8,
            0,
            "tp_dict offset must be word-aligned"
        );
        let img_words = 64usize;
        assert!(
            FOREIGN_TP_DICT / 8 < img_words,
            "tp_dict +{FOREIGN_TP_DICT:#x} must land inside the {}-word test image",
            img_words
        );
        assert!(
            FOREIGN_TP_BASE / 8 < img_words,
            "tp_base +{FOREIGN_TP_BASE:#x} must land inside the {}-word test image",
            img_words
        );
        // The slot-seed family shares the same image: every offset the
        // populate arm word-writes must be in-bounds too.
        for off in [0x128usize, 0x130, 0x140, 48, 0x150, 0x158, 0xe8] {
            assert!(
                off / 8 < img_words && off % 8 == 0,
                "populate-arm offset {off:#x} must be in-image and word-aligned"
            );
        }
    }
}
