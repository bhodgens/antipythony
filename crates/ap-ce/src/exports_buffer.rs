//! Plan 10 S2 first slice — the buffer protocol tier (exports band).
//!
//! The S2-buffer C-API surface torch/comfyui demand (NEXT-T5 wall 3,
//! tests/t5-probe/torch_symbol_delta.json bucket S2-buffer-protocol):
//! PyObject_GetBuffer / PyBuffer_Release / PyBuffer_IsContiguous /
//! PyObject_CheckBuffer / PyMemoryView_{FromBuffer,FromMemory,FromObject},
//! plus the S2-structsequence bucket (PyStructSequence_{InitType,New,
//! SetItem,GetItem}) — the struct-sequence exposure CPython provides.
//!
//! Style contract (mirrors exports_containers.rs): CPython-spelled UNPREFIXED
//! `#[no_mangle]` symbols (dlopen resolves against the running binary),
//! thin wrappers over handles, err_set with the CPython 3.14 dialect.
//!
//! Py_buffer layout: CPython pybuffer.h field order (stable abi3 shape) —
//! the struct is DEFINED IN include/apx_python.h as apx_Py_buffer so C
//! extension consumers declare it against our header; the Rust mirror here
//! is #[repr(C)] with the identical field order.
//!
//! Exporter model (the S1 ownership discipline, no runtime repr change):
//! `buf` points at a process-lifetime (leaked, never freed — the
//! established ce ownership model) copy of the exporter's bytes;
//! `obj` carries the exporter as a NEW CeHandle reference (PyBuffer_Release
//! XDECREFs it); `readonly` reflects the exporter kind (bytes/memoryview
//! of bytes → 1, bytearray → 0).
//!
//! Refcount contracts per the CPython docs: PyObject_GetBuffer fills the
//! caller's view and holds a strong ref on view->obj (new handle);
//! PyBuffer_Release releases it; PyMemoryView_* return NEW references.

use std::ffi::{c_char, c_int, c_void};

use crate::ffi_types::PyObjPtr;
use crate::state::{ce_xdecref, err_set, from_value, new_handle, CeHandle, CeKind, CePayload};
use ap_obj::int::Gc;
use ap_obj::value::Value;

/// Rust mirror of the header's PyStructSequence_Field (name/doc pair).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ApxPyStructSequenceField {
    pub name: *const c_char,
    pub doc: *const c_char,
}

/// Rust mirror of the header's PyStructSequence_Desc (name + n_in_sequence
/// + the NULL-terminated fields array).
#[repr(C)]
pub struct ApxPyStructSequenceDesc {
    pub name: *const c_char,
    pub n_in_sequence: c_int,
    pub fields: *mut ApxPyStructSequenceField,
}

/// Rust mirror of apx_Py_buffer (include/apx_python.h) — CPython pybuffer.h
/// field order, #[repr(C)].
#[repr(C)]
pub struct ApxPyBuffer {
    pub buf: *mut c_void,
    pub obj: PyObjPtr,
    pub len: isize,
    pub itemsize: isize,
    pub readonly: c_int,
    pub ndim: c_int,
    pub format: *mut c_char,
    pub shape: *mut isize,
    pub strides: *mut isize,
    pub suboffsets: *mut isize,
    pub internal: *mut c_void,
}

// PyBUF flags (pybuffer.h).
pub const PyBUF_SIMPLE: c_int = 0;
pub const PyBUF_WRITABLE: c_int = 0x0001;
pub const PyBUF_FORMAT: c_int = 0x0004;
pub const PyBUF_ND: c_int = 0x0008;
pub const PyBUF_STRIDES: c_int = 0x0010 | PyBUF_ND;
pub const PyBUF_C_CONTIGUOUS: c_int = 0x0020 | PyBUF_STRIDES;
pub const PyBUF_F_CONTIGUOUS: c_int = 0x0040 | PyBUF_STRIDES;
pub const PyBUF_ANY_CONTIGUOUS: c_int = 0x0080 | PyBUF_STRIDES;
pub const PyBUF_INDIRECT: c_int = 0x0100 | PyBUF_STRIDES;

// --- leaf slice-A (gh #439 residual) --- the bf slot proc types. The shim
// spec-walker carries the Py_bf_getbuffer/Py_bf_releasebuffer slot fns
// (CPython typeslots.h ids 1/2, probed 3.14) into the SpecRecord; the
// GetBuffer/Release exports route slot-exporter objects through these
// FIRST, the payload model second.
pub type GetBufferProc =
    unsafe extern "C" fn(slf: PyObjPtr, view: *mut ApxPyBuffer, flags: c_int) -> c_int;
pub type ReleaseBufferProc = unsafe extern "C" fn(slf: PyObjPtr, view: *mut ApxPyBuffer);

