//! Leaf 10.05c (S1 band, item 2): the error/traceback C-API plumbing —
//! PyErr_Format family, PyErr_NormalizeException, ExceptionMatches pair,
//! Fetch/Restore/SetObject/GetRaisedException/SetRaisedException,
//! PyErr_NewException, plus the PyFrame_*/PyCode_*/PyGen_GetCode projection
//! surface.
//!
//! Model (following runtime_ctx's registered-fn-pointer discipline — ap-ce
//! cannot depend on ap-run): the traceback/frame projections need LIVE
//! runtime state (interp.py_frames, the raised exception's __ap_tb__
//! entries), so this module declares ONE context fn-pointer table that
//! ap-run's ce_bridge installs at import time:
//!
//!   frame_query_fn  — resolves the live frame chain: returns
//!                     (frame depth, code-name, co_filename, lineno)
//!                     tuples outermost-first from interp.py_frames.
//!   matches_fn      — the runtime's exception-subclass predicate
//!                     (exc_hier::is_subclass + user-class MRO walk).
//!   newexc_fn       — PyErr_NewException backend: builds a real user
//!                     exception class via classes::dynamic_type.
//!
//! Error state: a NEW thread-local (ERRTB) that carries the exception
//! CLASS NAME, the str value, and the normalized instance Value. The S0
//! err_set/err_take machine in state.rs stays untouched (exports.rs
//! interop contract): PyErr_SetString writes BOTH (ERRTB is the rich
//! view), and the bridge's err_take path keeps working byte-identically.
//! Fetch moves ERRTB -> handles and clears; Restore puts them back.
//!
//! Varargs: Rust cannot declare C varargs fns, so PyErr_Format follows the
//! NEXT-1004 ParseTuple pattern — fixed-arity format-family backends live
//! here (apx_PyErr_Format*), and apx_shim.c carries ONE C varargs
//! dispatcher that reads the format string, fetches va_args, and routes to
//! the matching backend. The exported symbol `PyErr_Format` itself is the
//! C dispatcher (in apx_shim.c, compiled into the ap-ce staticlib).

use std::cell::RefCell;
use std::ffi::{c_char, c_int};
use std::sync::OnceLock;

use ap_obj::value::{PyString, Value};

use crate::ffi_types::PyObjPtr;
use crate::state::{
    ce_newref, err_is_set, err_set, new_handle, py_none, CeHandle, CeKind, CePayload,
};

// ---------------------------------------------------------------------------
// The rich error state (leaf-owned thread-local)
// ---------------------------------------------------------------------------

/// The rich per-thread error state. `set` mirrors state::ErrState's flag;
/// class is the exception CLASS NAME; value_text is str(exc); instance is
/// the normalized instance Value when one was raised (None-Value when the
/// error is class+message shaped).
#[derive(Default)]
pub struct ErrTb {
    pub set: bool,
    pub class: String,
    pub value_text: String,
    pub instance: Option<Value>,
}

thread_local! {
    pub static ERRTB: RefCell<ErrTb> = RefCell::new(ErrTb::default());
}

/// Write BOTH error machines: the S0 machine state.rs reads (err_set) and
/// this leaf's rich ERRTB. Every raise path in this module goes through
/// here; PyErr_SetString (exports.rs) keeps its own err_set call — the
/// bridge converts from err_take, so S0 behavior is unchanged.
pub fn errtb_set(class: &str, msg: impl Into<String>) {
    let msg = msg.into();
    err_set(class, msg.clone());
    ERRTB.with(|e| {
        let mut b = e.borrow_mut();
        // A fresh class+msg raise invalidates any parked instance from a
        // prior SetObject/Restore — a stale strong Value clone here is
        // the cumulative-abort suspect (findings #7).
        *b = ErrTb {
            set: true,
            class: class.to_string(),
            value_text: msg,
            instance: None,
        }
    });
}

/// Write the rich state from a RAISED instance Value (the raise round-trip:
/// the runtime hands us an exception instance object). Also writes the S0
/// machine so a NULL return from a C fn still surfaces the right class.
pub fn errtb_set_instance(v: &Value) {
    let (class, text) = crate::runtime_ctx::exc_describe(v);
    err_set(&class, text.clone());
    // gh #455 FACE 1: park the ORIGINAL instance on the S0 machine too, so
    // the bridge's err_take_full raise path hands `except` the same object
    // (attrs/identity/methods) instead of reminting from (class, msg).
    crate::state::err_park_instance(v);
    ERRTB.with(|e| {
        *e.borrow_mut() = ErrTb {
            set: true,
            class,
            value_text: text,
            instance: Some(v.clone()),
        }
    });
}

/// Take the rich state (Fetch semantics: clears). The S0 machine
/// (state::ErrState — what PyErr_SetString/Occurred and the bridge read)
/// is the AUTHORITY: a Fetch consumes its indicator and adopts its class/
/// msg into the rich view (the instance, when Restore parked one, rides
/// the ERRTB side table keyed by the same raise).
pub fn errtb_take() -> Option<ErrTb> {
    ERRTB.with(|e| {
        let mut b = e.borrow_mut();
        // S0 is authoritative: always consume it first. gh #455: take the
        // FULL state so the original instance parks with the rich view.
        let s0 = crate::state::err_take_full();
        if let Some((class, msg, s0_inst)) = s0 {
            // Rich state matches the S0 indicator only when both are set
            // with the same class (a Restore that parked an instance).
            let instance = if b.set && b.class == class {
                b.instance.take().or(s0_inst)
            } else {
                s0_inst
            };
            *b = ErrTb::default();
            return Some(ErrTb {
                set: true,
                class,
                value_text: msg,
                instance,
            });
        }
        // S0 clear: stale rich state is meaningless — drop it.
        *b = ErrTb::default();
        None
    })
}

/// Put rich state back (Restore semantics). The S0 machine gets re-set so
/// PyErr_Occurred / the bridge's err_take keep seeing the indicator.
pub fn errtb_restore(st: ErrTb) {
    let parked = st.instance.clone();
    if st.set {
        err_set(&st.class, st.value_text.clone());
        // gh #455: a Restore that carries an instance re-parks it on the
        // S0 machine so the bridge's err_take_full sees the SAME object.
        if let Some(v) = parked {
            crate::state::err_park_instance(&v);
        }
    }
    ERRTB.with(|e| *e.borrow_mut() = st);
}

/// Clear rich state (PyErr_Clear route — also clears the S0 machine via
/// state::err_clear, which exports.rs's PyErr_Clear already calls).
pub fn errtb_clear() {
    crate::state::err_clear();
    ERRTB.with(|e| *e.borrow_mut() = ErrTb::default());
}

/// The rich view of the CURRENT error (peek; does not clear). Used by
/// PyErr_Occurred's class-name surface and the tb projections.
pub fn errtb_peek() -> Option<(String, String)> {
    ERRTB.with(|e| {
        let b = e.borrow();
        if b.set {
            Some((b.class.clone(), b.value_text.clone()))
        } else {
            None
        }
    })
}

// ---------------------------------------------------------------------------
// The registered runtime-context fns (ap-run installs at first ce dispatch)
// ---------------------------------------------------------------------------

/// One live frame row: (code name/qualname, co_filename, lineno, f_lasti).
pub type FrameRow = (String, String, i64, i64);

/// Resolve the live Python frame chain, OUTERMOST FIRST
/// (interp.py_frames order; sys._getframe(0) = the LAST row). The callee
/// APPENDS rows into the caller's spare capacity via [`fill_frame_buf`];
/// it must never drop the (uninitialized / stale) destination slots.
pub type FrameQueryFn = fn(rows: &mut Vec<FrameRow>) -> c_int;

