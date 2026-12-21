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

pub const RELEASED_MSG: &str = "operation forbidden on released memoryview object";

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

/// --- sl-460 (gh #460) --- extend a memoryview Opaque with the N-D
/// face (ndim, shape, strides, explicit nbytes, suboffsets presence).
/// Payload views never call this (they keep the 1-D defaults).
fn attach_nd_face(
    v: &Value,
    ndim: i64,
    shape: &[i64],
    strides: &[i64],
    nbytes: i64,
    suboffsets: bool,
) {
    if let Value::Obj(o) = v {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(s("<ndim>"), i(ndim));
        let _ = a.set(
            s("<shape>"),
            Value::List(PyList::from_vec(shape.iter().map(|x| i(*x)).collect())),
        );
        let _ = a.set(
            s("<strides>"),
            Value::List(PyList::from_vec(strides.iter().map(|x| i(*x)).collect())),
        );
        let _ = a.set(s("<nbytes>"), i(nbytes));
        let _ = a.set(s("<suboffsets>"), Value::Bool(suboffsets));
        // gh #539: CPython's len(view) on an N-D view is shape[0] — the
        // <len> row IS the 0-th axis (the ctor band already mints it that
        // way for spec-slot exports; the cast(shape=) reshape and the
        // gh #539 slice views ride the same rule here).
        if ndim >= 1 {
            if let Some(&d0) = shape.first() {
                let _ = a.set(s("<len>"), i(d0));
            }
        }
    }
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
    // --- sl-460 (gh #460) --- the N-D face a spec-slot export carries.
    // Payload-face views (bytes/bytearray) keep ndim=1, empty shape/
    // strides (the 1-D fallback semantics), and nbytes derived
    // (len*itemsize) exactly as before.
    pub ndim: i64,
    pub shape: Vec<i64>,
    pub strides: Vec<i64>,
    /// The CPython nbytes face: len(view) * itemsize (the documented
    /// N-D sharp edge — NOT the stride-span for non-1-D views). -1 =
    /// "not explicit" (payload views derive it).
    pub nbytes: i64,
    /// True when the export carried suboffsets (the INDIRECT face).
    pub suboffsets: bool,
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
            // gh #439: a bytearray-backed view reads THROUGH the live
            // bytearray (CPython's buffer view semantics): ba[0] = 'J'
            // after memoryview(ba) is visible to tobytes()/mv[i]/bytes().
            // The <buffer> clone stays as the fallback face for views
            // over non-live exporters (spec-slot snapshots, re-exports).
            let data = match a.get(&s("<obj>")) {
                Some(Value::Obj(bo)) if bo.kind == ObjKind::Opaque && bo.name == "bytearray" => {
                    bytearray_data_pub(bo.as_ref()).unwrap_or(data)
                }
                // gh #439: array-backed views read through the live
                // array buffer the same way (av.tolist() after a[i] = v).
                Some(Value::Obj(bo)) if bo.kind == ObjKind::Opaque && bo.name == "array.array" => {
                    crate::array::arr_state(&Value::Obj(bo.clone()))
                        .ok()
                        .map(|st| st.data)
                        .unwrap_or(data)
                }
                _ => data,
            };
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
            // --- sl-460 --- the N-D face (absent on payload views -> 1-D
            // defaults; shape/strides ride as int lists).
            let ndim = g("<ndim>")
                .and_then(|v| v.as_int())
                .and_then(|v| v.to_i64())
                .unwrap_or(1);
            let read_irow = |k: &str| -> Vec<i64> {
                match g(k) {
                    Some(Value::List(l)) => l
                        .items()
                        .iter()
                        .filter_map(|x| x.as_int().and_then(|n| n.to_i64()))
                        .collect(),
                    _ => Vec::new(),
                }
            };
            let shape = read_irow("<shape>");
            let strides = read_irow("<strides>");
            let nbytes = g("<nbytes>")
                .and_then(|v| v.as_int())
                .and_then(|v| v.to_i64())
                .unwrap_or(-1);
            let suboffsets = matches!(g("<suboffsets>"), Some(Value::Bool(true)));
            Ok(MvState {
                data,
                start,
                len,
                readonly,
                released,
                format,
                itemsize,
                obj,
                ndim,
                shape,
                strides,
                nbytes,
                suboffsets,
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
            ));
        }
    };
    // Re-export of an existing view: CPython shares obj and the WINDOW
    // (memoryview(mv) re-wraps the same memory, format carried). The
    // sl-460 face: an N-D view's ndim/shape/strides/nbytes carry too.
    if let Value::Obj(o) = &arg {
        if o.kind == ObjKind::Opaque && o.name == "memoryview" {
            let st = mv_state(&arg)?;
            if st.released {
                return Err(released_err());
            }
            let mv = make_memoryview_obj(
                st.data,
                st.start,
                st.len,
                st.readonly,
                st.obj.clone().or(Some(arg.clone())),
                &st.format,
                st.itemsize,
            );
            if st.ndim != 1 || !st.shape.is_empty() {
                attach_nd_face(
                    &mv,
                    st.ndim,
                    &st.shape,
                    &st.strides,
                    st.nbytes,
                    st.suboffsets,
                );
            }
            return Ok(mv);
        }
    }
    // --- sl-460 (gh #460) --- SPEC-SLOT EXPORTERS: a PyType_FromSpec
    // type that declared Py_bf_getbuffer exports through its slot (the
    // ap-ce registry slice-A built; the C-side PyObject_GetBuffer was
    // already correct). Route the PYTHON memoryview() ctor through the
    // same resolution so the view fields (format/readonly/ndim/shape/
    // strides) match CPython; the exporter's own error text rides.
    if let Value::Obj(_o) = &arg {
        match unsafe { ap_ce::exports_buffer::slot_export_of_value(&arg) } {
            Ok(Some((data, readonly, format, itemsize, ndim, shape, strides, nlen, suboff))) => {
                // CPython: len(view) = shape[0] (or 1 for 0-d); nbytes
                // stays the EXPORTER's view.len (the N-D sharp edge —
                // the stride span is NOT nbytes). For ndim<=1 the view
                // length is the element count.
                let vlen = if ndim <= 0 {
                    1
                } else if shape.first().is_some_and(|x| *x >= 0) {
                    shape[0]
                } else {
                    nlen
                };
                let fmt = if format.is_empty() { "B" } else { &format };
                let mv = make_memoryview_obj(
                    Gc::new(data),
                    0,
                    vlen,
                    readonly,
                    Some(arg.clone()),
                    fmt,
                    itemsize,
                );
                attach_nd_face(&mv, ndim, &shape, &strides, nlen, suboff);
                return Ok(mv);
            }
            Ok(None) => {}
            Err((class, msg)) => return Err(raise(&class, msg)),
        }
    }
    // gh #483: array.array exports its raw buffer with the typecode's
    // struct format and C itemsize; the view is ELEMENT-counted
    // (len(view) == nelem, strides == itemsize) like CPython's
    // memoryview(array('i', [1,2])) — nbytes == byte span (8 for two i's,
    // live-probed: memoryview(A('i',[1,2])).nbytes == 8, len == 2).
    if let Value::Obj(o) = &arg {
        if o.kind == ObjKind::Opaque && o.name == "array.array" {
            let (tc, isz, data) = crate::array::arr_state(&arg)
                .map(|st| (st.tc, st.itemsize, st.data))
                .map_err(|_| {
                    raise(
                        "TypeError",
                        "memoryview: a bytes-like object is required, not 'array.array'",
                    )
                })?;
            let fmt = crate::array::mv_format_of(tc);
            let nelem = if isz <= 0 {
                0
            } else {
                data.len() / isz as usize
            };
            // <len> = element count (CPython len(view)), <nbytes> explicit
            // byte span via the sl-460 N-D face (shape (nelem,), strides
            // (itemsize,)); view_bytes multiplies len*itemsize internally.
            // gh #439: array.array is a WRITABLE exporter (CPython
            // memoryview(array('i',[...])).readonly == False; mv[i] = v
            // writes the array element) — the RO flag was the v0 posture.
            let mv =
                make_memoryview_obj(data, 0, nelem as i64, false, Some(arg.clone()), &fmt, isz);
            attach_nd_face(&mv, 1, &[nelem as i64], &[isz], nelem as i64 * isz, false);
            return Ok(mv);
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
    // --- sl-460 --- the N-D face (payload views: ndim 1, empty rows ->
    // every branch below collapses to the pre-fix byte face).
    let ndim = ivalue("<ndim>", 1);
    let row_len = |k: &str| -> Vec<i64> {
        match grab(k) {
            Some(Value::List(l)) => l
                .items()
                .iter()
                .filter_map(|x| x.as_int().and_then(|n| n.to_i64()))
                .collect(),
            _ => Vec::new(),
        }
    };
    let shape = row_len("<shape>");
    let strides = row_len("<strides>");
    let nbytes_explicit = ivalue("<nbytes>", -1);
    let has_suboff = matches!(grab("<suboffsets>"), Some(Value::Bool(true)));
    drop(a);

    // Contiguity per CPython's IsContiguous (the strided N-D face rides
    // the pinned truth; the payload face (no rows) stays all-True).
    // C-order: stride[k] == product(shape[k+1..]) * itemsize;
    // F-order: stride[k] == product(shape[..k]) * itemsize.
    let (c_contig, f_contig) = if ndim == 1 || shape.is_empty() {
        (true, true)
    } else if has_suboff || strides.len() != ndim as usize {
        (false, false)
    } else {
        (
            strides.iter().enumerate().all(|(k, s)| {
                let above: i64 = shape[k + 1..].iter().product();
                *s == above * itemsize
            }),
            strides.iter().enumerate().all(|(k, s)| {
                let below: i64 = shape[..k].iter().product();
                *s == below * itemsize
            }),
        )
    };

    let simple = |v: Value| Some(v);
    match name {
        // CPython nbytes == the EXPORTER's view.len, NOT len*itemsize
        // across all views (array -> nbytes == nelem, the pinned quirk).
        "nbytes" => simple(i(if nbytes_explicit >= 0 {
            nbytes_explicit
        } else {
            (len * itemsize).max(0)
        })),
        "itemsize" => simple(i(itemsize)),
        "ndim" => simple(i(ndim)),
        "format" => simple(s(&format)),
        "readonly" => simple(Value::Bool(readonly)),
        "c_contiguous" => simple(Value::Bool(c_contig)),
        "f_contiguous" => simple(Value::Bool(f_contig)),
        "contiguous" => simple(Value::Bool(c_contig || f_contig)),
        "shape" => simple(if shape.is_empty() {
            Value::Tuple(Gc::new(ap_obj::value::Tuple(vec![i(len)])))
        } else {
            Value::Tuple(Gc::new(ap_obj::value::Tuple(
                shape.iter().map(|x| i(*x)).collect(),
            )))
        }),
        "strides" => simple(if strides.is_empty() {
            Value::Tuple(Gc::new(ap_obj::value::Tuple(vec![i(itemsize)])))
        } else {
            Value::Tuple(Gc::new(ap_obj::value::Tuple(
                strides.iter().map(|x| i(*x)).collect(),
            )))
        }),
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
                // --- sl-460 --- N-D multi-index write through the stride
                // face (snapshot buffer, replace-write-back: the runtime
                // model aliases the view's <buffer>).
                if st.ndim > 1 && !st.shape.is_empty() && fname == "__setitem__" {
                    let key = required(rest, "subscript")?;
                    let val = rest
                        .get(1)
                        .ok_or_else(|| raise("TypeError", "memoryview.setitem: missing value"))?;
                    let idx = tuple_indices(key)?;
                    let off = nd_element_offset(&st, &idx)?;
                    let x = val
                        .as_int()
                        .and_then(|n| n.to_i64())
                        .ok_or_else(|| raise("TypeError", "an integer is required"))?;
                    let o = off.max(0) as usize;
                    let isz = st.itemsize.max(1) as usize;
                    let mut data = (*st.data).clone();
                    if o + isz > data.len() {
                        return Err(raise("IndexError", "index out of bounds"));
                    }
                    let mut v = x;
                    for k in 0..isz {
                        data[o + k] = (v & 0xff) as u8;
                        v >>= 8;
                    }
                    if let Value::Obj(ob) = &recv {
                        let _ = ob
                            .attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .set(s("<buffer>"), Value::Bytes(Gc::new(data)));
                    }
                    return Ok(Value::None);
                }
                // gh #439 (bf_getbuffer band): writable 1-D CONTIGUOUS
                // views take CPython's item/slice assignment face (the
                // memoryview/bytearray interplay): mv[i] = 0..255 writes
                // one byte; mv[a:b] = bytes-like replaces an EQUAL span
                // (a bytearray-backed view is written THROUGH — live
                // visibility; a snapshot view (spec-slot export) writes
                // its own buffer). Probed CPython 3.14.7 texts pinned.
                if fname == "__setitem__" {
                    let rhs = rest.get(1).cloned();
                    let k1 = required(rest, "subscript")?;
                    return mv_setitem_1d(&st, &recv, &k1, rhs.as_ref());
                }
                Err(raise("TypeError", "cannot delete memory"))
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
                // --- sl-460 --- CPython: hashing is restricted to the
                // byte formats. An N-D slot view (ndim>1) or a
                // non-'B'/'b'/'c' format raises with the exact text
                // (windowed 1-D byte views stay hashable by content).
                if st.ndim > 1 || !matches!(st.format.as_str(), "B" | "b" | "c") {
                    return Err(raise(
                        "ValueError",
                        "memoryview: hashing is restricted to formats 'B', 'b' or 'c'",
                    ));
                }
                let b = view_bytes(&st);
                Ok(i(ap_obj::hash::hash_bytes(&b)))
            }
            "tobytes" => Ok(Value::Bytes(Gc::new(view_bytes(&st)))),
            "tolist" => {
                // --- sl-460 --- N-D: nested lists over the shape (the
                // row-major C-order recursion over the stride face).
                if st.ndim > 1 && !st.shape.is_empty() {
                    let total: i64 = st.shape.iter().product();
                    let mut flat: Vec<i64> = Vec::with_capacity(total as usize);
                    for t in 0..total {
                        let mut rem = t;
                        let mut idx: Vec<i64> = vec![0; st.ndim as usize];
                        for k in (0..st.ndim as usize).rev() {
                            let sh = st.shape[k].max(1);
                            idx[k] = rem % sh;
                            rem /= sh;
                        }
                        let off = nd_element_offset(&st, &idx)?;
                        flat.push(nd_read_element(&st, off).unwrap_or(0));
                    }
                    return Ok(nest_from_rowmajor(&st.shape, &flat));
                }
                // gh #483: tolist decodes per FORMAT (memoryview(A('i',
                // [7,8])).tolist() == [7, 8]); byte views unchanged.
                let lst: Vec<Value> = mv_elements(&st);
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
            "toreadonly" => {
                let mv = make_memoryview_obj(
                    st.data.clone(),
                    st.start,
                    st.len,
                    true,
                    st.obj.clone(),
                    &st.format,
                    st.itemsize,
                );
                if st.ndim != 1 || !st.shape.is_empty() {
                    attach_nd_face(&mv, st.ndim, &st.shape, &st.strides, st.nbytes, false);
                }
                Ok(mv)
            }
            "count" => {
                let x = required(rest, "count")?;
                let needle = byte_of(x)?;
                // --- sl-460 --- CPython: count demands a sub-view walk
                // (the pinned text differs from index's lookup text).
                if st.ndim > 1 {
                    return Err(raise(
                        "NotImplementedError",
                        "multi-dimensional sub-views are not implemented",
                    ));
                }
                let n = view_bytes(&st).into_iter().filter(|b| *b == needle).count();
                Ok(i(n as i64))
            }
            "index" => {
                let x = required(rest, "index")?;
                let needle = byte_of(x)?;
                if st.ndim > 1 {
                    return Err(raise(
                        "NotImplementedError",
                        "multi-dimensional lookup is not implemented",
                    ));
                }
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
                        ));
                    }
                };
                let casted = mv_cast(&st, &recv, &fmt)?;
                // gh #539: cast(shape=[...]) — CPython's 2nd argument
                // reshapes the casted view onto an N-D stride face (the
                // sl-460 N-D machinery consumes it). The shape product
                // must equal the element count; the mismatch text is
                // pinned in the gh539 differential pins (live-probed).
                if let Some(new_shape) = _kwargs
                    .iter()
                    .find(|(k, _)| k == "shape")
                    .map(|(_, v)| v.clone())
                {
                    let dims: Vec<i64> = match &new_shape {
                        Value::List(l) => l
                            .items()
                            .iter()
                            .filter_map(|x| x.as_int().and_then(|n| n.to_i64()))
                            .collect(),
                        Value::Tuple(t) => {
                            t.0.iter()
                                .filter_map(|x| x.as_int().and_then(|n| n.to_i64()))
                                .collect()
                        }
                        Value::Int(n) => vec![n.to_i64().unwrap_or(0)],
                        _ => Vec::new(),
                    };
                    let cst = mv_state(&casted)?;
                    let prod: i64 = dims.iter().product();
                    if dims.is_empty() || prod * cst.itemsize != cst.len * cst.itemsize {
                        return Err(raise(
                            "TypeError",
                            "memoryview: product(shape) * itemsize != buffer size",
                        ));
                    }
                    // C-order strides for the new shape.
                    let mut strides = vec![0i64; dims.len()];
                    let mut acc = cst.itemsize;
                    for k in (0..dims.len()).rev() {
                        strides[k] = acc;
                        acc *= dims[k];
                    }
                    attach_nd_face(
                        &casted,
                        dims.len() as i64,
                        &dims,
                        &strides,
                        cst.len * cst.itemsize,
                        false,
                    );
                }
                Ok(casted)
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

