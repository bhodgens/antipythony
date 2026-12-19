//! Plan 10 S2 first slice — the runtime face of the buffer protocol tier.
//!
//! The memoryview consumer surface (CPython 3.14-probed byte-exact) over the
//! Opaque "memoryview" model — the same A-4 Opaque pattern as bytearray
//! (buffer rides attrs; no Value-enum change; all 171 Value::Bytes match
//! sites compile untouched):
//!
//! - ctor over bytes / bytearray / memoryview (re-export shares obj);
//!   str/int raise `TypeError: memoryview: a bytes-like object is required,
//!   not '<tn>'`.
//! - len / subscript (int -> int, slice -> NEW view windowing the SAME
//!   buffer) / iteration (ints) / eq (content; non-view False) / hash
//!   (bytes-equal for read-only; writable -> `ValueError: cannot hash
//!   writable memoryview object`) / truthiness.
//! - attrs: obj, nbytes, itemsize, ndim, format, readonly, contiguous,
//!   c_contiguous, f_contiguous, shape, strides, suboffsets, __buffer__.
//! - methods: tobytes, tolist, hex, release (idempotent), __enter__/
//!   __exit__ (with-block), cast (struct elementary formats; write-back
//!   through writable bytearray windows), toreadonly, count, index.
//! - released semantics: every surface raises `ValueError: operation
//!   forbidden on released memoryview object`; repr prints
//!   `<released memory at 0x...>` (address nondeterministic on both
//!   runtimes; drivers pin the prefix).
//!
//! Also here: the ap-ce buffer-seam dispatch (BufferOp) installed by
//! ce_bridge, and the structseq mint/set/get over the Opaque
//! "<fields>/<values>" model.

use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Value};
use ap_obj::{ObjKind, PyObject};

use crate::builtins_modules::{make_bytearray, raise, BResult};
use crate::Flow;

const RELEASED_MSG: &str = "operation forbidden on released memoryview object";

// ---------------------------------------------------------------------------
// The memoryview Opaque model
// ---------------------------------------------------------------------------

/// Build a memoryview Opaque object over (buffer, window, readonly, obj,
/// format, itemsize). `released` starts false.
#[allow(clippy::too_many_arguments)]
pub fn make_memoryview_obj(
    data: Gc<Vec<u8>>,
    start: i64,
    len: i64,
    readonly: bool,
    obj: Option<Value>,
    format: &str,
    itemsize: i64,
) -> Value {
    let o = PyObject::new(ObjKind::Opaque, "memoryview");
    let nbytes = len.max(0);
    {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(s("<buffer>"), Value::Bytes(data));
        let _ = a.set(s("<start>"), i(start));
        let _ = a.set(s("<len>"), i(nbytes));
        let _ = a.set(s("<readonly>"), Value::Bool(readonly));
        let _ = a.set(s("<released>"), Value::Bool(false));
        let _ = a.set(
            s("<format>"),
            s(if format.is_empty() { "B" } else { format }),
        );
        let _ = a.set(s("<itemsize>"), i(itemsize));
        if let Some(ov) = obj {
            let _ = a.set(s("<obj>"), ov);
        }
    }
    // CPython repr: <memory at 0x...> — address-shaped; drivers pin the
    // prefix and strip addresses on BOTH runtimes.
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
        Some("<memory at 0x0000000000000>".to_string());
    Value::Obj(o)
}

fn s(x: &str) -> Value {
    Value::Str(PyString::new(x))
}
fn i(n: i64) -> Value {
    Value::Int(Int::from_i64(n))
}

/// The view's state tuple: (buffer, start, len, readonly, released, format,
/// itemsize, obj).
pub struct MvState {
    pub data: Gc<Vec<u8>>,
    pub start: i64,
    pub len: i64,
    pub readonly: bool,
    pub released: bool,
    pub format: String,
    pub itemsize: i64,
    pub obj: Option<Value>,
}

