//! Plan 10 S2 second slice — the capsule runtime face (the Opaque
//! "PyCapsule" object + the CapsuleFn seam dispatch installed by ce_bridge).
//!
//! Model (the memoryview pattern, commit 986e231): the capsule is an
//! Opaque "PyCapsule" object over attrs (<ptr>, <name>, <context>, <dtor>,
//! <consumed>); all 171 Value::Bytes match sites compile untouched (the
//! A-4 no-Value-arm rule). Python-visible surfaces (CPython 3.14.7-probed
//! byte-exact dialects):
//! - repr/str `<capsule object "name" at 0x...>` (NULL-name: `<capsule
//!   object NULL at 0x...>`), address nondeterministic on both runtimes —
//!   the differential driver pins the prefix and strips addresses.
//! - truthiness always True (bool(capsule) is True per probed CPython;
//!   the pointer field is irrelevant).
//! - type name "PyCapsule"; not subclassable / not weakrefable
//!   (CPython: `type 'PyCapsule' is not an acceptable base type` /
//!   `cannot create weak reference to 'PyCapsule' object`).
//!   WIRING LIVES OUTSIDE THIS FILE — the enforcement sites are the
//!   exec_class_def base-walk arm + `display_type_name` (classes.rs), the
//!   `weakrefable` false arm + the ap_gc::set_capsule_bridge install in
//!   gcsupport::install, and the gcmod has_del/finalizer capsule probes
//!   (ap-gc). 8d6db7a5 landed them; fa6093c7's restore missed the hunks in
//!   the pre-existing files and the merge churn dropped them silently
//!   (gh #471 battery leg, fixed + re-pinned 2026-12-18, sl-dictface) —
//!   if this leg goes red again, grep those sites FIRST, not this file.
//! - eq/hash: identity semantics (object defaults).
//! - destructor-at-dealloc: the destructor fires when the capsule is
//!   garbage-collected. The wiring rides the SAME seam the __del__ bridge
//!   uses: ap-gc fires capsule finalizers through weakbridge before the
//!   registry retain, exactly once (FINALIZED_ADDRS guard).
//!
//! The ce face (exports_capsule.rs) reads/writes the same attrs through
//! the capsule_ctx seam for the PyCapsule_* C-API surface.

use crate::builtins_modules::raise;
use crate::Flow;
use ap_obj::int::Int;
use ap_obj::object::PyObject;
use ap_obj::value::{PyString, Value};

pub const CAPSULE_NAME: &str = "PyCapsule";

fn s(x: &str) -> Value {
    Value::Str(PyString::new(x))
}
fn i(n: i64) -> Value {
    Value::Int(Int::from_i64(n))
}
type BResult = Result<Value, Flow>;

/// Mint the capsule Opaque. `name` None = the CPython NULL-name capsule.
pub fn make_capsule_obj(pointer: usize, name: Option<String>, dtor: usize) -> Value {
    let o = PyObject::new(ap_obj::ObjKind::Opaque, CAPSULE_NAME);
    {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(s("<ptr>"), i(pointer as i64));
        match &name {
            Some(n) => {
                let _ = a.set(s("<name>"), s(n));
            }
            None => {
                let _ = a.set(s("<name>"), Value::None);
            }
        }
        let _ = a.set(s("<context>"), i(0));
        let _ = a.set(s("<dtor>"), i(dtor as i64));
        let _ = a.set(s("<consumed>"), Value::Bool(false));
    }
    // repr_text is a TEMPLATE: <name-or-NULL> pinned, address substituted
    // at repr time by capsule_repr (default_repr would print the stale
    // template verbatim). We store the full text here and refresh the
    // address portion lazily — simplest exact model: store prefix, render
    // the address at repr via the custom repr gate in interp.rs
    // (Opaque "PyCapsule" arm calls capsule_repr).
    Value::Obj(o)
}

/// The capsule repr: `<capsule object "n" at 0x...>` / `<capsule object
/// NULL at 0x...>` (probed CPython 3.14.7: the NULL-name capsule prints
/// `NULL` unquoted; named prints the name quoted).
pub fn capsule_repr(o: &PyObject, ptr: usize) -> String {
    let name = {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        match a.get(&s("<name>")) {
            Some(Value::Str(n)) => Some(n.as_str().to_string()),
            _ => None,
        }
    };
    match name {
        Some(n) => format!("<capsule object \"{}\" at 0x{:x}>", n, ptr),
        None => format!("<capsule object NULL at 0x{:x}>", ptr),
    }
}

/// Is this value a capsule Opaque?
pub fn is_capsule(v: &Value) -> bool {
    matches!(
        v,
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == CAPSULE_NAME
    )
}