/// gh #539: the 1-D element stride in BYTES. Explicit stride face
/// (sl-460 rows / gh #539 sliced views) -> row stride; payload views ->
/// itemsize (the contiguous default).
fn mv_stride0(st: &MvState) -> i64 {
    if st.ndim >= 1 && !st.shape.is_empty() && st.strides.len() == st.ndim as usize {
        st.strides[0]
    } else {
        st.itemsize
    }
}

/// gh #539: is this a 1-D view whose element stride differs from itemsize
/// (a strided slice — step != 1 composition)?
fn mv_is_strided_1d(st: &MvState) -> bool {
    st.ndim == 1 && !st.shape.is_empty() && st.strides.len() == 1 && st.strides[0] != st.itemsize
}

/// gh #539: is this a 1-D view whose element stride differs from itemsize
/// (a strided slice — step != 1 composition)? Public: the iter arm in
/// builtins_modules routes strided views through the element walk.
pub fn mv_is_strided_pub(st: &MvState) -> bool {
    mv_is_strided_1d(st)
}

/// The view's window bytes (a snapshot — iteration/eq/hash/tobytes).
/// `<len>` is in ELEMENTS (cast views have itemsize>1); the byte window is
/// start .. start + len*itemsize.
///
/// --- sl-460 (gh #460) --- N-D slot-export views: CPython's tobytes
/// GATHERS via the strides in C-index order and stops at nbytes (the
/// exporter's view.len — the pinned F-order sharp edge). Payload views
/// (no shape/strides rows) keep the 1-D window logic byte-identical.
fn view_bytes(st: &MvState) -> Vec<u8> {
    // --- sl-460 (gh #460) --- N-D slot-export views: CPython's tobytes
    // GATHERS via the strides in C-index order and stops at nbytes (the
    // exporter's view.len — the pinned F-order sharp edge). Payload views
    // (no shape/strides rows) keep the 1-D window logic byte-identical.
    let gather_nd = st.ndim > 1 && !st.shape.is_empty() && st.strides.len() == st.ndim as usize;
    // --- gh #539 --- a 1-D view with a non-itemsize element stride (a
    // step != 1 slice): gather ELEMENT-unit too (mv[a::2].tobytes() must
    // skip elements, not slide a byte window).
    let gather_1d = st.ndim == 1
        && !st.shape.is_empty()
        && st.strides.len() == 1
        && st.strides[0] != st.itemsize;
    if gather_nd || gather_1d {
        let total_items: i64 = st.shape.iter().product();
        // gh #539: a strided 1-D slice's nbytes face is the ELEMENT byte
        // count (oracle: memoryview(b)[2:9:2].nbytes == 4 — NOT the
        // stride span). The sl-460 N-D face keeps its explicit-nbytes
        // sharp edge; sliced views mint explicit = -1 and derive here.
        let want = if gather_nd && st.nbytes >= 0 {
            (st.nbytes as usize).min((total_items * st.itemsize).max(0) as usize)
        } else {
            (total_items * st.itemsize).max(0) as usize
        };
        let mut out = Vec::with_capacity(want);
        'gather: for t in 0..total_items {
            // C-order multi-index -> stride offset (bytes).
            let mut rem = t;
            let mut off: i64 = st.start;
            for k in (0..st.ndim as usize).rev() {
                let sh = st.shape[k].max(1);
                let idx = rem % sh;
                rem /= sh;
                off += idx * st.strides[k];
            }
            let o = off.clamp(0, st.data.len() as i64) as usize;
            for j in 0..st.itemsize.max(0) as usize {
                if out.len() >= want {
                    break 'gather;
                }
                match o.checked_add(j).and_then(|x| st.data.get(x)) {
                    Some(byte) => out.push(*byte),
                    None => break 'gather,
                }
            }
        }
        return out;
    }
    let nbytes = (st.len * st.itemsize).max(0);
    let s0 = st.start.clamp(0, st.data.len() as i64) as usize;
    let e0 = (st.start + nbytes).clamp(0, st.data.len() as i64) as usize;
    st.data.as_ref()[s0..e0.max(s0)].to_vec()
}