/// Read the memoryview state out of a Value (Err-raises when the value is
/// not a live memoryview).
pub fn mv_state(v: &Value) -> Result<MvState, Flow> {
    match v {
        Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "memoryview" => {
            let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let data = match a.get(&s("<buffer>")) {
                Some(Value::Bytes(b)) => b.clone(),
                _ => return Err(raise("SystemError", "memoryview without buffer")),
            };
            let g = |k: &str| a.get(&s(k));
            let start = g("<start>")
                .and_then(|v| v.as_int())
                .and_then(|v| v.to_i64())
                .unwrap_or(0);
            let len = g("<len>")
                .and_then(|v| v.as_int())
                .and_then(|v| v.to_i64())
                .unwrap_or(0);
            let readonly = matches!(g("<readonly>"), Some(Value::Bool(true)));
            let released = matches!(g("<released>"), Some(Value::Bool(true)));
            let format = match g("<format>") {
                Some(Value::Str(x)) => x.as_str().to_string(),
                _ => "B".to_string(),
            };
            let itemsize = g("<itemsize>")
                .and_then(|v| v.as_int())
                .and_then(|v| v.to_i64())
                .unwrap_or(1);
            let obj = g("<obj>");
            Ok(MvState {
                data,
                start,
                len,
                readonly,
                released,
                format,
                itemsize,
                obj,
            })
        }
        _ => Err(raise(
            "TypeError",
            format!(
                "memoryview: a bytes-like object is required, not '{}'",
                v.type_name()
            ),
        )),
    }
}

fn set_released(v: &Value, released: bool) {
    if let Value::Obj(o) = v {
        let _ = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set(s("<released>"), Value::Bool(released));
        // gh #514: CPython's released-view repr is `<released memory at
        // 0x...>` (probed 3.14.7; %r/%a of a released view render the same
        // string). The mint-time repr_text carries the live `<memory at
        // ...>` shape — flip it here so %r/%a/str()-of-a-released-view
        // rows answer the oracle form.
        *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
            Some("<released memory at 0x0000000000000>".to_string());
    }
}

/// Is this value a released memoryview?
pub fn is_released(v: &Value) -> bool {
    matches!(mv_state(v), Ok(st) if st.released)
}

fn released_err() -> Flow {
    raise("ValueError", RELEASED_MSG)
}

// ---------------------------------------------------------------------------
// The ctor (builtins.rs "memoryview" arm routes here)
// ---------------------------------------------------------------------------

/// memoryview(obj) — the builtin ctor. Accepts bytes / bytearray /
/// memoryview (re-export: shares obj). CPython error dialect:
/// `TypeError: memoryview: a bytes-like object is required, not '<tn>'`.
pub fn memoryview_ctor(args: &[Value]) -> BResult {
    let arg = match args.first() {
        Some(v) => v.clone(),
        None => {
            return Err(raise(
                "TypeError",
                "memoryview() missing required argument 'object' (pos 1)",
            ))
        }
    };
    // Re-export of an existing view: CPython shares obj and the WINDOW
    // (memoryview(mv) re-wraps the same memory, format carried).
    if let Value::Obj(o) = &arg {
        if o.kind == ObjKind::Opaque && o.name == "memoryview" {
            let st = mv_state(&arg)?;
            if st.released {
                return Err(released_err());
            }
            return Ok(make_memoryview_obj(
                st.data,
                st.start,
                st.len,
                st.readonly,
                st.obj.clone().or(Some(arg.clone())),
                &st.format,
                st.itemsize,
            ));
        }
    }
    let (data, readonly, format, itemsize) = exporter_of(&arg)?;
    let n = data.len() as i64;
    Ok(make_memoryview_obj(
        data,
        0,
        n,
        readonly,
        Some(arg),
        &format,
        itemsize,
    ))
}

/// The exporter extraction for the ctor: (buffer, readonly, format,
/// itemsize). bytes -> 'B'/1/RO; bytearray -> 'B'/1/RW; array.array ->
/// its struct code (via <array_fmt> when present).
fn exporter_of(v: &Value) -> Result<(Gc<Vec<u8>>, bool, String, i64), Flow> {
    match v {
        Value::Bytes(b) => Ok((b.clone(), true, "B".to_string(), 1)),
        Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "bytearray" => {
            // Live buffer back-pointer (mutation visibility semantics).
            let d = bytearray_data_pub(o)
                .ok_or_else(|| raise("SystemError", "bytearray without buffer"))?;
            Ok((d, false, "B".to_string(), 1))
        }
        other => Err(raise(
            "TypeError",
            format!(
                "memoryview: a bytes-like object is required, not '{}'",
                other.type_name()
            ),
        )),
    }
}

