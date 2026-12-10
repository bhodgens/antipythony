//! Leaf 10.04 (S1 item 1): the runtime-context registry — how a C extension
//! calls BACK into the running interpreter (PyObject_Call family).
//!
//! Model decision (recorded in docs/plan10-1004-s1-bridge-report.md):
//! ap-ce cannot depend on ap-run (workspace layering: ap-run depends on
//! ap-ce), so the call-back is a REGISTERED FUNCTION POINTER: ap-run's
//! ce_bridge installs one `PycallFn` at import time (`install_pycall`);
//! the exported PyObject_Call* symbols dispatch through it. The
//! interpreter handle itself rides the runtime's existing thread-local
//! (`interp::current_interp_handle`, the 02.09 per-worker model that
//! classes.rs metaclass hooks already use) — the explicit
//! runtime-context-parameter alternative was rejected because C slot fns
//! must keep CPython's exact ABI and the thread-local is already the
//! runtime's own convention.
//!
//! Re-entrancy is safe by construction: C fn -> registered pycall ->
//! call_value -> Python code -> C method -> registered pycall -> ... —
//! each hop is an ordinary Rust stack frame (no GIL to drop, no
//! thread-state swap; PEP 703 posture).

use std::ffi::c_int;
use std::sync::OnceLock;

use ap_obj::value::Value;

use crate::ffi_types::PyObjPtr;

/// The call-back ABI: (callable, args tuple, kwargs dict-or-NULL) -> result
/// handle. NULL return == error state set (CPython convention).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — installed once by ap-run ce_bridge (install_pycall's once-pin).
pub type PycallFn = unsafe extern "C" fn(PyObjPtr, PyObjPtr, PyObjPtr) -> PyObjPtr;

static PYCALL: OnceLock<PycallFn> = OnceLock::new();

/// Install the runtime's call-back (idempotent; first installer wins —
/// one runtime per process).
pub fn install_pycall(f: PycallFn) -> bool {
    PYCALL.set(f).is_ok()
}

/// The registered call-back, if the runtime is attached.
pub fn pycall_fn() -> Option<PycallFn> {
    PYCALL.get().copied()
}

// ===========================================================================
// Leaf 1005c (S1 band, item 2): the runtime seams the error/traceback
// projections need. Same registered-fn-pointer discipline: ap-run's
// ce_bridge installs one value-level entry (`ErrTbFn`) at import; the
// exported PyErr_*/PyFrame_*/PyCode_* symbols dispatch through it. The
// entry is a tiny value-domain interpreter: every op is a tagged enum
// crossing the boundary as a Rust enum by POINTER (never dereferenced C-
// side — the runtime owns the type), keeping the C ABI fixed while the
// op set grows.
// ===========================================================================

/// One dispatch op. `Value` args/results ride as ap-obj values (the fn
/// signature takes raw `*const Value` / writes `*mut Value`); the runtime
/// owns every dereference. Frame-chain ops carry their payloads inline.
#[derive(Debug, Clone)]
pub enum ErrTbOp {
    /// (frame index from top) -> Value: the runtime's `<frame>` stub value
    /// (the s016 py_frame_stub shape — carries f_code/f_lineno/f_locals).
    MakeFrame(usize),
    /// (qualname, filename, lineno) -> Value: a `<code>` Namespace stub.
    MakeCode(String, String, i64),
    /// (frame rows outermost-first) -> Value: a `<tb>` snapshot value.
    MakeTb(Vec<(String, String, usize)>),
    /// (frame value, attr) -> Option<Value>: f_locals/f_globals/f_lineno
    /// live reads.
    FrameAttr(Value, String),
    /// (frame value, name) -> Option<Value>: a live local by name.
    FrameGetVar(Value, String),
    /// (generator value) -> Option<Value>: gi_code.
    GeneratorCode(Value),
    /// (code value, attr) -> Option<Value>: co_code/co_varnames/... reads.
    CodeAttr(Value, String),
    /// (frame value) -> Option<usize>: the py_frames index a `<frame>`
    /// value represents (None when the value is not a frame).
    FrameIndex(Value),
    /// (exception instance value) -> (class, str(exc)).
    ExcDescribe(Value),
    /// (class name) -> Option<Value>: a real exception instance the way
    /// Python's `except` binding materializes one.
    MakeExceptionInstance(String, String),
    /// (value) -> Option<String>: the CLASS name behind a class-or-
    /// instance value (exception_instance's class or the class itself).
    ClassNameOf(Value),
    /// (value, attr) -> Option<Value>: the runtime attr protocol (the
    /// PyObject_GetAttrString route; user properties resolve).
    GetAttr(Value, String),
}

