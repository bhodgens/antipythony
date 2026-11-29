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

use crate::ffi_types::PyObjPtr;
use crate::state::{ce_newref, err_set, new_handle, CeHandle, CeKind, CePayload};

// ---------------------------------------------------------------------------
// Handle <-> Value plumbing (local, mirrors the sibling bands)
// ---------------------------------------------------------------------------

fn value_of(o: PyObjPtr) -> Option<Value> {
    if o.is_null() {
        return None;
    }
    crate::value_conv::to_value(o as CeHandle)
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
#[no_mangle]
pub unsafe extern "C" fn PyBytes_AsStringAndSize(
    o: PyObjPtr,
    s_out: *mut *mut c_char,
    size_out: *mut isize,
) -> c_int {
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
#[no_mangle]
pub unsafe extern "C" fn PyErr_NoMemory() -> PyObjPtr {
    err_set("MemoryError", "");
    std::ptr::null_mut()
}

/// PyErr_Print — print-and-clear (the runtime surfaces the traceback in its
/// own format; the C-level print path degrades to the PrintEx posture).
#[no_mangle]
pub unsafe extern "C" fn PyErr_Print() {
    crate::state::err_clear();
}

/// PyErr_SetNone(exc) — raise exc with NO args (str(exc) == ""; CPython
/// stores a NULL value, not a None value — measured D2/D3). The errtb
/// SetObject route would str() the None singleton into "None", so this
/// sets the empty-message error directly (the class token carries the
/// exception class name).
#[no_mangle]
pub unsafe extern "C" fn PyErr_SetNone(exc: PyObjPtr) {
    let class = if exc.is_null() {
        "Exception".to_string()
    } else {
        // The exception token is the apx Str-handle token (class name).
        // SAFETY: exc is non-null (checked above) and a live minted handle.
        unsafe {
            match (&*(exc as CeHandle)).payload.borrow().as_ref() {
                Some(CePayload::Str(s)) => s.clone(),
                _ => "Exception".to_string(),
            }
        }
    };
    err_set(&class, "");
}

/// PyErr_WarnExplicit — the fully-qualified warning emit. CPython returns
/// 0 honored / -1 error; the S1 warning posture is honored-and-suppressed
/// (the PyErr_WarnEx posture, pydantic band).
#[no_mangle]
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
#[no_mangle]
pub unsafe extern "C" fn PyException_SetContext(exc: PyObjPtr, ctx: PyObjPtr) {
    if exc.is_null() {
        return;
    }
    // SAFETY: forwarding to the objproto band's SetAttr with live handles;
    // both are null-checked inside it. The name is a fresh Str handle
    // (minted here, never freed — the S0 posture).
    let name = crate::state::new_handle(CeKind::Str, CePayload::Str("__context__".to_string()));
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
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromSize_t(v: usize) -> PyObjPtr {
    if v > i64::MAX as usize {
        err_set("OverflowError", "Python int too large to convert to C long");
        return std::ptr::null_mut();
    }
    new_handle(CeKind::Int, CePayload::Int(Int::from_i64(v as i64))) as PyObjPtr
}

/// PyLong_FromVoidPtr — NEW int from a pointer value.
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
#[no_mangle]
pub unsafe extern "C" fn PyIndex_Check(o: PyObjPtr) -> c_int {
    matches!(value_of(o), Some(Value::Int(_)) | Some(Value::Bool(_))) as c_int
}