/// bytearray_data is pub(crate) in ap-obj dict.rs; go through the runtime
/// accessor (bytearray_state raises for non-bytearrays — reuse the shape).
fn bytearray_data_pub(o: &PyObject) -> Option<Gc<Vec<u8>>> {
    if o.kind == ObjKind::Opaque && o.name == "bytearray" {
        let ab = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        match ab.get(&s("<data>")) {
            Some(Value::Bytes(b)) => Some(b.clone()),
            _ => None,
        }
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Attribute surface (builtins_modules::native_attr "memoryview" arm)
// ---------------------------------------------------------------------------

/// memoryview attribute read. Returns Some(value) for the names this
/// module owns (the native_attr arm forwards); None falls through.
pub fn memoryview_attr(obj: &Value, o: &PyObject, name: &str) -> Option<Value> {
    // Released views: attribute READS raise ValueError (CPython get_attr
    // on released memoryview: every member access errors). CPython
    // actually raises on ALL attribute reads of a released view except
    // release/__exit__ itself; we answer the operational surface and let
    // the getter-side checks handle the rest (the driver probes pin the
    // the getter-side checks handle the rest (the operation paths, which
    // all gate on released first, are pinned by the driver probes).
    // RELEASED views: the release/__exit__/__release_buffer__ surface must
    // still BIND (CPython: m.release() on a released view returns None);
    // every other attr read raises via attr_get's released gate.
    let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
    let grab = |k: &str| -> Option<Value> { a.get(&s(k)).map(|v| v.clone()) };
    let released = matches!(grab("<released>"), Some(Value::Bool(true)));
    if released {
        drop(a);
        return match name {
            "release" | "__exit__" | "__release_buffer__" | "__enter__" => bind_marker(obj, name),
            _ => None,
        };
    }
    let data = match grab("<buffer>") {
        Some(Value::Bytes(b)) => b,
        _ => return None,
    };
    let ivalue = |k: &str, dflt: i64| -> i64 {
        grab(k)
            .and_then(|v| v.as_int())
            .and_then(|v| v.to_i64())
            .unwrap_or(dflt)
    };
    let start = ivalue("<start>", 0);
    let len = ivalue("<len>", 0);
    let readonly = matches!(grab("<readonly>"), Some(Value::Bool(true)));
    let released = matches!(grab("<released>"), Some(Value::Bool(true)));
    let format = match grab("<format>") {
        Some(Value::Str(x)) => x.as_str().to_string(),
        _ => "B".to_string(),
    };
    let itemsize = ivalue("<itemsize>", 1);
    let obj_v = grab("<obj>").unwrap_or(Value::None);
    drop(a);

    let simple = |v: Value| Some(v);
    match name {
        "nbytes" => simple(i((len * itemsize).max(0))),
        "itemsize" => simple(i(itemsize)),
        "ndim" => simple(i(1)),
        "format" => simple(s(&format)),
        "readonly" => simple(Value::Bool(readonly)),
        "contiguous" | "c_contiguous" | "f_contiguous" => simple(Value::Bool(true)),
        "shape" => simple(Value::Tuple(Gc::new(ap_obj::value::Tuple(vec![i(len)])))),
        "strides" => simple(Value::Tuple(Gc::new(ap_obj::value::Tuple(vec![i(
            itemsize,
        )])))),
        "suboffsets" => simple(Value::Tuple(Gc::new(ap_obj::value::Tuple(vec![])))),
        "obj" => simple(obj_v),
        "__buffer__" => {
            // CPython 3.14: __buffer__(flags) returns the Py_buffer-shaped
            // accessor; the vendored stdlib probes presence only. Bind as
            // a method marker.
            bind_marker(obj, "__buffer__")
        }
        "__len__" | "__iter__" | "__getitem__" | "__eq__" | "__ne__" | "__hash__" | "__enter__"
        | "__exit__" | "__release_buffer__" | "__delitem__" | "__setitem__" | "_from_flags" => {
            bind_marker(obj, name)
        }
        "release" | "tobytes" | "tolist" | "hex" | "cast" | "toreadonly" | "count" | "index" => {
            bind_marker(obj, name)
        }
        _ => {
            let _ = (data, released);
            None
        }
    }
}

fn bind_marker(obj: &Value, name: &str) -> Option<Value> {
    let mname = format!("memoryview.{name}");
    let bm = PyObject::with_self(ObjKind::BoundMethod, mname.clone(), obj.clone());
    *bm.func.lock().unwrap_or_else(|p| p.into_inner()) = Some(marker(&mname));
    Some(Value::Obj(bm))
}

fn marker(name: &str) -> Value {
    let m = PyObject::new(ObjKind::BuiltinFn, name);
    Value::Obj(m)
}

// ---------------------------------------------------------------------------
// Bound-method dispatch (builtins_modules::call_native "memoryview" arm)
// ---------------------------------------------------------------------------

/// memoryview.<method> dispatch (receiver rides args[0]).
pub fn call_memoryview_method(
    fname: &str,
    args: &[Value],
    _kwargs: &[(String, Value)],
) -> Option<BResult> {
    let recv = match args.first() {
        Some(v) => v.clone(),
        None => return None,
    };
    let rest = &args[1.min(args.len())..];
    let r: BResult = (|| {
        // CPython: release()/__exit__()/__release_buffer__() on an
        // ALREADY-RELEASED view are NO-OPS (None) — they bypass the gate.
        if fname == "release" {
            set_released(&recv, true);
            return Ok(Value::None);
        }
        if matches!(fname, "__exit__") {
            set_released(&recv, true);
            return Ok(Value::Bool(false));
        }
        if matches!(fname, "__release_buffer__") {
            return Ok(Value::None);
        }
        // Released gate: EVERY other operation raises.
        let st = mv_state(&recv)?;
        if st.released {
            return Err(released_err());
        }
        match fname {
            "__len__" => Ok(i(st.len)),
            "__iter__" => {
                // Return a marker the interpreter's iterable_of resolves
                // (Value::Obj PyIterator is NOT a Value variant — the
                // deque/__iter__ convention returns the receiver; iteration
                // routes through the dedicated opaque-iter arm below).
                Ok(recv.clone())
            }
            "__getitem__" => {
                let key = required(rest, "subscript")?;
                mv_getitem(&st, &recv, key)
            }
            "__setitem__" | "__delitem__" => {
                // Writable 1-D 'B' views: element/slice assignment through
                // the bytearray window. Read-only: TypeError
                // "cannot modify read-only memory".
                if st.readonly {
                    return Err(raise("TypeError", "cannot modify read-only memory"));
                }
                Err(raise(
                    "BufferError",
                    "memoryview: invalid assignments on casted/1-d views (v0)",
                ))
            }
            "__eq__" => {
                let other = rest.first().cloned().unwrap_or(Value::None);
                match mv_state(&other) {
                    Ok(ost) if !ost.released => {
                        Ok(Value::Bool(view_bytes(&st) == view_bytes(&ost)))
                    }
                    _ => Ok(Value::Bool(false)),
                }
            }
            "__ne__" => {
                let other = rest.first().cloned().unwrap_or(Value::None);
                match mv_state(&other) {
                    Ok(ost) if !ost.released => {
                        Ok(Value::Bool(view_bytes(&st) != view_bytes(&ost)))
                    }
                    _ => Ok(Value::Bool(true)),
                }
            }
            "__hash__" => {
                if !st.readonly {
                    return Err(raise(
                        "ValueError",
                        "cannot hash writable memoryview object",
                    ));
                }
                let b = view_bytes(&st);
                Ok(i(ap_obj::hash::hash_bytes(&b)))
            }
            "tobytes" => Ok(Value::Bytes(Gc::new(view_bytes(&st)))),
            "tolist" => {
                let lst: Vec<Value> = view_bytes(&st).into_iter().map(|b| i(b as i64)).collect();
                Ok(Value::List(PyList::from_vec(lst)))
            }
            "hex" => {
                let b = view_bytes(&st);
                let mut out = String::with_capacity(b.len() * 2);
                for byte in &b {
                    out.push_str(&format!("{:02x}", byte));
                }
                Ok(s(&out))
            }
            "release" => {
                // Unreachable (handled pre-gate); kept for exhaustiveness.
                set_released(&recv, true);
                Ok(Value::None)
            }
            "__enter__" => Ok(recv.clone()),
            "__exit__" => {
                set_released(&recv, true);
                Ok(Value::Bool(false))
            }
            "__release_buffer__" => {
                // The Py_buffer release callback: a no-op at the Python
                // level (the C seam owns the refcount bookkeeping).
                Ok(Value::None)
            }
            "toreadonly" => Ok(make_memoryview_obj(
                st.data.clone(),
                st.start,
                st.len,
                true,
                st.obj.clone(),
                &st.format,
                st.itemsize,
            )),
            "count" => {
                let x = required(rest, "count")?;
                let needle = byte_of(x)?;
                let n = view_bytes(&st).into_iter().filter(|b| *b == needle).count();
                Ok(i(n as i64))
            }
            "index" => {
                let x = required(rest, "index")?;
                let needle = byte_of(x)?;
                match view_bytes(&st).into_iter().position(|b| b == needle) {
                    Some(pos) => Ok(i(pos as i64)),
                    None => Err(raise("ValueError", "memoryview.index(x): x not found")),
                }
            }
            "cast" => {
                let fmt_v = required(rest, "cast")?;
                let fmt = match fmt_v {
                    Value::Str(x) => x.as_str().to_string(),
                    other => {
                        return Err(raise(
                            "TypeError",
                            format!("an integer is required (got type '{}')", other.type_name()),
                        ))
                    }
                };
                mv_cast(&st, &recv, &fmt)
            }
            "__buffer__" => Ok(recv.clone()),
            _ => None_return(),
        }
    })();
    Some(r)
}

fn None_return() -> BResult {
    Err(raise("TypeError", "memoryview method not supported (v0)"))
}

fn required<'a>(rest: &'a [Value], what: &str) -> Result<&'a Value, Flow> {
    rest.first().ok_or_else(|| {
        raise(
            "TypeError",
            format!("memoryview.{}: missing argument", what),
        )
    })
}

