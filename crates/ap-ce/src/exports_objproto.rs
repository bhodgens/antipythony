//! Leaf 1005b (S1 band 2): the object-protocol C-API surface.
//!
//! Exports (CPython-spelled, unprefixed `#[no_mangle] extern "C"`, per the
//! 10.04 unprefixed-export gotcha — extensions reference the CPython symbol
//! names and dlopen resolves them against the running binary):
//!
//! - Attr: PyObject_Get/Set/DelAttr + Get/Set/DelAttrString + the 3.13+
//!   Optional variants (out-param + 1/0/-1 int contract).
//! - Length: PyObject_Length + PyObject_LengthHint (CPython's
//!   Objects/abstract.c protocol: __length_hint__ first — negative =>
//!   ValueError "__length_hint__() should return >= 0", non-int =>
//!   TypeError "__length_hint__ must be an integer, not '<T>'"; hint
//!   errors other than miss/NotImplemented PROPAGATE — probed live
//!   3.14.7), then len(o), then the default.
//! - Compare: PyObject_RichCompare/RichCompareBool (full user-slot
//!   reflectance + proper-subclass priority + exact op-spelled TypeError
//!   dialect) + PyObject_IsTrue/Not (user __bool__/__len__ honored).
//!   RichCompareBool carries CPython's identity shortcut (o1 is o2 =>
//!   Py_EQ answers 1 / Py_NE answers 0 WITHOUT dispatching).
//! - Iter: PyObject_GetIter/IterNext bridging the EXISTING iterator
//!   registry (runtime side routes through builtin_iter/pull_iter_pub —
//!   the OOM-campaign lifecycle; NO second registry here). IterNext
//!   returns NULL with the error state CLEAR at exhaustion (CPython
//!   clears the StopIteration before returning; PyO3 loops key on
//!   PyErr_Occurred() == NULL).
//! - Hash/Dir: PyObject_Hash (ap-obj py_hash — CPython-exact values incl.
//!   the -1 => -2 sentinel) + PyObject_Dir (the sorted builtin surface).
//!
//! Dispatch model: ap-ce cannot depend on ap-run (workspace layering:
//! ap-run depends on ap-ce), so — exactly like 10.04's PycallFn — the
//! runtime protocol implementations arrive as a REGISTERED VTABLE
//! (`install_objproto_vtable`, called by ap-run's ce_bridge at first ce
//! import through the shared `ensure_pycall_installed` seam). Every
//! exported fn checks the vtable; a missing runtime surfaces as
//! SystemError ("extension used outside ap-run"), never a panic.
//!
//! Error protocol: runtime Flow errors come back as (class, msg) strings
//! inside OpRes and are surfaced through `err_set` — the same thread-local
//! state PyErr_Occurred reads, byte-identical round-trip with 10.04.

use std::ffi::{c_char, c_int, c_void};
use std::sync::OnceLock;

use ap_obj::value::Value;

use crate::capsule_ctx;
use crate::ffi_types::PyObjPtr;

// t5-scalar R41: the fault-free foreign-block discriminator (the shim's
// vm_read_overwrite probe; the same extern the containers/exports faces use).
unsafe extern "C" {
    fn apx_foreign_cpython_object(obj: PyObjPtr) -> i32;
}

use crate::state::{
    ce_newref, err_clear, err_is_set, err_set, from_value, new_handle, py_none, CeHandle, CeKind,
    CePayload,
};

// ---------------------------------------------------------------------------
// The registered runtime vtable (installed by ap-run's ce_bridge)
// ---------------------------------------------------------------------------

/// One protocol-call result. `ok` = the call completed (success OR a clean
/// miss/exhaustion — check the flags); `ok == false` => err_class/err_msg
/// carry the raised exception.
pub struct OpRes {
    pub ok: bool,
    /// Attr miss (GetOptionalAttr contract: no error set).
    pub missing: bool,
    /// The AttributeError message the runtime's own protocol raised on a
    /// miss (byte-exact dialect — GetAttr re-raises it verbatim).
    pub miss_text: String,
    /// Iterator exhaustion (no error set).
    pub exhausted: bool,
    /// The result Value (len => Int, truth/rich => Bool, hash => Int,
    /// iter => iterator Obj, dir => List, next => the item).
    pub val: Option<Value>,
    pub err_class: String,
    pub err_msg: String,
}

impl OpRes {
    pub fn val(v: Value) -> Self {
        OpRes {
            ok: true,
            missing: false,
            miss_text: String::new(),
            exhausted: false,
            val: Some(v),
            err_class: String::new(),
            err_msg: String::new(),
        }
    }

    pub fn missing_with_text(text: impl Into<String>) -> Self {
        OpRes {
            ok: true,
            missing: true,
            miss_text: text.into(),
            exhausted: false,
            val: None,
            err_class: String::new(),
            err_msg: String::new(),
        }
    }

    pub fn exhausted() -> Self {
        OpRes {
            ok: true,
            missing: false,
            miss_text: String::new(),
            exhausted: true,
            val: None,
            err_class: String::new(),
            err_msg: String::new(),
        }
    }