/// The entry ABI: (op-by-move) -> Result. Success writes the Value result
/// (or Unit for None) into `out` and returns 0; failure returns -1 with
/// the runtime's error state NOT touched (ops are total — they answer
/// Option semantics).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — installed once by ap-run ce_bridge for the errtb op table.
pub type ErrTbFn = unsafe extern "C" fn(op: *const ErrTbOp, out: *mut ErrTbOut) -> c_int;

/// The op result carrier. `Value` for Some(Value); `None_` for None;
/// `Idx` for Option<usize>.
#[derive(Debug, Clone)]
pub enum ErrTbOut {
    Value(Value),
    None_,
    Idx(usize),
    NoIdx,
    /// Buffer seam: success-no-value (structseq register / set ok).
    Unit,
    /// Buffer seam: the flattened bytes-like export (payload Bytes,
    /// readonly, format-or-empty, itemsize, window_start, window_len,
    /// released).
    BufferExportFlat(Value, bool, String, i64, i64, i64, bool),
    /// Weakref seam: the runtime refused an op — the exception CLASS +
    /// message text to set ce-side (the CPython-exact dialect crossed
    /// verbatim; a distinct variant so Value arms never shadow it).
    ErrText(String, String),
}

static ERRTB_FN: OnceLock<ErrTbFn> = OnceLock::new();

/// Install the value-level entry (idempotent, first wins).
pub fn install_errtb(f: ErrTbFn) -> bool {
    ERRTB_FN.set(f).is_ok()
}

fn errtb_fn() -> Option<ErrTbFn> {
    ERRTB_FN.get().copied()
}

/// Run one op; Some(Value) back. Shared unwrapper for every projection.
fn op_value(op: ErrTbOp) -> Option<Value> {
    let f = errtb_fn()?;
    let mut out = ErrTbOut::None_;
    // SAFETY: f is the fn pointer ap-run installed via the install_* OnceLock
    // seam (first-wins, never uninstalled), called with pointers of the exact
    // ABI types, valid for the call's duration; the callee treats op as total.
    let rc = unsafe { (f)(&op, &mut out) };
    if rc != 0 {
        return None;
    }
    match out {
        ErrTbOut::Value(v) => Some(v),
        _ => None,
    }
}

fn op_idx(op: ErrTbOp) -> Option<usize> {
    let f = errtb_fn()?;
    let mut out = ErrTbOut::NoIdx;
    // SAFETY: f is the fn pointer ap-run installed via the install_* OnceLock
    // seam (first-wins, never uninstalled), called with pointers of the exact
    // ABI types, valid for the call's duration; the callee treats op as total.
    let rc = unsafe { (f)(&op, &mut out) };
    if rc != 0 {
        return None;
    }
    match out {
        ErrTbOut::Idx(i) => Some(i),
        _ => None,
    }
}

// --- thin wrappers the exported symbols call ------------------------------

pub fn make_frame_value(idx: usize) -> Option<Value> {
    op_value(ErrTbOp::MakeFrame(idx))
}
pub fn make_code_value(name: &str, file: &str, lineno: i64) -> Option<Value> {
    op_value(ErrTbOp::MakeCode(
        name.to_string(),
        file.to_string(),
        lineno,
    ))
}
pub fn make_tb_value(rows: &[(String, String, usize)]) -> Option<Value> {
    op_value(ErrTbOp::MakeTb(rows.to_vec()))
}
pub fn frame_attr(v: &Value, attr: &str) -> Option<Value> {
    op_value(ErrTbOp::FrameAttr(v.clone(), attr.to_string()))
}
pub fn frame_get_var(v: &Value, name: &str) -> Option<Value> {
    op_value(ErrTbOp::FrameGetVar(v.clone(), name.to_string()))
}
pub fn generator_code(v: &Value) -> Option<Value> {
    op_value(ErrTbOp::GeneratorCode(v.clone()))
}
pub fn code_attr(v: &Value, attr: &str) -> Option<Value> {
    op_value(ErrTbOp::CodeAttr(v.clone(), attr.to_string()))
}
pub fn frame_index(v: &Value) -> Option<usize> {
    op_idx(ErrTbOp::FrameIndex(v.clone()))
}

