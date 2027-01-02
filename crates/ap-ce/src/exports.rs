//! The exported S0 C-API symbols (`#[no_mangle] extern "C"`) — the surface
//! extensions link against. Thin wrappers over the api/state modules.
//!
//! Symbol list = the spike's S0 subset (survey §2 S0 rows the spike
//! exercises; every symbol added here counts toward the density number).

use std::ffi::{c_char, c_int, c_long, c_void};

use crate::ffi_types::PyObjPtr;

// t5-scalar R41: the fault-free foreign-block discriminator (the shim's
// vm_read_overwrite probe; the same extern the containers/dict faces use).
unsafe extern "C" {
    fn apx_foreign_cpython_object(obj: PyObjPtr) -> i32;
}

use crate::state::{
    ce_newref, ce_xdecref, err_set, from_value, new_handle, py_false, py_none, py_true, CeHandle,
    CeKind, CePayload,
};

// ---------------------------------------------------------------------------
// Refcount protocol
// ---------------------------------------------------------------------------

/// Py_INCREF.
#[no_mangle]
pub extern "C" fn Py_IncRef(o: PyObjPtr) {
    if !o.is_null() {
        ce_newref(o as CeHandle);
    }
}

/// Py_DECREF.
#[no_mangle]
pub extern "C" fn Py_DecRef(o: PyObjPtr) {
    if !o.is_null() {
        ce_xdecref(o as CeHandle);
    }
}

/// Py_REFCNT (debug/diagnostic surface).
#[no_mangle]
pub extern "C" fn Py_Refcnt(o: PyObjPtr) -> isize {
    if o.is_null() {
        0
    } else {
        // SAFETY: o is non-null (checked above) and is a Box::into_raw'd
        // CeObject the ce layer never frees; this is a plain atomic Relaxed
        // read of the emulated refcount field (G5: atomic, so shared-handle
        // traffic is race-free).
        unsafe {
            (*(o as CeHandle))
                .ob_refcnt
                .load(std::sync::atomic::Ordering::Relaxed)
        }
    }
}

// ---------------------------------------------------------------------------
// Singletons (Py_None / Py_True / Py_False live as FUNCTIONS in v0 — the
// header shim binds `#define Py_None (apx_Py_None())` so source compat
// holds without exporting data symbols).
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn apx_Py_None() -> PyObjPtr {
    py_none() as PyObjPtr
}

#[no_mangle]
pub extern "C" fn apx_Py_True() -> PyObjPtr {
    py_true() as PyObjPtr
}

#[no_mangle]
pub extern "C" fn apx_Py_False() -> PyObjPtr {
    py_false() as PyObjPtr
}

// ---------------------------------------------------------------------------
// Constructors (PyLong/PyFloat/PyUnicode/PyBool/PyTuple/PyList/PyDict)
// ---------------------------------------------------------------------------

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_FromLong`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromLong(v: std::ffi::c_long) -> PyObjPtr {
    new_handle(
        CeKind::Int,
        CePayload::Int(ap_obj::int::Int::from_i64(v as i64)),
    ) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_FromLongLong`
/// must uphold the CPython contract this symbol implements.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromLongLong(v: i64) -> PyObjPtr {
    new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(v))) as PyObjPtr
}