/// Resolve the SPEC INDEX behind a C-side handle for the bf-slot routing:
/// the minted Instance/CeInstance payloads carry it directly; a layout
/// heaptype instance resolves through its ob_type block; a faithful-Opaque
/// handle resolves through the runtime instance's class TypeRef name
/// (single-spec-per-name is the S0 contract, mirrored from from_value).
fn bf_spec_index(h: CeHandle) -> Option<usize> {
    if h.is_null() {
        return None;
    }
    // Layout faces FIRST (gh #105 lesson: never payload-borrow a
    // foreign-shaped block).
    if crate::state::is_heaptype_block(h) {
        return crate::exports_pyfunc::spec_of_heaptype_block(h);
    }
    if crate::state::is_heaptype_instance(h) {
        // SAFETY: is_heaptype_instance proved h is OUR layout block —
        // +0x8 is the mapped ob_type word (the same read value_conv does).
        let ob = unsafe { std::ptr::read_unaligned((h as usize + 0x8) as *const usize) };
        if ob > 0x1000 {
            return crate::exports_pyfunc::spec_of_heaptype_block(ob as CeHandle);
        }
        return None;
    }
    // gh #105 lesson (mirrored from ce_xdecref/bump_refcnt): the OTHER
    // layout-block registries are NOT CeObjects either — a payload borrow
    // on e.g. a mint_layout_str PyASCIIObject block reads a garbage
    // RwLock (the bufferslot-band segv: CheckBuffer on a C str arg).
    if crate::exports_pyfunc::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        || crate::exports_pyfunc::is_pytuple_block(h)
        || crate::exports_pyfunc::is_pylist_block(h)
        || crate::state::is_type_token(h)
    {
        return None;
    }
    if crate::state::is_minted(h) {
        // SAFETY: minted handle = Box::into_raw'd CeObject, never freed;
        // short payload borrow (worker-serialization protocol).
        let direct = unsafe {
            match (&*h).payload.borrow().as_ref() {
                Some(CePayload::Instance { class_spec, .. }) => Some(*class_spec),
                Some(CePayload::CeInstance { class_spec, .. }) => Some(*class_spec),
                _ => None,
            }
        };
        if direct.is_some() {
            return direct;
        }
    }
    // Faithful-Opaque face: the runtime UserInstance (from_value mints an
    // Opaque-payload handle for it); resolve the class TypeRef name.
    if let Some(Value::Obj(o)) = crate::value_conv::to_value(h) {
        let class_name = o
            .class_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .map(|t| t.name.clone())
            .or_else(|| {
                o.type_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .and_then(|w| w.upgrade())
                    .map(|t| t.name.clone())
            });
        if let Some(n) = class_name {
            return crate::slots::spec_index_for_class_name(&n);
        }
    }
    None
}

/// The bf slot pair for a handle's spec type when it EXPORTS via slots
/// (bf_getbuffer must be set; the release proc is optional per CPython).
fn slot_bf_exporters(h: CeHandle) -> Option<(GetBufferProc, Option<ReleaseBufferProc>)> {
    let idx = bf_spec_index(h)?;
    let (get, rel) = crate::slots::bf_slots_for_spec(idx);
    get.map(|g| (g, rel))
}

// ---------------------------------------------------------------------------
// Exporter extraction: the runtime bytes-like surfaces
// ---------------------------------------------------------------------------

/// What a handle can export as a buffer (the flattened tuple named).
struct BufExport {
    data: Gc<Vec<u8>>,
    readonly: bool,
    /// (format, itemsize) the exporter supplies (array.array et al).
    format: Option<String>,
    /// A handle that RE-EXPORTS (memoryview window): the window start/len.
    window: Option<(usize, usize)>,
    /// True when the view is released (ValueError on GetBuffer).
    released: bool,
}

/// Read a bytes-like export out of a CeHandle (None for non-exporters).
/// Returns (payload-Bytes-Value, readonly, format-or-empty, itemsize,
/// window_start, window_len, released) via the runtime seam.
#[allow(clippy::type_complexity)]
fn buffer_export(h: CeHandle) -> Option<BufExport> {
    if h.is_null() {
        return None;
    }
    // SAFETY: h is a live minted ce handle (Box::into_raw'd, never freed),
    // so the payload borrow is short (worker-serialization protocol).
    let v = unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::BytesMarker(b)) => Value::Bytes(b.clone()),
            Some(CePayload::Opaque(o)) => Value::Obj(o.clone()),
            _ => return None,
        }
    };
    let (payload, readonly, fmt, itemsize, start, len, released) =
        crate::runtime_ctx::buffer_export_of(&v)?;
    let data = match &payload {
        Value::Bytes(b) => b.clone(),
        _ => return None,
    };
    let format = if fmt.is_empty() { None } else { Some(fmt) };
    let window = if released {
        None
    } else {
        Some((start as usize, len as usize))
    };
    let _ = itemsize;
    Some(BufExport {
        data,
        readonly,
        format,
        window,
        released,
    })
}

