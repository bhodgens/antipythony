//! gh #429: the ap-run-side dispatch hooks for bytes %-formatting (PEP 461).
//!
//! `ap_obj::str_repr::bytes_percent_format` cannot reach the class MRO
//! (`special_lookup` / `call_value_pub` live in ap-run), so — same seam as
//! gc_gate's `set_hook` — ap-run installs three plain function pointers at
//! interpreter creation (interp.rs, right after `gcsupport::install`):
//!
//!   BYTES_LIKE_HOOK  %b/%s on a non-builtin value: the gh #249
//!                    bytes-derived `__ap_bytes__` payload, then the
//!                    `bytes()` protocol order (__bytes__ → __index__ →
//!                    iterable), with CPython's exact error bands.
//!   ASCII_REPR_HOOK  %a = ascii(obj) — reuses builtin_ascii verbatim.
//!   INDEX_HOOK       %d/%i/%u/%x/%X/%o on a non-int: the __index__
//!                    protocol (CPython's formatint path calls
//!                    _PyNumber_Index); misses raise the
//!                    '%x format: an integer is required, not str' band.
//!
//! With no hook installed (pure value-layer tests) the conversions stay
//! inert: %b rejects user instances, %d/%x report the type-error band, %a
//! falls back to repr — the builtin-only face still formats identically.

use ap_obj::exc::PyException;
use ap_obj::value::Value;

/// Flatten an executor Flow into the value-layer PyException (the same
/// shape format.rs uses at its __format__ dispatch seam; a non-Raise flow
/// can never escape a call_value of a plain function — SystemError band).
fn flow_to_pyexc(flow: crate::Flow) -> PyException {
    match flow {
        crate::Flow::Raise(ev) => PyException::new(
            Box::leak(ev.class.clone().into_boxed_str()),
            ev.args
                .first()
                .map(|a| crate::builtins::py_str_of(a).unwrap_or_default())
                .unwrap_or_default(),
        ),
        _ => PyException::new("SystemError", ""),
    }
}

/// gh #249 + bytes() protocol order for %b/%s. Ok(None) = definitively not
/// bytes-like (caller renders the %b TypeError band); Err = the dispatched
/// dunder itself raised / returned a wrong type (CPython's exact band).
fn bytes_like_dispatch(v: &Value) -> Result<Option<Vec<u8>>, PyException> {
    // bytes-derived instance: the payload IS the bytes (gh #249 face).
    if let Some(b) = ap_obj::dict::bytes_payload(v) {
        return Ok(Some(b.as_ref().clone()));
    }
    let interp = match crate::builtins_modules::current_interp() {
        Some(i) => i,
        None => crate::interp::interp_rc_pub(),
    };
    if let Some((f, _)) = crate::classes::special_lookup(&interp, v, "__bytes__") {
        let r = crate::interp::call_value_pub(&interp, &f, std::slice::from_ref(v), &[])
            .map_err(flow_to_pyexc)?;
        return match r {
            Value::Bytes(b) => Ok(Some(b.as_ref().clone())),
            other => Err(PyException::new(
                "TypeError",
                format!("__bytes__ returned non-bytes (type {})", other.type_name()),
            )),
        };
    }
    if let Some((f, _)) = crate::classes::special_lookup(&interp, v, "__index__") {
        let r = crate::interp::call_value_pub(&interp, &f, std::slice::from_ref(v), &[])
            .map_err(flow_to_pyexc)?;
        return match r {
            Value::Int(n) => Ok(Some(vec![0u8; n.to_i64().unwrap_or(0).max(0) as usize])),
            _ => Err(PyException::new(
                "TypeError",
                "%b requires a bytes-like object, or an object that implements __bytes__",
            )),
        };
    }
    Ok(None)
}

/// %a: CPython renders ascii(obj) — the exact builtin surface.
fn ascii_repr_dispatch(v: &Value) -> Result<String, PyException> {
    match crate::builtins::builtin_ascii(std::slice::from_ref(v)) {
        Ok(Value::Str(s)) => match s.as_str_opt() {
            Some(t) => Ok(t.to_string()),
            None => Err(PyException::new(
                "UnicodeEncodeError",
                "surrogates not allowed",
            )),
        },
        Ok(_) => Ok(String::new()),
        Err(flow) => Err(flow_to_pyexc(flow)),
    }
}

/// %d/%x/%o __index__ dispatch. Err carries the conversion-specific band
/// (CPython: '%x format: an integer is required, not str', from
/// formatobj's _PyNumber_Index failure text).
fn index_dispatch(v: &Value, conv: char) -> Result<ap_obj::Int, PyException> {
    let interp = match crate::builtins_modules::current_interp() {
        Some(i) => i,
        None => crate::interp::interp_rc_pub(),
    };
    // CPython's %x/%X/%o band names the RECEIVER's CLASS (probed 3.14.7:
    // '%x format: an integer is required, not Plain' for a dunder-less
    // instance — the __ap_int__ payload (gh #338) and __index__ dispatch
    // ride first).
    let tn = match v {
        Value::Obj(o) => o.name.clone(),
        _ => v.type_name().to_string(),
    };
    if let Some(n) = ap_obj::dict::int_payload(v) {
        return Ok(n);
    }
    if let Some((f, _)) = crate::classes::special_lookup(&interp, v, "__index__") {
        let r = crate::interp::call_value_pub(&interp, &f, std::slice::from_ref(v), &[])
            .map_err(flow_to_pyexc)?;
        return match r {
            Value::Int(n) => Ok(n),
            other => Err(PyException::new(
                "TypeError",
                format!("__index__ returned non-int (type {})", other.type_name()),
            )),
        };
    }
    Err(PyException::new(
        "TypeError",
        format!("%{} format: an integer is required, not {}", conv, tn),
    ))
}

/// Install the three hooks (once per process — first install wins, like the
/// gc hook).
pub fn install() {
    ap_obj::str_repr::set_bytes_like_hook(bytes_like_dispatch);
    ap_obj::str_repr::set_ascii_repr_hook(ascii_repr_dispatch);
    ap_obj::str_repr::set_index_hook(index_dispatch);
    ap_obj::str_repr::set_str_hook(str_dispatch);
}

/// gh #446: %s on a user-class value — CPython formats via str(x) (the
/// class MRO's __str__, falling back to __repr__). Only Obj payloads with a
/// real class face route here; everything else answers Ok(None) and keeps
/// the value-layer to_str (repr-stash) route the gh #429 pins recorded.
fn str_dispatch(v: &Value) -> Result<Option<String>, PyException> {
    if let Value::Obj(o) = v {
        if matches!(
            o.kind,
            ap_obj::ObjKind::UserInstance | ap_obj::ObjKind::NamedTuple
        ) {
            return Ok(Some(crate::builtins::py_str_of(v)?));
        }
    }
    Ok(None)
}