    pub fn unit() -> Self {
        OpRes::val(Value::None)
    }

    pub fn err(class: impl Into<String>, msg: impl Into<String>) -> Self {
        OpRes {
            ok: false,
            missing: false,
            miss_text: String::new(),
            exhausted: false,
            val: None,
            err_class: class.into(),
            err_msg: msg.into(),
        }
    }
}

/// The runtime's object-protocol implementations (function pointers —
/// the layering contract; ap-run installs once at first ce import).
pub struct ObjProtoVTable {
    pub attr_get: fn(obj: &Value, name: &str) -> OpRes,
    pub attr_set: fn(obj: &Value, name: &str, v: Value) -> OpRes,
    pub attr_del: fn(obj: &Value, name: &str) -> OpRes,
    pub len_of: fn(obj: &Value) -> OpRes,
    pub length_hint: fn(obj: &Value, default: i64) -> OpRes,
    pub truth_of: fn(obj: &Value) -> OpRes,
    pub rich_compare: fn(a: &Value, b: &Value, op: u8, bool_form: bool) -> OpRes,
    pub get_iter: fn(obj: &Value) -> OpRes,
    pub iter_next: fn(obj: &Value) -> OpRes,
    pub hash_of: fn(obj: &Value) -> OpRes,
    pub dir_of: fn(obj: Option<&Value>) -> OpRes,
    pub display_name: fn(v: &Value) -> String,
}

static VTABLE: OnceLock<ObjProtoVTable> = OnceLock::new();

/// Install the runtime vtable (idempotent; first installer wins — one
/// runtime per process). Called by ap-run's ce_bridge.
pub fn install_objproto_vtable(t: ObjProtoVTable) -> bool {
    VTABLE.set(t).is_ok()
}

/// The installed vtable, or None when no runtime is attached (the caller
/// raises SystemError — never panic across the C boundary).
fn vt() -> Option<&'static ObjProtoVTable> {
    VTABLE.get()
}

/// Clone-out accessor for sibling bands (fn pointers are Copy — cheap).
/// Sibling modules route their protocol-dependent members through the
/// SAME table (one runtime, one vtable).
pub fn installed_vtable() -> Option<&'static ObjProtoVTable> {
    vt()
}

fn err_no_runtime(api: &str) {
    err_set(
        "SystemError",
        format!("{api}: no runtime attached (extension used outside ap-run)"),
    );
}

// ---------------------------------------------------------------------------
// Handle <-> Value plumbing (module-private)
// ---------------------------------------------------------------------------

/// C handle -> runtime Value. None for NULL.
fn value_of(o: PyObjPtr) -> Option<Value> {
    if o.is_null() {
        return None;
    }
    crate::value_conv::to_value(o as CeHandle)
}

/// Mint a NEW-reference handle for a runtime Value.
fn new_ref(v: &Value) -> PyObjPtr {
    let h = from_value(v);
    ce_newref(h);
    h as PyObjPtr
}

fn sys_err_null(api: &str) -> PyObjPtr {
    err_set("SystemError", format!("{api}: NULL object"));
    std::ptr::null_mut()
}

// ---------------------------------------------------------------------------
// Attribute protocol
// ---------------------------------------------------------------------------