/// The buffer payload + (format, itemsize, window, released) for a runtime
/// Value's bytes-like surfaces — the SINGLE export model shared with the
/// runtime-side memoryview code (ap-run buffers.rs holds the same fn for
/// its face; this is the ce face).
fn bytes_like_of(v: &ap_obj::value::Value) -> Option<(Gc<Vec<u8>>, bool, Option<String>)> {
    use ap_obj::value::Value;
    match v {
        Value::Bytes(b) => Some((b.clone(), true, None)),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "bytearray" => {
            // bytearray's buffer rides the "<data>" attr (A-4 model).
            let b =
                o.attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
                        "<data>",
                    )));
            match b {
                Some(Value::Bytes(b)) => Some((b.clone(), false, None)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Fill an ApxPyBuffer for an export; leaks the format string + the 1-D
/// shape/strides arrays (process-lifetime ownership, the ce model).
fn fill_view(view: *mut ApxPyBuffer, exp: &BufExport, exporter: CeHandle, flags: c_int) -> c_int {
    let (start, win_len) = match exp.window {
        Some((s, l)) => (s, l),
        None => (0, exp.data.len()),
    };
    let len = win_len as isize;
    let (format, itemsize): (&str, isize) = match &exp.format {
        Some(f) => (f.as_str(), format_itemsize(f)),
        None => ("B", 1),
    };
    // WRITABLE on a read-only exporter: BufferError (CPython getbuffer).
    if flags & PyBUF_WRITABLE != 0 && exp.readonly {
        err_set("BufferError", "Object is not writable.");
        return -1;
    }
    // SAFETY: view is caller-allocated (the C contract: PyObject_GetBuffer
    // fills a caller-supplied Py_buffer).
    unsafe {
        // Leak the FULL buffer once per (exporter, GetBuffer) call: `buf`
        // must outlive the view and Rust cannot borrow the Gc payload raw;
        // the ce ownership model never frees, so this is the established
        // pattern (PyUnicode_AsUTF8AndSize leaks its terminator the same way).
        let copy: &'static [u8] = Box::leak(
            exp.data.as_ref()[start..start + win_len]
                .to_vec()
                .into_boxed_slice(),
        );
        (*view).buf = copy.as_ptr() as *mut c_void;
        (*view).obj = exporter as PyObjPtr;
        (*view).len = len;
        // CPython: format is filled ONLY when PyBUF_FORMAT is requested
        // (PyBUF_SIMPLE leaves it NULL — the C consumer prints it raw).
        if flags & PyBUF_FORMAT != 0 {
            // gh #87 class: the typestring is strcmp()-consumed by C — it
            // must be NUL-terminated INSIDE the allocation (the old
            // exact-fit leak ran scanners past the block).
            let mut fmt_bytes = format.as_bytes().to_vec();
            fmt_bytes.push(0);
            let fmt: &'static [u8] = Box::leak(fmt_bytes.into_boxed_slice());
            (*view).format = fmt.as_ptr() as *mut c_char;
        } else {
            (*view).format = std::ptr::null_mut();
        }
        (*view).itemsize = itemsize;
        (*view).readonly = if exp.readonly { 1 } else { 0 };
        (*view).ndim = 1;
        if flags & (PyBUF_ND | PyBUF_STRIDES) != 0 {
            let shape: &'static mut [isize] = Box::leak(Box::new([len]));
            (*view).shape = shape.as_mut_ptr();
            let strides: &'static mut [isize] = Box::leak(Box::new([itemsize]));
            (*view).strides = strides.as_mut_ptr();
        } else {
            (*view).shape = std::ptr::null_mut();
            (*view).strides = std::ptr::null_mut();
        }
        (*view).suboffsets = std::ptr::null_mut();
        (*view).internal = std::ptr::null_mut();
    }
    0
}

/// struct-format code -> itemsize (the struct-module elementary table).
pub fn format_itemsize(f: &str) -> isize {
    let s = f.trim_end_matches(|c: char| c.is_ascii_digit());
    let n: usize = f.len() - s.len();
    let base = match s {
        "c" | "b" | "B" | "?" => 1,
        "h" | "H" => 2,
        "i" | "I" | "l" | "L" | "f" => 4,
        "q" | "Q" | "d" | "n" | "N" => 8,
        _ => 1,
    };
    if n > 0 {
        // N-digit repeats ("4B") — structseq-style compound formats export
        // itemsize per ELEMENT (CPython buffer format "3B" itemsize 1).
        1
    } else {
        base
    }
}

// ---------------------------------------------------------------------------
// PyObject_GetBuffer / PyBuffer_Release / CheckBuffer / helpers
// ---------------------------------------------------------------------------

/// PyObject_GetBuffer(obj, view, flags) — 0 on success, -1 + error set.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_GetBuffer`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyObject_GetBuffer(
    o: PyObjPtr,
    view: *mut ApxPyBuffer,
    flags: c_int,
) -> c_int {
    let h = o as CeHandle;
    if view.is_null() {
        err_set("SystemError", "PyObject_GetBuffer: NULL view");
        return -1;
    }
    let v = match crate::value_conv::to_value(h) {
        Some(v) => v,
        None => {
            err_set("SystemError", "PyObject_GetBuffer: NULL input");
            return -1;
        }
    };
    // Released memoryview: ValueError (CPython memoryview getbuffer).
    if is_released_memoryview(h) {
        err_set(
            "ValueError",
            "operation forbidden on released memoryview object",
        );
        return -1;
    }
    // --- leaf slice-A (gh #439 residual) --- SLOT EXPORTERS FIRST: a
    // PyType_FromSpec type that declared Py_bf_getbuffer exports through
    // the extension's own proc (the CPython type-slot contract). The proc
    // fills the view (typically via PyBuffer_FillInfo, which increfs the
    // exporter) and answers 0/-1 with the error indicator it set. N-D/
    // strides beyond what the exporter fills is slice-B scope.
    if let Some((get, _rel)) = slot_bf_exporters(h) {
        // SAFETY: `get` is the extension's own getbufferproc from its
        // PyType_Slot table (live code in the dlopen'd image); view is
        // caller-allocated (the C contract). Errors stay the exporter's.
        return unsafe { get(o, view, flags) };
    }
    match buffer_export(h) {
        Some(exp) => {
            let exporter = new_exporter_ref(h);
            fill_view(view, &exp, exporter, flags)
        }
        None => {
            // CPython 3.14 dialect: memoryview's message names the exporter
            // ctor family (bytes-like required). All other exporters raise
            // TypeError "a bytes-like object is required, not '<tn>'".
            let tn = type_name_ce(h);
            err_set(
                "TypeError",
                format!("a bytes-like object is required, not '{}'", tn),
            );
            -1
        }
    }
}