/// --- sl-460 --- element read/write offset for an N-D multi-index.
fn nd_element_offset(st: &MvState, idx: &[i64]) -> Result<i64, Flow> {
    if idx.len() != st.ndim as usize || st.shape.len() != st.ndim as usize {
        return Err(raise(
            "TypeError",
            format!(
                "cannot index {}-dimension view with {}-element tuple",
                st.ndim,
                idx.len()
            ),
        ));
    }
    let mut off = st.start;
    for k in 0..idx.len() {
        let sh = st.shape[k];
        let mut x = idx[k];
        if x < 0 {
            x += sh;
        }
        if !(0..sh).contains(&x) {
            return Err(raise(
                "IndexError",
                // CPython memoryobject.c: 1-based axis number.
                format!("index out of bounds on dimension {}", k + 1),
            ));
        }
        let stride = st.strides.get(k).copied().unwrap_or(st.itemsize);
        off += x * stride;
    }
    Ok(off)
}

/// --- sl-460 --- multi-byte element LE read at a byte offset.
fn nd_read_element(st: &MvState, off: i64) -> Option<i64> {
    let o = off.max(0) as usize;
    let mut v: i64 = 0;
    for k in (0..st.itemsize.max(0) as usize).rev() {
        v = (v << 8) | *st.data.get(o + k)? as i64;
    }
    Some(v)
}