/// The shared getattr core. CPython checks the name type BEFORE dispatching
/// (probed 3.14.7: getattr(obj, 42) => TypeError "attribute name must be
/// string, not 'int'" even when the object would answer). `quiet` selects
/// the GetOptionalAttr contract (NULL + NO error on miss).
fn get_attr_impl(o: PyObjPtr, name: PyObjPtr, quiet: bool) -> PyObjPtr {
    if o.is_null() {
        return sys_err_null("PyObject_GetAttr");
    }
    let name_v = value_of(name);
    let Some(Value::Str(s)) = &name_v else {
        let tn = name_v
            .as_ref()
            .map(|v| match vt() {
                Some(t) => (t.display_name)(v),
                None => v.type_name().to_string(),
            })
            .unwrap_or_else(|| "NULL".to_string());
        err_set(
            "TypeError",
            format!("attribute name must be string, not '{tn}'"),
        );
        return std::ptr::null_mut();
    };
    let Some(v) = value_of(o) else {
        return sys_err_null("PyObject_GetAttr");
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_GetAttr");
        return std::ptr::null_mut();
    };
    let attr = s.as_str().to_string();
    // gh #600 R57 — THE _ARRAY_API CAPSULE EXPORT FACE (the real .so route).
    // _multiarray_umath's exec builds the PyArray_API table INSIDE ITS IMAGE
    // (a static array filled by __fill_dtype_api), mints the capsule with
    // PyCapsule_New(table_ptr, NULL, NULL) — name = NULL (probed disasm:
    // NpyCapsule_FromVoidPtr passes x1=0) — and PyDict_SetItemString's it
    // into the module dict as "_ARRAY_API"/"_UFUNC_API". Consumers
    // (PyCapsule_GetPointer(c, NULL) — the disasm shows x1=0 at both call
    // sites) compare ob_type against _PyCapsule_Type inline, so the Value
    // mint never satisfies them. The REAL answer: the capsule block whose
    // pointer is the image's API table. Synthesize it from the registry row
    // (the to_value clone still carries the <ptr> attr — the capsule
    // metadata) as a FRESH CPython-layout block with the SAME pointer and a
    // NULL name.
    if attr == "_ARRAY_API" || attr == "_UFUNC_API" {
        if let Value::Obj(mo) = &v {
            if mo.kind == ap_obj::ObjKind::Module
                && (mo.name.contains("multiarray_umath") || mo.name == "_multiarray_umath")
            {
                let candidates: [String; 2] =
                    [mo.name.clone(), "numpy._core._multiarray_umath".to_string()];
                for cand in &candidates {
                    if let Some((_, ns)) = crate::exports_pyfunc::module_payload_any_by_name(cand) {
                        if let Some(cv) = ns.get(&ap_obj::value::Value::Str(
                            ap_obj::value::PyString::new(attr.clone()),
                        )) {
                            // The registry clone carries <ptr>/<name> capsule
                            // attrs (capsules.rs make_capsule_obj seeds them).
                            if let Some(ptr_val) = (|| {
                                let o = match &cv {
                                    Value::Obj(o) => o,
                                    _ => return None,
                                };
                                let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                                a.get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
                                    "<ptr>",
                                )))
                            })() {
                                let ptr =
                                    ptr_val.as_int().and_then(|i| i.to_i64()).unwrap_or(0) as usize;
                                if ptr > 0x10000 {
                                    let block = crate::exports_capsule::mint_pycapsule_block_pub(
                                        ptr, None, 0,
                                    );
                                    if !block.is_null() {
                                        ce_newref(block);
                                        if std::env::var_os("APX_CE_TRACE").is_some() {
                                            eprintln!(
                                                "[r57] {} answered from registry ptr={ptr:#x} via {cand}",
                                                attr
                                            );
                                        }
                                        return block as PyObjPtr;
                                    }
                                }
                            }
                            if std::env::var_os("APX_CE_TRACE").is_some() {
                                eprintln!(
                                    "[r57] {attr} registry row present but unusable via {cand}"
                                );
                            }
                        }
                        break;
                    }
                }
                if std::env::var_os("APX_CE_TRACE").is_some() {
                    eprintln!("[r57] {attr} registry walk MISSED for {}", mo.name);
                }
            }
        }
    }
    // t5-scalar R41 — THE MODULE-ATTR IDENTITY FACE (the 'not_equal'
    // wall): a foreign block PARKED on this (module, name) answers the
    // ORIGINAL address, never a fresh mint (numpy's add_loops fetches
    // 'not_equal' and compares [result+8] DIRECT to its &_PyUFunc_Type
    // static — a re-minted CeObject fails the compare; see
    // exports_containers::foreign_module_attr_values for the full
    // producer trace). parked_at == o skips (the store path itself).
    if let Some(orig) = crate::exports_containers::foreign_module_attr_lookup(o as usize, &attr)
        .or_else(|| {
            crate::exports_containers::foreign_module_alias_of(o as usize)
                .and_then(|m| crate::exports_containers::foreign_module_attr_lookup(m, &attr))
        })
    {
        if orig != o as usize && orig > 0x10000 {
            let h = orig as CeHandle;
            ce_newref(h);
            return h as PyObjPtr;
        }
    }
    // gh #600 R81 — THE DTYPE-CLASS `.dtype` ATTR FACE (the _sanity_check
    // empty() converter crossing). CPython: np.float32.dtype == dtype
    // ('float32') — the scalar CLASS answers its descr through the dtypemeta
    // wrap's tp getset. Our class token (UserClass "numpy.float32") has no
    // attr row, the fetch missed, and numpy's converter declined with
    // "Cannot interpret '<foreign>' as a data type" (the R81 fix2 run).
    // Face: a UserClass whose name resolves through the dtypemeta registry
    // answers attr "dtype" with the SAME descr object
    // dtypemeta_singleton_for_class answers (the registry's validated
    // singleton — the warm R63 copy when the R63 face owns the posture;
    // never a fresh mint). Gate: APX_CE_R81_DESCRTOKEN (default-OFF).
    if std::env::var_os("APX_CE_R81_DESCRTOKEN").is_some() && attr == "dtype" {
        // R81 second population: the RECEIVER is numpy's OWN scalar-CLASS
        // static (unminted — the R53 ns park hands the original block back;
        // to_value on it hits the R81 guard and answers the synthetic str,
        // so the UserClass arm below never sees it). CPython:
        // np.float32.dtype == dtype('float32') — answer the family descr
        // through the registry/warm faces, keyed on the block address.
        let fam = crate::state::scalar_family_name_for_block(o as usize)
            .or_else(|| crate::exports_pyfunc::foreign_type_name(o as CeHandle));
        if std::env::var_os("APX_CE_R81_TRACE").is_some() {
            eprintln!(
                "[r81] DTYPE-ATTR-RECV o={:#x} minted={} fam={fam:?} mint_origin={:?}",
                o as usize,
                crate::state::is_minted(o as CeHandle),
                crate::state::mint_origin_of(o as usize)
            );
        }
        if let Some(full) = fam {
            let singleton = crate::state::dtypemeta_singleton_for_class(&full).or_else(|| {
                let last = full.rsplit('.').next().unwrap_or(&full).to_string();
                crate::state::dtypemeta_singleton_for_class(&format!("numpy.{last}"))
            });
            if let Some(singleton) = singleton {
                if std::env::var_os("APX_CE_R81_TRACE").is_some() {
                    eprintln!(
                        "[r81] DTYPE-ATTR-RAW {full} block={:#x} -> singleton {:#x}",
                        o as usize, singleton
                    );
                }
                let h = singleton as CeHandle;
                ce_newref(h);
                return h as PyObjPtr;
            }
        }
        if let Value::Obj(o) = &v {
            if o.kind == ap_obj::ObjKind::UserClass {
                let name = o.name.clone();
                if std::env::var_os("APX_CE_R81_TRACE").is_some() {
                    let s = crate::state::dtypemeta_singleton_for_class(&name);
                    let blk = crate::state::dtypemeta_class_block(&name);
                    eprintln!("[r81] DTYPE-ATTR-TRY name={name} singleton={s:?} block={blk:?}");
                }
                if let Some(singleton) = crate::state::dtypemeta_singleton_for_class(&name) {
                    if std::env::var_os("APX_CE_R81_TRACE").is_some() {
                        eprintln!("[r81] DTYPE-ATTR {} -> singleton {:#x}", name, singleton);
                    }
                    let h = singleton as CeHandle;
                    ce_newref(h);
                    return h as PyObjPtr;
                }
            }
        }
    }
    match (t.attr_get)(&v, &attr) {
        r if !r.ok => {
            if std::env::var_os("APX_CE_TRACE").is_some() && attr == "_ARRAY_API" {
                eprintln!(
                    "[r57] get_attr(_ARRAY_API) FAILED: {}:{}",
                    r.err_class, r.err_msg
                );
            }
            err_set(&r.err_class, &r.err_msg);
            std::ptr::null_mut()
        }
        r if r.missing => {
            if std::env::var_os("APX_CE_TRACE").is_some() && attr == "_ARRAY_API" {
                eprintln!("[r57] get_attr(_ARRAY_API) MISSING: {}", r.miss_text);
            }
            if quiet {
                std::ptr::null_mut() // NO error set (the Optional contract)
            } else {
                err_set("AttributeError", &r.miss_text);
                std::ptr::null_mut()
            }
        }
        r => match r.val {
            Some(out) => new_ref(&out),
            None => {
                err_set("SystemError", "PyObject_GetAttr: runtime returned no value");
                std::ptr::null_mut()
            }
        },
    }
}