/// PyObject *PyLong_FromString(const char *str, char **pend, int base)
///
/// gh #476 lost-fix restore (verbatim-in-shape from 87692c68; dropped by
/// merge 3b995349's bughunt-opens x main conflict resolution).
///
/// The decimal/probe face: parse `str` in `base` (0/8/10/16 and the rest
/// of CPython's bases via the runtime int parser; 99999999999999999999-
/// shaped probe strings are the t5efh differential's demand). pend ==
/// NULL (the probe dialect); parse failure -> NULL + ValueError (the
/// CPython contract).
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromString(
    str: *const std::ffi::c_char,
    pend: *mut *mut std::ffi::c_char,
    base: c_int,
) -> PyObjPtr {
    if str.is_null() {
        err_set("ValueError", "PyLong_FromString: NULL string");
        return std::ptr::null_mut();
    }
    // SAFETY: str is the caller's NUL-terminated C string per the
    // signature; CStr borrow ends before any mint.
    let s = unsafe { std::ffi::CStr::from_ptr(str) }
        .to_string_lossy()
        .into_owned();
    // Parse via the runtime int parser (Int::parse_base — CPython's
    // bases 2..36 incl. the per-base prefix dialect). Base 0 = INFER: the
    // 0x/0o/0b prefix picks the radix, a bare leading '0' without the
    // prefix letter is invalid, otherwise plain base-10 — the same
    // dialect the runtime int() builtin answers (builtins.rs base-0 arm).
    let parsed = if base == 0 {
        let tt = s.trim();
        let unsigned = tt
            .strip_prefix('-')
            .or_else(|| tt.strip_prefix('+'))
            .unwrap_or(tt);
        let inferred = if unsigned.len() >= 2 && unsigned.as_bytes()[0] == b'0' {
            match unsigned.as_bytes()[1] {
                b'x' | b'X' => Some(16u32),
                b'o' | b'O' => Some(8),
                b'b' | b'B' => Some(2),
                _ => None,
            }
        } else {
            None
        };
        match inferred {
            Some(b) => ap_obj::int::Int::parse_base(tt, b).ok(),
            None => {
                if unsigned.len() >= 2 && unsigned.as_bytes()[0] == b'0' {
                    None
                } else {
                    ap_obj::int::Int::parse_base10(tt).ok()
                }
            }
        }
    } else {
        ap_obj::int::Int::parse_base(s.trim(), base.max(0) as u32).ok()
    };
    match parsed {
        Some(i) => {
            if !pend.is_null() {
                // SAFETY: pend is the caller's char** out-slot.
                unsafe { *pend = (str as *mut std::ffi::c_char).byte_add(s.trim_end().len()) };
            }
            new_handle(CeKind::Int, CePayload::Int(i)) as PyObjPtr
        }
        None => {
            err_set(
                "ValueError",
                format!("invalid literal for int() with base {base}"),
            );
            std::ptr::null_mut()
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_FromUnsignedLong`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyLong_FromUnsignedLong(v: std::ffi::c_ulong) -> PyObjPtr {
    new_handle(
        CeKind::Int,
        CePayload::Int(ap_obj::int::Int::from_i64(v as i64)),
    ) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsLong`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsLong(o: PyObjPtr) -> std::ffi::c_long {
    let h = o as CeHandle;
    // T5-CPPFN round-3: BLOCK faces answer the type-correct error text
    // WITHOUT derefing the caller's block (gp18 SIGBUS: the error path
    // type_name_of'd a str BLOCK as a CeObject).
    let tn = if crate::exports_pyfunc::is_pystr_block(h) {
        "str".to_string()
    } else {
        // SAFETY: h is non-null here (as_i64 returned None only for a
        // non-int payload); type_name_of null-checks and derefs a live,
        // never-freed handle, so the call is sound.
        unsafe { type_name_of(h) }
    };
    match crate::value_conv::as_i64(h) {
        Some(v) => v as std::ffi::c_long,
        None => {
            err_set(
                "TypeError",
                format!("'{}' object cannot be interpreted as an integer", tn),
            );
            -1
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyLong_AsLongLong`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyLong_AsLongLong(o: PyObjPtr) -> i64 {
    let h = o as CeHandle;
    // t5-scalar R20: the CPython-layout PyLong SCALAR BLOCK face (the
    // identity-packing mint_pylong_layout_block product — numpy's
    // discover_descriptor_from_pylong calls this with the block whose
    // BLOCK START is the C-layout PyLongScalarObject, deliberately NOT a
    // minted CeObject; derefing it as a handle read the lv_tag/data word
    // as a payload flag and Bus-errored at discover_descriptor_from_pylong
    // +55, rc=138). Restore the Int from the block's mapped payload
    // CeObject (the pylong-block registry — the to_value route's face).
    if crate::exports_pyfunc::is_pylong_block(h) {
        if let Some(ce) = crate::exports_pyfunc::pylong_block_payload(h) {
            if let Some(v) = crate::value_conv::as_i64(ce) {
                return v;
            }
        }
        return 0;
    }
    match crate::value_conv::as_i64(h) {
        Some(v) => v,
        None => {
            // SAFETY: h is non-null here (as_i64 returned None only for a
            // non-int payload); type_name_of null-checks and derefs a live,
            // never-freed handle, so the call is sound.
            let tn = unsafe { type_name_of(h) };
            err_set(
                "TypeError",
                format!("'{}' object cannot be interpreted as an integer", tn),
            );
            -1
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFloat_FromDouble`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyFloat_FromDouble(v: f64) -> PyObjPtr {
    new_handle(CeKind::Float, CePayload::Float(v)) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFloat_AsDouble`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyFloat_AsDouble(o: PyObjPtr) -> f64 {
    // G11 (2026-11-28): NULL must be a Python exception, not a deref abort.
    // CPython 3.14 dereferences PyFloat_AsDouble(NULL) and dies; we answer the
    // API's own error return (-1.0) with the error state set. Recorded
    // divergence (tests/ce-s1/expected/g11_nullargs_*.txt).
    // (main/T5's earlier NaN-returning NULL check is folded into this arm —
    // the pinned error value is CPython's own -1.0.)
    if o.is_null() {
        err_set("SystemError", "PyFloat_AsDouble: NULL argument");
        return -1.0;
    }
    let h = o as CeHandle;
    // SAFETY: o is non-null (checked above) and a live minted ce handle
    // (handles are Box::into_raw'd and never freed), so the deref is valid;
    // the payload borrow is short.
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Float(x)) => *x,
            Some(CePayload::Int(i)) => i.to_f64().unwrap_or(f64::NAN),
            Some(CePayload::Bool(b)) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            _ => {
                let tn = type_name_of(h);
                err_set("TypeError", format!("must be real number, not '{tn}'"));
                f64::NAN
            }
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBool_FromLong`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyBool_FromLong(v: std::ffi::c_long) -> PyObjPtr {
    if v != 0 {
        py_true() as PyObjPtr
    } else {
        py_false() as PyObjPtr
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_FromString`
/// must uphold the CPython contract this symbol implements.
/// s: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_FromString(s: *const c_char) -> PyObjPtr {
    if s.is_null() {
        err_set("SystemError", "PyUnicode_FromString: NULL input");
        return std::ptr::null_mut();
    }
    let owned = std::ffi::CStr::from_ptr(s).to_string_lossy().into_owned();
    // T5-CPPFN (gh #63 band): pybind's PYBIND11_FROM_STRING(name) result is
    // stored into ht_name and later walked by C consumers as a PyUnicodeObject
    // (ob_type walk + AsUTF8AndSize) — the FOREIGN-FACING str face (the
    // layout-backed PyASCIIObject block), not a plain CeObject token.
    crate::exports_pyfunc::mint_layout_str(&owned) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_FromStringAndSize`
/// must uphold the CPython contract this symbol implements.
/// s: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_FromStringAndSize(s: *const c_char, n: isize) -> PyObjPtr {
    // CPython ABI: `n < 0` is NOT strlen for unicode (unlike
    // PyBytes_FromString) — CPython raises SystemError; see the G4 arm
    // below, which is the landed pin. (main/T5's strlen branch here was
    // checked against CPython and removed.)
    if s.is_null() {
        err_set("SystemError", "PyUnicode_FromStringAndSize: NULL input");
        return std::ptr::null_mut();
    }
    // G4 (bughunt 2026-11-28): the LENGTH is extension-controlled. CPython
    // 3.14.7 raises SystemError for a negative size and MemoryError for a size
    // the allocator cannot serve. The old code cast n straight to usize, so
    // n = -1 became a ~2^64-byte slice (the from_raw_parts UB check aborted
    // the process, rc 134) and a huge n died inside the allocator. Reject the
    // negative half with CPython's own message, then reserve FALLIBLY before
    // touching the caller's buffer: an impossible size is an exception, never
    // an abort.
    if n < 0 {
        err_set(
            "SystemError",
            "Negative size passed to PyUnicode_FromStringAndSize",
        );
        return std::ptr::null_mut();
    }
    let n = n as usize;
    let mut bytes: Vec<u8> = Vec::new();
    if bytes.try_reserve_exact(n).is_err() {
        err_set("MemoryError", "");
        return std::ptr::null_mut();
    }
    // SAFETY: PyUnicode_FromStringAndSize's contract is that s points at n
    // readable bytes for the duration of the call; n is non-negative and the
    // destination allocation has already succeeded.
    bytes.extend_from_slice(std::slice::from_raw_parts(s as *const u8, n));
    let owned = String::from_utf8_lossy(&bytes).into_owned();
    // T5-CPPFN: the foreign-facing str face (see PyUnicode_FromString).
    crate::exports_pyfunc::mint_layout_str(&owned) as PyObjPtr
}

/// PyUnicode_AsUTF8AndSize: hands out a pointer INTO the handle's string
/// (stable: the payload String lives as long as the process — we never
/// free, tracing-GC ownership).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_AsUTF8AndSize`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_AsUTF8AndSize(
    o: PyObjPtr,
    size_out: *mut isize,
) -> *const c_char {
    // CPython ABI: NULL is accepted and yields NULL + SystemError;
    // dereferencing it here would be UB (audit finding 4).
    if o.is_null() {
        err_set("SystemError", "PyUnicode_AsUTF8AndSize: NULL input");
        if !size_out.is_null() {
            *size_out = -1;
        }
        return std::ptr::null();
    }
    // SAFETY: o is non-null (checked above). T5-CPPFN: the LAYOUT-BACKED
    // str block face first (the from_value/mint_layout_str face — NOT a
    // CeObject; its data lives at the PyASCIIObject offsets).
    let h = o as CeHandle;
    // G11 (2026-11-28): NULL argument -> SystemError + NULL return, not the
    // deref abort CPython 3.14 takes (recorded divergence).
    if h.is_null() {
        err_set("SystemError", "PyUnicode_AsUTF8AndSize: NULL argument");
        return std::ptr::null();
    }
    // T5-CPPFN: the LAYOUT-BACKED str block face (from_value/mint_layout_str
    // — NOT a CeObject; its data lives at the PyASCIIObject offsets).
    if crate::exports_pyfunc::is_pystr_block(h) {
        // SAFETY: h passed is_pystr_block (a live minted block).
        if let Some(s) = crate::exports_pyfunc::str_block_value(h) {
            if !size_out.is_null() {
                *size_out = s.len() as isize;
            }
            // SAFETY: the mint's data region at +0x28 is NUL-terminated and
            // pinned for the process lifetime (leaked allocation).
            return (h as *const c_char).add(0x28);
        }
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (handles are Box::into_raw'd and never freed), so the deref is valid;
    // the payload borrow is short.
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Str(s)) => {
                if !size_out.is_null() {
                    *size_out = s.len() as isize;
                }
                // CPython ABI: the returned pointer is NUL-terminated and
                // stays valid for the object's lifetime — extensions
                // strlen() it (spike.c snprintf(buf,..) did; CI linux
                // 2026-11-25 read past the payload into adjacent heap and
                // returned garbage suffixes). Rust String::as_ptr() does
                // NOT carry a trailing NUL, so hand out a leaked
                // NUL-terminated copy instead (the file's ownership model
                // never frees; per-call leak bounded by call count).
                let mut term = s.clone().into_bytes();
                term.push(0);
                let leaked = term.leak().as_ptr() as *const c_char;
                leaked
            }
            _ => {
                let tn = type_name_of(h);
                /* CPython 3.14 ParseTuple-'s' dialect: "argument N must be
                str, not int" (older PyUnicode_FromString surfaces said
                "expected str, not 'int'" — measured-divergent 10.03). */
                err_set("TypeError", format!("argument 1 must be str, not {tn}"));
                std::ptr::null()
            }
        }
    }
}

/// PyObject_Str fallback for the S0 dispatch surface.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Str`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Str(o: PyObjPtr) -> PyObjPtr {
    let h = o as CeHandle;
    match crate::value_conv::to_value(h) {
        Some(v) => {
            let s = match &v {
                ap_obj::value::Value::Str(sv) => sv.as_str().to_string(),
                // gh #421 D2: an exception instance strs to its MESSAGE
                // (str(ValueError("plain")) == "plain"), not the default
                // repr — the runtime's own py_str dialect via the
                // ExcDescribe seam (KeyError repr etc. carried). A
                // non-exception Obj falls back to to_str (repr) inside
                // exc_describe, which is the pre-change behavior.
                ap_obj::value::Value::Obj(_) => crate::runtime_ctx::exc_describe(&v).1,
                other => ap_obj::ops::repr(other).unwrap_or_else(|_| "<str failed>".to_string()),
            };
            new_handle(CeKind::Str, CePayload::Str(s)) as PyObjPtr
        }
        None => {
            err_set("SystemError", "PyObject_Str: NULL input");
            std::ptr::null_mut()
        }
    }
}

/// PyObject_Repr.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Repr`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Repr(o: PyObjPtr) -> PyObjPtr {
    let h = o as CeHandle;
    // T5-CPPFN (gh #63 band): pybind's initialize_generic repr-walks
    // default-arg values and .cast<std::string>()s the result — the C++
    // caller immediately reads the returned handle as a PyUnicodeObject
    // (PyUnicode_Check on ob_type then AsUTF8AndSize). A plain CeObject
    // token reads ob_type=CeKind(4) -> ob_type+0xab faults (the measured
    // string_caster+32 SIGSEGV). Route through the FOREIGN-FACING str
    // face: the layout-backed PyASCIIObject block (the gh #56 posture
    // from_value already uses for every C-consumer-visible str).
    match crate::value_conv::to_value(h) {
        Some(v) => match ap_obj::ops::repr(&v) {
            Ok(s) => crate::exports_pyfunc::mint_layout_str(&s) as PyObjPtr,
            Err(e) => {
                err_set("SystemError", format!("PyObject_Repr failed: {e:?}"));
                std::ptr::null_mut()
            }
        },
        None => {
            err_set("SystemError", "PyObject_Repr: NULL input");
            std::ptr::null_mut()
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyTuple_New`
/// must uphold the CPython contract this symbol implements.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyTuple_New(n: isize) -> PyObjPtr {
    // G4 (bughunt 2026-11-28): extension-controlled length. CPython 3.14.7:
    // negative -> SystemError (Objects/tupleobject.c:40), unreservable ->
    // MemoryError. The old `n.max(0)` clamped the negative half to an empty
    // tuple with NO error set, and with_capacity(huge) panicked
    // ("capacity overflow", rc 134).
    if n < 0 {
        err_set(
            "SystemError",
            "Objects/tupleobject.c:40: bad argument to internal function",
        );
        return std::ptr::null_mut();
    }
    let mut items: Vec<CeHandle> = Vec::new();
    if items.try_reserve_exact(n as usize).is_err() {
        err_set("MemoryError", "");
        return std::ptr::null_mut();
    }
    // gh #100 ROOT FIX: a CPython-layout tuple BLOCK (ob_size + inline
    // ob_item slots) so foreign SET_ITEM MACRO writes land in real slots
    // instead of corrupting a CeObject payload region.
    crate::exports_pyfunc::mint_layout_tuple_sized(n as usize, items) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyTuple_Size`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyTuple_Size(o: PyObjPtr) -> isize {
    let h = o as CeHandle;
    // G11 (2026-11-28): NULL -> SystemError + -1 (CPython aborts; recorded
    // divergence).
    if h.is_null() {
        err_set("SystemError", "PyTuple_Size: NULL argument");
        return -1;
    }
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        // gh #100: the block face answers from ob_size (macro parity).
        if crate::exports_pyfunc::is_pytuple_block(h) {
            let sz = std::ptr::read_unaligned((h as usize + 0x10) as *const u64);
            return (sz as u64).min(1 << 20) as isize;
        }
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Tuple(items)) => items.len() as isize,
            _ => {
                let tn = type_name_of(h);
                err_set("TypeError", format!("expected tuple, not '{tn}'"));
                -1
            }
        }
    }
}

/// PyTuple_SetItem: STEALS a reference on success (CPython contract).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyTuple_SetItem`
/// must uphold the CPython contract this symbol implements.
/// o, v: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyTuple_SetItem(o: PyObjPtr, i: isize, v: PyObjPtr) -> c_int {
    let h = o as CeHandle;
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        // gh #100: the block face writes the REAL slot (macro parity) and
        // the payload Vec in lockstep. Slot fill below ob_size keeps the
        // old NULL-slot padding contract for plain mints.
        //
        // gh #681 C10 ARG-CHECK: CPython's PyTuple_SetItem refuses ANY
        // tuple whose refcount exceeds 1 (tupleobject.c:123, the immortality
        // of the shared shape — a Python-passed tuple arrives rc>1). The
        // bridge's args_to_handle (ce_bridge.rs) mints EVERY args tuple —
        // including the Python-passed tuple items PyArg_ParseTuple "O"
        // hands to the C fn — through mint_pytuple_block (tagged
        // "pytuple_block_pack"), so the block face here is BOTH the
        // C-owned PyTuple_New/Pack mints AND the shared runtime mints.
        // Distinguish by mint origin: the C-owned writes go through
        // mint_layout_tuple ("pytuple_block" layout face, refcount 1 at
        // mint, the sole-write-rights owner); the shared runtime mints
        // ("pytuple_block_pack") raise SystemError tupleobject.c:123 and
        // leave the tuple unchanged (the old face silently returned 0 with
        // the content unchanged — the C10 probe's `None` + `(5, 6)` row).
        if crate::exports_pyfunc::is_pytuple_block(h) {
            if crate::state::mint_origin_of(h as usize) == Some("pytuple_block_pack") {
                err_set(
                    "SystemError",
                    "Objects/tupleobject.c:123: bad argument to internal function",
                );
                return -1;
            }
            if i < 0 {
                err_set("SystemError", "PyTuple_SetItem: negative index");
                return -1;
            }
            let idx = i as usize;
            let sz = std::ptr::read_unaligned((h as usize + 0x10) as *const u64) as usize;
            if idx >= sz {
                err_set("IndexError", "tuple assignment index out of range");
                return -1;
            }
            // SLOT ONLY — no payload lock here. This face runs inside a
            // foreign C call (the worker thread holds payload read guards on
            // other handles while the C fn runs); a payload borrow_mut() on
            // the tuple co-CeObject can self-deadlock against a guard the
            // caller still holds (measured: the descfunc mint_call probe
            // hung in runtime_pycall → SetItem → RwLock::lock_contended).
            // The slots are the source of truth for the block face (GetItem
            // and to_value read slots; the payload Vec is the mint snapshot).
            crate::exports_pyfunc::pytuple_block_set_slot(h, idx, v as CeHandle);
            return 0;
        }
        let ok = matches!((&*h).payload.borrow().as_ref(), Some(CePayload::Tuple(_)));
        if !ok {
            let tn = type_name_of(h);
            err_set("SystemError", format!("expected tuple, not '{tn}'"));
            return -1;
        }
        // gh #420 C10: EVERY plain-CePayload::Tuple handle came FROM the
        // runtime (a from_value mint — Python owns it too, the shared
        // shape), so it is IMMUTABLE to C exactly like CPython's
        // refcount>1 tuple: CPython 3.14 (tupleobject.c:123) raises
        // SystemError "Objects/tupleobject.c:123: bad argument to internal
        // function" and leaves the tuple unchanged. Only the C-side-owned
        // mints (PyTuple_New / apx_PyTuple_Pack — the BLOCK face above)
        // carry a C owner with sole write rights, and they took the block
        // route already. The old face silently returned 0 with the content
        // unchanged (and even GREW the tuple for i >= len) — the C10
        // probe's `None` + `(5, 6)` row.
        err_set(
            "SystemError",
            "Objects/tupleobject.c:123: bad argument to internal function",
        );
        -1
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyTuple_GetItem`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyTuple_GetItem(o: PyObjPtr, i: isize) -> PyObjPtr {
    let h = o as CeHandle;
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        // gh #100: the block face answers from the REAL slots (a foreign
        // SET_ITEM macro write is visible here).
        if crate::exports_pyfunc::is_pytuple_block(h) {
            let sz = std::ptr::read_unaligned((h as usize + 0x10) as *const u64) as usize;
            if i >= 0 && (i as usize) < sz {
                let r = std::ptr::read_unaligned(
                    (h as usize + crate::exports_pyfunc::PYTUPLE_ITEM0_OFFSET + (i as usize) * 8)
                        as *const usize,
                ) as CeHandle;
                if std::env::var_os("APX_CE_R60_ARGS").is_some() {
                    eprintln!(
                        "[r60] PyTuple_GetItem block={:#x} i={i} sz={sz} -> {:#x}",
                        h as usize, r as usize
                    );
                }
                ce_newref(r); // borrowed -> new ref
                return r as PyObjPtr;
            }
            err_set("IndexError", "tuple index out of range");
            return std::ptr::null_mut();
        }
        if let Some(CePayload::Tuple(items)) = (&*h).payload.borrow().as_ref() {
            if i >= 0 && (i as usize) < items.len() {
                let r = items[i as usize];
                ce_newref(r); // borrowed -> new ref
                return r as PyObjPtr;
            }
        }
        err_set("IndexError", "tuple index out of range");
        std::ptr::null_mut()
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_New`
/// must uphold the CPython contract this symbol implements.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_New(n: isize) -> PyObjPtr {
    // G4 (bughunt 2026-11-28): extension-controlled length. CPython 3.14.7:
    // negative -> SystemError (Objects/listobject.c:238), unreservable ->
    // MemoryError. The old `n.max(0)` clamp returned an empty list with no
    // error for the negative half, and `vec![py_none(); huge]` aborted with
    // "capacity overflow" (rc 134) for the huge half.
    if n < 0 {
        err_set(
            "SystemError",
            "Objects/listobject.c:238: bad argument to internal function",
        );
        return std::ptr::null_mut();
    }
    let n = n as usize;
    let mut items: Vec<CeHandle> = Vec::new();
    if items.try_reserve_exact(n).is_err() {
        err_set("MemoryError", "");
        return std::ptr::null_mut();
    }
    // Capacity is already reserved, so resize cannot reallocate (and cannot
    // panic on the OOM path); every slot is a real None handle like CPython's
    // PyList_New, which fills the array with NULL and lets the caller overwrite.
    items.resize(n, py_none());
    // t5-addloop: the layout-backed LIST BLOCK face (the tuple-block pattern;
    // see exports_pyfunc). Foreign C consumers (numpy's AddLoop loops list)
    // drive Size/GetItemRef/Append on this object — the block face answers
    // without the payload RwLock in the path.
    crate::exports_pyfunc::mint_layout_list(items) as PyObjPtr
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyList_Append`
/// must uphold the CPython contract this symbol implements.
/// o, v: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyList_Append(o: PyObjPtr, v: PyObjPtr) -> c_int {
    let h = o as CeHandle;
    // t5-addloop: the list BLOCK face answers without the payload RwLock
    // (the AddLoop hang was this Append's write-lock parking inside the
    // foreign call). CPython Append: -1 OOB never happens; steal semantics
    // (the block owns the handle now).
    if crate::exports_pyfunc::is_pylist_block(h) {
        crate::exports_pyfunc::pylist_block_append(h, v as CeHandle);
        return 0;
    }
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        if let Some(CePayload::List(items)) = &mut *(&*h).payload.borrow_mut() {
            items.push(v as CeHandle);
            0
        } else {
            let tn = type_name_of(h);
            err_set("SystemError", format!("expected list, not '{tn}'"));
            -1
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_New`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyDict_New() -> PyObjPtr {
    // t5-scalar R10 (the R7 face (a) identity fix): the DICT-BLOCK face.
    // numpy's `_global_pytype_to_type_dict` (`__common` cache, so+0x32c9c8)
    // is a PyDict_New() dict cached in a .so static for the process lifetime;
    // the CeObject-token mint made that static hold a word foreign code
    // walks as a PyDictObject head (the stale-cache SIGSEGV face). The
    // layout-backed block keeps the cached word identity-stable and the
    // head words macro-true.
    crate::exports_pyfunc::mint_layout_dict(ap_obj::dict::PyDict::new()) as PyObjPtr
}

/// T5-R53 — is this numerictypes ns row name a numpy scalar-family
/// spelling (the float16/half/int8/... set _add_newdocs_scalars.py
/// documents rows on)? Kept next to the SetItemString park site; the
/// same family sets the ap-run face gates on (classes.rs scalar_float_
/// /scalar_int_family — kept textually in sync, single source would
/// need an ap-ce↔ap-run fn export this layer does not have).
pub fn exports_scalar_ns_row_is_family(key: &str) -> bool {
    matches!(
        key,
        "float16"
            | "half"
            | "float32"
            | "single"
            | "float64"
            | "double"
            | "float128"
            | "longdouble"
            | "int8"
            | "byte"
            | "uint8"
            | "ubyte"
            | "int16"
            | "short"
            | "uint16"
            | "ushort"
            | "int32"
            | "intc"
            | "uint32"
            | "uintc"
            | "int64"
            | "long"
            | "ulong"
            | "int_"
            | "uint64"
            | "uint"
            | "uint_"
            | "longlong"
            | "ulonglong"
            | "intp"
            | "uintp"
    )
}

/// PyDict_SetItemString: owned-set, str key.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyDict_SetItemString`
/// must uphold the CPython contract this symbol implements.
/// o, v: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// k: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyDict_SetItemString(o: PyObjPtr, k: *const c_char, v: PyObjPtr) -> c_int {
    if k.is_null() {
        err_set("SystemError", "PyDict_SetItemString: NULL key");
        return -1;
    }
    let key = std::ffi::CStr::from_ptr(k).to_string_lossy().into_owned();
    let h = o as CeHandle;
    // G11 (2026-11-28): NULL dict -> SystemError + -1 instead of the deref
    // abort (CPython 3.14 aborts; recorded divergence).
    if h.is_null() {
        err_set("SystemError", "PyDict_SetItemString: NULL argument");
        return -1;
    }
    // G5: convert the value BEFORE taking the write guard. `d[k] = d` is
    // legal C, and to_value on the SAME handle would need this lock's read
    // side — write-then-read on one thread blocks forever.
    // t5-scalar R40: a FOREIGN-block value (numpy's ufunc objects —
    // _PyObject_New products, unminted, foreign-shaped) must park its BLOCK
    // ADDRESS before the conversion: to_value on it answers the synthetic
    // '<foreign object>' Str, and every later reader of this key (numpy's
    // SetNumericOps → PyCallable_Check(add_ufunc)) then probes a STR. Park
    // (dict payload addr, key repr) -> block handle — the same registry
    // PyDict_GetItemString's R23 identity route answers from.
    if !v.is_null() {
        let d_addr = crate::exports_containers::dict_payload_addr_of(h);
        let key_repr = ap_obj::ops::repr(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
            key.clone(),
        )))
        .unwrap_or_default();
        // t5-scalar R41: also park under (dict handle addr, name) — the
        // module-ns GetItem face's keyspace (the 'equal'/'not_equal'
        // fetch answer). The d_addr==0 arm keeps the module HANDLE key.
        if d_addr != 0 {
            crate::exports_containers::foreign_dict_values_note(d_addr, key_repr, v as usize);
        }
        if crate::exports_pyfunc::is_pymodule_block(h) || !crate::state::is_minted(h) {
            crate::exports_containers::foreign_module_attr_note(h as usize, &key, v as usize);
        }
        // T5-R42 (the ndarray face): a TYPE-shaped foreign block parked into
        // a module ns (numpy: PyDict_SetItemString(ns, "ndarray",
        // &PyArray_Type) — NOT AddType) must register its tp_methods image
        // rows, or every later `ndarray.<method>` / GetAttrString on the
        // class misses (the __array_finalize__ AttributeError wall this
        // round's probe stopped at). The same walk foreign_type_ready_and_add
        // runs for the AddType route.
        if !v.is_null() && !crate::state::is_minted(v as CeHandle) {
            let vh = v as CeHandle;
            if crate::exports_pyfunc::apx_foreign_type_probe(vh) {
                // SAFETY: vh passed apx_foreign_type_probe (fault-free
                // mapped foreign memory); the +0xe8 read is the tp_methods
                // ABI offset (the t5-detach ground truth).
                let tpm = unsafe { std::ptr::read_unaligned((vh as usize + 0xe8) as *const u64) };
                if tpm >= 0x1000 {
                    // SAFETY: both words are probed-mapped image addresses.
                    unsafe {
                        crate::exports_t5r4::register_foreign_tp_methods_pub(
                            vh as usize,
                            tpm as usize,
                        )
                    };
                }
                // T5-R50 (the slot-wrapper rich-comparison face, the __ge__
                // wall): the slot dunders live in NO tp_methods/tp_getset/
                // tp_members table (R49 ground truth: tp_richcompare is a
                // raw fn pointer @0xc8). Probe-before-deref (the R52 rule 1
                // posture): the +0xc8 word is loaded only after
                // apx_foreign_type_probe passed above; a NON-NULL word parks
                // the oracle-slot-backed family — BuiltinFn-kind markers
                // (the R46 lesson: Descriptor-kind markers SIGBUS in
                // add_docstring's Py_TYPE dispatch). tp_hash@0xb0,
                // tp_repr@0x68, tp_str@0x90 come along: CPython's slot
                // wrappers for the whole family answer on the same type.
                let richcmp =
                    unsafe { std::ptr::read_unaligned((vh as usize + 0xc8) as *const u64) };
                if richcmp >= 0x1000 {
                    let fam: Vec<String> = [
                        "__ge__", "__le__", "__gt__", "__lt__", "__ne__", "__eq__", "__hash__",
                        "__repr__", "__str__",
                    ]
                    .iter()
                    .map(|s| s.to_string())
                    .collect();
                    let mut reg = crate::state::foreign_slotwrappers()
                        .lock()
                        .unwrap_or_else(|p| p.into_inner());
                    let entry = reg.entry(vh as usize).or_default();
                    for n in &fam {
                        if !entry.iter().any(|e| e == n) {
                            entry.push(n.clone());
                        }
                    }
                    if std::env::var_os("APX_CE_R50_TRACE").is_some() {
                        eprintln!(
                            "[r50] SLOTWRAP-PARK type={:#x} richcmp={:#x} names={:?}",
                            vh as usize, richcmp, fam
                        );
                    }
                }
                // T5-R47 (the flatiter/generic class-getset band, the .base
                // wall): ALSO walk the block's tp_getset table (+0xf8,
                // cross-validated against the R42 tp_methods@0xe8 /
                // tp_base@0x100 / tp_dict@0x108 anchors). PyGetSetDef =
                // {name*, get, set, doc*, closure*} = 40 bytes; the
                // sentinel is a NULL name. One bounded walk per block
                // (the same 4096-row backstop as the tp_methods walk),
                // into the identity-keyed getset registry — the
                // class_attr_get face reads it through the Arc-identity
                // reverse bridge, so answering stays gated on the REAL
                // image carrying the row (the R46 name-table face's
                // dtypes-band derailment mechanism, priced and closed).
                // SAFETY: vh is probed-mapped foreign image memory; every
                // row read is a bounded unaligned word read; the NULL-name
                // sentinel terminates before any OOB (CPython ABI).
                // tp_members (+0xf0) too: numpy.flatiter.base is a
                // MEMBER_DESCRIPTOR (PyMemberDef table row), not a getset —
                // ground-truthed on live 3.14.7 (numpy 2.4.3): flatiter
                // tp_getset = {index, coords}, tp_members = {base};
                // broadcast.ndim is a members row; ndarray/generic/dtype
                // .base are getset rows. PyMemberDef on 3.14 = 40 bytes
                // {name*, type@8, offset@16, flags@24, doc*@32} (live-table
                // ground truth: broadcast = {numiter, nd, ndim} at stride
                // 40), name at +0, NULL-name sentinel.
                // t5-r75 — THE TABLE-WORD PLAUSIBILITY GATE (the 235539 .ips
                // ground truth: on an UNMINTED block classified foreign whose
                // +0xf0 word is allocator garbage — 0x00050000c0000000 — the
                // old `>= 0x1000` clause PASSED and the row-0 name read
                // `ldr x25,[x8]` FAULTED at PyDict_SetItemString+1548). A
                // word-gate cannot classify mapped-vs-unmapped — only the
                // vm_read-backed probe can (the R18 lesson, verbatim). Both
                // table words are read fault-free through the shim's
                // apx_cstr_plausible-on-the-first-row posture: probe the
                // table pointer by reading its first 8 bytes fault-free
                // (foreign_block_word_dump on the TABLE address); a dump
                // that comes back empty or short means unmapped => skip the
                // walk. Same gate before every row's CStr::from_ptr below
                // (the name_ptr words get the cstr plausibility probe — a
                // real PyMemberDef/PyGetSetDef name is a printable
                // NUL-terminated static string; a garbage word is not).
                let tpmem = unsafe { std::ptr::read_unaligned((vh as usize + 0xf0) as *const u64) }
                    as usize;
                let tpmem_mapped = tpmem >= 0x1000
                    && !crate::exports_pyfunc::foreign_block_word_dump(
                        tpmem as crate::state::CeHandle,
                        1,
                    )
                    .is_empty();
                if tpmem_mapped {
                    let mut mnames: Vec<String> = Vec::new();
                    let mut mi = 0usize;
                    loop {
                        let name_ptr =
                            unsafe { std::ptr::read_unaligned((tpmem + mi * 40) as *const u64) };
                        if name_ptr < 0x1000 {
                            break;
                        }
                        // SAFETY: the name word passed the cstr-plausibility
                        // probe (a mapped printable NUL-terminated string) —
                        // from_ptr is in-bounds per the probe contract.
                        if !crate::exports_pyfunc::foreign_cstr_plausible(name_ptr as usize) {
                            break; // garbage row: the walk terminates parent-exact
                        }
                        let mname = unsafe {
                            std::ffi::CStr::from_ptr(name_ptr as *const std::ffi::c_char)
                                .to_string_lossy()
                                .into_owned()
                        };
                        if !mname.is_empty() {
                            mnames.push(mname);
                        }
                        mi += 1;
                        if mi > 4096 {
                            break; // corrupt-table backstop
                        }
                    }
                    for mn in &mnames {
                        let mut reg = crate::state::foreign_tp_getsets()
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        let entry = reg.entry(vh as usize).or_default();
                        if !entry.iter().any(|n| n == mn) {
                            entry.push(mn.clone());
                        }
                        if std::env::var_os("APX_CE_R47_TRACE").is_some() {
                            eprintln!("[r47] TPMEMBER-ROW type={:#x} name={}", vh as usize, mn);
                        }
                    }
                }
                let tpgs = unsafe { std::ptr::read_unaligned((vh as usize + 0xf8) as *const u64) }
                    as usize;
                // t5-r75: the SAME table-word gate as tp_members above (the
                // +0xf8 garbage word passed `>= 0x1000` and faulted the
                // row-0 read in the same 235539 posture).
                let tpgs_mapped = tpgs >= 0x1000
                    && !crate::exports_pyfunc::foreign_block_word_dump(
                        tpgs as crate::state::CeHandle,
                        1,
                    )
                    .is_empty();
                if tpgs_mapped {
                    let mut names: Vec<String> = Vec::new();
                    let mut i = 0usize;
                    loop {
                        let name_ptr =
                            unsafe { std::ptr::read_unaligned((tpgs + i * 40) as *const u64) };
                        if name_ptr < 0x1000 {
                            break;
                        }
                        // SAFETY: tp_name words in a real PyGetSetDef table
                        // point into the extension's static strings (the
                        // CPython ABI contract; the same posture the
                        // tp_methods walk reads).
                        // t5-r75: the name word is cstr-plausibility probed
                        // first (a garbage row terminates the walk
                        // parent-exact instead of faulting in from_ptr).
                        if !crate::exports_pyfunc::foreign_cstr_plausible(name_ptr as usize) {
                            break;
                        }
                        let gname = unsafe {
                            std::ffi::CStr::from_ptr(name_ptr as *const std::ffi::c_char)
                                .to_string_lossy()
                                .into_owned()
                        };
                        if !gname.is_empty() {
                            names.push(gname);
                        }
                        i += 1;
                        if i > 4096 {
                            break; // corrupt-table backstop (CPython tables are small)
                        }
                    }
                    if !names.is_empty() {
                        if std::env::var_os("APX_CE_R47_TRACE").is_some() {
                            eprintln!(
                                "[r47] TPGETSET-ROW type={:#x} names={:?}",
                                vh as usize, names
                            );
                        }
                        // MERGE (not insert — the tp_members walk above may
                        // have already seeded this entry; an insert would
                        // clobber the merged member names).
                        let mut reg = crate::state::foreign_tp_getsets()
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        let entry = reg.entry(vh as usize).or_default();
                        for n in &names {
                            if !entry.iter().any(|e| e == n) {
                                entry.push(n.clone());
                            }
                        }
                    }
                }
            }
        }
        // T5-R50 (the slot-wrapper rich-comparison face): parked INSIDE the
        // apx_foreign_type_probe arm above (probe-before-deref posture).
        // t5-scalar R41: ALSO park under the OWNING module handle when the
        // receiver is a module ns (the store keyed on the ns dict handle
        // only reaches the GetItem face; numpy's final PyObject_GetAttr(
        // module, "equal") keys on the MODULE handle).
        if let Some(modh) = crate::exports_containers::foreign_module_for_ns(h as usize) {
            if modh != h as usize {
                crate::exports_containers::foreign_module_attr_note(modh, &key, v as usize);
                // T5-R53 — THE SCALAR-FAMILY REGISTRY SEED. When the parked
                // (module ns, name) row IS a numpy scalar-family spelling
                // (numerictypes' `float16`/`half`/`int8`/... ns rows), the
                // VALUE behind it is the scalar class token whose mint-time
                // tp_name is unreadable on this image (name=<???>) — the
                // dtypemeta registry never sees it and every identity/
                // registry gate on the token misses. Seed the registry HERE
                // (probe-before-deref: the value block is probed first).
                if exports_scalar_ns_row_is_family(&key) {
                    let vh = v as CeHandle;
                    if vh as usize > 0x1000 && crate::exports_pyfunc::apx_foreign_type_probe(vh) {
                        crate::state::note_dtypemeta_class(&format!("numpy.{key}"), vh as usize);
                        crate::state::note_dtypemeta_class(&key, vh as usize);
                        crate::state::scalar_family_seeds()
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .insert(vh as usize, format!("numpy.{key}"));
                        if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                            eprintln!(
                                "[r53] SCALAR-NS-SEED module={:#x} name={} block={:#x}",
                                modh, key, vh as usize
                            );
                        }
                    }
                }
            }
        }
        if std::env::var_os("APX_CE_R41_TRACE").is_some() && v.is_null() {
            eprintln!(
                "[r41] SETITEMSTR NULL-value dict={:#x} name={}",
                h as usize, key
            );
        }
    }
    let val = crate::value_conv::to_value(v as CeHandle).unwrap_or(ap_obj::value::Value::None);
    // t5-scalar R10: the DICT-BLOCK face (the PyDict_New mint) — route the
    // set through the block's payload CeObject and keep ma_used in lockstep.
    if crate::exports_pyfunc::is_pydict_block(h) {
        // SAFETY: h passed is_pydict_block (a live minted block); k was
        // null-checked/NUL-terminated above.
        let ns = unsafe { crate::exports_pyfunc::pydict_block_ns(h) };
        if let Some(d) = ns {
            let _ = d.set(
                ap_obj::value::Value::Str(ap_obj::value::PyString::new(key)),
                val,
            );
            // SAFETY: h passed is_pydict_block.
            unsafe { crate::exports_pyfunc::pydict_block_sync_used(h) };
            return 0;
        }
    }
    // SAFETY: k was null-checked and is NUL-terminated (PyDict_SetItemString
    // contract), so from_ptr is in-bounds; h is a live minted handle, the
    // deref valid, the borrow_mut short (worker-serialization protocol).
    unsafe {
        if let Some(CePayload::Dict(d)) = &mut *(&*h).payload.borrow_mut() {
            let _ = d.set(
                ap_obj::value::Value::Str(ap_obj::value::PyString::new(key)),
                val,
            );
            0
        } else {
            let tn = type_name_of(h);
            err_set("SystemError", format!("expected dict, not '{tn}'"));
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Module API
// ---------------------------------------------------------------------------

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_Create2`
/// must uphold the CPython contract this symbol implements.
/// def_base: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyModule_Create2(def_base: PyObjPtr, _api_version: c_int) -> PyObjPtr {
    crate::api::module_create(def_base) as PyObjPtr
}

/// int PyModule_AddStringConstant(PyObject *m, const char *name,
/// const char *value) — CPython macro expanded to a real symbol (binary
/// wheels reference the symbol, not the macro — issue #42 probe face).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_AddStringConstant`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyModule_AddStringConstant(
    m: PyObjPtr,
    name: *const c_char,
    value: *const c_char,
) -> c_int {
    if name.is_null() || value.is_null() {
        err_set("SystemError", "PyModule_AddStringConstant: NULL input");
        return -1;
    }
    // SAFETY: both C strings were null-checked above and are static
    // per the PyModule_AddStringConstant contract; the object face is
    // PyModule_AddObject (the ONE OWNER of module-attr installs).
    let v = unsafe { PyUnicode_FromString(value) };
    if v.is_null() {
        return -1;
    }
    // SAFETY: m is the caller's handle (PyModule_AddObject re-validates it),
    // name/v were null-checked/minted above — v is a live fresh handle to steal.
    unsafe { PyModule_AddObject(m, name, v) }
}

/// PyModule_AddObject (steals on success).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyModule_AddObject`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyModule_AddObject(
    m: PyObjPtr,
    name: *const c_char,
    v: PyObjPtr,
) -> c_int {
    if name.is_null() {
        // G11 (2026-11-28): a failure return must carry the exception; a bare
        // -1 leaves the caller with "error without exception".
        err_set("SystemError", "PyModule_AddObject: NULL name");
        return -1;
    }
    let key = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let h = m as CeHandle;
    // G11 (2026-11-28): NULL module -> SystemError + -1 (CPython aborts;
    // recorded divergence).
    if h.is_null() {
        err_set("SystemError", "PyModule_AddObject: NULL argument");
        return -1;
    }
    // T5 pyfunc round-2b: layout-backed module blocks ride the face.
    if crate::exports_pyfunc::is_pymodule_block(h) {
        if let Some((_, ns)) = crate::exports_pyfunc::module_block_ns_arc(h) {
            let _ = ns.set(
                ap_obj::value::Value::Str(ap_obj::value::PyString::new(key.clone())),
                crate::value_conv::to_value(v as CeHandle).unwrap_or(ap_obj::value::Value::None),
            );
            // t5-scalar R41: park the ORIGINAL foreign block under
            // (module, name) — the GetAttr/GetItem faces answer it (the
            // 'not_equal' ufunc identity wall; see exports_containers).
            if !v.is_null()
                && unsafe { apx_foreign_cpython_object(v) } == 1
                && !crate::state::is_minted(v as CeHandle)
            {
                crate::exports_containers::foreign_module_attr_note(h as usize, &key, v as usize);
            }
            return 0;
        }
        return -1;
    }
    // G5: hoist the value conversion out of the write guard (same-handle
    // self-add would re-enter the payload lock's read side).
    let val = crate::value_conv::to_value(v as CeHandle).unwrap_or(ap_obj::value::Value::None);
    // t5-scalar R41: park before the conversion (same contract as the
    // block face above).
    if !v.is_null()
        && unsafe { apx_foreign_cpython_object(v) } == 1
        && !crate::state::is_minted(v as CeHandle)
    {
        crate::exports_containers::foreign_module_attr_note(h as usize, &key, v as usize);
    }
    // SAFETY: name was null-checked above; m is a live minted module handle
    // (the ce layer never frees handles), so the deref is valid and the
    // borrow is short (worker-serialization protocol).
    unsafe {
        if let Some(CePayload::Module { ns, .. }) = &mut *(&*h).payload.borrow_mut() {
            let _ = ns.set(
                ap_obj::value::Value::Str(ap_obj::value::PyString::new(key)),
                val,
            );
            0
        } else {
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Type API (PyType_FromSpec — the survey's measured PyO3 path)
// ---------------------------------------------------------------------------

/// PyType_Ready: a no-op on S0 (heap types only; static PyTypeObject
/// layouts are OURS and don't need CPython's ready sequence).
#[no_mangle]
/// PyType_Ready — REAL slot-inheritance semantics (T5-CPPFN round-3).
/// CPython's Ready walks tp_base and fills every ZERO slot in the type's
/// own table from the base (slot inheritance). pybind RELIES on it:
/// make_default_metaclass allocates a heaptype via PyType_Type.tp_alloc,
/// sets tp_call/tp_setattro/tp_getattro/tp_dealloc, and calls
/// PyType_Ready — after which make_object_base_type calls
/// metaclass->tp_alloc (@+0x130), a slot pybind NEVER set and CPython
/// inherited from PyType_Type. Our old no-op Ready left that slot 0 =>
/// `blr x8` on NULL (the pc=0 crash inside make_object_base_type).
///
/// Face: for a heaptype block (or any CPython-layout type pointer), fill
/// the allocation/init/free slots (+0x128 tp_init, +0x130 tp_alloc,
/// +0x138 tp_new, +0x140 tp_free) and tp_getattro/tp_setattro when zero.
/// 3.14 arm64 offsets verified by offsetof-probe against the live
/// 3.14.7 headers. Returns 0 (success) always; -1 for a NULL type.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyType_Ready`
/// must uphold the CPython contract this symbol implements.
/// t: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyType_Ready(t: PyObjPtr) -> c_int {
    use std::sync::atomic::{AtomicU64, Ordering};
    if t.is_null() {
        return -1;
    }
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!("[t5ht] PyType_Ready type={:#x}", t as usize);
    }
    // The allocator faces (populated by exports_typelayout::populate for
    // PyType_Type; heaptype blocks inherit them).
    let alloc_new = |base: usize| -> Option<u64> {
        // SAFETY: single word reads of live type-object memory (the dlopen
        // contract keeps the image mapped).
        let a = unsafe { std::ptr::read_unaligned((base + 0x130) as *const u64) };
        // SAFETY: base is a live type-object address (donor gate >0x1000, dlopen
        // contract keeps the image mapped); single unaligned word read.
        let n = unsafe { std::ptr::read_unaligned((base + 0x138) as *const u64) };
        Some(a & n)
    };
    // Source of the inherited slots: PyType_Type's cell (it carries the
    // working tp_alloc at +0x130 from resolve_all's populate), else the
    // type's own tp_base.
    let type_cell = crate::exports_alias::cell_address("PyType_Type").unwrap_or(0);
    let base_cell =
        // SAFETY: t is the caller's type-object pointer (PyType_Ready contract — a
        // mapped image static or our heaptype block); +0x100 (tp_base) word read.
        unsafe { std::ptr::read_unaligned((t as usize + 0x100) as *const u64) } as usize;
    let donor = if base_cell > 0x1000 {
        base_cell
    } else {
        type_cell
    };
    if donor > 0x1000 {
        // The inherited allocation/init/free family.
        for off in [0x128usize, 0x130, 0x138, 0x140, 48] {
            // SAFETY: t is a mapped writable type object; off is a documented slot
            // offset (0x128..0x140) — single in-bounds word read.
            let dst = unsafe { std::ptr::read_unaligned((t as usize + off) as *const u64) };
            if dst == 0 {
                // SAFETY: donor passed the >0x1000 mapping gate and is a type-object
                // address (tp_base cell or PyType_Type cell); in-bounds slot word.
                let src = unsafe { std::ptr::read_unaligned((donor + off) as *const u64) };
                if src != 0 {
                    // SAFETY: dylib __DATA / our leaked heaptype allocations
                    // are process-writable; single-word store at the ABI
                    // slot offset.
                    unsafe {
                        std::ptr::write_unaligned((t as usize + off) as *mut u64, src);
                    }
                }
            }
        }
        // T5 HEAPTYPE (gh #82): tp_bases@0x150 + tp_mro@0x158 — pybind's
        // all_type_info_populate walks tp_bases as a TUPLE during the first
        // instance allocation (allocate_layout); a NULL word faults the
        // caster. Inherit from the donor when zero (CPython Ready shape:
        // a heaptype with tp_base=object gets tp_bases=(object,)).
        for off in [0x150usize, 0x158] {
            // SAFETY: same mapped type object; 0x150/0x158 are tp_bases/tp_mro slot
            // offsets inside the PyTypeObject region.
            let dst = unsafe { std::ptr::read_unaligned((t as usize + off) as *const u64) };
            if dst == 0 {
                // SAFETY: donor is a mapped type object (gate above); slot word read.
                let src = unsafe { std::ptr::read_unaligned((donor + off) as *const u64) };
                if src != 0 {
                    // SAFETY: t's image __DATA / leaked heaptype region is process-writable;
                    // single word store at the documented slot offset.
                    unsafe {
                        std::ptr::write_unaligned((t as usize + off) as *mut u64, src);
                    }
                }
            }
        }
        // gh #600 R66 — THE PROPER tp_mro BUILD (env-gated
        // APX_CE_R66_PROPER_MRO, probe-first): the donor/object-tuple
        // inheritance above leaves a DEGENERATE size-1 mro on every
        // foreign type whose own mro was never built (A/B ground truth
        // this round, stock numpy 2.4.3: every registered wrapped scalar
        // class carries mro_size=1 [type] or [object]; the CPython host
        // answers size 4-6 real MROs — e.g. np.int64 =
        // (np.int64, signedinteger, integer, number, generic, object),
        // the DType metas = (meta, abstract, dtype, object)). The IsSubtype
        // base-walks and numpy's converter gates consume the mro.
        // THE FACE: when tp_mro is still degenerate (the word is 0, or
        // equals the donor's inherited tuple, or the object-bases 1-tuple
        // — i.e. a tuple WE produced, never a foreign-wired one), build
        // the single-inheritance MRO by the tp_base chain walk
        // [t, base, ..., object] into a leaked REAL CPython-layout tuple
        // block (mint_pytuple_block — the macro-parity face) and store it
        // at +0x158. NEVER clobber a mro that differs from every face we
        // write (a real CPython-built mro, or numpy's own wired tuple).
        if std::env::var_os("APX_CE_R66_PROPER_MRO").is_some() {
            let cur_mro =
                unsafe { std::ptr::read_unaligned((t as usize + 0x158) as *const u64) as usize };
            let donor_mro =
                unsafe { std::ptr::read_unaligned((donor + 0x158) as *const u64) as usize };
            let object_tuple = crate::exports_typelayout::object_bases_tuple_pub()
                .map(|p| p as usize)
                .unwrap_or(0);
            let ours_wrote = cur_mro == 0
                || cur_mro == donor_mro
                || (object_tuple != 0 && cur_mro == object_tuple)
                || {
                    // DEGENERATE 1-TUPLE GATE (the A/B ground truth: the
                    // heap dtypemeta mint face wires its own (object,)
                    // 1-tuple, unregistered — the A/B dump named it
                    // mro_size=1 mro0='object' mro_minted=false). Treat
                    // ANY size-1 tuple whose single item is the object
                    // cell as ours-to-rebuild: real CPython never mints
                    // a size-1 mro (every type's mro ends at object and
                    // carries at least [self, ..., object] — size >= 2).
                    cur_mro > 0x10000
                        && (cur_mro >> 56) != 0x5
                        && {
                            let sz = unsafe {
                                std::ptr::read_unaligned((cur_mro + 0x10) as *const usize)
                            };
                            sz == 1
                        }
                        && {
                            let it0 = unsafe {
                                std::ptr::read_unaligned((cur_mro + 0x20) as *const usize)
                            };
                            crate::exports_alias::cell_address("PyBaseObject_Type")
                                .map(|cell| it0 == cell)
                                .unwrap_or(false)
                                || crate::exports_alias::cell_address("object")
                                    .map(|cell| it0 == cell)
                                    .unwrap_or(false)
                        }
                };
            if ours_wrote {
                // Walk the tp_base chain (probe-first, bounded; the chain
                // on this band is <= 8 deep — CPython types are shallow).
                let mut chain: Vec<usize> = Vec::with_capacity(8);
                let mut cur = t as usize;
                for _ in 0..8 {
                    if cur == 0 || cur < 0x1000 {
                        break;
                    }
                    if chain.iter().any(|&c| c == cur) {
                        break; // cycle guard
                    }
                    chain.push(cur);
                    let nb = unsafe { std::ptr::read_unaligned((cur + 0x100) as *const usize) };
                    if nb <= 0x1000 || nb >= 0x1000000000000 {
                        break;
                    }
                    cur = nb;
                }
                // CPython's MRO always terminates at object; append the
                // object cell when the walk did not reach it (the object
                // CELL here = the PyBaseObject_Type layout cell — the same
                // identity every mro's tail carries in our exports).
                if let Some(obj_cell) = crate::exports_alias::cell_address("PyBaseObject_Type") {
                    if !chain.iter().any(|&c| c == obj_cell) {
                        chain.push(obj_cell);
                    }
                }
                if chain.len() >= 2 {
                    let items: Vec<CeHandle> = chain.iter().map(|&c| c as CeHandle).collect();
                    let tup = crate::exports_pyfunc::mint_pytuple_block(&items);
                    if !tup.is_null() {
                        crate::state::note_minted_tag(tup as usize, "r66_proper_mro");
                        // SAFETY: t is a mapped writable type object (the
                        // Ready contract); +0x158 is the tp_mro slot.
                        unsafe {
                            std::ptr::write_unaligned((t as usize + 0x158) as *mut u64, tup as u64);
                        }
                        if std::env::var_os("APX_CE_R66_TRACE").is_some() {
                            eprintln!(
                                "[r66] proper mro built type={:#x} chain={:?} tuple={:#x}",
                                t as usize,
                                chain.iter().map(|c| format!("{c:#x}")).collect::<Vec<_>>(),
                                tup as usize
                            );
                        }
                    }
                }
            }
        }
    }
    // T5 HEAPTYPE: even WITHOUT a donor, a heaptype block with NULL tp_bases
    // must get the object tuple (the PyBaseObject_Type cell's tp_bases is
    // also NULL on our cells — CPython's is NULL too for object itself, but
    // pybind's walk needs a tuple, so mint the (object,) 1-tuple directly).
    // SAFETY: mapped writable type object; tp_bases word at +0x150.
    let bases_now = unsafe { std::ptr::read_unaligned((t as usize + 0x150) as *const u64) };
    if bases_now == 0 {
        if let Some(tup) = crate::exports_typelayout::object_bases_tuple_pub() {
            // SAFETY: t is mapped writable; tup is the leaked process-lifetime (object,)
            // 1-tuple address — storing it in both base slots is a word store in bounds.
            unsafe {
                std::ptr::write_unaligned((t as usize + 0x150) as *mut u64, tup as u64);
                std::ptr::write_unaligned((t as usize + 0x158) as *mut u64, tup as u64);
            }
        }
    }
    // tp_flags DEFAULT when zero (pybind writes its own flags BEFORE Ready;
    // static foreign images may leave 0).
    // SAFETY: mapped type object; tp_flags word at +0xa8.
    let flags = unsafe { std::ptr::read_unaligned((t as usize + 0xa8) as *const u64) };
    if flags == 0 {
        // SAFETY: single-word store (see above).
        unsafe {
            std::ptr::write_unaligned(
                (t as usize + 0xa8) as *mut AtomicU64,
                AtomicU64::new(1 << 18), // Py_TPFLAGS_DEFAULT
            );
        }
    }
    let _ = alloc_new;
    0
}

/// PyObject_TypeCheck-ish helper the header shim uses for Py_TYPE.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_TypeName`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through type_name_of, never an unvalidated deref.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn apx_TypeName(o: PyObjPtr) -> *const c_char {
    let h = o as CeHandle;
    if h.is_null() {
        return b"?\0".as_ptr() as *const c_char;
    }
    // Names are static; a per-kind static table keeps the pointer valid.
    // SAFETY: h is non-null (checked above); type_name_of only reads the
    // handle payload and type_name_cstr returns a static literal pointer.
    unsafe { type_name_cstr(type_name_of(h)) }
}

// SAFETY: callers pass h as a live minted ce handle (Box::into_raw'd, never freed) or
// null (handled below); the payload RefCell borrow is short (worker-serialization
// protocol, the markers.rs claim).
unsafe fn type_name_of(h: CeHandle) -> String {
    if h.is_null() {
        return "<null>".to_string();
    }
    // MED-5: the block faces (funcrec / heaptype+FromSpec / layout str /
    // pyfunc / module) are NOT CeObjects — derefing `(*h).payload` would
    // read a foreign C field as an RwLock state (the garbage-payload SIGBUS
    // family). Only the str block was special-cased at the call sites
    // (PyLong_AsLong/AsDouble); this fatal path is reachable via
    // apx_TypeName too. Mirror the exact block-kind guard bump_refcnt uses
    // and answer a safe static name instead of borrowing the payload.
    if crate::exports_pyfunc::is_pystr_block(h) {
        return "str".to_string();
    }
    if crate::exports_pyfunc::is_pyfunc_block(h) {
        return "builtin_function_or_method".to_string();
    }
    if crate::exports_pyfunc::is_pymodule_block(h) {
        return "module".to_string();
    }
    if crate::exports_pyfunc::is_pytuple_block(h) {
        return "tuple".to_string();
    }
    if crate::state::is_heaptype_block(h) || crate::exports_pyfunc::is_funcrec_block(h) {
        return "type".to_string();
    }
    let o = &*h;
    match o.payload.borrow().as_ref() {
        Some(CePayload::Type { spec_index }) => crate::slots::record_clone(*spec_index)
            .map(|s| s.name)
            .unwrap_or_else(|| o.type_name().to_string()),
        Some(CePayload::Instance { class_spec, .. }) => crate::slots::record_clone(*class_spec)
            .map(|s| s.name)
            .unwrap_or_else(|| "object".to_string()),
        _ => o.type_name().to_string(),
    }
}

fn type_name_cstr(_n: String) -> *const c_char {
    // Static names only for the S0 error paths (int/str/tuple/...); heap
    // type names route through PyErr_Format messages instead.
    b"object\0".as_ptr() as *const c_char
}

// ---------------------------------------------------------------------------
// Error protocol
// ---------------------------------------------------------------------------

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_SetString`
/// must uphold the CPython contract this symbol implements.
/// exc: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// msg: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_SetString(exc: PyObjPtr, msg: *const c_char) {
    // S0: exc is accepted for API shape; the CLASS name is carried by the
    // msg convention on S0 (extension passes PyExc_ValueError etc. — the
    // header shim maps those to apx exception tokens carrying class names).
    let m = if msg.is_null() {
        "".to_string()
    } else {
        std::ffi::CStr::from_ptr(msg).to_string_lossy().into_owned()
    };
    // The exception token is a Str handle carrying the class name (header
    // shim: apx_PyExc_<Name>() returns those).
    // T5-CPPFN round-2: the token may be the layout-backed exception-class
    // block (NOT a CeObject) — route through the tp_name-reading face.
    // SAFETY: exc is null-checked; a non-null exc is a live minted handle
    // (Str token or exc-class block), so the deref inside is valid and the
    // payload borrow is short.
    let class = unsafe {
        if exc.is_null() {
            "Exception".to_string()
        } else if crate::state::is_funcrec_block(exc as CeHandle) {
            let tp = std::ptr::read_unaligned(((exc as CeHandle) as usize + 0x18) as *const usize);
            if tp >= 0x1000 {
                std::ffi::CStr::from_ptr(tp as *const std::ffi::c_char)
                    .to_string_lossy()
                    .into_owned()
            } else {
                "Exception".to_string()
            }
        } else if let Some(CePayload::Str(s)) = (&*(exc as CeHandle)).payload.borrow().as_ref() {
            s.clone()
        } else {
            "Exception".to_string()
        }
    };
    err_set(&class, m);
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_Clear`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_Clear() {
    // t5-scalar R40: clear BOTH machines. numpy's LONGDOUBLE_setitem
    // string face calls PyErr_Clear in its fallback swallow (bl PyErr_Clear
    // at setitem+0x13c, disassembly ground truth) before the float
    // fallback, and its caller re-raises only when PyErr_Occurred() says
    // so. errtb_clear resets the S0 machine AND the rich ERRTB — a plain
    // err_clear left a stale ERRTB row alive (the "expected bytes" from a
    // prior band read back as the current error).
    crate::exports_errtb::errtb_clear();
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_Occurred`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_Occurred() -> PyObjPtr {
    if crate::state::err_is_set() {
        // Truthy token (CPython returns the exception handle).
        py_true() as PyObjPtr
    } else {
        std::ptr::null_mut()
    }
}

/// PyObject* PyObject_Type(PyObject *o) — Py_TYPE(o) with a NEW reference
/// (CPython typeobject.c). t5-scalar R40: numpy's
/// install_logical_ufunc_promoter calls PyObject_Type(ufunc) — the name was
/// previously registered as a layout CELL (a DATA symbol), so the call
/// jumped into non-executable memory (KERN_PROTECTION_FAILURE, .ips
/// install_logical_ufunc_promoter+28 → PyObject_Type). The function face:
/// read the ob_type word and hand back a new-ref handle on the type block.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Type`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null answers NULL per CPython's contract (SystemError-set).
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Type(o: PyObjPtr) -> PyObjPtr {
    let h = o as CeHandle;
    if h.is_null() {
        err_set("SystemError", "PyObject_Type: NULL argument");
        return std::ptr::null_mut();
    }
    // SAFETY: h is a plausible handle (minted or registered foreign block);
    // +0x8 (ob_type) lies inside the mapped block head.
    let ob_type = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
    if ob_type <= 0x1000 {
        err_set("SystemError", "PyObject_Type: ob_type not live");
        return std::ptr::null_mut();
    }
    // NEW reference per CPython: bump the type block's refcount seam (the
    // ce_newref registry counts handles; the block itself is immortal for
    // numpy statics / our cells).
    let th = ob_type as crate::state::CeHandle;
    crate::state::ce_newref(th);
    th as PyObjPtr
}

/// apx exception tokens: the header shim's PyExc_<Name> macros call these;
/// each returns a Str handle carrying the class name (interned per call —
/// cheap and identity-stable for the S0 raise path).
macro_rules! apx_exc {
    ($fn_name:ident, $class:expr, $cached:ident) => {
        #[no_mangle]
        pub extern "C" fn $fn_name() -> PyObjPtr {
            // bughunt G9: STABLE singleton — CPython's PyExc_* are cached
            // class objects; identity across calls must hold.
            crate::state::$cached() as PyObjPtr
        }
    };
}

apx_exc!(apx_PyExc_ValueError, "ValueError", py_exc_value_error);
apx_exc!(apx_PyExc_TypeError, "TypeError", py_exc_type_error);
apx_exc!(apx_PyExc_RuntimeError, "RuntimeError", py_exc_runtime_error);
apx_exc!(apx_PyExc_IndexError, "IndexError", py_exc_index_error);
apx_exc!(apx_PyExc_KeyError, "KeyError", py_exc_key_error);
apx_exc!(
    apx_PyExc_AttributeError,
    "AttributeError",
    py_exc_attribute_error
);
apx_exc!(
    apx_PyExc_NotImplementedError,
    "NotImplementedError",
    py_exc_not_implemented_error
);
apx_exc!(
    apx_PyExc_OverflowError,
    "OverflowError",
    py_exc_overflow_error
);
apx_exc!(
    apx_PyExc_ZeroDivisionError,
    "ZeroDivisionError",
    py_exc_zero_division_error
);
apx_exc!(apx_PyExc_MemoryError, "MemoryError", py_exc_memory_error);
apx_exc!(apx_PyExc_SystemError, "SystemError", py_exc_system_error);
// T5-R8 down-payment restore (alias band consumers): the remaining tokens.
apx_exc!(apx_PyExc_BufferError, "BufferError", py_exc_buffer_error);
apx_exc!(
    apx_PyExc_FutureWarning,
    "FutureWarning",
    py_exc_future_warning
);
apx_exc!(
    apx_PyExc_ModuleNotFoundError,
    "ModuleNotFoundError",
    py_exc_module_not_found_error
);
apx_exc!(
    apx_PyExc_StopIteration,
    "StopIteration",
    py_exc_stop_iteration
);
apx_exc!(apx_PyExc_SyntaxError, "SyntaxError", py_exc_syntax_error);

/// PyObject_Call — leaf 10.04: the REAL call-back, dispatched through the
/// registered runtime pycall (runtime_ctx). NULL callable => TypeError;
/// NULL return from the runtime => error state (already set by the bridge).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Call`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Call(
    callable: PyObjPtr,
    args: PyObjPtr,
    kwds: PyObjPtr,
) -> PyObjPtr {
    let Some(f) = crate::runtime_ctx::pycall_fn() else {
        err_set(
            "SystemError",
            "PyObject_Call: no runtime attached (extension used outside ap-run)",
        );
        return std::ptr::null_mut();
    };
    if callable.is_null() {
        err_set("TypeError", "'NoneType' object is not callable");
        return std::ptr::null_mut();
    }
    // SAFETY: f is the pycall seam ap-run's ce_bridge installed (PycallFn
    // ABI, OnceLock first-wins) and callable/args/kwds are live handles or
    unsafe { f(callable, args, kwds) }
}

/// PyObject_CallNoArgs (PyO3 emission set).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_CallNoArgs`
/// must uphold the CPython contract this symbol implements.
/// callable: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyObject_CallNoArgs(callable: PyObjPtr) -> PyObjPtr {
    // SAFETY: forwarding to PyObject_Call with the same live callable (its
    unsafe { PyObject_Call(callable, py_none() as PyObjPtr, std::ptr::null_mut()) }
}

/// PyObject_CallOneArg (PyO3 emission set; arity-checked like CPython).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_CallOneArg`
/// must uphold the CPython contract this symbol implements.
/// callable, arg: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyObject_CallOneArg(callable: PyObjPtr, arg: PyObjPtr) -> PyObjPtr {
    let args = crate::state::new_handle(CeKind::Tuple, CePayload::Tuple(vec![arg as CeHandle]));
    ce_newref(args);
    // SAFETY: forwarding to PyObject_Call; the fresh 1-tuple handle was
    unsafe { PyObject_Call(callable, args as PyObjPtr, std::ptr::null_mut()) }
}

/// PyObject_Vectorcall (minimal S1: kwnames NULL => positional vector).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Vectorcall`
/// must uphold the CPython contract this symbol implements.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyObject_Vectorcall(
    callable: PyObjPtr,
    args: *const PyObjPtr,
    nargsf: usize,
    _kwnames: PyObjPtr,
) -> PyObjPtr {
    // CPython ABI: nargsf's top bit is PY_VECTORCALL_ARGUMENTS_OFFSET (a
    // promise that args[-1] is writable), never a count — mask it before it is
    // read anywhere, or a flag-bearing caller reads as a 2^63-element vector.
    // The caller already applied the offset to `args` (it may index from -1
    // for the backup slot); never re-offset it here.
    const VECTORCALL_ARGUMENTS_OFFSET: usize = 1 << (usize::BITS - 1);
    // The remaining bits are the positional count.
    let n = nargsf & !VECTORCALL_ARGUMENTS_OFFSET;
    // T5-CPPFN round-3: plausibility gate — pybind's dispatcher can pass a
    // massive nargsf when the vectorcall convention differs; a raw
    // from_raw_parts on it is UB. Clamp to a sane window as a backstop after
    // the flag mask (a real call never exceeds a few dozen args; CPython's own
    // taxi-cap is 2^28).
    let n = n.min(64);
    let items: Vec<CeHandle> = if args.is_null() || n == 0 {
        Vec::new()
    } else {
        // SAFETY: args non-null and n clamped to 64 — in-bounds per the
        // vectorcall ABI (the caller owns at least nargsf slots).
        std::slice::from_raw_parts(args, n)
            .iter()
            .map(|p| *p as CeHandle)
            .collect()
    };
    let args_t = crate::state::new_handle(CeKind::Tuple, CePayload::Tuple(items));
    ce_newref(args_t);
    // SAFETY: forwarding to PyObject_Call; the args tuple was minted from
    unsafe { PyObject_Call(callable, args_t as PyObjPtr, std::ptr::null_mut()) }
}