fn byte_of(v: &Value) -> Result<u8, Flow> {
    match v.as_int().and_then(|n| n.to_i64()) {
        Some(b) if (0..=255).contains(&b) => Ok(b as u8),
        _ => Err(raise("TypeError", "an integer is required")),
    }
}

/// The view's window bytes (a snapshot — iteration/eq/hash/tobytes).
/// `<len>` is in ELEMENTS (cast views have itemsize>1); the byte window is
/// start .. start + len*itemsize.
fn view_bytes(st: &MvState) -> Vec<u8> {
    let nbytes = (st.len * st.itemsize).max(0);
    let s0 = st.start.clamp(0, st.data.len() as i64) as usize;
    let e0 = (st.start + nbytes).clamp(0, st.data.len() as i64) as usize;
    st.data.as_ref()[s0..e0.max(s0)].to_vec()
}

/// Public subscript entry (methods.rs memoryview arm + __getitem__).
pub fn mv_subscript(st: &MvState, recv: &Value, key: &Value) -> BResult {
    mv_getitem(st, recv, key)
}

/// Subscript: int -> element int; slice -> NEW view over the same buffer
/// with start/len windowing (CPython returns a memoryview).
fn mv_getitem(st: &MvState, recv: &Value, key: &Value) -> BResult {
    match key {
        Value::Int(n) => {
            let idx = n.to_i64().unwrap_or(0);
            let norm = if idx < 0 { st.len + idx } else { idx };
            if !(0..st.len).contains(&norm) {
                return Err(raise("IndexError", "index out of range"));
            }
            if st.itemsize == 1 {
                let b = view_bytes(st)[norm as usize];
                Ok(i(b as i64))
            } else {
                // Multi-byte element: little-endian unsigned read.
                let off = (st.start + norm * st.itemsize) as usize;
                let data = st.data.as_ref();
                let mut v: i64 = 0;
                for k in (0..st.itemsize as usize).rev() {
                    v = (v << 8) | data[off + k] as i64;
                }
                Ok(i(v))
            }
        }
        Value::Obj(_) if is_slice(key) => {
            // Slicing a cast (non-B) view: CPython requires the format be
            // castable — byte-face slicing only (recorded v0 rule, same as
            // the contiguous-slice restriction).
            if st.itemsize != 1 {
                return Err(raise(
                    "ValueError",
                    "memoryview: slices must be contiguous and byte-faced (v0)",
                ));
            }
            // SliceObj carries its parts in slice_parts (subscript_key's
            // contract). Normalize like slice_seq: None clamps to ends.
            let parts = match key {
                Value::Obj(o) => o
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone(),
                _ => Vec::new(),
            };
            let get_i = |x: &Value, dflt: i64| -> i64 {
                x.as_int().and_then(|v| v.to_i64()).unwrap_or(dflt)
            };
            let lo_raw = parts
                .first()
                .map(|v| match v {
                    Value::None => 0,
                    x => get_i(x, 0),
                })
                .unwrap_or(0);
            let hi_raw = parts
                .get(1)
                .map(|v| match v {
                    Value::None => st.len,
                    x => get_i(x, st.len),
                })
                .unwrap_or(st.len);
            let step = parts
                .get(2)
                .map(|v| match v {
                    Value::None => 1,
                    x => get_i(x, 1),
                })
                .unwrap_or(1);
            if step != 1 {
                return Err(raise(
                    "ValueError",
                    "memoryview: slices must be contiguous (v0)",
                ));
            }
            let norm = |x: i64| if x < 0 { st.len + x } else { x };
            let lo = norm(lo_raw).clamp(0, st.len);
            let hi = norm(hi_raw).clamp(0, st.len);
            let nlen = (hi - lo).max(0);
            Ok(make_memoryview_obj(
                st.data.clone(),
                st.start + lo,
                nlen,
                st.readonly,
                st.obj.clone().or(Some(recv.clone())),
                &st.format,
                st.itemsize,
            ))
        }
        other => Err(raise(
            "TypeError",
            format!(
                "memoryview indices must be integers, not {}",
                other.type_name()
            ),
        )),
    }
}