/// PyObject_GetAttr — NEW reference or NULL with AttributeError set.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GetAttr`
/// must uphold the CPython contract this symbol implements.
/// o, name: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyObject_GetAttr(o: PyObjPtr, name: PyObjPtr) -> PyObjPtr {
    get_attr_impl(o, name, false)
}

/// PyObject_GetOptionalAttr (3.13+ ABI): (obj, name, *result) -> 1 found /
/// 0 miss (*result = NULL, no error) / -1 error (*result = NULL).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GetOptionalAttr`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyObject_GetOptionalAttr(
    o: PyObjPtr,
    name: PyObjPtr,
    result: *mut PyObjPtr,
) -> c_int {
    if !result.is_null() {
        *result = std::ptr::null_mut();
    }
    let r = get_attr_impl(o, name, true);
    if r.is_null() {
        return if err_is_set() { -1 } else { 0 };
    }
    if !result.is_null() {
        *result = r;
    }
    1
}

/// PyObject_GetAttrString.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GetAttrString`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_GetAttrString(o: PyObjPtr, name: *const c_char) -> PyObjPtr {
    if name.is_null() {
        err_set("SystemError", "PyObject_GetAttrString: NULL name");
        return std::ptr::null_mut();
    }
    let owned = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let s = new_handle(CeKind::Str, CePayload::Str(owned));
    ce_newref(s);
    get_attr_impl(o, s as PyObjPtr, false)
}

/// PyObject_GetOptionalAttrString (3.13+ ABI): (obj, name, *result).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GetOptionalAttrString`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_GetOptionalAttrString(
    o: PyObjPtr,
    name: *const c_char,
    result: *mut PyObjPtr,
) -> c_int {
    if name.is_null() {
        err_set("SystemError", "PyObject_GetOptionalAttrString: NULL name");
        if !result.is_null() {
            *result = std::ptr::null_mut();
        }
        return -1;
    }
    let owned = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let s = new_handle(CeKind::Str, CePayload::Str(owned));
    ce_newref(s);
    PyObject_GetOptionalAttr(o, s as PyObjPtr, result)
}