/// Append `rows` into `buf`'s SPARE CAPACITY (the caller sizes `buf` with
/// `Vec::with_capacity`). `Vec::extend` writes into spare capacity WITHOUT
/// dropping the destination bytes, so this never runs drop glue on the
/// uninitialized (or stale, post-`clear`) slot contents. G8 (bughunt
/// fixwave): the old frame-buffer fill assigned through a raw pointer
/// (`*out.rows.add(i) = r`) into uninitialized slots — FrameRow carries
/// String drop glue, so that was UB (drop of garbage bytes -> invalid free).
/// Returns the number of rows appended.
pub fn fill_frame_buf(buf: &mut Vec<FrameRow>, rows: Vec<FrameRow>) -> usize {
    let start = buf.len();
    let room = buf.capacity().saturating_sub(buf.len());
    buf.extend(rows.into_iter().take(room));
    buf.len() - start
}

/// Exception-subclass predicate: (raised class name, target class name) ->
/// 1 when `raised` IS `target` or derives from it per the runtime's
/// subclass semantics (builtin tree + user-class MRO edges).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — the errtb table calls it on interned class-name strings only.
pub type MatchesFn = unsafe extern "C" fn(*const c_char, *const c_char) -> c_int;

/// PyErr_NewException backend: (dotted name, base class name-or-NULL,
/// members json-or-NULL) -> the new class as a runtime Value parked in
/// value_map under the returned key (usize::MAX on failure).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — the errtb factory table calls it with static NUL-terminated names.
pub type NewExcFn = unsafe extern "C" fn(*const c_char, *const c_char, *const c_char) -> usize;

/// Describe an exception instance Value: (class, str(exc)) — used by
/// errtb_set_instance. Implemented as a small ABI over the runtime.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — the errtb describe path calls it on live Value pointers.
pub type DescribeFn = unsafe extern "C" fn(*const Value, *mut Value, *mut Value) -> c_int;

static FRAME_QUERY: OnceLock<FrameQueryFn> = OnceLock::new();
static MATCHES: OnceLock<MatchesFn> = OnceLock::new();
static NEWEXC: OnceLock<NewExcFn> = OnceLock::new();

pub fn install_frame_query(f: FrameQueryFn) -> bool {
    FRAME_QUERY.set(f).is_ok()
}
pub fn install_matches(f: MatchesFn) -> bool {
    MATCHES.set(f).is_ok()
}
pub fn install_newexc(f: NewExcFn) -> bool {
    NEWEXC.set(f).is_ok()
}

fn frame_query_fn() -> Option<FrameQueryFn> {
    FRAME_QUERY.get().copied()
}
fn matches_fn() -> Option<MatchesFn> {
    MATCHES.get().copied()
}
fn newexc_fn() -> Option<NewExcFn> {
    NEWEXC.get().copied()
}

/// Snapshot the live frame chain into a fresh Vec (None when no runtime /
/// no frames). Rows outermost-first, matching interp.py_frames order.
pub fn frame_rows() -> Option<Vec<FrameRow>> {
    let f = frame_query_fn()?;
    const CAP: usize = 256;
    // G8 (bughunt 2026-11-28): WARNING to the callee — this is spare capacity,
    // i.e. UNINITIALISED FrameRow slots (len 0). The query MUST move rows in
    // with std::ptr::write (ap-run's runtime_frame_query does); a plain
    // assignment would drop the garbage slot and free an unallocated pointer.
    let mut storage: Vec<FrameRow> = Vec::with_capacity(CAP);
    // The callee appends into the spare capacity via fill_frame_buf, which
    // writes WITHOUT dropping the (uninitialized) slots — never construct a
    // &mut to uninit FrameRow bytes (G8). Clamp to CAP afterwards.
    let _ = (f)(&mut storage);
    if storage.len() > CAP {
        storage.truncate(CAP);
    }
    Some(storage)
}

/// Runtime subclass check by NAME with the registered predicate; falls
/// back to state.rs's class-name equality when no runtime is attached.
pub fn runtime_matches(raised: &str, target: &str) -> bool {
    if raised == target {
        return true;
    }
    if let Some(f) = matches_fn() {
        let r = std::ffi::CString::new(raised).unwrap_or_default();
        let t = std::ffi::CString::new(target).unwrap_or_default();
        // SAFETY: f is the matches fn ap-run installed (MatchesFn ABI); r and t
        let ok = unsafe { (f)(r.as_ptr(), t.as_ptr()) };
        return ok != 0;
    }
    // No runtime attached (pure unit-test context): exact match only.
    false
}

// ---------------------------------------------------------------------------
// PyErr_Format family (the fixed-arity backends; `PyErr_Format` itself is
// the C varargs dispatcher in apx_shim.c routing here per format char).
// ---------------------------------------------------------------------------

/// PyErr_Format with an argument object under %S / %s(str() form) —
/// msg pre-rendered by the shim; class from the token handle.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_PyErr_Format_1`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// exc: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// msg: NUL-terminated C string(s); the CPython contract supplies them non-null.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn apx_PyErr_Format_1(exc: PyObjPtr, msg: *const c_char) -> PyObjPtr {
    apx_PyErr_Format_s(exc, msg)
}

/// Backend: class token + fully-rendered message (the shim renders the
/// format string from its va_args; %S/%s/%d/%zd/... resolve C-side).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_PyErr_Format_s`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// exc: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// msg: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn apx_PyErr_Format_s(exc: PyObjPtr, msg: *const c_char) -> PyObjPtr {
    let m = if msg.is_null() {
        "".to_string()
    } else {
        std::ffi::CStr::from_ptr(msg).to_string_lossy().into_owned()
    };
    // gh #600 R90 — the RAISE-MOMENT census (TRANSIENT, strip at merge):
    // FromSpec_int's unaligned-strided raise @0xd7908 renders through this
    // export. The numpy-side caller writes the FromSpec_int STACK spec
    // address into the process global below (a one-instruction store at
    // the raise seam is not available in-image; instead the census hook
    // in the shim's %s converter... actually the stack address is NOT
    // recoverable from this export — dump only the message + the static
    // band state at the exact raise moment).
    if m.contains("Must provide unaligned strided inner loop") {
        // gh #600 R91 — the RAISE-SEAM TRACE (the IsSubtype seam does
        // not cross in the all-faces posture — this hook fires in every
        // posture at the exact raise). Full broken-block state + the
        // datetime static + the cell, the watchpoint-anchor data.
        crate::r91_note_face::note_broken_block();
        crate::r90_census_face::run();
        crate::r90_census_face::run_stack(0, &m);
    }
    let class = exception_class_of_token(exc);
    errtb_set(&class, m);
    std::ptr::null_mut()
}

/// The exception CLASS NAME behind a PyExc_* token handle (a Str handle
/// carrying the class name per the S0 convention; a real class Value
/// (Opaque) reads its object name).
// SAFETY: callers pass exc as a live minted ce handle (PyExc_* token or Opaque) or null
// (handled below); the payload RefCell borrow is short (worker-serialization protocol).
unsafe fn exception_class_of_token(exc: PyObjPtr) -> String {
    if exc.is_null() {
        return "Exception".to_string();
    }
    let h = exc as CeHandle;
    // T5-CPPFN round-2: the layout-backed exception-class blocks (the
    // py_exc_class face) are NOT CeObjects — read the tp_name word directly.
    if crate::state::is_funcrec_block(h) {
        // SAFETY: a minted exc-class block: tp_name@0x18 is the leaked
        // class-name C string (bounded scan).
        let tp = unsafe { std::ptr::read_unaligned((h as usize + 0x18) as *const usize) };
        if tp >= 0x1000 {
            // SAFETY: tp_name is the mint's leaked NUL-terminated string.
            return unsafe { std::ffi::CStr::from_ptr(tp as *const std::ffi::c_char) }
                .to_string_lossy()
                .into_owned();
        }
        return "Exception".to_string();
    }
    // gh #455 FACE 1: a Python-defined class passed to PyErr_SetObject is a
    // Type-TOKEN/heaptype BLOCK face (from_value's UserClass mint) — NOT a
    // CeObject at its raw address. The old fallthrough reinterpreted the
    // block's words as a payload and answered "Exception", so the
    // SetObject class-patch OVERWROTE the real class. Route the block face
    // through to_value (the block_class_values cache answers the ORIGINAL
    // runtime class Value) and ask the runtime for its class name.
    if crate::state::is_type_token(h) || crate::state::is_heaptype_block(h) {
        if let Some(val) = crate::value_conv::to_value(h) {
            if let Some(name) = crate::runtime_ctx::class_name_of(&val) {
                if !name.is_empty() {
                    return name;
                }
            }
        }
        return "Exception".to_string();
    }
    let o = &*h;
    let decoded = match o.payload.borrow().as_ref() {
        Some(CePayload::Str(s)) => Some(s.clone()),
        Some(CePayload::Opaque(v)) => {
            let val = Value::Obj(v.clone());
            crate::runtime_ctx::class_name_of(&val)
        }
        _ => None,
    };
    let _ = o;
    decoded.unwrap_or_else(|| {
        // Fall back to the payload kind name (a Type handle named the
        // class; an unrecognized shape degrades to Exception — recorded).
        // T5-RELSGV: kind recovery via the payload (the ob_type word is a
        // layout-cell address now).
        match o.payload.borrow().as_ref() {
            Some(CePayload::Str(_)) => "Exception".to_string(),
            _ => "Exception".to_string(),
        }
    })
}