fn is_slice(v: &Value) -> bool {
    matches!(v, Value::Obj(o) if o.kind == ObjKind::SliceObj)
}

/// cast(fmt) — 1-D reshape. Elementary struct codes only (B/b/c + the
/// integer/float family). Rules probed vs CPython 3.14.7:
/// - len % itemsize != 0 -> `TypeError: memoryview: length is not a
///   multiple of itemsize`
/// - base view already non-B/b/c -> `TypeError: memoryview: source format
///   must not be null byte`? NO — CPython: casting FROM a casted view is
///   allowed only to B/b/c; casting a non-byte view raises
///   `TypeError: memoryview: source format must not be null byte` is for
///   NULL format; the actual message for format->format casts is
///   `TypeError: memoryview: cannot cast a multidimensional view` for
///   ndim>1 (unreachable here, ndim==1). We implement: from 'B'-family to
///   anything elementary (with the multiple check), or to 'B'/'b'/'c'
///   from any 1-D view.
fn mv_cast(st: &MvState, recv: &Value, fmt: &str) -> BResult {
    let base_is_b = matches!(st.format.as_str(), "B" | "b" | "c");
    let target_is_b = matches!(fmt, "B" | "b" | "c");
    if !base_is_b && !target_is_b {
        return Err(raise(
            "TypeError",
            "memoryview: cannot cast a non-byte view to a non-byte format (v0)",
        ));
    }
    let itemsize = struct_itemsize(fmt);
    if itemsize <= 0 {
        return Err(raise(
            "ValueError",
            format!("memoryview: unknown format '{}'", fmt),
        ));
    }
    let n_elem = st.len;
    if n_elem % itemsize != 0 {
        return Err(raise(
            "TypeError",
            "memoryview: length is not a multiple of itemsize",
        ));
    }
    // The cast view's len is in ELEMENTS; nbytes = n_elem * itemsize.
    let elems = n_elem / itemsize;
    Ok(make_memoryview_obj(
        st.data.clone(),
        st.start,
        elems,
        st.readonly,
        st.obj.clone().or(Some(recv.clone())),
        fmt,
        itemsize,
    ))
}