/// The name-must-be-string gate shared by set/del (probed 3.14.7:
/// setattr/delattr raise the same text as getattr). None => error set.
fn name_string(name: PyObjPtr, api: &str) -> Option<String> {
    let name_v = value_of(name);
    match name_v {
        Some(Value::Str(s)) => Some(s.as_str().to_string()),
        other => {
            let tn = other
                .as_ref()
                .map(|v| match vt() {
                    Some(t) => (t.display_name)(v),
                    None => v.type_name().to_string(),
                })
                .unwrap_or_else(|| "NULL".to_string());
            err_set(
                "TypeError",
                format!("attribute name must be string, not '{tn}'"),
            );
            let _ = api;
            None
        }
    }
}

/// PyObject_SetAttr — 0 ok / -1 error. NULL value means DELETE (the
/// CPython C-API contract PyObject_SetAttr documents).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_SetAttr`
/// must uphold the CPython contract this symbol implements.
/// o, name, v: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_SetAttr(o: PyObjPtr, name: PyObjPtr, v: PyObjPtr) -> c_int {
    if o.is_null() {
        err_set("SystemError", "PyObject_SetAttr: NULL object");
        return -1;
    }
    let Some(attr) = name_string(name, "PyObject_SetAttr") else {
        return -1;
    };
    // t5-scalar R41: park the ORIGINAL foreign block under (module, name)
    // BEFORE the conversion (numpy's InitOperators SetAttrStrings the
    // ufuncs into the module ns; the later GetItem fetch must answer the
    // original block — the '&_PyUFunc_Type' ob_type compare). The
    // discriminator: real CPython-layout memory, never one of our mints.
    if !v.is_null()
        && unsafe { apx_foreign_cpython_object(v) } == 1
        && !crate::state::is_minted(v as CeHandle)
    {
        crate::exports_containers::foreign_module_attr_note(o as usize, &attr, v as usize);
        // T5-R53 — THE SCALAR-FAMILY REGISTRY SEED: a numpy scalar-family
        // attr store (numerictypes' `float16`/`half`/`int8`/... ns rows
        // setattr'd by numpy's dtypes C band) parks the scalar class
        // token's block under its NS ROW SPELLING — the registry the
        // scalar-method face gates on (the mint-time tp_name is
        // unreadable on this image, so the to_value-mint-time
        // registration never fires for these tokens).
        if crate::exports::exports_scalar_ns_row_is_family(&attr) {
            let vh = v as CeHandle;
            if crate::exports_pyfunc::apx_foreign_type_probe(vh) {
                crate::state::note_dtypemeta_class(&format!("numpy.{attr}"), vh as usize);
                crate::state::note_dtypemeta_class(&attr, vh as usize);
                crate::state::scalar_family_seeds()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .insert(vh as usize, format!("numpy.{attr}"));
                if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                    eprintln!(
                        "[r53] SCALAR-SETATTR-SEED module={:#x} name={} block={:#x}",
                        o as usize, attr, vh as usize
                    );
                }
            }
        }
    }
    // T5-CPPFN round-2: the HEAPTYPE-BLOCK face (pybind's
    // make_static_property_type output — setattr "__module__" lands here
    // straight after PyType_Ready) and the funcrec type block are NOT
    // CeObjects. CPython's type setattr lands in the type's tp_dict; ours:
    // register the attr on the runtime-side class Value the to_value
    // face answers, and answer success (pybind treats failure as fatal).
    // T5 ENTRIES (gh #84): heaptype blocks (FromSpec mints AND the
    // PyType_Type.tp_new face pybind class_ types ride) restore to a real
    // class Value — route the write through the runtime's class-attr
    // protocol (the vtable below) instead of parking it on the restored
    // Value's PyObject attrs. pybind's enum_base::init writes __entries on
    // the class and reads it back through the interp class walk, which
    // answers from the class TypeObject dict; the pre-fix early-return
    // dropped the write into attrs of a per-call conversion and the chain
    // died on the AttributeError. funcrec blocks keep the attrs parking
    // (they carry no class-dict semantics).
    if crate::state::is_funcrec_block(o as CeHandle) {
        if let Some(cv) = crate::value_conv::to_value(o as CeHandle) {
            if let Value::Obj(io) = &cv {
                let _ = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(ap_obj::value::PyString::new(attr)), {
                        crate::value_conv::to_value(v as CeHandle).unwrap_or(Value::None)
                    });
            }
        }
        return 0;
    }
    let Some(obj) = value_of(o) else {
        err_set("SystemError", "PyObject_SetAttr: NULL object");
        return -1;
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_SetAttr");
        return -1;
    };
    let r = if v.is_null() {
        (t.attr_del)(&obj, &attr)
    } else {
        match value_of(v) {
            Some(val) => (t.attr_set)(&obj, &attr, val),
            None => OpRes::err("SystemError", "PyObject_SetAttr: NULL value"),
        }
    };
    if r.ok {
        0
    } else {
        err_set(&r.err_class, &r.err_msg);
        -1
    }
}

/// PyObject_SetAttrString.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_SetAttrString`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_SetAttrString(
    o: PyObjPtr,
    name: *const c_char,
    v: PyObjPtr,
) -> c_int {
    if name.is_null() {
        err_set("SystemError", "PyObject_SetAttrString: NULL name");
        return -1;
    }
    let owned = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let s = new_handle(CeKind::Str, CePayload::Str(owned));
    ce_newref(s);
    PyObject_SetAttr(o, s as PyObjPtr, v)
}