/// gh #483: decode the view element at index k per the view's FORMAT
/// (CPython struct-style unpack: byte formats -> ints, multi-byte int
/// formats LE signed/unsigned, f/d floats, w/u codepoints). Used by
/// __iter__ and tolist so a format-'i' view iterates [7, 8], not the
/// raw bytes [7, 0, 0, 0, 8, 0, 0, 0].
pub fn mv_element_value(st: &MvState, k: i64) -> Option<Value> {
    let isz = st.itemsize.max(1) as usize;
    // gh #539: ELEMENT-unit addressing rides the view's own stride (a
    // step != 1 slice addresses start + k*stride_bytes, NOT the packed
    // start + k*itemsize window).
    let off = (st.start.max(0) + k * mv_stride0(st)) as usize;
    let bytes = st.data.get(off..off + isz)?;
    let le_u = |n: usize| -> u64 {
        let mut v: u64 = 0;
        for j in 0..n.min(8) {
            v |= (*bytes.get(j).unwrap_or(&0) as u64) << (8 * j);
        }
        v
    };
    let f = st.format.as_str();
    Some(match f {
        "b" => i(le_u(1) as u8 as i8 as i64),
        "c" => Value::Bytes(Gc::new(bytes[..1.min(isz)].to_vec())),
        "B" => i(le_u(1) as i64),
        "h" => i(le_u(2) as u16 as i16 as i64),
        "H" => i(le_u(2) as i64),
        "i" | "l" if f == "i" => i(le_u(4) as u32 as i32 as i64),
        "I" | "L" if f == "I" => i(le_u(4) as i64),
        "l" => i(le_u(if isz >= 8 { 8 } else { 4 }) as i64),
        "L" => i(le_u(if isz >= 8 { 8 } else { 4 }) as i64),
        "q" => i(le_u(8) as i64),
        "Q" => i(le_u(8) as i64),
        "f" => {
            let mut b4 = [0u8; 4];
            b4.copy_from_slice(&bytes[..4.min(isz)]);
            Value::Float(f32::from_le_bytes(b4) as f64)
        }
        "d" => {
            let mut b8 = [0u8; 8];
            b8[..isz.min(8)].copy_from_slice(&bytes[..isz.min(8)]);
            Value::Float(f64::from_le_bytes(b8))
        }
        "w" | "u" | "W" | "U" => i(le_u(4) as i64),
        "?" => Value::Bool(le_u(1) != 0),
        _ => i(le_u(isz) as i64),
    })
}