/// Is this handle a released memoryview (probed via the runtime attrs).
fn is_released_memoryview(h: CeHandle) -> bool {
    if h.is_null() {
        return false;
    }
    // SAFETY: live minted ce handle (established precondition).
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Opaque(o)) => {
                o.kind == ap_obj::ObjKind::Opaque
                    && o.name == "memoryview"
                    && o.attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
                            "<released>",
                        )))
                        .map(|v| matches!(v, ap_obj::value::Value::Bool(true)))
                        .unwrap_or(false)
            }
            _ => false,
        }
    }
}

/// A NEW reference to the exporter handle (the view->obj contract).
/// The exporter was minted from_value (refcount 1); GetBuffer hands the
/// SAME handle to the view (CPython's view->obj is the exporter itself) —
/// one extra emulated INCREF so a Release on the view doesn't race the
/// caller's reference. from_value handles are never freed, so the extra
/// ref is bookkeeping only.
fn new_exporter_ref(h: CeHandle) -> CeHandle {
    crate::state::ce_newref(h);
    h
}

/// The C-visible type name of a handle (for error dialects).
fn type_name_ce(h: CeHandle) -> String {
    match crate::value_conv::to_value(h) {
        Some(v) => v.type_name().to_string(),
        None => "object".to_string(),
    }
}

/// PyBuffer_Release(view) — releases the view's exporter ref; idempotent
/// (CPython 3.14: a NULL internal marker + obj=NULL makes double-release
/// a no-op; we mirror with obj=NULL).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBuffer_Release`
/// must uphold the CPython contract this symbol implements.
/// view: caller-allocated ApxPyBuffer with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
#[no_mangle]
pub unsafe extern "C" fn PyBuffer_Release(view: *mut ApxPyBuffer) {
    if view.is_null() {
        return;
    }
    if !(*view).obj.is_null() {
        // --- leaf slice-A (gh #439 residual) --- CPython 3.14's exact
        // release order (pybuffer.h inline): bf_releasebuffer slot FIRST
        // (on the exporter + live view with obj still set), then ONLY
        // view->obj is cleared, then the exporter decref. len/buf fields
        // KEEP their values (probed: rel2 len2=8 — the pre-fix buf/len
        // zeroing was a divergence the bufferslot differential pins).
        let obj = (*view).obj;
        if let Some((_get, Some(rel))) = slot_bf_exporters(obj as CeHandle) {
            // SAFETY: the extension's own releasebufferproc from its
            // PyType_Slot table; view is the caller's live Py_buffer.
            rel(obj, view);
        }
        (*view).obj = std::ptr::null_mut();
        ce_xdecref(obj as CeHandle);
    }
}