/// PyObject_DelAttr.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_DelAttr`
/// must uphold the CPython contract this symbol implements.
/// o, name: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_DelAttr(o: PyObjPtr, name: PyObjPtr) -> c_int {
    if o.is_null() {
        err_set("SystemError", "PyObject_DelAttr: NULL object");
        return -1;
    }
    let Some(attr) = name_string(name, "PyObject_DelAttr") else {
        return -1;
    };
    let Some(obj) = value_of(o) else {
        err_set("SystemError", "PyObject_DelAttr: NULL object");
        return -1;
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_DelAttr");
        return -1;
    };
    let r = (t.attr_del)(&obj, &attr);
    if r.ok {
        0
    } else {
        err_set(&r.err_class, &r.err_msg);
        -1
    }
}

/// PyObject_DelAttrString.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_DelAttrString`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_DelAttrString(o: PyObjPtr, name: *const c_char) -> c_int {
    if name.is_null() {
        err_set("SystemError", "PyObject_DelAttrString: NULL name");
        return -1;
    }
    let owned = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let s = new_handle(CeKind::Str, CePayload::Str(owned));
    ce_newref(s);
    PyObject_DelAttr(o, s as PyObjPtr)
}

// ---------------------------------------------------------------------------
// Length protocol
// ---------------------------------------------------------------------------

/// PyObject_Length (len()) — -1 with error on "has no len()".
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Length`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Length(o: PyObjPtr) -> isize {
    let Some(v) = value_of(o) else {
        err_set("SystemError", "PyObject_Length: NULL object");
        return -1;
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_Length");
        return -1;
    };
    let r = (t.len_of)(&v);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return -1;
    }
    match r.val.and_then(|v| v.as_int().and_then(|i| i.to_i64())) {
        Some(n) => n as isize,
        None => {
            err_set("SystemError", "PyObject_Length: runtime returned non-int");
            -1
        }
    }
}

/// PyObject_LengthHint — the CPython abstract.c protocol (see module doc:
/// hint first with its two exact error dialects, then len, then default;
/// hint miss/NotImplemented falls through, other hint errors propagate).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_LengthHint`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_LengthHint(o: PyObjPtr, defaultvalue: isize) -> isize {
    let Some(v) = value_of(o) else {
        err_set("SystemError", "PyObject_LengthHint: NULL object");
        return -1;
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_LengthHint");
        return -1;
    };
    let r = (t.length_hint)(&v, defaultvalue as i64);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return -1;
    }
    match r.val.and_then(|v| v.as_int().and_then(|i| i.to_i64())) {
        Some(n) => n as isize,
        None => {
            err_set(
                "SystemError",
                "PyObject_LengthHint: runtime returned non-int",
            );
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// Rich comparison + truthiness
// ---------------------------------------------------------------------------

/// Py_LT/Py_LE/Py_EQ/Py_NE/Py_GT/Py_GE (CPython object.h values).
pub const PY_LT: c_int = 0;
pub const PY_LE: c_int = 1;
pub const PY_EQ: c_int = 2;
pub const PY_NE: c_int = 3;
pub const PY_GT: c_int = 4;
pub const PY_GE: c_int = 5;

fn rich_impl(o1: PyObjPtr, o2: PyObjPtr, op: c_int, bool_form: bool) -> PyObjPtr {
    let (Some(a), Some(b)) = (value_of(o1), value_of(o2)) else {
        err_set("SystemError", "PyObject_RichCompare: NULL argument");
        return std::ptr::null_mut();
    };
    if !(PY_LT..=PY_GE).contains(&op) {
        err_set("SystemError", "PyObject_RichCompare: bad op");
        return std::ptr::null_mut();
    }
    let Some(t) = vt() else {
        err_no_runtime("PyObject_RichCompare");
        return std::ptr::null_mut();
    };
    let r = (t.rich_compare)(&a, &b, op as u8, bool_form);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    match r.val {
        Some(out) => new_ref(&out),
        None => {
            err_set(
                "SystemError",
                "PyObject_RichCompare: runtime returned no value",
            );
            std::ptr::null_mut()
        }
    }
}

/// PyObject_RichCompare — returns a Bool (new reference) or NULL + error.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_RichCompare`
/// must uphold the CPython contract this symbol implements.
/// o1, o2: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyObject_RichCompare(o1: PyObjPtr, o2: PyObjPtr, op: c_int) -> PyObjPtr {
    rich_impl(o1, o2, op, false)
}

/// PyObject_RichCompareBool — same protocol + CPython's identity shortcut
/// (o1 is o2: Py_EQ => 1, Py_NE => 0, WITHOUT dispatching __eq__; probed
/// nan != nan semantics unaffected — the shortcut only fires on identity).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_RichCompareBool`
/// must uphold the CPython contract this symbol implements.
/// o1, o2: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyObject_RichCompareBool(o1: PyObjPtr, o2: PyObjPtr, op: c_int) -> c_int {
    if !o1.is_null() && !o2.is_null() && std::ptr::eq(o1, o2) {
        if op == PY_EQ {
            return 1;
        }
        if op == PY_NE {
            return 0;
        }
    }
    // t5-addloop: AddLoop's dedup loop runs RichCompareBool(x27=old info
    // tuple, x22=dtypes tuple, PY_EQ) — BOTH are our minted tuple BLOCKS
    // (the pack fix). The old info tuple's items are the previous call's
    // minted blocks (descr instances); sending them through the FULL
    // runtime compare protocol re-enters the interpreter from inside the
    // numpy C call — and the measured hang is the Append write-lock right
    // after this compare (a runtime re-entry leaves a payload guard held
    // on the ufunc loops list' thread path). CPython's identity shortcut
    // for C-internal comparisons is the faithful face here: compare the
    // block items pairwise by IDENTITY (handle equality) — no runtime.
    if !o1.is_null()
        && !o2.is_null()
        && crate::exports_pyfunc::is_pytuple_block(o1 as CeHandle)
        && crate::exports_pyfunc::is_pytuple_block(o2 as CeHandle)
        && (op == PY_EQ || op == PY_NE)
    {
        let a = crate::exports_pyfunc::pytuple_block_items(o1 as CeHandle);
        let b = crate::exports_pyfunc::pytuple_block_items(o2 as CeHandle);
        let eq = a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x == y);
        return if eq == (op == PY_EQ) { 1 } else { 0 };
    }
    let r = rich_impl(o1, o2, op, true);
    if r.is_null() {
        return -1;
    }
    crate::value_conv::as_i64(r as CeHandle)
        .map(|b| (b != 0) as c_int)
        .unwrap_or(-1)
}