// ---------------------------------------------------------------------------
// PyErr_ExceptionMatches / PyErr_GivenExceptionMatches
// ---------------------------------------------------------------------------

/// PyErr_ExceptionMatches(exc): match the CURRENT error against a class.
/// The S0 machine is the single raise-side authority (PyErr_SetString and
/// the PyErr_Format backend both write it) — its class is what matches.
/// The ERRTB instance only refines GivenExceptionMatches (explicit
/// instance argument); ExceptionMatches is a pure class-pair check.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_ExceptionMatches`
/// must uphold the CPython contract this symbol implements.
/// exc: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_ExceptionMatches(exc: PyObjPtr) -> c_int {
    if !err_is_set() {
        return 0;
    }
    // Read the S0 class WITHOUT consuming (take + re-set is atomic here —
    // single-threaded mutator, per the S0 thread contract).
    let raised = match crate::state::err_take() {
        Some((class, msg)) => {
            crate::state::err_set(&class, msg);
            class
        }
        None => return 0,
    };
    let target = exception_class_of_token(exc);
    runtime_matches(&raised, &target) as c_int
}

/// PyErr_GivenExceptionMatches(given, exc): match an EXPLICIT exception
/// class-or-instance against a class. `given` may be a class token
/// (Str/Opaque class) or an instance (Opaque exception instance).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_GivenExceptionMatches`
/// must uphold the CPython contract this symbol implements.
/// given, exc: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through class_name_of, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_GivenExceptionMatches(given: PyObjPtr, exc: PyObjPtr) -> c_int {
    if given.is_null() || exc.is_null() {
        return 0;
    }
    let h = given as CeHandle;
    let o = &*h;
    let given_class = match o.payload.borrow().as_ref() {
        // Class token: the class name directly.
        Some(CePayload::Str(s)) => s.clone(),
        // Instance or class Value: resolve through the runtime's
        // instance->class mapping (Opaque arm; fall back to the name).
        Some(CePayload::Opaque(v)) => {
            let val = Value::Obj(v.clone());
            match crate::runtime_ctx::class_name_of(&val) {
                Some(cn) => cn,
                None => v.name.clone(),
            }
        }
        _ => {
            errtb_set(
                "SystemError",
                "PyErr_GivenExceptionMatches: non-exception argument",
            );
            return -1;
        }
    };
    let target = exception_class_of_token(exc);
    runtime_matches(&given_class, &target) as c_int
}

// ---------------------------------------------------------------------------
// PyErr_Fetch / PyErr_Restore / PyErr_SetObject / raisedException pair
// ---------------------------------------------------------------------------

/// PyErr_Fetch(exc, val, tb): MOVES the error into the three slots (new
/// references) and clears the indicator. Value = str(exc) handle when the
/// error was class+message shaped, else the normalized instance. The tb
/// slot gets the frame chain snapshot encoded as an opaque FrameRow-list
/// handle (CPython hands a traceback object; our snapshot is what the
/// projections below read — honest about the shape: a `<tb>` marker).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_Fetch`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_Fetch(
    exc_out: *mut PyObjPtr,
    val_out: *mut PyObjPtr,
    tb_out: *mut PyObjPtr,
) {
    let st = errtb_take();
    let Some(st) = st else {
        if !exc_out.is_null() {
            *exc_out = std::ptr::null_mut();
        }
        if !val_out.is_null() {
            *val_out = std::ptr::null_mut();
        }
        if !tb_out.is_null() {
            *tb_out = std::ptr::null_mut();
        }
        return;
    };
    // The class token (a Str handle carrying the class name — the same
    // shape PyExc_* tokens have, so Restore/Fetch round-trips).
    // T5-CPPFN round-2: the CLASS slot is a real CLASS object to C
    // consumers (pybind's obj_class_name walks Py_TYPE->tp_name right
    // after Fetch) — the layout-backed exception-class block, not a
    // CeKind::Str token (whose ob_type discriminant derefs as a pointer).
    let exc_h = crate::exports_pyfunc::exc_class_block(&st.class.clone());
    // The value: prefer the raised instance; a class+msg error renders
    // str(exc) (the message) per CPython's val = str-shaped instance.
    let val_h = match &st.instance {
        Some(v) => crate::state::from_value(v),
        None => new_handle(CeKind::Str, CePayload::Str(st.value_text.clone())),
    };
    // The tb slot: None (the tb snapshot is NOT parked here — a fresh
    // Namespace value per Fetch raced the GC in the double-Fetch repro,
    // p_e/p_d; CPython permits tb=NULL in Restore, and the projections
    // read the LIVE frame chain rather than a parked snapshot).
    let tb_h = py_none();
    ce_newref(exc_h);
    ce_newref(val_h);
    ce_newref(tb_h);
    if !exc_out.is_null() {
        *exc_out = exc_h as PyObjPtr;
    }
    if !val_out.is_null() {
        *val_out = val_h as PyObjPtr;
    }
    if !tb_out.is_null() {
        *tb_out = tb_h as PyObjPtr;
    }
}

/// PyErr_Restore(exc, val, tb): moves the three back INTO the indicator.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_Restore`
/// must uphold the CPython contract this symbol implements.
/// exc, val, tb: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_Restore(exc: PyObjPtr, val: PyObjPtr, tb: PyObjPtr) {
    let _ = tb; // accepted for ABI shape; our indicator keeps no tb slot
    if exc.is_null() {
        errtb_clear();
        return;
    }
    let class = exception_class_of_token(exc);
    // Value: an instance Value when the val slot carried one; otherwise
    // str() of the val handle (the message text).
    let v = val as CeHandle;
    if v.is_null() {
        errtb_set(&class, "");
        return;
    }
    let o = &*v;
    // G5: the payload is read under a SHORT guard and the decision carried
    // out of it — the fallback arm calls `to_value(v)` on this SAME handle,
    // which would re-enter the payload lock (read-under-read on one thread
    // is a hazard the moment a writer queues on the handle).
    enum Decide {
        Instance(ap_obj::int::Gc<ap_obj::object::PyObject>),
        Text(String),
        Other,
    }
    let decided = match o.payload.borrow().as_ref() {
        Some(CePayload::Opaque(v)) => Decide::Instance(v.clone()),
        Some(CePayload::Str(s)) => Decide::Text(s.clone()),
        _ => Decide::Other,
    };
    match decided {
        Decide::Instance(obj) => {
            // Exception instance round-trip: rich state carries it.
            errtb_set_instance(&Value::Obj(obj));
            // errtb_set_instance derived class/str from the instance; but
            // the EXC slot's class is authoritative when it names a builtin
            // token (the instance arm of CPython's Restore keeps type(exc)).
            errtb_patch_class(&class);
        }
        Decide::Text(s) => errtb_set(&class, s),
        Decide::Other => {
            let text = crate::value_conv::to_value(v)
                .map(|vv| ap_obj::ops::to_str(&vv).unwrap_or_default())
                .unwrap_or_default();
            errtb_set(&class, text);
        }
    }
}