// Keep c_void referenced (the header shim uses it through this module).
#[allow(unused)]
fn _unused(_: *mut c_void) {}

/// from_value re-export used by the bridge (public for ap-run).
pub fn handle_from_value(v: &ap_obj::value::Value) -> CeHandle {
    from_value(v)
}

// ---------------------------------------------------------------------------
// Shim-backend registrations (called from apx_shim.c)
// ---------------------------------------------------------------------------

/// apx_PyModule_AddFunctions backend: register + install the ns marker.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_method_register`
/// must uphold the CPython/pybind11 contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn apx_method_register(
    m: PyObjPtr,
    name: *const c_char,
    flags: c_int,
    meth: crate::ffi_types::PyCFunctionRaw,
) -> c_int {
    if name.is_null() || m.is_null() {
        return -1;
    }
    let n = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let h = m as CeHandle;
    // T5 pyfunc round-2b: module tokens may ride the layout block face.
    // gh #572 root cause: `module_payload_any` returns (name, ns) for BOTH
    // faces — the raw `(*h).payload.borrow()` below that used to derive
    // mod_key REINTERPRETED layout-block bytes as a PayloadSlot RwLock when
    // the handle was a pymodule block (futex word = garbage block data →
    // try_read fails → read_contended sleeps forever; the intermittent
    // longgc/methodmem/gh206 linux-only hang, darwin zeroes usually passed).
    let Some((mn, ns)) = crate::exports_pyfunc::module_payload_any(h) else {
        return -1;
    };
    let _ = ns.set(
        ap_obj::value::Value::Str(ap_obj::value::PyString::new(n.clone())),
        crate::state::marker_for(&mn, &n),
    );
    // gh #572: mn IS the module name — no second borrow of the handle.
    let mod_key = mn;
    crate::api::method_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(crate::api::MethodRecord::own(
            mod_key,
            n,
            flags as i32,
            meth,
        ));
    0
}