/// (class, str(exc)) for an exception instance value, via the standard
/// single-Value carrier (a 2-tuple). Falls back to (type name, str) when
/// no runtime is attached.
pub fn exc_describe(v: &Value) -> (String, String) {
    match op_value(ErrTbOp::ExcDescribe(v.clone())) {
        Some(Value::Tuple(t)) => {
            let c = match t.0.first() {
                Some(Value::Str(s)) => s.as_str().to_string(),
                _ => String::new(),
            };
            let x = match t.0.get(1) {
                Some(Value::Str(s)) => s.as_str().to_string(),
                _ => String::new(),
            };
            (c, x)
        }
        _ => {
            let cls = match v {
                Value::Obj(o) => o.name.clone(),
                other => other.type_name().to_string(),
            };
            let text = ap_obj::ops::to_str(v).unwrap_or_default();
            (cls, text)
        }
    }
}

pub fn make_exception_instance(class: &str, text: &str) -> Option<Value> {
    op_value(ErrTbOp::MakeExceptionInstance(
        class.to_string(),
        text.to_string(),
    ))
}

pub fn class_name_of(v: &Value) -> Option<String> {
    match op_value(ErrTbOp::ClassNameOf(v.clone())) {
        Some(Value::Str(s)) => Some(s.as_str().to_string()),
        _ => None,
    }
}

pub fn get_attr(v: &Value, name: &str) -> Option<Value> {
    op_value(ErrTbOp::GetAttr(v.clone(), name.to_string()))
}

// ===========================================================================
// Plan 10 S2 first slice: the buffer-protocol runtime seam. Same
// registered-fn-pointer discipline: ap-run's ce_bridge installs one
// BufferFn at import; the exported PyObject_GetBuffer /
// PyMemoryView_{FromObject,FromMemory,FromBuffer} / PyStructSequence_*
// symbols dispatch through it. Every op is total (Option semantics).
// ===========================================================================

/// One buffer-domain op. Values cross by clone (the ErrTb model).
#[derive(Debug, Clone)]
pub enum BufferOp {
    /// (value) -> Option<(buffer, readonly, format, itemsize, window,
    /// released)>: the runtime's bytes-like export surface (bytes /
    /// bytearray "<data>" / memoryview window), INCLUDING the released
    /// view check (released=true → exporter refuses).
    ///
    /// The tuple rides flattened: (Gc-shape is not Send across the seam —
    /// values cross as plain Value; the runtime answers with
    /// Bytes-backed payloads and plain ints.)
    BufferExport(Value),
    /// (data, start, len, readonly, obj-or-None, format-or-empty,
    /// itemsize) -> Value: mint a runtime memoryview Opaque.
    MakeMemoryview(Value, i64, i64, bool, Option<Value>, String, i64),
    /// (type_name, fields) -> Value: mint a structseq instance over the
    /// Opaque "<fields>/<values>" model.
    MakeStructseq(String, Vec<String>, Vec<Value>),
    /// (value, index, new_value) -> Result<(), String>: structseq SetItem.
    StructseqSetItem(Value, i64, Value),
    /// (value, index) -> Option<Value>: structseq GetItem.
    StructseqGetItem(Value, i64),
    /// (type_name, fields, type_handle-as-usize) -> Result: register a
    /// structseq TYPE (the InitType route).
    StructseqRegister(String, Vec<String>, usize),
}

/// The entry ABI: (op-by-move, out) -> 0 success / -1 no-answer.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — installed once by ap-run ce_bridge for the buffer op table.
pub type BufferFn = unsafe extern "C" fn(op: *const BufferOp, out: *mut ErrTbOut) -> c_int;

static BUFFER_FN: OnceLock<BufferFn> = OnceLock::new();

/// Install the buffer-domain entry (idempotent, first wins).
pub fn install_buffer(f: BufferFn) -> bool {
    BUFFER_FN.set(f).is_ok()
}