/// Patch ONLY the class name in the rich state (Restore's type-slot wins
/// over the instance-derived class, matching CPython PyErr_Restore).
fn errtb_patch_class(class: &str) {
    ERRTB.with(|e| {
        let mut b = e.borrow_mut();
        if b.set {
            b.class = class.to_string();
        }
    });
    // Mirror into the S0 machine (err_set overwrites wholesale; re-set with
    // the current text under the new class). gh #455: err_set clears the
    // parked instance, so re-park the ERRTB's instance right after — a
    // SetObject class-patch keeps the ORIGINAL object for the bridge.
    let parked = ERRTB.with(|e| e.borrow().instance.clone());
    if let Some((_, text)) = errtb_peek() {
        err_set(class, text);
        if let Some(v) = parked {
            crate::state::err_park_instance(&v);
        }
    }
}

/// PyErr_NormalizeException(exc, val, tb): normalize a (class, value, tb)
/// triple so val IS a real exception instance. Our raise path already
/// normalizes (the rich error state carries the instance when one was
/// raised), so this materializes the instance when the val slot is a bare
/// message and passes the class through — CPython semantics for the
/// normalized shape. NULL slots pass through untouched.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_NormalizeException`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_NormalizeException(
    exc: *mut PyObjPtr,
    val: *mut PyObjPtr,
    _tb: *mut PyObjPtr,
) {
    if exc.is_null() || val.is_null() {
        return;
    }
    let e = *exc;
    let v = *val;
    if e.is_null() {
        return;
    }
    // gh #421 D2: normalize per CPython's normalize_exception semantics,
    // all three probe shapes:
    //   plain  — SetString(ValueError,"plain") -> Fetch (val = the message
    //            str) -> Normalize materializes a ValueError instance whose
    //            str() IS "plain";
    //   mismatch — a TypeError instance parked under a ValueError class:
    //            CPython REPLACES it with a fresh ValueError instance whose
    //            message is str(old) ("type-msg" — probed: cls stays
    //            ValueError, val str = "type-msg");
    //   intval — SetObject(ValueError, 33): Fetch carried the str form
    //            ("33"), Normalize materializes ValueError("33").
    // The class slot stays whatever the exc slot carries (the exc-class
    // block; CPython keeps type(exc) — the MISMATCHED instance's own class
    // does NOT win).
    let v_h = v as CeHandle;
    if !v_h.is_null() {
        // SAFETY: h is non-null (checked above) and a live minted ce handle
        // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
        // borrow is short (worker-serialization protocol, the markers.rs claim).
        let inst_payload = unsafe {
            match (&*v_h).payload.borrow().as_ref() {
                Some(CePayload::Opaque(v)) => Some(v.clone()),
                _ => None,
            }
        };
        if let Some(obj) = inst_payload {
            // An instance rides the slot. Is it an instance OF the exc
            // class? (name match — the runtime exc hierarchy's class name;
            // a subclass instance normalizes to itself per CPython's
            // isinstance check, and our name-level probe is the ce-tier
            // contract: builtin exc instances carry the class name.)
            let class = exception_class_of_token(e);
            let (inst_class, inst_text) = crate::runtime_ctx::exc_describe(&Value::Obj(obj));
            if inst_class == class {
                // Already normalized (the instance IS of the class):
                // pass through unchanged.
                return;
            }
            // Mismatched instance: re-instantiate under the exc class with
            // str(old) as the message (the probed CPython shape).
            let Some(inst) = crate::runtime_ctx::make_exception_instance(&class, &inst_text) else {
                return; // No runtime: leave the triple as-is.
            };
            let new_v = crate::state::from_value(&inst);
            ce_newref(new_v);
            *val = new_v as PyObjPtr;
            return;
        }
    }
    // Bare value (the message str, an int, ...): materialize the instance
    // (class + str(val)).
    let class = exception_class_of_token(e);
    let text = if v_h.is_null() {
        String::new()
    } else {
        crate::value_conv::to_value(v_h)
            .map(|vv| ap_obj::ops::to_str(&vv).unwrap_or_default())
            .unwrap_or_default()
    };
    let Some(inst) = crate::runtime_ctx::make_exception_instance(&class, &text) else {
        // No runtime: leave the triple as-is (honest degradation).
        return;
    };
    let new_v = crate::state::from_value(&inst);
    ce_newref(new_v);
    *val = new_v as PyObjPtr;
}

/// PyErr_SetObject(exc, value): raise with an EXPLICIT value object.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_SetObject`
/// must uphold the CPython contract this symbol implements.
/// exc, value: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_SetObject(exc: PyObjPtr, value: PyObjPtr) {
    let class = exception_class_of_token(exc);
    if value.is_null() {
        // CPython: value NULL => bare class raise (empty message).
        errtb_set(&class, "");
        return;
    }
    let v = value as CeHandle;
    let o = &*v;
    // G5: decision out of a SHORT read guard; `to_value(v)` in the fallback
    // re-enters this handle's payload lock.
    enum Decide {
        Instance(ap_obj::int::Gc<ap_obj::object::PyObject>),
        Text(String),
        Other,
    }
    let decided = match o.payload.borrow().as_ref() {
        // Exception instance (or any runtime object): carry it faithfully.
        Some(CePayload::Opaque(v)) => Decide::Instance(v.clone()),
        Some(CePayload::Str(s)) => Decide::Text(s.clone()),
        Some(CePayload::Int(i)) => Decide::Text(i.to_string_raw()),
        _ => Decide::Other,
    };
    match decided {
        // gh #421 D2 (mismatch): CPython's SetObject keeps the CLASS SLOT
        // from the exc argument — the instance only fills the value slot.
        // errtb_set_instance derives the class from the instance (the
        // Python-raise shape), so a TypeError instance parked under
        // SetObject(ValueError, inst) leaked cls=TypeError into Fetch's
        // class token. Patch the class back (Restore's type-slot-wins
        // rule, which PyErr_SetObject shares).
        Decide::Instance(obj) => {
            errtb_set_instance(&Value::Obj(obj));
            errtb_patch_class(&class);
        }
        Decide::Text(t) => errtb_set(&class, t),
        Decide::Other => {
            let text = crate::value_conv::to_value(v)
                .map(|vv| ap_obj::ops::to_str(&vv).unwrap_or_default())
                .unwrap_or_default();
            errtb_set(&class, text);
        }
    }
}

/// PyErr_GetRaisedException(): MOVES the current error into a single
/// exception-instance handle (or NULL when no error). CPython 3.14 form.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_GetRaisedException`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_GetRaisedException() -> PyObjPtr {
    let st = errtb_take();
    let Some(st) = st else {
        return std::ptr::null_mut();
    };
    match st.instance {
        Some(v) => crate::state::from_value(&v) as PyObjPtr,
        None => {
            // Materialize an exception instance the same shape Python's
            // `except` binding sees (class name + args=(str,)).
            match crate::runtime_ctx::make_exception_instance(&st.class, &st.value_text) {
                Some(v) => crate::state::from_value(&v) as PyObjPtr,
                None => new_handle(CeKind::Str, CePayload::Str(st.value_text)) as PyObjPtr,
            }
        }
    }
}

/// PyErr_SetRaisedException(exc): set the indicator FROM an exception
/// instance handle (the inverse of Get). NULL clears.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_SetRaisedException`
/// must uphold the CPython contract this symbol implements.
/// exc: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyErr_SetRaisedException(exc: PyObjPtr) {
    if exc.is_null() {
        errtb_clear();
        return;
    }
    let v = exc as CeHandle;
    let o = &*v;
    // G5: decision out of a SHORT read guard (see PyErr_SetObject).
    let instance = match o.payload.borrow().as_ref() {
        Some(CePayload::Opaque(v)) => Some(v.clone()),
        _ => None,
    };
    match instance {
        Some(obj) => errtb_set_instance(&Value::Obj(obj)),
        None => {
            // Non-Opaque handles (Str value etc.) degrade to a class+text
            // raise under the runtime's generic Exception — recorded as a
            // finding (SetRaisedException contracts an instance).
            let text = crate::value_conv::to_value(v)
                .map(|vv| ap_obj::ops::to_str(&vv).unwrap_or_default())
                .unwrap_or_default();
            errtb_set("Exception", text);
        }
    }
}