/// apx_PyType_FromSpec backend: normalized registration.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_type_register`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// In-body prototype transmutes are the flags-selected casts CPython
/// itself applies (METH_/slot prototypes; see ffi_types.rs notes).
/// Error paths write the thread-local indicator; a table row with ml_meth
/// None ABORTS (the deliberate S0-registration-contract assertion).
#[no_mangle]
pub unsafe extern "C" fn apx_type_register(
    name: *const c_char,
    tp_new: *mut c_void,
    tp_init: *mut c_void,
    tp_dealloc: *mut c_void,
    methods: *mut c_void,
    getsets: *mut c_void,
    basicsize: c_long,
    tp_doc: *const c_char,
    tp_getattr: *mut c_void,
    bf_getbuffer: *mut c_void,
    bf_releasebuffer: *mut c_void,
) -> c_long {
    use crate::ffi_types::{GetterRaw, InitRaw, PyCFunctionRaw, SetterRaw};
    if name.is_null() {
        err_set("SystemError", "PyType_FromSpec: NULL name");
        return -1;
    }
    let n = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    // Walk the raw C tables (the shim passed the ORIGINAL pointers).
    let mut meths: Vec<(String, i32, PyCFunctionRaw)> = Vec::new();
    if !methods.is_null() {
        let mut md = methods as *const ApxCMethodDef;
        while !(*md).ml_name.is_null() {
            let mn = std::ffi::CStr::from_ptr((*md).ml_name)
                .to_string_lossy()
                .into_owned();
            meths.push((
                mn,
                (*md).ml_flags,
                (*md).ml_meth.expect("ml_meth required on S0"),
            ));
            md = md.add(1);
        }
    }
    let mut gs: Vec<(
        String,
        Option<crate::ffi_types::GetterRaw>,
        Option<crate::ffi_types::SetterRaw>,
    )> = Vec::new();
    if !getsets.is_null() {
        let mut gd = getsets as *const ApxCGetSetDef;
        while !(*gd).name.is_null() {
            let gn = std::ffi::CStr::from_ptr((*gd).name)
                .to_string_lossy()
                .into_owned();
            gs.push((gn, (*gd).get, (*gd).set));
            gd = gd.add(1);
        }
    }
    let newf: Option<PyCFunctionRaw> = if tp_new.is_null() {
        None
    } else {
        // SAFETY: tp_new came from the extension's PyType_Slot table; on S0
        // the tp_new signature is already PyCFunction-shaped (see
        // type_from_spec_normalized), so the pun preserves the honored ABI.
        Some(unsafe { std::mem::transmute(tp_new) })
    };
    let initf: Option<InitRaw> = if tp_init.is_null() {
        None
    } else {
        // SAFETY: tp_init came from the extension's PyType_Slot table; the
        // InitRaw (self, args, kwds) signature collapses to PyCFunctionRaw on
        // S0, so the pun preserves the ABI the caller already honors.
        Some(unsafe { std::mem::transmute(tp_init) })
    };
    let delf: Option<PyCFunctionRaw> = if tp_dealloc.is_null() {
        None
    } else {
        // SAFETY: tp_dealloc came from the extension's PyType_Slot table; the
        // pointer is a valid fn compiled against our headers and the
        // PyCFunctionRaw shape preserves the honored (self, args) ABI.
        Some(unsafe { std::mem::transmute(tp_dealloc) })
    };
    // GH #93: the tp_doc C string (Py_tp_doc) — leak it to 'static (the C
    // side's own statics/leaks make this the honest lifetime; a NUL-walk
    // copy would be equally immortal). A garbage pointer (below the
    // mapping gate) degrades to None — never a fault.
    let doc: Option<&'static str> = if tp_doc.is_null() {
        None
    } else {
        // SAFETY: tp_doc is the extension's Py_tp_doc payload — a
        // NUL-terminated C string per the PyType_Slot ABI; the bounded
        // walk stops at 4096 (docs are short).
        let bytes = unsafe {
            let mut out = Vec::new();
            let mut p = tp_doc as *const u8;
            for _ in 0..4096 {
                let b = *p;
                if b == 0 {
                    break;
                }
                out.push(b);
                p = p.add(1);
            }
            out
        };
        match String::from_utf8(bytes) {
            Ok(s) => {
                // Leak to 'static (the extension's own statics/leaks make
                // this the honest lifetime for a class docstring).
                let leaked: &'static mut str = Box::leak(s.into_boxed_str());
                Some(leaked)
            }
            Err(_) => None,
        }
    };
    // GH #93: the tp_getattr slot — seeded into the heaptype BLOCK face.
    let getattr_fn: Option<PyCFunctionRaw> = if tp_getattr.is_null() {
        None
    } else {
        // SAFETY: tp_getattr came from the extension's PyType_Slot table
        // (getattr(self, name) collapses to the (self, args) S0 shape);
        // the pointer pun preserves the honored ABI.
        Some(unsafe { std::mem::transmute(tp_getattr) })
    };
    match crate::api::type_from_spec_normalized(
        &n,
        newf,
        initf,
        delf,
        meths,
        gs,
        Vec::new(),
        basicsize.max(0) as usize,
        doc,
    ) {
        Ok(idx) => {
            // --- leaf slice-A (gh #439 residual) --- the bf slot pair:
            // recorded in the SpecRecord (the GetBuffer/Release route
            // reads it) AND seeded into the minted block's tp_as_buffer
            // suite at the probed 3.14 arm64 offsets (tp_as_buffer@0xa0 —
            // PyBufferProcs{bf_getbuffer@0,bf_releasebuffer@8}). A foreign
            // C walk of the PyTypeObject sees the extension's own
            // exporters.
            {
                use crate::exports_buffer::{GetBufferProc, ReleaseBufferProc};
                let get: Option<GetBufferProc> = if bf_getbuffer.is_null() {
                    None
                } else {
                    // SAFETY: the pointer came from the extension's
                    // PyType_Slot table compiled against the CPython
                    // getbufferproc ABI (self, view, flags) -> int; the
                    // pun preserves the honored ABI.
                    Some(unsafe { std::mem::transmute(bf_getbuffer) })
                };
                let rel: Option<ReleaseBufferProc> = if bf_releasebuffer.is_null() {
                    None
                } else {
                    // SAFETY: same table; releasebufferproc is
                    // (self, view) -> void.
                    Some(unsafe { std::mem::transmute(bf_releasebuffer) })
                };
                crate::slots::set_bf_slots(idx as usize, get, rel);
            }
            // GH #93 (build-ext FromSpec heaptype block): the two-argument
            // dialect face used to return the raw spec-table index with NO
            // block registered — every build-ext extension's
            // heaptype_block_for_spec(idx) answered None and the class
            // round-trip fell to the token mint. Register the REAL
            // heaptype block EAGERLY here (the same mint the flat
            // CPython-ABI face in exports_alias.rs performs), so identity
            // is the block address from the very first crossing. The
            // tp_getattr slot (when the spec carries one) rides the mint's
            // tp_getattro/@0x90 word.
            let bs = crate::slots::record_clone(idx as usize)
                .map(|s| s.basicsize)
                .unwrap_or(0);
            let block = crate::exports_pyfunc::mint_fromspec_heaptype_block(idx as usize, &n, bs);
            if let Some(ga) = getattr_fn {
                crate::exports_pyfunc::seed_fromspec_getattro(block, ga);
            }
            // --- leaf slice-A --- seed tp_as_buffer@0xa0 on the SAME mint
            // (the set_bf_slots above registered the pair in the spec
            // table; read it back — a no-op when the spec carried none).
            {
                let (bg, br) = crate::slots::bf_slots_for_spec(idx as usize);
                crate::exports_pyfunc::seed_fromspec_buffer(block, bg, br);
            }
            idx as c_long
        }
        Err(msg) => {
            err_set("SystemError", msg);
            -1
        }
    }
}