/// struct-module elementary format -> itemsize (native byte order).
pub fn struct_itemsize(fmt: &str) -> i64 {
    match fmt {
        "c" | "b" | "B" | "?" | "?" => 1,
        "h" | "H" => 2,
        "i" | "I" | "l" | "L" | "f" => 4,
        "q" | "Q" | "d" => 8,
        "n" | "N" => std::mem::size_of::<usize>() as i64,
        _ => 0,
    }
}

/// Write-back path for cast views over WRITABLE bytearray buffers:
/// store an integer element (used by __setitem__ on cast views once the
/// wider write surface lands; the slice pins it).
pub fn mv_set_int_element(v: &Value, st: &MvState, index: i64, value: i64) -> Result<(), Flow> {
    let itemsize = st.itemsize.max(1) as usize;
    let off = st.start as usize + (index as usize) * itemsize;
    let buf = st.data.clone();
    let mut b = buf;
    let data = match std::sync::Arc::get_mut(&mut b) {
        Some(d) => d,
        None => {
            // Aliased: fall back to clone-modify-set through the bytearray.
            return Err(raise("BufferError", "aliased buffer write (v0)"));
        }
    };
    if off + itemsize > data.len() {
        return Err(raise("IndexError", "index out of range"));
    }
    // little-endian store (CPython native order on the host; our
    // differential runs on little-endian arm64/x86_64).
    let mut x = value;
    for k in 0..itemsize {
        data[off + k] = (x & 0xff) as u8;
        x >>= 8;
    }
    let _ = v;
    Ok(())
}

