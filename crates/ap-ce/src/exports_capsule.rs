//! Plan 10 S2 second slice — the capsule tier (exports band).
//!
//! The S2-capsule C-API surface torch/comfyui demand (NEXT-T5 wall 3,
//! tests/t5-probe/torch_symbol_delta.json bucket S2-capsule, 8 members):
//! PyCapsule_New / PyCapsule_GetPointer / PyCapsule_IsValid /
//! PyCapsule_GetDestructor / PyCapsule_SetDestructor /
//! PyCapsule_GetContext / PyCapsule_SetContext / PyCapsule_GetName +
//! PyCapsule_SetName (the 9th in-family setter, abi3) + the PyCapsule_Type
//! token (S1-token bucket).
//!
//! Style contract (mirrors exports_buffer.rs): CPython-spelled UNPREFIXED
//! `#[no_mangle]` symbols, thin wrappers over handles, err_set with the
//! CPython 3.14 dialect (probed first-hand with ctypes.pythonapi on
//! 3.14.7 — every message in this file is byte-pinned from that probe).
//!
//! Object model: the capsule is a runtime-side Opaque "PyCapsule" object
//! (ap-run/src/capsules.rs) carrying (<ptr>, <name>, <context>, <dtor>,
//! <consumed>) attrs; the ce face mints it through the CapsuleFn seam
//! (runtime_ctx) and reads the fields back for the getters/setters. C
//! consumers hold CeHandles whose Opaque payload IS that object, so the
//! Python-visible identity/repr/truthiness/gate surfaces and the C-API
//! surface share one object.

use std::ffi::{c_char, c_int, c_void};

use crate::capsule_ctx;
use crate::ffi_types::PyObjPtr;
use crate::state::{err_set, from_value, CeHandle, CePayload};
use ap_obj::value::Value;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The C-visible type name of a handle (for the error dialects).
fn type_name_ce(h: CeHandle) -> String {
    match crate::value_conv::to_value(h) {
        Some(v) => v.type_name().to_string(),
        None => "object".to_string(),
    }
}

/// The capsule field of a handle: Some((value, consumed)) when the handle
/// is a live capsule Opaque; None otherwise. `consumed` pins the
/// PyCapsule_GetPointer-fired state (CPython: the pointer field is NULled
/// after a successful GetPointer).
fn capsule_state(h: CeHandle) -> Option<(Value, bool)> {
    if h.is_null() {
        return None;
    }
    let v = crate::value_conv::to_value(h)?;
    let is_capsule = matches!(
        &v,
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "PyCapsule"
    );
    if !is_capsule {
        return None;
    }
    // SAFETY: live minted ce handle (Box::into_raw'd, never freed); the
    // payload borrow is short (worker-serialization protocol).
    let consumed = unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Opaque(o)) => o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
                    "<consumed>",
                )))
                .map(|x| matches!(x, ap_obj::value::Value::Bool(true)))
                .unwrap_or(false),
            _ => false,
        }
    };
    Some((v, consumed))
}

/// The invalid-capsule error dialect (probed: every getter/setter raises
/// ValueError with the fn-name-shaped text — NOT TypeError). The caller
/// returns NULL after this (err_set only records the thread error state;
/// the NULL return is what ap-run's bridge converts to Flow::Raise).
fn err_invalid(op: &str) {
    err_set(
        "ValueError",
        format!("PyCapsule_{op} called with invalid PyCapsule object"),
    );
}

// ---------------------------------------------------------------------------
// The 8 members (+ SetName — in-family, abi3)
// ---------------------------------------------------------------------------

/// PyCapsule_New(pointer, name, destructor) -> capsule | NULL + ValueError
/// "PyCapsule_New called with null pointer" (probed: ValueError, not
/// SystemError, on 3.14). name may be NULL (PyCapsule_GetName returns
/// NULL; IsValid matches name==NULL only). destructor may be NULL.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_New`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_New(
    pointer: *mut c_void,
    name: *const c_char,
    destructor: *mut c_void,
) -> PyObjPtr {
    if pointer.is_null() {
        err_set("ValueError", "PyCapsule_New called with null pointer");
        return std::ptr::null_mut();
    }
    let name_s = if name.is_null() {
        None
    } else {
        // SAFETY: caller contract — name is a NUL-terminated C string that
        // stays valid for the call (CPython copies it; we do the same via
        // the runtime Opaque attr).
        Some(
            std::ffi::CStr::from_ptr(name)
                .to_string_lossy()
                .into_owned(),
        )
    };
    let dtor = destructor as usize;
    let v = capsule_ctx::make_capsule(pointer as usize, name_s, dtor);
    from_value(&v) as PyObjPtr
}