/// The raw C table layouts (mirror apx_python.h; kept local so this module
/// does not include C headers).
#[repr(C)]
struct ApxCMethodDef {
    ml_name: *const c_char,
    ml_meth: Option<crate::ffi_types::PyCFunctionRaw>,
    ml_flags: c_int,
    ml_doc: *const c_char,
}

#[repr(C)]
struct ApxCGetSetDef {
    name: *const c_char,
    get: Option<crate::ffi_types::GetterRaw>,
    set: Option<crate::ffi_types::SetterRaw>,
    doc: *mut c_void,
    closure: *mut c_void,
}

/// Spec-index escape for tests/bridge: the CLASS Value of a FromSpec type.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_spec_class_value`
/// must uphold the CPython/pybind11 contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn apx_spec_class_value(spec_index: c_long) -> PyObjPtr {
    match crate::slots::class_value_for_spec(spec_index as usize) {
        Some(v) => from_value(&v) as PyObjPtr,
        None => std::ptr::null_mut(),
    }
}

/// GH #93 identity escape: the minted heaptype BLOCK address for a
/// registered spec (0 = no block — the pre-#93 token-only shape). Lets a
/// build-ext extension verify the face compiled-side (the cc probe).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary; the fn itself performs no derefs
/// (an address read out of the spec-keyed map).
#[no_mangle]
pub unsafe extern "C" fn apx_spec_heaptype_block(spec_index: c_long) -> c_long {
    if spec_index < 0 {
        return 0;
    }
    crate::exports_pyfunc::heaptype_block_for_spec(spec_index as usize)
        .map(|h| h as c_long)
        .unwrap_or(0)
}