// ---------------------------------------------------------------------------
// PyErr_NewException (+ WithDoc)
// ---------------------------------------------------------------------------

/// PyErr_NewException(name, base, dict): create a REAL exception class via
/// the runtime's dynamic_type (a UserClass with is_exception). Returns a
/// faithful Opaque handle carrying the class Value.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_NewException`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_NewException(
    name: *const c_char,
    base: PyObjPtr,
    dict: PyObjPtr,
) -> PyObjPtr {
    let h = new_exception_impl(name, base, std::ptr::null());
    // Plan 10.04: honor the class-dict param (CPython semantics — the
    // pydantic shim's PydanticCustomError.type/.message methods ride it).
    if !h.is_null() && !dict.is_null() {
        if let Some(ap_obj::value::Value::Dict(d)) = crate::value_conv::to_value(dict as CeHandle) {
            if let Some(ap_obj::value::Value::Obj(o)) = crate::value_conv::to_value(h as CeHandle) {
                if o.kind == ap_obj::ObjKind::UserClass {
                    if let Some(t) = o
                        .class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone()
                    {
                        for (k, v) in d.items() {
                            let _ = t.dict.set(k, v);
                        }
                    }
                }
            }
        }
    }
    h
}

/// PyErr_NewExceptionWithDoc(name, doc, base, dict): doc lands in the
/// class __doc__ (kept: CPython semantics — visible via help()/__doc__).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyErr_NewExceptionWithDoc`
/// must uphold the CPython contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn PyErr_NewExceptionWithDoc(
    name: *const c_char,
    doc: *const c_char,
    base: PyObjPtr,
    _dict: PyObjPtr,
) -> PyObjPtr {
    new_exception_impl(name, base, doc)
}

// SAFETY: name is NULL (handled) or a caller-supplied NUL-terminated C string per the
// PyErr_NewException contract; base/doc are live minted ce handles or null.
unsafe fn new_exception_impl(name: *const c_char, base: PyObjPtr, doc: *const c_char) -> PyObjPtr {
    if name.is_null() {
        errtb_set("SystemError", "PyErr_NewException: NULL name");
        return std::ptr::null_mut();
    }
    let full = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    // The DOTTED name rides the class identity (CPython repr <class
    // 'errtb.custom'>) — pass it through whole; the runtime carries it as
    // the class payload's name.
    let bare = full.clone();
    let base_class = if base.is_null() {
        "Exception".to_string()
    } else {
        exception_class_of_token(base)
    };
    match newexc_fn() {
        Some(f) => {
            let n = std::ffi::CString::new(bare.clone()).unwrap_or_default();
            let b = std::ffi::CString::new(base_class).unwrap_or_default();
            let d = if doc.is_null() {
                std::ffi::CString::new("").unwrap_or_default()
            } else {
                std::ffi::CString::new(std::ffi::CStr::from_ptr(doc).to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            // SAFETY: f is the newexc fn ap-run installed (NewExcFn ABI); the three
            let key = unsafe { (f)(n.as_ptr(), b.as_ptr(), d.as_ptr()) };
            if key == usize::MAX {
                // Error state set by the runtime side.
                return std::ptr::null_mut();
            }
            match crate::value_map::take_runtime_value(key) {
                // G6 (bughunt 2026-11-28): hand the class back as a FAITHFUL
                // Opaque handle. `from_value` reverse-resolves a UserClass by
                // NAME through slots::spec_index_for_class_name, so a dynamic
                // class whose bare name collided with a PyType_FromSpec type
                // came back as THAT type — a class with is_exception=false,
                // which made `except <returned class>` raise "catching classes
                // that do not inherit from BaseException is not allowed"
                // (shape A). The handle now carries the exception class itself.
                Some(ap_obj::value::Value::Obj(o)) => {
                    crate::state::new_handle(CeKind::Opaque, CePayload::Opaque(o)) as PyObjPtr
                }
                Some(v) => crate::state::from_value(&v) as PyObjPtr,
                None => {
                    errtb_set("SystemError", "PyErr_NewException: class value lost");
                    std::ptr::null_mut()
                }
            }
        }
        None => {
            errtb_set(
                "SystemError",
                "PyErr_NewException: no runtime attached (extension used outside ap-run)",
            );
            std::ptr::null_mut()
        }
    }
}

// ---------------------------------------------------------------------------
// Frame / code projections
// ---------------------------------------------------------------------------

/// A `<code>` marker handle for frame row `row` (co_name/co_filename/
/// co_firstlineno set; CPython spelling via apx_TypeName-compatible
/// naming stays in the header — this handle reads as Namespace "<code>").
fn code_handle_for(row: &FrameRow) -> PyObjPtr {
    let v = crate::runtime_ctx::make_code_value(&row.0, &row.1, row.2);
    match v {
        Some(v) => {
            let h = crate::state::from_value(&v);
            // Frame-eval seam (fix-t5-frameval, restored from the frameval
            // leaf): stamp the frame row's Arc<FnDef> registry key onto the
            // code handle so PyCode_Addr2Line resolves the line table. The
            // runtime_frame_query fill carries the fn key in the row's
            // f_lasti slot (row.3, previously a constant -1); >0 marks a
            // function frame.
            if row.3 > 0 {
                let key = ap_obj::Int::from_i64(row.3);
                // SAFETY: h is a live cached code handle (minted by this fn's own path);
                // the in-block comment pins the deref + short borrow.
                if let Some(CePayload::Opaque(o)) = unsafe {
                    let ptr = h as CeHandle;
                    // SAFETY: h is a live minted ce handle (Box::into_raw'd,
                    // never freed); short payload borrow (worker-serialization
                    // protocol, the markers.rs claim).
                    (&*ptr).payload.borrow().as_ref()
                } {
                    let _ = o.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        ap_obj::value::Value::Str(ap_obj::value::PyString::new("__ap_fn_key__")),
                        ap_obj::value::Value::Int(key),
                    );
                }
            }
            h as PyObjPtr
        }
        None => std::ptr::null_mut(),
    }
}

/// A `<frame>` handle for the live frame at py_frames index `idx`.
fn frame_handle_for(idx: usize) -> PyObjPtr {
    match crate::runtime_ctx::make_frame_value(idx) {
        Some(v) => crate::state::from_value(&v) as PyObjPtr,
        None => std::ptr::null_mut(),
    }
}

/// The traceback-snapshot handle: a runtime `<tb>` Namespace value
/// carrying the live frame chain (tb_frames-shaped tuples under the
/// "__ap_tb__" attr; CPython's tb object is itself a chain — ours is a
/// flat snapshot, honest about the shape).
fn tb_snapshot_handle() -> CeHandle {
    let rows = frame_rows().unwrap_or_default();
    match crate::runtime_ctx::make_tb_value(
        &rows
            .iter()
            .map(|(q, f, l, _)| (q.clone(), f.clone(), *l as usize))
            .collect::<Vec<_>>(),
    ) {
        Some(v) => crate::state::from_value(&v),
        None => py_none(),
    }
}

/// PyFrame_GetCode(frame) -> strong ref. Our `<frame>` handles carry the
/// py_frames index (slice_parts[0], the s016 shape; the index is the
/// OUTERMOST-FIRST array position — the same convention frame_rows()
/// snapshots in), so the code row is the DIRECT read.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetCode`
/// must uphold the CPython contract this symbol implements.
/// frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through frame_index_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetCode(frame: PyObjPtr) -> PyObjPtr {
    let Some(idx) = frame_index_of(frame) else {
        return std::ptr::null_mut();
    };
    match frame_rows() {
        Some(rows) if idx < rows.len() => code_handle_for(&rows[idx]),
        _ => std::ptr::null_mut(),
    }
}

/// PyFrame_GetBack(frame) -> the frame one level out (new ref; NULL at
/// the outermost).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetBack`
/// must uphold the CPython contract this symbol implements.
/// frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through frame_index_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetBack(frame: PyObjPtr) -> PyObjPtr {
    let Some(idx) = frame_index_of(frame) else {
        return std::ptr::null_mut();
    };
    if idx == 0 {
        return std::ptr::null_mut();
    }
    frame_handle_for(idx - 1)
}