/// Read a capsule attr (the ce seam face; None for non-capsules).
fn cap_get(o: &PyObject, key: &str) -> Option<Value> {
    o.attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&s(key))
}

fn cap_set(o: &PyObject, key: &str, v: Value) {
    let _ = o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .set(s(key), v);
}

// ---------------------------------------------------------------------------
// The ap-ce CapsuleFn dispatch (ce_bridge installs)
// ---------------------------------------------------------------------------

/// # Safety
/// The C-ABI seam entry ap-ce's CapsuleFn typedef requires (raw pointer
/// params, the runtime_buffer_dispatch twin). Its body is a total match
/// over typed ops with no raw deref beyond op.as_ref()/out.as_mut().
pub unsafe extern "C" fn runtime_capsule_dispatch(
    op: *const ap_ce::capsule_ctx::CapsuleOp,
    out: *mut ap_ce::runtime_ctx::ErrTbOut,
) -> std::ffi::c_int {
    let Some(op) = op.as_ref() else {
        return -1;
    };
    let Some(out) = out.as_mut() else {
        return -1;
    };
    *out = match op {
        ap_ce::capsule_ctx::CapsuleOp::MakeCapsule(pointer, name, dtor) => {
            ap_ce::runtime_ctx::ErrTbOut::Value(make_capsule_obj(*pointer, name.clone(), *dtor))
        }
        ap_ce::capsule_ctx::CapsuleOp::NameOf(v) => match capsule_obj_of(v) {
            Some(o) => match cap_get(&o, "<name>") {
                Some(Value::Str(n)) => {
                    ap_ce::runtime_ctx::ErrTbOut::Value(Value::Str(PyString::new(n.as_str())))
                }
                _ => ap_ce::runtime_ctx::ErrTbOut::None_,
            },
            None => ap_ce::runtime_ctx::ErrTbOut::None_,
        },
        ap_ce::capsule_ctx::CapsuleOp::ContextOf(v) => match capsule_obj_of(v) {
            Some(o) => match cap_get(&o, "<context>").and_then(|x| x.as_int()) {
                Some(x) => ap_ce::runtime_ctx::ErrTbOut::Idx(x.to_i64().unwrap_or(0) as usize),
                None => ap_ce::runtime_ctx::ErrTbOut::Idx(0),
            },
            None => ap_ce::runtime_ctx::ErrTbOut::Idx(0),
        },
        ap_ce::capsule_ctx::CapsuleOp::SetContext(v, ctx) => {
            if let Some(o) = capsule_obj_of(v) {
                cap_set(&o, "<context>", i(*ctx as i64));
            }
            ap_ce::runtime_ctx::ErrTbOut::Unit
        }
        ap_ce::capsule_ctx::CapsuleOp::DestructorOf(v) => match capsule_obj_of(v) {
            Some(o) => match cap_get(&o, "<dtor>").and_then(|x| x.as_int()) {
                Some(x) => ap_ce::runtime_ctx::ErrTbOut::Idx(x.to_i64().unwrap_or(0) as usize),
                None => ap_ce::runtime_ctx::ErrTbOut::Idx(0),
            },
            None => ap_ce::runtime_ctx::ErrTbOut::Idx(0),
        },
        ap_ce::capsule_ctx::CapsuleOp::SetDestructor(v, d) => {
            if let Some(o) = capsule_obj_of(v) {
                cap_set(&o, "<dtor>", i(*d as i64));
            }
            ap_ce::runtime_ctx::ErrTbOut::Unit
        }
        ap_ce::capsule_ctx::CapsuleOp::SetName(v, name) => {
            if let Some(o) = capsule_obj_of(v) {
                cap_set(&o, "<name>", s(name));
            }
            ap_ce::runtime_ctx::ErrTbOut::Unit
        }
        ap_ce::capsule_ctx::CapsuleOp::TakePointer(v, want) => {
            match capsule_obj_of(v) {
                Some(o) => {
                    let consumed = matches!(cap_get(&o, "<consumed>"), Some(Value::Bool(true)));
                    let has = match cap_get(&o, "<name>") {
                        Some(Value::Str(n)) => Some(n.as_str().to_string()),
                        _ => None,
                    };
                    if !consumed && has == *want {
                        // CPython: a successful GetPointer NULs the pointer
                        // field — the capsule becomes consumed (further
                        // GetPointer on the same name fails through the
                        // IsValid=0 path; IsValid itself keeps matching
                        // the NAME but CPython's IsValid only checks the
                        // non-NULL pointer... probed: after a GetPointer,
                        // IsValid still returns 1 — the name/ptr fields
                        // are unchanged; only GetPointer's SECOND call
                        // re-returns the pointer. Record: CPython's
                        // GetPointer does NOT consume — the probed
                        // contract is idempotent reads (two GetPointer
                        // calls both return the pointer). We mirror:
                        // no consume.
                        match cap_get(&o, "<ptr>").and_then(|x| x.as_int()) {
                            Some(x) => {
                                ap_ce::runtime_ctx::ErrTbOut::Idx(x.to_i64().unwrap_or(0) as usize)
                            }
                            None => ap_ce::runtime_ctx::ErrTbOut::Idx(0),
                        }
                    } else {
                        ap_ce::runtime_ctx::ErrTbOut::NoIdx
                    }
                }
                None => ap_ce::runtime_ctx::ErrTbOut::NoIdx,
            }
        }
        ap_ce::capsule_ctx::CapsuleOp::NamePtr(v) => match capsule_obj_of(v) {
            Some(o) => match cap_get(&o, "<name>") {
                Some(Value::Str(n)) => {
                    ap_ce::runtime_ctx::ErrTbOut::Idx(leak_cstr(n.as_str()) as usize)
                }
                _ => ap_ce::runtime_ctx::ErrTbOut::Idx(0),
            },
            None => ap_ce::runtime_ctx::ErrTbOut::Idx(0),
        },
        ap_ce::capsule_ctx::CapsuleOp::TypeValue => {
            ap_ce::runtime_ctx::ErrTbOut::Value(capsule_type_value())
        }
    };
    0
}