fn buffer_fn() -> Option<BufferFn> {
    BUFFER_FN.get().copied()
}

fn op_buf(op: BufferOp) -> Option<ErrTbOut> {
    let f = buffer_fn()?;
    let mut out = ErrTbOut::None_;
    // SAFETY: f is the fn pointer ap-run installed via the install_* OnceLock
    // seam (first-wins, never uninstalled), called with pointers of the exact
    // ABI types, valid for the call's duration; the callee treats op as total.
    let rc = unsafe { (f)(&op, &mut out) };
    if rc != 0 {
        return None;
    }
    Some(out)
}

/// The runtime bytes-like export of a Value: flattened
/// (Bytes-payload, readonly, format-or-empty, itemsize, window_start,
/// window_len, released). None for non-exporters.
pub fn buffer_export_of(v: &Value) -> Option<(Value, bool, String, i64, i64, i64, bool)> {
    match op_buf(BufferOp::BufferExport(v.clone()))? {
        ErrTbOut::BufferExportFlat(b, ro, fmt, isz, start, len, rel) => {
            Some((b, ro, fmt, isz, start, len, rel))
        }
        _ => None,
    }
}

/// Mint a runtime memoryview Opaque Value.
pub fn make_memoryview(
    data: Value,
    start: i64,
    len: i64,
    readonly: bool,
    obj: Option<Value>,
    format: String,
    itemsize: i64,
) -> Value {
    match op_buf(BufferOp::MakeMemoryview(
        data, start, len, readonly, obj, format, itemsize,
    )) {
        Some(ErrTbOut::Value(v)) => v,
        _ => Value::None,
    }
}

/// Mint a structseq instance (the Opaque "<fields>/<values>" model).
pub fn make_structseq_value(tname: &str, fields: &[String], vals: &[Value]) -> Value {
    match op_buf(BufferOp::MakeStructseq(
        tname.to_string(),
        fields.to_vec(),
        vals.to_vec(),
    )) {
        Some(ErrTbOut::Value(v)) => v,
        _ => Value::None,
    }
}

/// structseq SetItem (Err string is the SystemError text on failure).
pub fn structseq_set_item(v: &Value, index: i64, nv: &Value) -> Result<(), String> {
    match op_buf(BufferOp::StructseqSetItem(v.clone(), index, nv.clone())) {
        Some(ErrTbOut::Unit) => Ok(()),
        Some(ErrTbOut::Value(Value::Str(s))) => Err(s.as_str().to_string()),
        _ => Err("structseq set failed".to_string()),
    }
}

/// structseq GetItem (None = out of range).
pub fn structseq_get_item(v: &Value, index: i64) -> Option<Value> {
    match op_buf(BufferOp::StructseqGetItem(v.clone(), index)) {
        Some(ErrTbOut::Value(x)) => Some(x),
        _ => None,
    }
}

/// Register a structseq TYPE (the InitType route): attaches the field list
/// to the type handle's Opaque payload. Err = SystemError text.
pub fn register_structseq_type(
    tname: &str,
    fields: &[String],
    type_handle: crate::state::CeHandle,
) -> Result<(), String> {
    match op_buf(BufferOp::StructseqRegister(
        tname.to_string(),
        fields.to_vec(),
        type_handle as usize,
    )) {
        Some(ErrTbOut::Unit) => Ok(()),
        Some(ErrTbOut::Value(Value::Str(s))) => Err(s.as_str().to_string()),
        _ => Err("structseq register failed".to_string()),
    }
}

// ===========================================================================
// T5 frame-eval introspection seam (fix-t5-frameval). Same registered-
// fn-pointer discipline: ap-run's ce_bridge installs one FrameEvalFn at
// import; the PyEval_*/PyCode_Addr2Line exports in exports_t5small.rs
// dispatch through it. Every op is total (Option semantics); a missing
// runtime (pure unit-test context) degrades to the None arms.
// ===========================================================================