/// PyFrame_GetLocals/Globals/Builtins: dict handles from the live frame
/// (locals for module frames IS globals — the runtime's own convention).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetLocals`
/// must uphold the CPython contract this symbol implements.
/// frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetLocals(frame: PyObjPtr) -> PyObjPtr {
    frame_dict_attr(frame, "f_locals")
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetGlobals`
/// must uphold the CPython contract this symbol implements.
/// frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetGlobals(frame: PyObjPtr) -> PyObjPtr {
    frame_dict_attr(frame, "f_globals")
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetBuiltins`
/// must uphold the CPython contract this symbol implements.
/// frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetBuiltins(frame: PyObjPtr) -> PyObjPtr {
    // The builtins dict surface: our runtime resolves builtins through the
    // global namespace chain; CPython exposes a dedicated dict. Honest
    // projection: the module globals (where our builtin lookups land).
    frame_dict_attr(frame, "f_globals")
}

fn frame_dict_attr(frame: PyObjPtr, attr: &str) -> PyObjPtr {
    let h = frame as CeHandle;
    if h.is_null() {
        return std::ptr::null_mut();
    }
    match crate::state::opaque_object(h) {
        Some(v) => match crate::runtime_ctx::frame_attr(&Value::Obj(v), attr) {
            Some(av) => crate::state::from_value(&av) as PyObjPtr,
            None => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

/// PyFrame_GetGenerator(frame): NULL on S1 (our frame chain carries no
/// generator back-pointer; recorded finding, not a lying stub).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetGenerator`
/// must uphold the CPython contract this symbol implements.
/// _frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetGenerator(_frame: PyObjPtr) -> PyObjPtr {
    std::ptr::null_mut()
}

/// PyFrame_GetLasti(frame): -1 (our frames carry statement granularity,
/// not instruction offsets; CPython's own default for entry frames).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetLasti`
/// must uphold the CPython contract this symbol implements.
/// _frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetLasti(_frame: PyObjPtr) -> c_int {
    -1
}

/// PyFrame_GetLineNumber(frame): the frame's live line cell.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetLineNumber`
/// must uphold the CPython contract this symbol implements.
/// frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetLineNumber(frame: PyObjPtr) -> c_int {
    let h = frame as CeHandle;
    if h.is_null() {
        return -1;
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe {
        let o = &*h;
        if let Some(CePayload::Opaque(v)) = o.payload.borrow().as_ref() {
            if let Some(av) = crate::runtime_ctx::frame_attr(&Value::Obj(v.clone()), "f_lineno") {
                if let Some(i) = av.as_int().and_then(|i| i.to_i64()) {
                    return i as c_int;
                }
            }
        }
    }
    -1
}

/// PyFrame_GetVar(frame, name) / GetVarString: the live local (new ref;
/// raises KeyError per CPython 3.12+ on a missing name — the CPython
/// 3.14 dialect: PyErr_SetString(PyExc_KeyError...)).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetVar`
/// must uphold the CPython contract this symbol implements.
/// frame, name: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetVar(frame: PyObjPtr, name: PyObjPtr) -> PyObjPtr {
    let name_text = {
        let h = name as CeHandle;
        if h.is_null() {
            return std::ptr::null_mut();
        }
        match crate::value_conv::to_value(h) {
            Some(Value::Str(s)) => s.as_str().to_string(),
            Some(_) => {
                errtb_set("TypeError", "PyFrame_GetVar: name must be a string");
                return std::ptr::null_mut();
            }
            None => return std::ptr::null_mut(),
        }
    };
    let h = frame as CeHandle;
    if h.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe {
        let o = &*h;
        let opaque = o.payload.borrow().as_ref().and_then(|p| match p {
            CePayload::Opaque(v) => Some(v.clone()),
            _ => None,
        });
        let Some(v) = opaque else {
            return std::ptr::null_mut();
        };
        match crate::runtime_ctx::frame_get_var(&Value::Obj(v), &name_text) {
            Some(av) => {
                let out = crate::state::from_value(&av);
                ce_newref(out);
                out as PyObjPtr
            }
            None => {
                errtb_set("KeyError", format!("PyFrame_GetVar: {name_text}"));
                std::ptr::null_mut()
            }
        }
    }
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyFrame_GetVarString`
/// must uphold the CPython contract this symbol implements.
/// frame: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Inner forwards re-enter sibling exports whose handles are re-validated
#[no_mangle]
pub unsafe extern "C" fn PyFrame_GetVarString(frame: PyObjPtr, name: *const c_char) -> PyObjPtr {
    if name.is_null() {
        return std::ptr::null_mut();
    }
    let n = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    let name_h = new_handle(CeKind::Str, CePayload::Str(n));
    // SAFETY: forwarding to PyFrame_GetVar; name_h is a freshly minted Str
    unsafe { PyFrame_GetVar(frame, name_h as PyObjPtr) }
}

/// PyGen_GetCode(gen): the code object of a generator's frame. Our
/// generator objects carry gi_code (interp.rs Generator arm); the Opaque
/// handle resolves through the runtime attr surface.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyGen_GetCode`
/// must uphold the CPython contract this symbol implements.
/// gen: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyGen_GetCode(gen: PyObjPtr) -> PyObjPtr {
    let h = gen as CeHandle;
    if h.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe {
        let o = &*h;
        let opaque = o.payload.borrow().as_ref().and_then(|p| match p {
            CePayload::Opaque(v) => Some(v.clone()),
            _ => None,
        });
        let Some(v) = opaque else {
            errtb_set("SystemError", "PyGen_GetCode: not a generator");
            return std::ptr::null_mut();
        };
        match crate::runtime_ctx::generator_code(&Value::Obj(v)) {
            Some(cv) => crate::state::from_value(&cv) as PyObjPtr,
            None => {
                errtb_set("SystemError", "PyGen_GetCode: generator carries no code");
                std::ptr::null_mut()
            }
        }
    }
}

/// PyCode_GetCode(co) -> co_code as a bytes handle (b"" — our projected
/// code objects carry no bytecode; CPython's own answer for stub frames).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCode_GetCode`
/// must uphold the CPython contract this symbol implements.
/// co: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyCode_GetCode(co: PyObjPtr) -> PyObjPtr {
    code_attr_handle(co, "co_code")
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCode_GetVarnames`
/// must uphold the CPython contract this symbol implements.
/// co: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyCode_GetVarnames(co: PyObjPtr) -> PyObjPtr {
    code_attr_handle(co, "co_varnames")
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCode_GetCellvars`
/// must uphold the CPython contract this symbol implements.
/// co: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyCode_GetCellvars(co: PyObjPtr) -> PyObjPtr {
    code_attr_handle(co, "co_cellvars")
}

///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCode_GetFreevars`
/// must uphold the CPython contract this symbol implements.
/// co: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — routed by value here; no pointer arg is deref'd.
#[no_mangle]
pub unsafe extern "C" fn PyCode_GetFreevars(co: PyObjPtr) -> PyObjPtr {
    code_attr_handle(co, "co_freevars")
}

// SAFETY: callers pass co as a live minted ce handle (or null, handled below); the inner
// derefs keep to that contract and short payload borrows (worker-serialization protocol).
unsafe fn code_attr_handle(co: PyObjPtr, attr: &str) -> PyObjPtr {
    let h = co as CeHandle;
    if h.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed), so the deref is valid; the payload RefCell
    // borrow is short (worker-serialization protocol, the markers.rs claim).
    unsafe {
        let o = &*h;
        let opaque = o.payload.borrow().as_ref().and_then(|p| match p {
            CePayload::Opaque(v) => Some(v.clone()),
            _ => None,
        });
        let Some(v) = opaque else {
            return std::ptr::null_mut();
        };
        match crate::runtime_ctx::code_attr(&Value::Obj(v), attr) {
            Some(av) => {
                let out = crate::state::from_value(&av);
                ce_newref(out);
                out as PyObjPtr
            }
            None => std::ptr::null_mut(),
        }
    }
}