/// PyObject_CheckBuffer(obj) — 1 when the object exports a buffer.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_CheckBuffer`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through bytes_like_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyObject_CheckBuffer(o: PyObjPtr) -> c_int {
    let h = o as CeHandle;
    // --- leaf slice-A --- a slot exporter answers 1 before any payload
    // sniff (CPython: tp_as_buffer->bf_getbuffer is the whole question).
    if slot_bf_exporters(h).is_some() {
        return 1;
    }
    match crate::value_conv::to_value(h) {
        Some(v) => match bytes_like_of(&v) {
            Some(_) => 1,
            None => {
                if memoryview_export(&v).is_some() {
                    1
                } else {
                    0
                }
            }
        },
        None => 0,
    }
}

/// The memoryview window export (shared with bytes_like_of for CheckBuffer).
fn memoryview_export(v: &ap_obj::value::Value) -> Option<BufExport> {
    if let ap_obj::value::Value::Obj(o) = v {
        if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" {
            let (payload, readonly, fmt, itemsize, start, len, released) =
                crate::runtime_ctx::buffer_export_of(v)?;
            let data = match &payload {
                Value::Bytes(b) => b.clone(),
                _ => return None,
            };
            let format = if fmt.is_empty() { None } else { Some(fmt) };
            let window = if released {
                None
            } else {
                Some((start as usize, len as usize))
            };
            let _ = itemsize;
            return Some(BufExport {
                data,
                readonly,
                format,
                window,
                released,
            });
        }
    }
    None
}

/// PyBuffer_FillInfo(view, obj, buf, len, readonly, flags) — the standard
/// helper for C-owned memory. NULL buf is SystemError (CPython).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBuffer_FillInfo`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyBuffer_FillInfo(
    view: *mut ApxPyBuffer,
    o: PyObjPtr,
    buf: *mut c_void,
    len: isize,
    readonly: c_int,
    flags: c_int,
) -> c_int {
    if view.is_null() {
        err_set("SystemError", "PyObject_GetBuffer: NULL view");
        return -1;
    }
    if buf.is_null() {
        err_set("SystemError", "pybuffer: NULL pointer in PyBuffer_FillInfo");
        return -1;
    }
    if flags & PyBUF_WRITABLE != 0 && readonly != 0 {
        err_set("BufferError", "Object is not writable.");
        return -1;
    }
    // --- leaf slice-A --- field dialect byte-pinned against the live
    // CPython 3.14.7 probe (bufferslot band): format rides "B" ONLY when
    // PyBUF_FORMAT is requested; shape is &view->len itself (CPython
    // pybuffer.c) and only when PyBUF_ND; strides is &view->itemsize and
    // only when PyBUF_STRIDES; the exporter is INCREF'd (PyBuffer_Release
    // drops it). ndim is always 1, itemsize always 1 (FillInfo is the
    // bytes-shaped helper — N-D exporters fill by hand, slice-B scope).
    (*view).buf = buf;
    (*view).obj = o;
    // CPython: Py_INCREF(obj) — the view owns a reference (the ce-side
    // Release ce_xdecref pairs with this bump).
    crate::state::ce_newref(o as CeHandle);
    (*view).len = len;
    (*view).itemsize = 1;
    (*view).readonly = readonly;
    (*view).ndim = 1;
    if flags & PyBUF_FORMAT != 0 {
        // gh #87 class: NUL-terminated inside the allocation (strcmp
        // consumers) — the leaked "B\0" is process-lifetime.
        let fmt: &'static [u8] = Box::leak(b"B\0".to_vec().into_boxed_slice());
        (*view).format = fmt.as_ptr() as *mut c_char;
    } else {
        (*view).format = std::ptr::null_mut();
    }
    if (flags & PyBUF_ND) == PyBUF_ND {
        (*view).shape = std::ptr::addr_of_mut!((*view).len);
    } else {
        (*view).shape = std::ptr::null_mut();
    }
    if (flags & PyBUF_STRIDES) == PyBUF_STRIDES {
        (*view).strides = std::ptr::addr_of_mut!((*view).itemsize);
    } else {
        (*view).strides = std::ptr::null_mut();
    }
    (*view).suboffsets = std::ptr::null_mut();
    (*view).internal = std::ptr::null_mut();
    0
}

/// PyBuffer_FillContiguousStrides(ndims, shape, strides, itemsize, fort) —
/// fill the strides array for a contiguous layout.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBuffer_FillContiguousStrides`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyBuffer_FillContiguousStrides(
    _ndims: c_int,
    shape: *mut isize,
    strides: *mut isize,
    itemsize: c_int,
    _fort: c_char,
) {
    if shape.is_null() || strides.is_null() {
        return;
    }
    // 1-D face: strides[0] = itemsize (the landed export model is 1-D).
    *strides = itemsize as isize;
    let _ = shape;
}