/// The view's element list (format-decoded) for tolist/iter.
pub fn mv_elements(st: &MvState) -> Vec<Value> {
    (0..st.len.max(0))
        .map(|k| mv_element_value(st, k))
        .collect::<Option<Vec<_>>>()
        .unwrap_or_else(|| {
            // Fallback: byte-window ints (pre-existing posture for
            // malformed windows).
            view_bytes(st).into_iter().map(|b| i(b as i64)).collect()
        })
}

/// --- sl-460 --- build nested lists from a row-major flat element run.
fn nest_from_rowmajor(shape: &[i64], flat: &[i64]) -> Value {
    fn rec(shape: &[i64], flat: &[i64], pos: &mut usize) -> Value {
        if shape.len() <= 1 {
            let take = shape.first().copied().unwrap_or(flat.len() as i64).max(0) as usize;
            let lo = (*pos).min(flat.len());
            let hi = (lo + take).min(flat.len());
            let row: Vec<Value> = flat[lo..hi].iter().map(|x| i(*x)).collect();
            *pos = hi;
            return Value::List(PyList::from_vec(row));
        }
        let per: usize = shape[1..].iter().product::<i64>().max(0) as usize;
        let mut rows: Vec<Value> = Vec::new();
        for _ in 0..shape[0].max(0) {
            let lo = (*pos).min(flat.len());
            let hi = (lo + per).min(flat.len());
            // The child consumes the SLICED window (its own cursor runs
            // over flat[lo..hi], starting at 0); the parent's cursor
            // advances by the window span. A shared cursor emptied every
            // row after the first (the child left *pos at the window end
            // and the next parent lo snapped past the data).
            let mut child_pos = 0usize;
            rows.push(rec(&shape[1..], &flat[lo..hi], &mut child_pos));
            *pos = hi;
        }
        Value::List(PyList::from_vec(rows))
    }
    let mut pos = 0usize;
    rec(shape, flat, &mut pos)
}

/// --- sl-460 --- tuple-key -> index row (N-D subscript).
fn tuple_indices(key: &Value) -> Result<Vec<i64>, Flow> {
    match key {
        Value::Tuple(t) => {
            let idx: Vec<i64> =
                t.0.iter()
                    .filter_map(|x| x.as_int().and_then(|n| n.to_i64()))
                    .collect();
            if idx.len() != t.0.len() {
                return Err(raise("TypeError", "invalid index (v0)"));
            }
            Ok(idx)
        }
        Value::Int(n) => Ok(vec![n.to_i64().unwrap_or(0)]),
        other => Err(raise(
            "TypeError",
            format!(
                "memoryview indices must be integers, not {}",
                other.type_name()
            ),
        )),
    }
}

/// --- sl-460 --- axis-0 slice over an N-D stride face: window shape[0]
/// (CPython: the slice view keeps ndim, re-bases start on the row span).
fn mv_nd_slice(st: &MvState, recv: &Value, key: &Value) -> BResult {
    let parts = match key {
        Value::Obj(o) => o
            .slice_parts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        _ => Vec::new(),
    };
    let get_i =
        |x: &Value, dflt: i64| -> i64 { x.as_int().and_then(|v| v.to_i64()).unwrap_or(dflt) };
    let n0 = st.shape.first().copied().unwrap_or(0);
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
            Value::None => n0,
            x => get_i(x, n0),
        })
        .unwrap_or(n0);
    let step = parts
        .get(2)
        .map(|v| match v {
            Value::None => 1,
            x => get_i(x, 1),
        })
        .unwrap_or(1);
    if step == 0 {
        return Err(raise("ValueError", "slice step cannot be zero"));
    }
    // gh #539: slice INDICES are ELEMENT-unit on axis 0 (each index steps
    // the row stride, not one byte). CPython slice.indices semantics:
    // negative bounds count from n0; a negative step counts DOWN from the
    // top bound and keeps the stride's sign on the sub-view.
    let norm = |x: i64| if x < 0 { n0 + x } else { x };
    let row_stride = st.strides.first().copied().unwrap_or(st.itemsize);
    let (lo, hi, rows, stride0) = if step > 0 {
        let lo = norm(lo_raw).clamp(0, n0);
        let hi = norm(hi_raw).clamp(0, n0);
        (
            lo,
            hi,
            ((hi - lo) + step - 1).div_euclid(step).max(0),
            row_stride * step,
        )
    } else {
        // Negative step: default bounds flip (None lo -> n0-1, None hi ->
        // "before 0"); walk downward; keep shape rows = visited count.
        let lo = match parts.first() {
            Some(Value::None) | None => n0 - 1,
            Some(x) => norm(get_i(x, n0 - 1)).clamp(0, n0 - 1),
        };
        let hi = match parts.get(1) {
            Some(Value::None) | None => -1,
            Some(x) => norm(get_i(x, -1)).clamp(-1, n0),
        };
        let rows = if hi < lo {
            ((lo - hi) + (-step) - 1).div_euclid(-step).max(0)
        } else {
            0
        };
        (lo, hi, rows, row_stride * step)
    };
    let mut shape = st.shape.clone();
    shape[0] = rows;
    let mv = make_memoryview_obj(
        st.data.clone(),
        st.start + lo * row_stride,
        rows,
        st.readonly,
        st.obj.clone().or(Some(recv.clone())),
        &st.format,
        st.itemsize,
    );
    // nbytes: rows * (per-row byte span) via the stride face.
    let mut per_row: i64 = st.itemsize;
    for k in 1..st.ndim.max(0) as usize {
        let sh = st.shape.get(k).copied().unwrap_or(1).max(1);
        let s = st.strides.get(k).copied().unwrap_or(st.itemsize).abs();
        per_row += (sh - 1) * s;
    }
    // gh #539: the sub-view's axis-0 stride carries the slice step
    // (oracle: cast('B', shape=[2,4])[::-1] -> strides (-4, 1)).
    let mut new_strides = st.strides.clone();
    if !new_strides.is_empty() {
        new_strides[0] = stride0;
    }
    attach_nd_face(
        &mv,
        st.ndim,
        &shape,
        &new_strides,
        (rows * per_row).max(0),
        st.suboffsets,
    );
    Ok(mv)
}