/// PyCode_NewEmpty(filename, funcname, lineno) — a fresh code marker with
/// just the three fields (CPython's own documented semantics).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCode_NewEmpty`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyCode_NewEmpty(
    filename: *const c_char,
    funcname: *const c_char,
    lineno: c_int,
) -> PyObjPtr {
    if filename.is_null() || funcname.is_null() {
        errtb_set("SystemError", "PyCode_NewEmpty: NULL argument");
        return std::ptr::null_mut();
    }
    let f = std::ffi::CStr::from_ptr(filename)
        .to_string_lossy()
        .into_owned();
    let n = std::ffi::CStr::from_ptr(funcname)
        .to_string_lossy()
        .into_owned();
    match crate::runtime_ctx::make_code_value(&n, &f, lineno as i64) {
        Some(v) => crate::state::from_value(&v) as PyObjPtr,
        None => std::ptr::null_mut(),
    }
}

// ---------------------------------------------------------------------------
// Attribute / bytes / unicode accessors the band's proof extension probes
// through (each routes the runtime's own protocol).
//
// PyObject_GetAttrString lives in exports_objproto.rs (leaf 1005b, with the
// Optional family); PyLong_FromSsize_t in exports_containers.rs (leaf 1005a).
// This band consumes both; no local definitions (duplicate-C-symbol rule).
// ---------------------------------------------------------------------------

/// PyBytes_Size: len(bytes) (b"" for our projected code objects).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyBytes_Size`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyBytes_Size(o: PyObjPtr) -> isize {
    let h = o as CeHandle;
    if h.is_null() {
        errtb_set("SystemError", "PyBytes_Size: NULL object");
        return -1;
    }
    match crate::value_conv::to_value(h) {
        Some(Value::Bytes(b)) => b.len() as isize,
        Some(_) => {
            let tn = crate::value_conv::to_value(h)
                .map(|v| v.type_name().to_string())
                .unwrap_or_default();
            errtb_set("TypeError", format!("expected bytes, not '{tn}'"));
            -1
        }
        None => -1,
    }
}

/// The bytes-payload reader behind apx_BytesData/PyBytes_AsString (the ONE
/// owner route; the t5-scalar R40 face lives here).
///
/// CPython-exact contract (PyBytes_AsString, Objects/bytesobject.c):
/// bytes answers the payload pointer; ANY other type raises
/// `TypeError: expected bytes, <type> found` and answers NULL (measured on
/// the live 3.14.7 oracle for str/int/float/bool/None).
///
/// t5 R40 ADDITION — THE STR ENCODE ARM: numpy's LONGDOUBLE_setitem string
/// face calls PyObject_Str(op) FIRST and hands the RESULT to
/// PyBytes_AsString (disassembly ground truth, numpy 2.4.6 stock .so
/// 700142ac: setitem+0x1a4 bl PyObject_Str -> cbz -> +0x208 bl
/// PyBytes_AsString; vendored arraytypes.c.src `string_to_long_double`).
/// PyObject_Str therefore ALWAYS answers a str handle here and the
/// strict-bytes TypeError would re-kill the import at the same stop.
/// The R39 decode prices the CPython caller contract, not a Python-level
/// one: numpy consumes the ENCODED BYTES of that str (NumPyOS_ascii_strtold
/// walks them — '2.5' / 'inf' / 'nan'), so the str arm encodes UTF-8 and
/// hands the bytes payload to the caller. (CPython's AsUTF8 window is the
/// same memory.) The Python-visible error faces keep their exact texts.
///
/// Process-lifetime stability: the snapshot Vec leaks (the S0 str-pointer
/// posture — probes read it immediately).
fn bytes_data_of(h: CeHandle) -> *const std::ffi::c_char {
    match crate::value_conv::to_value(h) {
        Some(Value::Bytes(b)) => {
            let snapshot: Vec<u8> = (*b).clone();
            Box::leak(snapshot.into_boxed_slice()).as_ptr() as *const std::ffi::c_char
        }
        // t5 R40: the str-encode arm (numpy LONGDOUBLE_setitem's identity
        // string face) — UTF-8 encode, same process-lifetime leak posture.
        Some(Value::Str(s)) => {
            let snapshot: Vec<u8> = s.as_str().as_bytes().to_vec();
            Box::leak(snapshot.into_boxed_slice()).as_ptr() as *const std::ffi::c_char
        }
        Some(other) => {
            errtb_set(
                "TypeError",
                format!("expected bytes, {} found", other.type_name()),
            );
            std::ptr::null()
        }
        None => {
            errtb_set("SystemError", "apx_BytesData: NULL object");
            std::ptr::null()
        }
    }
}

/// apx_BytesData (leaf 1006): a stable pointer to the bytes payload
/// (PyBytes_AsString on CPython). The t5 R40 str-encode arm serves numpy's
/// LONGDOUBLE_setitem identity face (PyObject_Str output -> AsString); see
/// bytes_data_of for the CPython-exact contract.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_BytesData`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn apx_BytesData(o: PyObjPtr) -> *const std::ffi::c_char {
    let h = o as CeHandle;
    if h.is_null() {
        errtb_set("SystemError", "apx_BytesData: NULL object");
        return std::ptr::null();
    }
    match crate::value_conv::to_value(h) {
        Some(Value::Bytes(b)) => {
            // CPython bytes contract: ob_s[size] is always NUL so %s prints
            // stop at the payload (run 49685812864 ubuntu red: "ASCII abcV\x07"
            // - the %s walked past the leaked slice into heap garbage).
            let mut snapshot: Vec<u8> = (*b).clone();
            snapshot.push(0);
            Box::leak(snapshot.into_boxed_slice()).as_ptr() as *const std::ffi::c_char
        }
        _ => {
            errtb_set("TypeError", "expected bytes");
            std::ptr::null()
        }
    }
}

/// PyUnicode_GetLength: len(str) (code points).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyUnicode_GetLength`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyUnicode_GetLength(o: PyObjPtr) -> isize {
    let h = o as CeHandle;
    if h.is_null() {
        errtb_set("SystemError", "PyUnicode_GetLength: NULL object");
        return -1;
    }
    match crate::value_conv::to_value(h) {
        Some(Value::Str(s)) => s.as_str().chars().count() as isize,
        Some(_) => {
            let tn = crate::value_conv::to_value(h)
                .map(|v| v.type_name().to_string())
                .unwrap_or_default();
            errtb_set("TypeError", format!("expected str, not '{tn}'"));
            -1
        }
        None => -1,
    }
}

/// The py_frames INDEX a `<frame>` handle represents (CPython frame
/// handles ours mint carry slice_parts[0] = index from the TOP/innermost;
/// resolved live through the runtime's own stub value).
// SAFETY: callers pass frame as a live minted ce handle (or null, handled below); the
// payload RefCell borrow is short (worker-serialization protocol, the markers.rs claim).
unsafe fn frame_index_of(frame: PyObjPtr) -> Option<usize> {
    let h = frame as CeHandle;
    if h.is_null() {
        return None;
    }
    let o = &*h;
    let opaque = o.payload.borrow().as_ref().and_then(|p| match p {
        CePayload::Opaque(v) => Some(v.clone()),
        _ => None,
    });
    crate::runtime_ctx::frame_index(&Value::Obj(opaque?))
}

/// C-side text view of an object for PyErr_Format's %S/%s conversions:
/// str(o) or repr(o) resolved through the runtime (CPython protocol —
/// user __str__/__repr__ dispatch). Process-lifetime stable pointer into
/// a leaked allocation (the same ownership the S0 UTF8 views use).
/// t5-heapaudit audit face: the C string `apx_errtb_obj_text` hands
/// PyErr_Format's %s (the same leak route as the #[no_mangle] face — the
/// RED pin for the gh #87 NUL-terminator class).
pub fn obj_text_cstr_audit(
    h: crate::state::CeHandle,
    use_repr: std::ffi::c_int,
) -> *const std::ffi::c_char {
    // SAFETY: the shim's obj_text re-validates h against the handle registry
    // (null answers a static literal) and returns a process-lifetime pointer
    // into its leaked arena — the documented owner route for this text face.
    unsafe { apx_errtb_obj_text(h as crate::ffi_types::PyObjPtr, use_repr) }
}

