// Plan 10 S2 second slice: the capsule runtime seam. Same registered-
// fn-pointer discipline as BufferOp: ap-run's ce_bridge installs one
// CapsuleFn at import; the exported PyCapsule_* symbols dispatch through
// it. Every op is total (Option semantics).

use crate::runtime_ctx::ErrTbOut;
use ap_obj::value::Value;
use std::ffi::c_int;
use std::sync::OnceLock;

/// One capsule-domain op. Values cross by clone (the ErrTb model).
#[derive(Debug, Clone)]
pub enum CapsuleOp {
    /// (pointer, name-or-None, destructor-as-usize) -> Value: mint the
    /// runtime capsule Opaque.
    MakeCapsule(usize, Option<String>, usize),
    /// (value) -> Option<String>: the capsule name.
    NameOf(Value),
    /// (value) -> usize: the context field.
    ContextOf(Value),
    /// (value, context) -> (): set the context field.
    SetContext(Value, usize),
    /// (value) -> usize: the destructor fn pointer.
    DestructorOf(Value),
    /// (value, destructor) -> (): set the destructor fn pointer.
    SetDestructor(Value, usize),
    /// (value, name) -> (): set the name.
    SetName(Value, String),
    /// (value, want-name-or-None) -> Option<usize>: the GetPointer surface
    /// — name match + consume (None = mismatch/consumed).
    TakePointer(Value, Option<String>),
    /// (value) -> *const c_char as usize: the process-lifetime C string
    /// pointer for the name (0 when the name is None).
    NamePtr(Value),
    /// () -> Value: the interned PyCapsule type object.
    TypeValue,
}

/// The entry ABI: (op-by-move, out) -> 0 success / -1 no-answer.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — capsule-context dispatch (runtime_ctx) invokes it under the C capsule-op ABI.
pub type CapsuleFn = unsafe extern "C" fn(op: *const CapsuleOp, out: *mut ErrTbOut) -> c_int;

static CAPSULE_FN: OnceLock<CapsuleFn> = OnceLock::new();

/// Install the capsule-domain entry (idempotent, first wins).
pub fn install_capsule(f: CapsuleFn) -> bool {
    CAPSULE_FN.set(f).is_ok()
}

fn capsule_fn() -> Option<CapsuleFn> {
    CAPSULE_FN.get().copied()
}

fn op_cap(op: CapsuleOp) -> Option<ErrTbOut> {
    let f = capsule_fn()?;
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

/// Mint a runtime capsule Opaque Value.
pub fn make_capsule(pointer: usize, name: Option<String>, dtor: usize) -> Value {
    match op_cap(CapsuleOp::MakeCapsule(pointer, name, dtor)) {
        Some(ErrTbOut::Value(v)) => v,
        _ => Value::None,
    }
}

/// The capsule's name (None for NULL-name capsules).
pub fn capsule_name_of(v: &Value) -> Option<String> {
    match op_cap(CapsuleOp::NameOf(v.clone()))? {
        ErrTbOut::Value(Value::Str(s)) => Some(s.as_str().to_string()),
        ErrTbOut::None_ => None,
        _ => None,
    }
}

/// The capsule's context field.
pub fn capsule_context_of(v: &Value) -> usize {
    match op_cap(CapsuleOp::ContextOf(v.clone())) {
        Some(ErrTbOut::Idx(i)) => i,
        _ => 0,
    }
}

pub fn capsule_set_context(v: &Value, context: usize) {
    if let Some(ErrTbOut::Unit) = op_cap(CapsuleOp::SetContext(v.clone(), context)) {}
}

/// The capsule's destructor fn pointer (0 when unset).
pub fn capsule_destructor_of(v: &Value) -> usize {
    match op_cap(CapsuleOp::DestructorOf(v.clone())) {
        Some(ErrTbOut::Idx(i)) => i,
        _ => 0,
    }
}

pub fn capsule_set_destructor(v: &Value, dtor: usize) {
    if let Some(ErrTbOut::Unit) = op_cap(CapsuleOp::SetDestructor(v.clone(), dtor)) {}
}

pub fn capsule_set_name(v: &Value, name: String) {
    if let Some(ErrTbOut::Unit) = op_cap(CapsuleOp::SetName(v.clone(), name)) {}
}

/// The GetPointer surface: Some(pointer) on a name-matched, unconsumed
/// capsule (the consume fires runtime-side).
pub fn capsule_take_pointer(v: &Value, want: Option<String>) -> Option<usize> {
    match op_cap(CapsuleOp::TakePointer(v.clone(), want))? {
        ErrTbOut::Idx(i) => Some(i),
        _ => None,
    }
}

/// The process-lifetime C string pointer for the capsule's name (0 for
/// NULL names). The runtime leaks the byte buffer per the ce ownership
/// model; the pointer stays valid for the process lifetime.
pub fn capsule_name_ptr(v: &Value) -> usize {
    match op_cap(CapsuleOp::NamePtr(v.clone())) {
        Some(ErrTbOut::Idx(i)) => i,
        _ => 0,
    }
}

/// The interned PyCapsule type object.
pub fn capsule_type_value() -> Value {
    match op_cap(CapsuleOp::TypeValue) {
        Some(ErrTbOut::Value(v)) => v,
        _ => Value::None,
    }
}