/// Public subscript entry (methods.rs memoryview arm + __getitem__).
pub fn mv_subscript(st: &MvState, recv: &Value, key: &Value) -> BResult {
    mv_getitem(st, recv, key)
}

/// --- sl-460 (gh #460) --- the public window/gather bytes for the
/// bytes(memoryview) builtin arm (CPython PyObject_Bytes semantics).
pub fn view_bytes_pub(st: &MvState) -> Vec<u8> {
    view_bytes(st)
}

/// Subscript: int -> element int; slice -> NEW view over the same buffer
/// with start/len windowing (CPython returns a memoryview).
fn mv_getitem(st: &MvState, recv: &Value, key: &Value) -> BResult {
    // gh #539: the CPython key dialect (probed 3.14.7) — a non-int/
    // non-slice key on ANY ndim raises `TypeError: memoryview: invalid
    // slice key`; a 1-element int tuple indexes that element; an EMPTY
    // tuple demands a sub-view (`NotImplementedError: sub-views are not
    // implemented`); a tuple carrying a slice is "multi-dimensional
    // slicing" (`NotImplementedError` ... not implemented).
    if !matches!(key, Value::Int(_) | Value::Bool(_)) && !is_slice(key) {
        if let Value::Tuple(t) = key {
            if t.0.is_empty() {
                return Err(raise(
                    "NotImplementedError",
                    "sub-views are not implemented",
                ));
            }
            if t.0
                .iter()
                .all(|x| matches!(x, Value::Int(_) | Value::Bool(_)))
            {
                let idx: Vec<i64> =
                    t.0.iter()
                        .filter_map(|x| x.as_int().and_then(|n| n.to_i64()))
                        .collect();
                if idx.len() == 1 && st.ndim == 1 {
                    // mv[(i,)] == mv[i] (1-D singleton tuple).
                    return mv_getitem(st, recv, &i(idx[0]));
                }
                // gh #539: a tuple SHORTER than ndim (any ndim) demands a
                // sub-view — CPython's NotImplementedError (probed:
                // m2[(0,)] and m2[()] both raise "sub-views are not
                // implemented" on the 2-D cast face).
                if idx.len() < st.ndim as usize || st.ndim == 0 {
                    return Err(raise(
                        "NotImplementedError",
                        "sub-views are not implemented",
                    ));
                }
                let off = nd_element_offset(st, &idx)?;
                return match nd_read_element(st, off) {
                    Some(x) => Ok(i(x)),
                    None => Err(raise("IndexError", "index out of bounds")),
                };
            }
            // Any slice inside the tuple: the CPython key VALIDITY gate
            // first — a tuple that MIXES an int with a slice on ANY axis
            // raises `TypeError: memoryview: invalid slice key` (probed:
            // m2[0,1:2], m2[:,1], m2[0:1,1], m2[0,:]); an all-slice
            // tuple (any steps) reaches the slicing demand
            // `NotImplementedError: multi-dimensional slicing is not
            // implemented` (probed: m2[0:2,0:2], m2[:, :], m2[0:1,:]).
            let has_int =
                t.0.iter()
                    .any(|x| matches!(x, Value::Int(_) | Value::Bool(_)));
            if has_int {
                return Err(raise("TypeError", "memoryview: invalid slice key"));
            }
            return Err(raise(
                "NotImplementedError",
                "multi-dimensional slicing is not implemented",
            ));
        }
        return Err(raise("TypeError", "memoryview: invalid slice key"));
    }
    // --- sl-460 (gh #460) --- N-D slot-export views: an int index is a
    // sub-view demand (CPython: NotImplementedError); a full-length tuple
    // indexes the element via the stride face.
    if st.ndim > 1 && !st.shape.is_empty() {
        match key {
            Value::Int(_) => {
                return Err(raise(
                    "NotImplementedError",
                    "multi-dimensional sub-views are not implemented",
                ));
            }
            Value::Obj(_) if is_slice(key) => {
                // Axis-0 slice over the stride face: window the shape
                // (CPython keeps ndim, re-bases on the first row span).
                return mv_nd_slice(st, recv, key);
            }
            _ => unreachable!("gh #539: tuple/non-int keys answered above"),
        }
    }
    match key {
        Value::Int(n) => {
            let idx = n.to_i64().unwrap_or(0);
            let norm = if idx < 0 { st.len + idx } else { idx };
            if !(0..st.len).contains(&norm) {
                // gh #539: CPython's 1-D int index raises the DIMENSIONAL
                // text on ANY live 1-D view (probed 3.14.7: plain OOB and
                // strided OOB both answer "index out of bounds on
                // dimension 1").
                return Err(raise("IndexError", "index out of bounds on dimension 1"));
            }
            if st.itemsize == 1 {
                // gh #539: ELEMENT-unit addressing via the view's stride
                // (a step != 1 slice indexes start + k*stride).
                let off = (st.start.max(0) + norm * mv_stride0(st)) as usize;
                let b = st
                    .data
                    .get(off)
                    .copied()
                    .ok_or_else(|| raise("IndexError", "index out of bounds on dimension 1"))?;
                Ok(i(b as i64))
            } else {
                // Multi-byte element: little-endian unsigned read.
                let off = (st.start + norm * mv_stride0(st)) as usize;
                let data = st.data.as_ref();
                let mut v: i64 = 0;
                for k in (0..st.itemsize as usize).rev() {
                    v = (v << 8) | data[off + k] as i64;
                }
                Ok(i(v))
            }
        }
        Value::Obj(_) if is_slice(key) => {
            // gh #539: FULL slice semantics — the slice start/stop are in
            // ELEMENTS (start offset scales by the element stride), a
            // step != 1 sub-view carries stride = stride*step (negative
            // steps walk down and flip the stride sign), and the sub-view
            // SHARES the exporter (obj face) with C-format/itemsize ride.
            // Oracle texts: step 0 -> ValueError "slice step cannot be
            // zero"; a non-castable-format rule only gates cast() (a
            // strided slice of a cast 'i' view is legal: format 'i' rides,
            // element reads stay LE per itemsize).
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
            let stride0 = mv_stride0(st);
            let step = parts
                .get(2)
                .map(|v| match v {
                    Value::None => 1,
                    x => get_i(x, 1),
                })
                .unwrap_or(1);
            if step == 0 {
                return Err(raise("ValueError", "slice step cannot be zero"));
            }
            let norm = |x: i64| if x < 0 { st.len + x } else { x };
            let (lo, nlen) = if step > 0 {
                let lo = norm(
                    parts
                        .first()
                        .map(|v| match v {
                            Value::None => 0,
                            x => get_i(x, 0),
                        })
                        .unwrap_or(0),
                )
                .clamp(0, st.len);
                let hi = norm(
                    parts
                        .get(1)
                        .map(|v| match v {
                            Value::None => st.len,
                            x => get_i(x, st.len),
                        })
                        .unwrap_or(st.len),
                )
                .clamp(0, st.len);
                (lo, ((hi - lo) + step - 1).div_euclid(step).max(0))
            } else {
                let lo = match parts.first() {
                    Some(Value::None) | None => st.len - 1,
                    Some(x) => norm(get_i(x, st.len - 1)).clamp(0, st.len - 1),
                };
                let hi = match parts.get(1) {
                    Some(Value::None) | None => -1,
                    Some(x) => norm(get_i(x, -1)).clamp(-1, st.len),
                };
                let nlen = if hi < lo {
                    ((lo - hi) + (-step) - 1).div_euclid(-step).max(0)
                } else {
                    0
                };
                (lo, nlen)
            };
            let mv = make_memoryview_obj(
                st.data.clone(),
                st.start + lo * stride0,
                nlen,
                st.readonly,
                st.obj.clone().or(Some(recv.clone())),
                &st.format,
                st.itemsize,
            );
            // gh #539: the sub-view carries the stride face
            // (stride0 * step — the flattened element stride), shape
            // (nlen,), and element-count nbytes (the oracle's face for
            // sliced views). A negative step keeps the SIGNED stride.
            attach_nd_face(
                &mv,
                1,
                &[nlen],
                &[stride0 * step],
                nlen * st.itemsize,
                false,
            );
            Ok(mv)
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

/// gh #439 (bf_getbuffer band): writable 1-D item/slice assignment —
/// the memoryview/bytearray interplay the issue repro exercises.
/// CPython semantics (probed 3.14.7):
///   * mv[i] = int 0..255        -> one byte written ("memoryview:
///     invalid value for format 'B'" ValueError out of range; IndexError
///     "index out of bounds on dimension N" out of bounds);
///   * mv[i] = non-int           -> TypeError "memoryview: invalid type
///     for format 'B'";
///   * mv[a:b] = bytes-like      -> equal-span replace ("a bytes-like
///     object is required, not 'int'" for a non-buffer rhs; "memoryview
///     assignment: lvalue and rvalue have different structures" for a
///     span mismatch or a non-1 step; "cannot delete memory" for del);
///   * write-through: a bytearray-backed view mutates the LIVE bytearray
///     (bytearray_mutate); snapshot views (spec-slot exports) write their
///     own buffer.
/// 1-D only: N-D multi-index writes are sl-460's face (handled above).
fn mv_setitem_1d(st: &MvState, recv: &Value, key: &Value, rhs: Option<&Value>) -> BResult {
    if st.readonly {
        return Err(raise("TypeError", "cannot modify read-only memory"));
    }
    let bytes_of = |v: &Value| -> Option<Vec<u8>> { view_bytes_of_other(v) };
    // Item form: mv[i] = int.
    if let Value::Int(n) = key {
        let idx = n.to_i64().unwrap_or(0);
        let norm = if idx < 0 { st.len + idx } else { idx };
        if !(0..st.len).contains(&norm) {
            return Err(raise(
                "IndexError",
                format!("index out of bounds on dimension {}", st.ndim.max(1)),
            ));
        }
        let isz = st.itemsize.max(1) as usize;
        // The VALUE is the rhs (an int); the non-int rhs is CPython's
        // "memoryview: invalid type for format 'B'" TypeError.
        let Some(rv) = rhs else {
            return Err(raise("TypeError", "cannot delete memory"));
        };
        let v = match rv {
            Value::Int(m) => match m.to_i64() {
                Some(v) => v,
                None => {
                    return Err(raise(
                        "ValueError",
                        format!("memoryview: invalid value for format '{}'", st.format),
                    ))
                }
            },
            _ => {
                return Err(raise(
                    "TypeError",
                    format!("memoryview: invalid type for format '{}'", st.format),
                ))
            }
        };
        let out: Vec<u8> = if isz == 1 {
            if !(0..=255).contains(&v) {
                return Err(raise(
                    "ValueError",
                    format!("memoryview: invalid value for format '{}'", st.format),
                ));
            }
            vec![v as u8]
        } else {
            // Multi-byte element: int.to_bytes(itemsize, little) range
            // check (CPython struct semantics); negatives two's-complement.
            let bits = isz * 8;
            let lo = -(1i64 << (bits - 1));
            let hi = (1i64 << (bits - 1)) - 1;
            if isz > 8 || v < lo || v > hi {
                return Err(raise(
                    "ValueError",
                    format!("memoryview: invalid value for format '{}'", st.format),
                ));
            }
            let mut out = vec![0u8; isz];
            out[..8.min(isz)].copy_from_slice(&v.to_le_bytes()[..8.min(isz)]);
            out
        };
        // An array-backed view writes the ELEMENT (live visibility via
        // array.rs's own setitem face — repr/coercion ride along).
        if let Some(Value::Obj(ao)) = &st.obj {
            if ao.kind == ObjKind::Opaque && ao.name == "array.array" {
                if st.itemsize == 1 {
                    return mv_write_span(st, recv, norm, &out);
                }
                let av = Value::Obj(ao.clone());
                let ast = crate::array::arr_state(&av)?;
                return crate::array::arr_setitem(&av, &ast, key, rhs.unwrap_or(&Value::None))
                    .map(|_| Value::None);
            }
        }
        return mv_write_span(st, recv, norm * st.itemsize, &out);
    }
    // Slice form: mv[a:b] = bytes-like (contiguous, step 1).
    let Some(rhs) = rhs else {
        return Err(raise("TypeError", "cannot delete memory"));
    };
    if is_slice(key) {
        // Non-bytes rhs (an int of any size reaches the slice form):
        // CPython's exact TypeError.
        let Some(data) = bytes_of(rhs) else {
            return Err(raise(
                "TypeError",
                format!("a bytes-like object is required, not '{}'", rhs.type_name()),
            ));
        };
        let parts = match key {
            Value::Obj(o) => o
                .slice_parts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            _ => Vec::new(),
        };
        let get_i =
            |x: &Value, dflt: i64| -> i64 { x.as_int().and_then(|v| v.to_i64()).unwrap_or(dflt) };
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
        let norm = |x: i64| if x < 0 { st.len + x } else { x };
        let lo = norm(lo_raw).clamp(0, st.len);
        let hi = norm(hi_raw).clamp(0, st.len);
        let span = (hi - lo).max(0);
        if step != 1 || data.len() as i64 != span {
            return Err(raise(
                "ValueError",
                "memoryview assignment: lvalue and rvalue have different structures",
            ));
        }
        return mv_write_span(st, recv, lo * st.itemsize, &data);
    }
    Err(raise(
        "TypeError",
        format!(
            "memoryview indices must be integers, not {}",
            key.type_name()
        ),
    ))
}

/// The subscript_set-facing wrapper (methods.rs memoryview arm).
pub fn mv_setitem_1d_pub(st: &MvState, recv: &Value, key: &Value, rhs: Option<&Value>) -> BResult {
    mv_setitem_1d(st, recv, key, rhs)
}

/// The byte window a bytes-like Value exports (bytes / bytearray /
/// memoryview / array.array; None for anything else).
fn view_bytes_of_other(v: &Value) -> Option<Vec<u8>> {
    match v {
        Value::Bytes(b) => Some(b.as_ref().clone()),
        Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "bytearray" => {
            let d = bytearray_data_pub(o)?;
            Some(d.as_ref().clone())
        }
        Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "memoryview" => {
            let st = mv_state(v).ok()?;
            if st.released {
                return None;
            }
            Some(view_bytes(&st))
        }
        Value::Obj(o) if o.kind == ObjKind::Opaque && o.name == "array.array" => {
            let arr_st = crate::array::arr_state(v).ok()?;
            Some(arr_st.data.as_ref().clone())
        }
        _ => None,
    }
}

/// Write `data` at byte offset `byte_off` of the view's window: a
/// bytearray-backed exporter is written THROUGH (live visibility, repr
/// refresh rides); anything else writes the view's own (snapshot) buffer.
fn mv_write_span(st: &MvState, recv: &Value, byte_off: i64, data: &[u8]) -> BResult {
    // Live bytearray back-pointer: <obj> is the exporting bytearray.
    if let Some(Value::Obj(ob)) = &st.obj {
        if ob.kind == ObjKind::Opaque && ob.name == "bytearray" {
            let ba = Value::Obj(ob.clone());
            crate::builtins_modules::bytearray_mutate(&ba, |buf| {
                let s = byte_off.clamp(0, buf.len() as i64) as usize;
                let e = (byte_off + data.len() as i64).clamp(0, buf.len() as i64) as usize;
                if e - s != data.len() {
                    return Err(raise(
                        "ValueError",
                        "memoryview assignment: lvalue and rvalue have different structures",
                    ));
                }
                buf[s..e].copy_from_slice(data);
                Ok(())
            })?;
            // gh #439: the view's own snapshot (<buffer>) must reflect
            // the write too — tobytes()/mv[i] read the view face, and
            // CPython's view IS the live window.
            return mv_write_snapshot(st, recv, byte_off, data);
        }
    }
    // Snapshot buffer: clone-modify-write-back into the view's <buffer>.
    mv_write_snapshot(st, recv, byte_off, data)
}

/// Write into the view's OWN <buffer> snapshot (the tobytes/mv[i] face).
fn mv_write_snapshot(st: &MvState, recv: &Value, byte_off: i64, data: &[u8]) -> BResult {
    let mut buf = (*st.data).clone();
    let b0 = byte_off.clamp(0, buf.len() as i64) as usize;
    let e0 = (byte_off + data.len() as i64).clamp(0, buf.len() as i64) as usize;
    if e0 - b0 != data.len() {
        return Err(raise(
            "IndexError",
            format!("index out of bounds on dimension {}", st.ndim.max(1)),
        ));
    }
    buf[b0..e0].copy_from_slice(data);
    if let Value::Obj(ob) = recv {
        let _ = ob
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set(s("<buffer>"), Value::Bytes(Gc::new(buf)));
    }
    Ok(Value::None)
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
    // gh #539: a STRIDED 1-D view (step != 1 slice) is NOT C-contiguous —
    // every cast on it raises the CPython restriction text (probed:
    // cast strided byte->'i' AND array-fmt strided ->'B' both raise).
    if mv_is_strided_1d(st) {
        return Err(raise(
            "TypeError",
            "memoryview: casts are restricted to C-contiguous views",
        ));
    }
    // --- sl-460 (gh #460) --- N-D slot views: CPython's cast gate is
    // C-contiguity (and byte-family targets from a non-byte view raise
    // the pinned texts). A C-contiguous N-D view casts to 'B' by
    // flattening the gathered bytes into a 1-D byte view.
    if st.ndim > 1 && !st.shape.is_empty() {
        let c_contig = st.strides.iter().enumerate().all(|(k, s)| {
            let above: i64 = st.shape[k + 1..].iter().product();
            *s == above * st.itemsize
        });
        if matches!(fmt, "B" | "b" | "c") {
            if !c_contig {
                return Err(raise(
                    "TypeError",
                    "memoryview: casts are restricted to C-contiguous views",
                ));
            }
            let gathered = view_bytes(st);
            let n = gathered.len() as i64;
            let mv = make_memoryview_obj(
                Gc::new(gathered),
                0,
                n,
                st.readonly,
                st.obj.clone().or(Some(recv.clone())),
                fmt,
                1,
            );
            return Ok(mv);
        }
        if !matches!(st.format.as_str(), "B" | "b" | "c") {
            return Err(raise(
                "TypeError",
                "memoryview: cannot cast between two non-byte formats",
            ));
        }
        return Err(raise(
            "TypeError",
            "memoryview: casts are restricted to C-contiguous views",
        ));
    }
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
    // gh #483: the CAST domain is the BYTE SPAN (len * itemsize), not the
    // element count — memoryview(A('i',[1,2])) is a 2-ELEMENT/8-byte view;
    // .cast('B') yields 8 bytes (probe11: castB nbytes == 8). Pre-array
    // callers were all itemsize==1 where span == len, so this is exact.
    let n_elem = st.len.max(0) * st.itemsize.max(1);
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