/// The str()/repr() text of `o` as a C string for PyErr_Format's %s/%S
/// conversions. Process-lifetime stable pointer into a leaked allocation.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_errtb_obj_text`
/// must uphold the CPython/pybind11 contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn apx_errtb_obj_text(o: PyObjPtr, use_repr: c_int) -> *const c_char {
    let h = o as CeHandle;
    if h.is_null() {
        return b"NULL\0".as_ptr() as *const c_char;
    }
    // T5-R72 — THE ERROR-PATH PROBE (the result-crossing SEGV round). The
    // crash report (antipythony-2026-12-26-030417.ips) faults INSIDE the
    // CePayload::clone of the to_value this fn calls, when numpy's own
    // array_dot error band formats the object it declined. Identify the
    // handle in bytes BEFORE any deref (fault-free word dump + registry
    // membership) so the fix is grounded, not guessed. Gate APX_CE_R72_TRACE.
    if std::env::var_os("APX_CE_R72_TRACE").is_some() {
        let words = crate::exports_pyfunc::foreign_block_word_dump(h, 8);
        eprintln!(
            "[r72] ERRTB h={:#x} minted={} heapinst={} heapblock={} funcrec={} pystr={} pytuple={} pylist={} descrinst={} words={:?}",
            h as usize,
            crate::state::is_minted(h),
            crate::state::is_heaptype_instance(h),
            crate::state::is_heaptype_block(h),
            crate::state::is_funcrec_block(h),
            crate::exports_pyfunc::is_pystr_block(h),
            crate::exports_pyfunc::is_pytuple_block(h),
            crate::exports_pyfunc::is_pylist_block(h),
            crate::state::is_descr_instance_block(h as usize),
            words.iter().map(|w| format!("{w:#x}")).collect::<Vec<_>>(),
        );
    }
    let Some(v) = crate::value_conv::to_value(h) else {
        return b"<str failed>\0".as_ptr() as *const c_char;
    };
    let text = if use_repr != 0 {
        ap_obj::ops::repr(&v)
    } else {
        ap_obj::ops::to_str(&v)
    };
    match text {
        Ok(s) => {
            // gh #87 class fix (t5-heapaudit): the consumed face is
            // snprintf("%s") — the leaked pointer must carry its own NUL
            // (the old exact-fit Box<str> leak ran the scan past the block).
            let mut term = s.into_bytes();
            term.push(0);
            let leaked = term.leak();
            leaked.as_ptr() as *const c_char
        }
        Err(_) => b"<str failed>\0".as_ptr() as *const c_char,
    }
}

// ---------------------------------------------------------------------------
// ap-ce unit-test escape hatches (also used by the ce_bridge installer)
// ---------------------------------------------------------------------------

/// The shim's PyErr_Format varargs dispatcher re-export shim: the C side
/// calls the backends directly; this fn exists so cargo test can exercise
/// the class-token decode path.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: ap-run's ce_bridge or the apx_shim.c dispatcher calling `apx_errtb_frame_rows_len`
/// must uphold the CPython/pybind11 contract this symbol implements.
#[no_mangle]
pub unsafe extern "C" fn apx_errtb_frame_rows_len() -> c_int {
    frame_rows().map(|r| r.len() as c_int).unwrap_or(-1)
}

// ===========================================================================
// R73 — THE ERROR-TEXT RENDER FACE (gh #644 re-land, redesigned)
// ===========================================================================
// The .ips + [r72]-trace ground truth (this round): numpy's dtype-decline
// PyErr_Format("%S", dtype) reaches apx_errtb_obj_text with blocks the
// registry CANNOT classify (minted/heapinst/heapblock/funrec/pystr/pytuple/
// pylist/descrinst all false) — often (block+delta) INTO a static C string.
// The old walk entered to_value -> CePayload::clone -> memmove on unmapped
// words (NULL+4 SEGV, deterministic on the R71 band). CPython's posture:
// the OBJECT conversions render through tp_str/tp_name text — the NAME
// crosses, never a payload borrow. New faces (used by the C shim inline):
use std::sync::atomic::{AtomicUsize, Ordering};

static R73_UNCLASSIFIED: AtomicUsize = AtomicUsize::new(0);
static R73_FOREIGN_TEXT: AtomicUsize = AtomicUsize::new(0);
static R73_CLASSIFIED: AtomicUsize = AtomicUsize::new(0);

/// Registry-classification test the C shim inline cannot do:
/// nonzero = classified (safe to route to_value), 0 = unclassified.
///
/// # Safety
/// The `unsafe` marks the C-ABI boundary: reads only registry tables +
/// probed words (apx_foreign_type_probe is vm_read-backed, fault-free).
#[no_mangle]
pub unsafe extern "C" fn apx_errtb_classified(h: usize) -> c_int {
    let ch = h as crate::state::CeHandle;
    if h < 0x1000 {
        return 0;
    }
    // R73e FINAL: even is_minted handles crash in to_value on this band
    // (.ips 06-10-02: 5/5 with the is_minted-only classification — the R71
    // mint-park hands numpy's decline path a minted token whose payload is
    // foreign-shaped; CePayload::clone memmoves unmapped words). The
    // error-text face NEVER walks to_value; the S1 byte-exact contract is
    // served by apx_errtb_obj_text for callers that verified a live
    // CeObject themselves. Answer 0 unconditionally.
    let _ = ch;
    R73_UNCLASSIFIED.fetch_add(1, Ordering::Relaxed);
    0
}

/// The unclassified-block TEXT face (CPython %S/%s posture WITHOUT to_value):
/// the defining type's tp_name (fault-free vm_read probes) is the text
/// CPython's PyObject_Str would surface for a foreign block; NULL answers
/// "<foreign>". Never derefs a payload word, never borrows a CeObject.
///
/// # Safety
/// The `unsafe` marks the C-ABI boundary: every read is behind the
/// vm_read-backed probe pair (apx_foreign_type_probe + foreign_type_name).
#[no_mangle]
pub unsafe extern "C" fn apx_errtb_foreign_text(h: usize) -> *const c_char {
    R73_FOREIGN_TEXT.fetch_add(1, Ordering::Relaxed);
    if h < 0x1000 || !crate::exports_pyfunc::apx_foreign_type_probe(h as crate::state::CeHandle) {
        return b"<foreign>\0".as_ptr() as *const c_char;
    }
    // gh #600 R102 — THE DESCR-IDENTITY REPR FACE (APX_CE_R102_DESCRREPR,
    // default-OFF): a descr-shaped block renders the oracle-exact
    // dtype('...') text from numpy's own identity fields (+0x18 kind byte,
    // +0x1c type_num, +0x28 elsize) — the same mapping CPython's
    // PyArrayDescr_Type.tp_repr chain performs through numpy._core._dtype.
    if let Some(text) = crate::r102_descr_faces::descr_repr_text(h) {
        let mut b = text.into_bytes();
        b.push(0);
        let leaked = b.leak();
        return leaked.as_ptr() as *const c_char;
    }
    match crate::exports_pyfunc::foreign_type_name(h as crate::state::CeHandle) {
        Some(n) => {
            let mut b = n.into_bytes();
            b.push(0);
            let leaked = b.leak();
            leaked.as_ptr() as *const c_char
        }
        None => b"<foreign>\0".as_ptr() as *const c_char,
    }
}

/// R73b: the char* plausibility probe for the shim's %s arm — re-export of
/// the vm_read-backed apx_cstr_plausible with a char* signature.
///
/// # Safety
/// The `unsafe` marks the C-ABI boundary: the read is vm_read-backed
/// (fault-free); garbage answers 0.
#[no_mangle]
pub unsafe extern "C" fn apx_cstr_plausible_shim(s: *const c_char) -> c_int {
    if (s as usize) < 0x1000 {
        return 0;
    }
    unsafe extern "C" {
        fn apx_cstr_plausible(addr: usize) -> i32;
    }
    unsafe { apx_cstr_plausible(s as usize) }
}