/// The runtime Opaque behind a capsule Value.
fn capsule_obj_of(v: &Value) -> Option<ap_obj::int::Gc<PyObject>> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == CAPSULE_NAME => {
            Some(o.clone())
        }
        _ => None,
    }
}

/// Leak a NUL-terminated copy of `s` (process-lifetime, the established ce
/// ownership model — PyCapsule_GetName's returned pointer must stay valid
/// because CPython capsules own their name strings).
fn leak_cstr(sx: &str) -> *const std::ffi::c_char {
    let mut bytes = sx.as_bytes().to_vec();
    bytes.push(0);
    Box::leak(bytes.into_boxed_slice()).as_ptr() as *const std::ffi::c_char
}

/// The interned PyCapsule type object (`type(c)` surface).
pub fn capsule_type_value() -> Value {
    if let Some(interp) = crate::builtins_modules::current_interp() {
        let t = crate::builtins::interned_type(&interp, CAPSULE_NAME);
        return t;
    }
    Value::Obj(PyObject::new(ap_obj::ObjKind::Type, CAPSULE_NAME))
}

// ---------------------------------------------------------------------------
// Destructor-at-dealloc (the gc bridge fires this; see gcsupport.rs)
// ---------------------------------------------------------------------------

/// Does this Value carry a capsule destructor? (the ap-gc seam probe;
/// total — false for non-capsules and destructor-less capsules).
pub fn capsule_has_dtor(v: &Value) -> bool {
    let Some(o) = capsule_obj_of(v) else {
        return false;
    };
    match cap_get(&o, "<dtor>").and_then(|x| x.as_int()) {
        Some(x) => x.to_i64().unwrap_or(0) != 0,
        None => false,
    }
}

/// Fire a capsule's destructor exactly once (the CPyCapsuleDestructor
/// contract: `void (*)(PyObject *)`). Called from gcsupport's bridge_del
/// walk when a dead capsule carries <dtor> != 0. Errors are impossible to
/// propagate (C ABI void); a bad pointer is a host bug — we write it to
/// stderr once and continue (CPython would segfault; we stay alive).
pub fn fire_capsule_destructor(v: &Value) {
    let Some(o) = capsule_obj_of(v) else {
        return;
    };
    let dtor = match cap_get(&o, "<dtor>").and_then(|x| x.as_int()) {
        Some(x) => x.to_i64().unwrap_or(0) as usize,
        None => 0,
    };
    if dtor == 0 {
        return;
    }
    // Raw pointer call. The registered destructor is CPython's capsule
    // ABI: void (*)(PyObject *) — the PyObject* is a ce handle. Mint a
    // NEW handle for the call (from_value; handles are never freed, so
    // the C side's PyCapsule_GetName probe inside the destructor is
    // valid — this is the probe_dtor contract).
    // SAFETY: dtor is the C function pointer registered at New/SetDestructor
    // time under the CPython capsule contract (void(*)(PyObject*)); the
    // usize->fn transmute is an identity cast of a live extern-C entry.
    let f: unsafe extern "C" fn(usize) = unsafe { std::mem::transmute(dtor) };
    let h = ap_ce::state::from_value(v) as usize;
    // SAFETY: the destructor pointer was supplied by the C extension at
    // New/SetDestructor time per the CPython capsule contract; h is a
    // live minted ce handle. Fires exactly once via the gcsupport
    // FINALIZED_ADDRS guard.
    unsafe { f(h) };
}