/// PyMemoryView_GetContiguous(base, buffertype, order) — the contiguous
/// view route (1-D exports are always contiguous; buffertype honored for
/// the readonly bit: PyBUF_WRITABLE(1) requests writable).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyMemoryView_GetContiguous`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyMemoryView_GetContiguous(
    base: PyObjPtr,
    buffertype: c_int,
    _order: c_char,
) -> PyObjPtr {
    let h = base as CeHandle;
    let v = match crate::value_conv::to_value(h) {
        Some(v) => v,
        None => {
            err_set("SystemError", "PyMemoryView_GetContiguous: NULL input");
            return std::ptr::null_mut();
        }
    };
    match buffer_export(h) {
        Some(exp) => {
            let exporter_v = crate::value_conv::to_value(h);
            let isz = format_itemsize(exp.format.as_deref().unwrap_or("B"));
            let mv = make_memoryview_value(
                exp.data,
                exp.window,
                if buffertype == 1 { false } else { exp.readonly },
                exporter_v,
                exp.format,
                isz,
            );
            from_value(&mv) as PyObjPtr
        }
        None => {
            let tn = type_name_ce(h);
            err_set(
                "TypeError",
                format!("a bytes-like object is required, not '{}'", tn),
            );
            std::ptr::null_mut()
        }
    }
}

// ---------------------------------------------------------------------------
// PyMemoryView_{FromObject,FromMemory,FromBuffer}
// ---------------------------------------------------------------------------

/// Mint a runtime memoryview Opaque Value over (data, window, readonly,
/// exporter obj, format, itemsize).
fn make_memoryview_value(
    data: Gc<Vec<u8>>,
    window: Option<(usize, usize)>,
    readonly: bool,
    obj_v: Option<ap_obj::value::Value>,
    format: Option<String>,
    itemsize: isize,
) -> ap_obj::value::Value {
    let (start, len) = match window {
        Some((s, l)) => (s as i64, l as i64),
        None => (0i64, data.len() as i64),
    };
    crate::runtime_ctx::make_memoryview(
        Value::Bytes(data),
        start,
        len,
        readonly,
        obj_v,
        format.unwrap_or_default(),
        itemsize as i64,
    )
}

/// PyMemoryView_FromObject(obj) — memoryview(obj) semantics incl. errors.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyMemoryView_FromObject`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyMemoryView_FromObject(o: PyObjPtr) -> PyObjPtr {
    let h = o as CeHandle;
    let v = match crate::value_conv::to_value(h) {
        Some(v) => v,
        None => {
            err_set("SystemError", "PyMemoryView_FromObject: NULL input");
            return std::ptr::null_mut();
        }
    };
    if is_released_memoryview(h) {
        err_set(
            "ValueError",
            "operation forbidden on released memoryview object",
        );
        return std::ptr::null_mut();
    }
    match buffer_export(h) {
        Some(exp) => {
            let exporter_v = crate::value_conv::to_value(h);
            let isz = format_itemsize(exp.format.as_deref().unwrap_or("B"));
            let mv = make_memoryview_value(
                exp.data,
                exp.window,
                exp.readonly,
                exporter_v,
                exp.format,
                isz,
            );
            from_value(&mv) as PyObjPtr
        }
        None => {
            let tn = type_name_ce(h);
            err_set(
                "TypeError",
                format!("a bytes-like object is required, not '{}'", tn),
            );
            std::ptr::null_mut()
        }
    }
}

/// PyMemoryView_FromMemory(mem, size, flags) — wraps RAW C memory.
/// The bytes are copied into a process-lifetime buffer (the ce ownership
/// model never frees; C-side mutability of the wrapped region is the
/// documented S2 divergence — exporters that mutate through the raw
/// pointer see no change in the runtime view).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyMemoryView_FromMemory`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyMemoryView_FromMemory(
    mem: *mut c_char,
    size: isize,
    flags: c_int,
) -> PyObjPtr {
    if mem.is_null() {
        err_set("SystemError", "PyMemoryView_FromMemory: NULL memory");
        return std::ptr::null_mut();
    }
    if size < 0 {
        err_set("SystemError", "PyMemoryView_FromMemory: negative size");
        return std::ptr::null_mut();
    }
    let bytes = std::slice::from_raw_parts(mem as *const u8, size as usize);
    let owned: &'static [u8] = Box::leak(bytes.to_vec().into_boxed_slice());
    let data = Gc::new(owned.to_vec());
    let readonly = flags & PyBUF_WRITABLE == 0;
    let mv = make_memoryview_value(data, None, readonly, None, None, 1);
    from_value(&mv) as PyObjPtr
}