/// PyObject_IsTrue — user __bool__/__len__ honored; -1 on error.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_IsTrue`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_IsTrue(o: PyObjPtr) -> c_int {
    let Some(v) = value_of(o) else {
        err_set("SystemError", "PyObject_IsTrue: NULL object");
        return -1;
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_IsTrue");
        return -1;
    };
    let r = (t.truth_of)(&v);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return -1;
    }
    match r.val {
        Some(Value::Bool(b)) => b as c_int,
        _ => {
            err_set("SystemError", "PyObject_IsTrue: runtime returned non-bool");
            -1
        }
    }
}

/// PyObject_Not — !IsTrue.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Not`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Not(o: PyObjPtr) -> c_int {
    let r = PyObject_IsTrue(o);
    if r < 0 {
        -1
    } else {
        (r == 0) as c_int
    }
}

// ---------------------------------------------------------------------------
// Iterator protocol (bridge to the EXISTING registry)
// ---------------------------------------------------------------------------

/// PyObject_GetIter — NEW-reference iterator handle (runtime side routes
/// through builtin_iter: register_shared_iter lifecycle + generator lazy
/// anchors; iter(it) re-fetches the SAME state).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GetIter`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_GetIter(o: PyObjPtr) -> PyObjPtr {
    let Some(v) = value_of(o) else {
        err_set("SystemError", "PyObject_GetIter: NULL object");
        return std::ptr::null_mut();
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_GetIter");
        return std::ptr::null_mut();
    };
    let r = (t.get_iter)(&v);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    match r.val {
        Some(out) => new_ref(&out),
        None => {
            err_set("SystemError", "PyObject_GetIter: runtime returned no value");
            std::ptr::null_mut()
        }
    }
}

/// PyObject_IterNext — next value (NEW reference) or NULL:
///   - NULL with the error state CLEAR at exhaustion (guaranteed here:
///     a pull path may transiently set StopIteration; CPython clears it),
///   - NULL with the error set on a real mid-iteration error.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_IterNext`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_IterNext(o: PyObjPtr) -> PyObjPtr {
    let Some(v) = value_of(o) else {
        err_set("SystemError", "PyObject_IterNext: NULL object");
        return std::ptr::null_mut();
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_IterNext");
        return std::ptr::null_mut();
    };
    let r = (t.iter_next)(&v);
    if !r.ok {
        // A StopIteration surfacing at the C boundary IS exhaustion
        // (gen_pull maps clean generator exhaustion to a StopIteration
        // Flow in the Python-visible protocol; the C contract wants NULL +
        // cleared error — the PyO3 loop-breaker).
        if r.err_class == "StopIteration" {
            if err_is_set() {
                err_clear();
            }
            return std::ptr::null_mut();
        }
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    if r.exhausted {
        if err_is_set() {
            err_clear();
        }
        return std::ptr::null_mut();
    }
    match r.val {
        Some(item) => new_ref(&item),
        None => {
            err_set(
                "SystemError",
                "PyObject_IterNext: runtime returned no value",
            );
            std::ptr::null_mut()
        }
    }
}

// ---------------------------------------------------------------------------
// Hash / Dir
// ---------------------------------------------------------------------------