/// The shim's module-init runner re-export (C lives in apx_shim.c).
#[no_mangle]
pub extern "C" fn apx_init_count() -> c_int {
    // apx_run_module_init is defined in C; this count fn exists so the
    // runtime can enumerate before probing. Backed by the C static table
    // through a tiny C helper below.
    extern "C" {
        fn apx_c_init_count() -> c_int;
    }
    // SAFETY: apx_c_init_count is defined in apx_shim.c (linked into this
    // binary by the build); calling the linked C-ABI fn with its exact
    unsafe { apx_c_init_count() }
}

// ---------------------------------------------------------------------------
// Leaf 10.04: instance payload + call-back seams (consumed by ap-run's
// ce_bridge and by the header shim's macros).
// ---------------------------------------------------------------------------

/// The C payload block for a ce instance handle (NULL when the spec has no
/// payload / the handle is not a ce instance). Header shim:
/// apx_InstancePayload(self) macro route — the pydantic-core `&self` shape.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_InstancePayload`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through payload_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn apx_InstancePayload(o: PyObjPtr) -> *mut c_void {
    let h = o as CeHandle;
    if h.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::CeInstance { payload_key, .. }) => {
                crate::payloads::payload_of(*payload_key)
            }
            _ => std::ptr::null_mut(),
        }
    }
}