/// PyMemoryView_FromBuffer(view) — wraps an EXISTING Py_buffer (the
/// zero-copy path extensions hand back). buf == NULL is SystemError.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyMemoryView_FromBuffer`
/// must uphold the CPython contract this symbol implements.
/// view: caller-allocated ApxPyBuffer with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyMemoryView_FromBuffer(view: *mut ApxPyBuffer) -> PyObjPtr {
    if view.is_null() {
        err_set("SystemError", "PyMemoryView_FromBuffer: NULL view");
        return std::ptr::null_mut();
    }
    if (*view).buf.is_null() {
        err_set(
            "SystemError",
            "PyMemoryView_FromBuffer: view is not fillable",
        );
        return std::ptr::null_mut();
    }
    let nbytes = ((*view).len * (*view).itemsize).max(0) as usize;
    let bytes = std::slice::from_raw_parts((*view).buf as *const u8, nbytes);
    let owned: &'static [u8] = Box::leak(bytes.to_vec().into_boxed_slice());
    let data = Gc::new(owned.to_vec());
    let readonly = (*view).readonly != 0;
    let fmt = if (*view).format.is_null() {
        None
    } else {
        Some(
            std::ffi::CStr::from_ptr((*view).format)
                .to_string_lossy()
                .into_owned(),
        )
    };
    let itemsize = if fmt.is_some() { (*view).itemsize } else { 1 };
    let obj_v = if (*view).obj.is_null() {
        None
    } else {
        crate::value_conv::to_value((*view).obj as CeHandle)
    };
    let mv = make_memoryview_value(data, None, readonly, obj_v, fmt, itemsize);
    from_value(&mv) as PyObjPtr
}

/// PyBuffer_IsContiguous(view, fort) — 1-D views are C-contiguous;
/// 'F' answers 1 for ndim<=1 (CPython semantics), 'A' always 1 when
/// non-NULL view with a buf.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBuffer_IsContiguous`
/// must uphold the CPython contract this symbol implements.
/// fort: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// view: caller-allocated ApxPyBuffer with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
#[no_mangle]
pub unsafe extern "C" fn PyBuffer_IsContiguous(view: *mut ApxPyBuffer, fort: c_char) -> c_int {
    if view.is_null() || (*view).buf.is_null() {
        return 0;
    }
    if (*view).ndim == 0 {
        return 1;
    }
    match fort as u8 {
        b'C' | b'A' => 1,
        b'F' => ((*view).ndim <= 1) as c_int,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Band 2: the struct-sequence exposure (S2-structsequence bucket)
// ---------------------------------------------------------------------------

/// PyStructSequence_New(type) — mints a structseq instance over the type's
/// registered field list. CPython dialect: TypeError
/// "structseq() argument must be tuple, not '<tn>'" for non-tuples;
/// arity mismatch rides the tuple-ctor dialect.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyStructSequence_New`
/// must uphold the CPython contract this symbol implements.
/// type_: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyStructSequence_New(type_: PyObjPtr) -> PyObjPtr {
    let th = type_ as CeHandle;
    let (tname, fields) = match structseq_type_fields(th) {
        Some(x) => x,
        None => {
            err_set("SystemError", "PyStructSequence_New: not a structseq type");
            return std::ptr::null_mut();
        }
    };
    // CPython PyStructSequence_New() mints an EMPTY (n_fields-long,
    // unset-field) instance; the value-ctor route is the Unnamed variant.
    let n = fields.len();
    let vals: Vec<ap_obj::value::Value> = std::iter::repeat(ap_obj::value::Value::None)
        .take(n)
        .collect();
    let v = crate::runtime_ctx::make_structseq_value(&tname, &fields, &vals);
    from_value(&v) as PyObjPtr
}

/// The registered (type_name, fields) behind a structseq TYPE handle.
fn structseq_type_fields(h: CeHandle) -> Option<(String, Vec<String>)> {
    if h.is_null() {
        return None;
    }
    // SAFETY: live minted ce handle (established precondition).
    unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Opaque(o)) => {
                if o.kind != ap_obj::ObjKind::Opaque {
                    return None;
                }
                let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let fields_v = attrs.get(&ap_obj::value::Value::Str(
                    ap_obj::value::PyString::new("<structseq_fields>"),
                ))?;
                let mut fields = Vec::new();
                if let ap_obj::value::Value::List(l) = fields_v {
                    for it in l.items().iter() {
                        if let ap_obj::value::Value::Str(s) = it {
                            fields.push(s.as_str().to_string());
                        }
                    }
                }
                Some((o.name.clone(), fields))
            }
            _ => None,
        }
    }
}

/// PyStructSequence_SetItem(o, index, value) — STEALS nothing (CPython
/// keeps its own ref; we clone into the <values> list).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyStructSequence_SetItem`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyStructSequence_SetItem(
    o: PyObjPtr,
    index: isize,
    value: PyObjPtr,
) -> c_int {
    let h = o as CeHandle;
    let sv = structseq_value_of(h);
    let v = match crate::value_conv::to_value(value as CeHandle) {
        Some(v) => v,
        None => Value::None,
    };
    match crate::runtime_ctx::structseq_set_item(&sv, index as i64, &v) {
        Ok(()) => 0,
        Err(msg) => {
            err_set("SystemError", msg);
            -1
        }
    }
}