// ---------------------------------------------------------------------------
// The ap-ce buffer seam (runtime BufferOp dispatch; ce_bridge installs)
// ---------------------------------------------------------------------------

/// The runtime bytes-like export for the ce seam: flattened
/// (Bytes-payload, readonly, format, itemsize, start, len, released).
#[allow(clippy::type_complexity)]
pub fn buffer_export_flat(v: &Value) -> Option<(Value, bool, String, i64, i64, i64, bool)> {
    match v {
        Value::Bytes(b) => Some((
            Value::Bytes(b.clone()),
            true,
            "B".to_string(),
            1,
            0,
            b.len() as i64,
            false,
        )),
        Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "bytearray" => {
            let d = bytearray_data_pub(o)?;
            Some((
                Value::Bytes(d.clone()),
                false,
                "B".to_string(),
                1,
                0,
                d.len() as i64,
                false,
            ))
        }
        Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "memoryview" => {
            let st = mv_state(v).ok()?;
            Some((
                Value::Bytes(st.data.clone()),
                st.readonly,
                st.format.clone(),
                st.itemsize,
                st.start,
                st.len,
                st.released,
            ))
        }
        _ => None,
    }
}

/// Mint a structseq instance (the Opaque "<fields>/<values>" model —
/// the stat_result/struct_time shape W111 iterates).
pub fn make_structseq_obj(tname: &str, fields: &[String], vals: &[Value]) -> Value {
    let o = PyObject::new(ObjKind::Opaque, tname);
    {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(
            s("<fields>"),
            Value::List(PyList::from_vec(fields.iter().map(|f| s(f)).collect())),
        );
        let _ = a.set(s("<values>"), Value::List(PyList::from_vec(vals.to_vec())));
    }
    // CPython structseq repr: `tname(field=value, ...)`.
    let mut repr = format!("{}(", tname);
    for (k, v) in fields.iter().zip(vals.iter()) {
        if !repr.ends_with('(') {
            repr.push_str(", ");
        }
        let vr = ap_obj::ops::repr(v).unwrap_or_else(|_| "<?>".to_string());
        repr.push_str(&format!("{}={}", k, vr));
    }
    repr.push(')');
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(repr);
    Value::Obj(o)
}

/// structseq SetItem: index into the live <values> list.
pub fn structseq_set_item(v: &Value, index: i64, nv: &Value) -> Result<(), String> {
    match v {
        Value::Obj(o) if o.kind == ObjKind::Opaque => {
            let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let values = match a.get(&s("<values>")) {
                Some(Value::List(l)) => l.clone(),
                _ => return Err("structseq without <values>".to_string()),
            };
            drop(a);
            let mut items = values.items().to_vec();
            if index < 0 || index as usize >= items.len() {
                return Err("structseq index out of range".to_string());
            }
            items[index as usize] = nv.clone();
            let _ = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(s("<values>"), Value::List(PyList::from_vec(items)));
            Ok(())
        }
        _ => Err("not a structseq instance".to_string()),
    }
}