/// PyCapsule_IsValid(capsule, name) — 1 when capsule is a live PyCapsule
/// whose name matches (name==NULL matches NULL-name capsules; probed: an
/// empty b"" name matches only an empty-STRING name, and NULL matches only
/// NULL). Never raises for non-capsules (returns 0).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_IsValid`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through capsule_name_of, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_IsValid(o: PyObjPtr, name: *const c_char) -> c_int {
    let Some(h) = (o as CeHandle).non_null() else {
        return 0;
    };
    let Some((v, _)) = capsule_state(h) else {
        return 0;
    };
    let want = if name.is_null() {
        None
    } else {
        // SAFETY: caller contract — NUL-terminated string for the call.
        Some(
            std::ffi::CStr::from_ptr(name)
                .to_string_lossy()
                .into_owned(),
        )
    };
    let has = capsule_ctx::capsule_name_of(&v);
    if has == want {
        1
    } else {
        0
    }
}

/// PyCapsule_GetPointer(capsule, name) — the pointer; on a name mismatch
/// ValueError "PyCapsule_GetPointer called with incorrect name"; a
/// successful GetPointer CONSUMES the capsule (CPython: the pointer field
/// is NULled — a second GetPointer on the same name fails with the
/// incorrect-name dialect through the IsValid=0 path).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetPointer`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetPointer(o: PyObjPtr, name: *const c_char) -> *mut c_void {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetPointer");
        return std::ptr::null_mut();
    };
    let want = if name.is_null() {
        None
    } else {
        // SAFETY: caller contract — NUL-terminated string for the call.
        Some(
            std::ffi::CStr::from_ptr(name)
                .to_string_lossy()
                .into_owned(),
        )
    };
    match capsule_ctx::capsule_take_pointer(&v, want) {
        Some(p) => p as *mut c_void,
        None => {
            err_set(
                "ValueError",
                "PyCapsule_GetPointer called with incorrect name",
            );
            std::ptr::null_mut()
        }
    }
}

/// PyCapsule_GetName(capsule) — the name pointer (NULL for NULL-name
/// capsules; the C string is process-lifetime per the ce ownership model —
/// the runtime stores an owned copy and exposes it via the seam-owned
/// leak table, mirroring the S1 buffer buf-pointer discipline).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetName`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetName(o: PyObjPtr) -> *const c_char {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetName");
        return std::ptr::null();
    };
    let p = capsule_ctx::capsule_name_ptr(&v);
    p as *const c_char
}

/// PyCapsule_GetContext(capsule).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetContext`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through capsule_context_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetContext(o: PyObjPtr) -> *mut c_void {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetContext");
        return std::ptr::null_mut();
    };
    capsule_ctx::capsule_context_of(&v) as *mut c_void
}

/// PyCapsule_SetContext(capsule, context) — 0.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_SetContext`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// context: opaque CPython void* payloads per the paired API contract.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_SetContext(o: PyObjPtr, context: *mut c_void) -> c_int {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("SetContext");
        return -1;
    };
    capsule_ctx::capsule_set_context(&v, context as usize);
    0
}

/// PyCapsule_GetDestructor(capsule) — the raw fn pointer (0 when none;
/// probed: CPython returns the stored pointer, NULL when unset — ctypes
/// saw 0x0 for the no-dtor capsule).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetDestructor`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through capsule_destructor_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetDestructor(o: PyObjPtr) -> *mut c_void {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetDestructor");
        return std::ptr::null_mut();
    };
    capsule_ctx::capsule_destructor_of(&v) as *mut c_void
}

/// PyCapsule_SetDestructor(capsule, destructor) — 0.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_SetDestructor`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// destructor: opaque CPython void* payloads per the paired API contract.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_SetDestructor(o: PyObjPtr, destructor: *mut c_void) -> c_int {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("SetDestructor");
        return -1;
    };
    capsule_ctx::capsule_set_destructor(&v, destructor as usize);
    0
}

/// PyCapsule_SetName(capsule, name) — 0. Probed: SetName over a NULL-name
/// capsule is LEGAL (CPython allows it; the capsule becomes named).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_SetName`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_SetName(o: PyObjPtr, name: *const c_char) -> c_int {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("SetName");
        return -1;
    };
    if name.is_null() {
        // CPython raises ValueError on SetName(NULL) over a NULL-name
        // capsule ("PyCapsule_SetName called with NULL name"); passing
        // NULL over a NAMED capsule clears... actually CPython REJECTS
        // NULL names on SetName outright (PyErr raised, -1 returned).
        err_set("ValueError", "PyCapsule_SetName called with NULL name");
        return -1;
    }
    // SAFETY: caller contract — NUL-terminated string for the call.
    let s = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    capsule_ctx::capsule_set_name(&v, s);
    0
}

/// PyCapsule_CheckExact — 1 for live capsule objects (the CPython-spelled
/// symbol; the header macro passes through to it directly).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_CheckExact`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_CheckExact(o: PyObjPtr) -> c_int {
    matches!(capsule_state(o as CeHandle), Some(_)) as c_int
}

trait NonNullExt {
    fn non_null(self) -> Option<Self>
    where
        Self: Sized;
}

impl NonNullExt for CeHandle {
    fn non_null(self) -> Option<Self> {
        if self.is_null() {
            None
        } else {
            Some(self)
        }
    }
}