/// The runtime Value behind a structseq INSTANCE handle (None-safe default:
/// a Value the seam answers with no-fields on non-structseq payloads).
fn structseq_value_of(h: CeHandle) -> Value {
    match crate::value_conv::to_value(h) {
        Some(v) => v,
        None => Value::None,
    }
}

/// PyStructSequence_GetItem(o, index) — borrowed ref (we hand a new
/// handle per the ce borrow convention).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyStructSequence_GetItem`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through structseq_value_of, never an unvalidated deref.
/// The scalar args (indices/sizes/flags) are plain C values: no
/// pointer deref depends on them; out-of-range values answer the API's
/// own error return, never UB.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyStructSequence_GetItem(o: PyObjPtr, index: isize) -> PyObjPtr {
    let h = o as CeHandle;
    match crate::runtime_ctx::structseq_get_item(&structseq_value_of(h), index as i64) {
        Some(v) => from_value(&v) as PyObjPtr,
        None => {
            err_set("IndexError", "structseq index out of range");
            std::ptr::null_mut()
        }
    }
}

/// PyStructSequence_InitType(type, name, fields) — registers a named
/// structseq type marker (void return per CPython).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyStructSequence_InitType`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyStructSequence_InitType(
    type_: PyObjPtr,
    name: *const c_char,
    fields: *mut ApxPyStructSequenceField,
) {
    if name.is_null() {
        return;
    }
    let tname = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let mut field_names: Vec<String> = Vec::new();
    if !fields.is_null() {
        let mut k = 0isize;
        loop {
            let fp: ApxPyStructSequenceField = *fields.offset(k);
            if fp.name.is_null() {
                break;
            }
            field_names.push(
                std::ffi::CStr::from_ptr(fp.name)
                    .to_string_lossy()
                    .into_owned(),
            );
            k += 1;
        }
    }
    let _ = crate::runtime_ctx::register_structseq_type(&tname, &field_names, type_ as CeHandle);
}

/// PyStructSequence_NewType(desc) — mints a structseq TYPE from a Desc
/// (name + fields). The descriptor's fields are a NULL-terminated array.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyStructSequence_NewType`
/// must uphold the CPython contract this symbol implements.
/// desc: caller-allocated ApxPyStructSequenceDesc with the CPython ABI
/// layout declared in ffi_types.rs (only documented fields are read/written).
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyStructSequence_NewType(desc: *mut ApxPyStructSequenceDesc) -> PyObjPtr {
    if desc.is_null() || (*desc).name.is_null() {
        err_set("SystemError", "PyStructSequence_NewType: NULL desc");
        return std::ptr::null_mut();
    }
    let tname = std::ffi::CStr::from_ptr((*desc).name)
        .to_string_lossy()
        .into_owned();
    // The desc's fields array is NULL-terminated (ApxPyStructSequenceField
    // with name == NULL at the end).
    let mut field_names: Vec<String> = Vec::new();
    if !(*desc).fields.is_null() {
        let mut k = 0isize;
        loop {
            let fp: ApxPyStructSequenceField = *(*desc).fields.offset(k);
            if fp.name.is_null() {
                break;
            }
            field_names.push(
                std::ffi::CStr::from_ptr(fp.name)
                    .to_string_lossy()
                    .into_owned(),
            );
            k += 1;
        }
    }
    // Mint a structseq TYPE marker whose payload carries <structseq_fields>
    // (PyStructSequence_New reads it back).
    let type_obj = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, tname.clone());
    {
        let a = type_obj.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(
            Value::Str(ap_obj::value::PyString::new("<structseq_fields>")),
            Value::List(ap_obj::value::PyList::from_vec(
                field_names
                    .iter()
                    .map(|f| Value::Str(ap_obj::value::PyString::new(f.clone())))
                    .collect(),
            )),
        );
    }
    new_handle(CeKind::Opaque, CePayload::Opaque(type_obj)) as PyObjPtr
}

/// t5-heapaudit audit face: the Py_buffer.format typestring mint (the same
/// leak route the GetBuffer faces carried pre-fix — the RED pin for the
/// gh #87 NUL-terminator class). The PRODUCTION fix terminates; this face
/// keeps the old shape until the pin drives it (kept as the pre-fix
/// demonstrator only).
pub fn format_cstr_audit(fmt: &str) -> *const std::ffi::c_char {
    let mut bytes = fmt.as_bytes().to_vec();
    bytes.push(0);
    let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    leaked.as_ptr() as *const std::ffi::c_char
}