/// PyObject_Hash — CPython-exact hash values (ap-obj py_hash incl. the
/// -1 => -2 sentinel); -1 with TypeError set on unhashable.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Hash`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Hash(o: PyObjPtr) -> isize {
    let Some(v) = value_of(o) else {
        err_set("SystemError", "PyObject_Hash: NULL object");
        return -1;
    };
    let Some(t) = vt() else {
        err_no_runtime("PyObject_Hash");
        return -1;
    };
    let r = (t.hash_of)(&v);
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return -1;
    }
    match r.val.and_then(|v| v.as_int().and_then(|i| i.to_i64())) {
        Some(h) => {
            if h == -1 {
                // The C contract: -1 signals error — never a valid hash.
                -2
            } else {
                h as isize
            }
        }
        None => {
            err_set("SystemError", "PyObject_Hash: runtime returned non-int");
            -1
        }
    }
}

/// PyObject_Dir — the sorted builtin dir() surface (module ns / MRO dicts
/// / instance attrs). NULL object => SystemError (never calls the runtime).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_Dir`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_Dir(o: PyObjPtr) -> PyObjPtr {
    if o.is_null() {
        return sys_err_null("PyObject_Dir");
    }
    let v = value_of(o);
    let Some(t) = vt() else {
        err_no_runtime("PyObject_Dir");
        return std::ptr::null_mut();
    };
    let r = (t.dir_of)(v.as_ref());
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    match r.val {
        Some(list) => new_ref(&list),
        None => {
            err_set("SystemError", "PyObject_Dir: runtime returned no value");
            std::ptr::null_mut()
        }
    }
}

// ---------------------------------------------------------------------------
// Test helpers (private to the unit gates; no C surface)
// ---------------------------------------------------------------------------

#[allow(unused)]
fn _unused(_: *mut c_void) {}

/// None mint kept module-local for unit tests of the attr layer.
#[doc(hidden)]
pub fn test_str_value(s: &str) -> Value {
    Value::Str(ap_obj::value::PyString::new(s))
}

/// apx_PyIter_Check — the PyIter_Check seam (CPython parity: PyIter_Next
/// takes "is an iterator" as a CALLER precondition — bpo-19005; extensions
/// guard through this before calling PyObject_IterNext, mirroring how
/// CPython's builtin next() guards). Recognizes the runtime's Iterator /
/// Generator kinds through the faithful handle.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_PyIter_Check`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn apx_PyIter_Check(o: PyObjPtr) -> c_int {
    let Some(Value::Obj(ob)) = value_of(o) else {
        return 0;
    };
    let it = matches!(
        ob.kind,
        ap_obj::ObjKind::Iterator | ap_obj::ObjKind::Generator
    );
    it as c_int
}

/// apx_DisplayTypeName — the runtime-side display type name (class name
/// for user instances/exceptions; the builtin kind otherwise). The
/// PyIter_Check-guard dialect and extension diagnostics route through it
/// ('int' for an int handle — the apx_TypeName static-table spelling says
/// 'object' for Opaque handles).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_DisplayTypeName`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through value_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn apx_DisplayTypeName(o: PyObjPtr) -> *const c_char {
    static NAMES: std::sync::Mutex<Vec<std::ffi::CString>> = std::sync::Mutex::new(Vec::new());
    // gh #418 A4/A5 / #421 D1/D4: the minted exception-class blocks ride
    // the funcrec-block registry (NOT CeObjects), so to_value answers the
    // generic pybind function-record Opaque and the name came out `object`
    // / record-flavored — the measured `cls=object` on every FETCHED class
    // token. The tp_name-reading face answers first: a minted exc-class
    // block's tp_name@0x18 IS the class name (mint_exc_class_block).
    //
    // SAFETY: o null-checked; a non-null o that passes the registry probe
    // is a live minted exc-class block whose tp_name word is the mint's
    // own leaked NUL-terminated string, so the reads are in-bounds.
    if !o.is_null() && crate::state::is_funcrec_block(o as CeHandle) {
        if let Some(name) = crate::exports_pyfunc::exc_class_block_name(o as CeHandle) {
            let c = std::ffi::CString::new(name).unwrap_or_default();
            let mut g = NAMES.lock().unwrap_or_else(|p| p.into_inner());
            g.push(c);
            return g.last().unwrap().as_ptr();
        }
    }
    let name = match value_of(o) {
        Some(v) => match vt() {
            Some(t) => (t.display_name)(&v),
            None => v.type_name().to_string(),
        },
        None => "NULL".to_string(),
    };
    let c = std::ffi::CString::new(name).unwrap_or_default();
    let mut g = NAMES.lock().unwrap_or_else(|p| p.into_inner());
    g.push(c);
    g.last().unwrap().as_ptr()
}

// PyLong_FromSsize_t: defined once in exports_containers.rs (leaf 1005a);
// the object-protocol band (leaf 1005b) consumes the same C symbol.

/// Unit-test seam: a no-op vtable (never installed in production; the
/// tests install their own probes and CANNOT uninstall — install order
/// matters, hence each test family owns a distinct fn-pointer identity).
#[doc(hidden)]
pub fn test_vtable_installed() -> bool {
    vt().is_some()
}

/// py_none re-export for the tests.
#[doc(hidden)]
pub fn test_none_handle() -> CeHandle {
    let h = py_none();
    ce_newref(h);
    h
}