/// One frame-eval domain op.
#[derive(Debug, Clone)]
pub enum FrameEvalOp {
    /// () -> Option<usize>: the INNERMOST py_frames index (the executing
    /// frame CPython's PyEval_GetFrame answers); None when no frame.
    CurrentFrameIdx,
    /// (py_frames index) -> Option<i64>: the frame's Arc<FnDef> registry
    /// key (0 for module frames; None out of range). PyCode_Addr2Line's
    /// code-object -> line-table resolution rides this.
    FrameFnKey(usize),
    /// () -> Value: the ROOT builtins dict (interp.builtins). CPython's
    /// PyEval_GetBuiltins answers the calling frame's f_builtins, which
    /// for module/function frames IS builtins.__dict__ == the root dict.
    RootBuiltins,
    /// () -> Value: a FRESH snapshot dict of the innermost frame's locals
    /// (CPython 3.14 PyEval_GetFrameLocals: new dict per call; module
    /// frames snapshot globals). None when no frame.
    CurrentFrameLocals,
    /// (fn_key, byte_offset) -> Option<i64>: the line for a bytecode
    /// offset over the fn's lowered CodeObject line table (CPython 3.14
    /// dialect: offsets past the code -> -1; before the first entry ->
    /// the first line). None when the fn_key has no lowered body.
    Addr2Line(usize, i64),
}

/// The entry ABI: (op-by-move, out) -> 0 success / -1 no-answer.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — installed once by ap-run ce_bridge for the frame-eval seam.
pub type FrameEvalFn = unsafe extern "C" fn(op: *const FrameEvalOp, out: *mut ErrTbOut) -> c_int;

static FRAME_EVAL_FN: OnceLock<FrameEvalFn> = OnceLock::new();

/// Install the frame-eval entry (idempotent, first wins).
pub fn install_frame_eval(f: FrameEvalFn) -> bool {
    FRAME_EVAL_FN.set(f).is_ok()
}

fn frame_eval_fn() -> Option<FrameEvalFn> {
    FRAME_EVAL_FN.get().copied()
}

fn op_frame_eval(op: FrameEvalOp) -> Option<ErrTbOut> {
    let f = frame_eval_fn()?;
    let mut out = ErrTbOut::None_;
    // SAFETY: f is the fn pointer ap-run installed via the install_* OnceLock
    // seam (first-wins, never uninstalled), called with pointers of the exact
    // ABI types, valid for the call's duration; the callee treats op as total.
    let rc = unsafe { (f)(&op, &mut out) };
    if rc != 0 {
        return None;
    }
    Some(out)
}

/// The innermost executing frame's py_frames index (None when no frame).
pub fn current_frame_idx() -> Option<usize> {
    match op_frame_eval(FrameEvalOp::CurrentFrameIdx) {
        Some(ErrTbOut::Idx(i)) => Some(i),
        _ => None,
    }
}

/// A frame's Arc<FnDef> registry key (None when out of range / no runtime).
pub fn frame_fn_key(idx: usize) -> Option<usize> {
    match op_frame_eval(FrameEvalOp::FrameFnKey(idx)) {
        Some(ErrTbOut::Idx(i)) => Some(i),
        _ => None,
    }
}

/// The root builtins dict Value (None when no runtime attached).
pub fn root_builtins() -> Option<Value> {
    match op_frame_eval(FrameEvalOp::RootBuiltins) {
        Some(ErrTbOut::Value(v)) => Some(v),
        _ => None,
    }
}

/// A fresh snapshot dict of the innermost frame's locals (None when no
/// frame; CPython 3.14 PyEval_GetFrameLocals mints a new dict per call).
pub fn current_frame_locals() -> Option<Value> {
    match op_frame_eval(FrameEvalOp::CurrentFrameLocals) {
        Some(ErrTbOut::Value(v)) => Some(v),
        _ => None,
    }
}

/// The line for `byte_offset` over fn_key's lowered code (None when the
/// fn has no lowered body / no runtime). CPython dialect applied here:
/// offsets past the instruction stream answer -1; offsets before the
/// first line-table entry answer the first recorded line.
pub fn code_addr2line(fn_key: usize, byte_offset: i64) -> Option<i64> {
    match op_frame_eval(FrameEvalOp::Addr2Line(fn_key, byte_offset)) {
        Some(ErrTbOut::Idx(i)) => Some(i as i64),
        Some(ErrTbOut::Value(Value::Int(n))) => n.to_i64(),
        _ => None,
    }
}