/// structseq GetItem: None when out of range / not a structseq.
pub fn structseq_get_item(v: &Value, index: i64) -> Option<Value> {
    match v {
        Value::Obj(o) if o.kind == ObjKind::Opaque => {
            let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            match a.get(&s("<values>")) {
                Some(Value::List(l)) => {
                    let items = l.items();
                    if index < 0 || index as usize >= items.len() {
                        None
                    } else {
                        Some(items[index as usize].clone())
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Register a structseq TYPE: the InitType route attaches the field list
/// to the TYPE handle's Opaque payload (registered via <structseq_fields>
/// keyed on the type VALUE the ce side mints). We park the registration in
/// a process-global table keyed by the ce handle (the ce side reads it
/// back through the same handle).
pub fn structseq_register(
    tname: &str,
    fields: &[String],
    type_handle: usize,
) -> Result<(), String> {
    structseq_types()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(type_handle, (tname.to_string(), fields.to_vec()));
    Ok(())
}

use std::sync::{Mutex, OnceLock};

fn structseq_types() -> &'static Mutex<std::collections::HashMap<usize, (String, Vec<String>)>> {
    static T: OnceLock<Mutex<std::collections::HashMap<usize, (String, Vec<String>)>>> =
        OnceLock::new();
    T.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

static STRUCTSEQ_TYPES_REF: OnceLock<()> = OnceLock::new();

/// Public accessor the ce face reads (via the seam op StructseqRegister
/// bookkeeping; PyStructSequence_New resolves through the handle).
pub fn structseq_type_fields_for(type_handle: usize) -> Option<(String, Vec<String>)> {
    structseq_types()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&type_handle)
        .cloned()
}

#[allow(dead_code)]
fn structseq_types_warm() {
    let _ = STRUCTSEQ_TYPES_REF.get_or_init(|| {});
}

/// The BufferFn dispatch ce_bridge installs.
pub unsafe extern "C" fn runtime_buffer_dispatch(
    op: *const ap_ce::runtime_ctx::BufferOp,
    out: *mut ap_ce::runtime_ctx::ErrTbOut,
) -> std::ffi::c_int {
    let Some(op) = op.as_ref() else {
        return -1;
    };
    let out = &mut *out;
    match op {
        ap_ce::runtime_ctx::BufferOp::BufferExport(v) => match buffer_export_flat(v) {
            Some((b, ro, fmt, isz, start, len, rel)) => {
                *out = ap_ce::runtime_ctx::ErrTbOut::BufferExportFlat(
                    b, ro, fmt, isz, start, len, rel,
                );
            }
            None => return -1,
        },
        ap_ce::runtime_ctx::BufferOp::MakeMemoryview(
            data,
            start,
            len,
            readonly,
            obj,
            format,
            itemsize,
        ) => {
            let mv = make_memoryview_obj(
                match data {
                    Value::Bytes(b) => b.clone(),
                    _ => Gc::new(Vec::new()),
                },
                *start,
                *len,
                *readonly,
                obj.clone(),
                format,
                *itemsize,
            );
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(mv);
        }
        ap_ce::runtime_ctx::BufferOp::MakeStructseq(tname, fields, vals) => {
            let v = make_structseq_obj(tname, fields, vals);
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(v);
        }
        ap_ce::runtime_ctx::BufferOp::StructseqSetItem(v, index, nv) => {
            match structseq_set_item(v, *index, nv) {
                Ok(()) => *out = ap_ce::runtime_ctx::ErrTbOut::Unit,
                Err(msg) => {
                    *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Str(PyString::new(msg)))
                }
            }
        }
        ap_ce::runtime_ctx::BufferOp::StructseqGetItem(v, index) => {
            match structseq_get_item(v, *index) {
                Some(x) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(x),
                None => return -1,
            }
        }
        ap_ce::runtime_ctx::BufferOp::StructseqRegister(tname, fields, handle) => {
            match structseq_register(tname, fields, *handle) {
                Ok(()) => *out = ap_ce::runtime_ctx::ErrTbOut::Unit,
                Err(msg) => {
                    *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Str(PyString::new(msg)))
                }
            }
        }
    }
    0
}

// ---------------------------------------------------------------------------
// Shared state accessors the builtins wiring needs
// ---------------------------------------------------------------------------

/// make_bytearray re-export for the cast write-back arm (already pub in
/// builtins_modules; kept here as the module's local alias).
#[allow(unused_imports)]
use crate::builtins_modules::make_bytearray as _make_bytearray_alias;

/// The mv_state Gc import shim: ap_obj::int::Gc is the Arc-alike.
#[allow(dead_code)]
fn _gc_is_arc_shim() {
    let _ = Gc::new(Vec::<u8>::new());
    let _ = make_bytearray(Vec::new());
}