/// Register the runtime call-back (called ONCE by ap-run's ce_bridge at
/// first ce dispatch). Returns 0 on success, -1 when already installed
/// with a different pointer.
#[no_mangle]
pub extern "C" fn apx_install_pycall(f: crate::runtime_ctx::PycallFn) -> c_int {
    if crate::runtime_ctx::install_pycall(f) {
        0
    } else {
        -1
    }
}

/// Attach the runtime-side instance Value for a payload key (called by
/// ap-run's ce_bridge at tp_new alloc).
#[no_mangle]
pub extern "C" fn apx_set_instance_value(key: usize, v: *const ap_obj::value::Value) -> c_int {
    if v.is_null() {
        return -1;
    }
    let v = clone_value_ptr(v);
    crate::value_map::set_runtime_value(key, v);
    0
}

/// The deref lives in a private helper: `clippy::not_unsafe_ptr_arg_deref`
/// (deny-by-default) rejects raw-pointer derefs in public fn bodies (issue #27),
/// and the C ABI entry point above must keep its safe signature.
fn clone_value_ptr(v: *const ap_obj::value::Value) -> ap_obj::value::Value {
    // SAFETY: v was null-checked by the caller and points at a runtime Value
    // the bridge owns for the call's duration, so the deref-and-clone is valid.
    unsafe { &*v }.clone()
}

/// Resolve the runtime Value behind a ce instance handle (called by the
/// bridge when converting CeInstance handles back into runtime values —
/// the pointer form of value_conv's CeInstance arm).
/// Returns 0 on success (*out filled), -1 when the handle has no attached
/// runtime value.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_instance_value`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn apx_instance_value(o: PyObjPtr, out: *mut ap_obj::value::Value) -> c_int {
    let h = o as CeHandle;
    if h.is_null() || out.is_null() {
        return -1;
    }
    // SAFETY: h and out were null-checked above; h is a live minted handle,
    // so the payload deref is valid and the borrow is short (this arm only
    // reads the payload_key integer — no ownership crosses the borrow).
    let key = unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::CeInstance { payload_key, .. }) => *payload_key,
            _ => return -1,
        }
    };
    // G3 (2026-11-28): READ the entry, never remove it — the payload key is
    // the instance's identity for the handle's whole lifetime. `take_runtime_value`
    // here would make the SECOND resolve of the same handle answer -1 (the same
    // take-once bug value_conv's CeInstance arm had). Unreferenced export today;
    // any future wiring (the pointer form of value_conv's CeInstance arm) needs
    // exactly this read semantics.
    match crate::value_map::get_runtime_value(key) {
        Some(v) => {
            // SAFETY: out was null-checked above and points at the caller's Value
            // slot, valid and aligned for the write (apx header contract).
            unsafe { *out = v };
            0
        }
        None => -1,
    }
}
