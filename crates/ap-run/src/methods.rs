//! Method dispatch on builtin values (str/bytes/list/dict/set methods the
//! corpus slices exercise) + dunder protocol dispatch for UserInstances
//! (`__len__`, `__bool__`, `__str__`, `__repr__` — the V048/V050/V066/f12
//! surface; the full class model is 02.03).

use crate::exc_hier::ExceptionValue;
use crate::frame::Interpreter;
use crate::Flow;

use ap_obj::dict::PyDict;
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Tuple, Value};

pub type MResult = Result<Value, Flow>;

fn raise(class: &str, msg: impl Into<String>) -> Flow {
    let m = msg.into();
    if std::env::var_os("APX_CE_TRACE").is_some()
        && class == "AttributeError"
        && m.contains("__module__")
    {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = bt.lines().filter(|l| l.contains("ap_")).take(10).collect();
        eprintln!("[t5raise] {} {}\nbt:{}", class, m, frames.join("\n"));
    }
    if class == "IndexError"
        && ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::IdxDebug)
    {
        eprintln!("APX-IDX-RAISE: IndexError {:?} at methods::raise", m);
    }
    Flow::Raise(ExceptionValue::msg(class, m))
}

/// Slice-index algorithm (S-01-15): negative bounds, clamping, step.
/// Returns the (start, stop, step) triple already clamped, CPython's
/// PySlice_GetIndicesEx behavior.
pub fn slice_indices(
    len: i64,
    lo: Option<i64>,
    hi: Option<i64>,
    step: i64,
) -> Result<(i64, i64, i64), Flow> {
    if step == 0 {
        return Err(raise("ValueError", "slice step cannot be zero"));
    }
    let mut start = match lo {
        None => {
            if step < 0 {
                len - 1
            } else {
                0
            }
        }
        Some(v) => {
            if v < 0 {
                (v + len).max(if step < 0 { -1 } else { 0 })
            } else if v > len {
                if step < 0 {
                    len - 1
                } else {
                    len
                }
            } else {
                v
            }
        }
    };
    let mut stop = match hi {
        None => {
            if step < 0 {
                -1
            } else {
                len
            }
        }
        Some(v) => {
            if v < 0 {
                (v + len).max(if step < 0 { -1 } else { 0 })
            } else if v > len {
                if step < 0 {
                    len - 1
                } else {
                    len
                }
            } else {
                v
            }
        }
    };
    // Normalize for step direction.
    if step < 0 {
        if start < stop {
            return Ok((0, 0, step)); // empty
        }
    } else if start >= stop {
        return Ok((0, 0, step)); // empty
    }
    let _ = (&mut start, &mut stop);
    Ok((start, stop, step))
}

/// Apply a slice to a sequence snapshot (chars for str, bytes, list items).
pub fn slice_seq<T: Clone>(items: &[T], lo: Option<i64>, hi: Option<i64>, step: i64) -> Vec<T> {
    let len = items.len() as i64;
    if step == 0 {
        return vec![];
    }
    let (start, stop, step) = match slice_indices(len, lo, hi, step) {
        Ok(t) => t,
        Err(_) => return vec![],
    };
    // gh #431: the step==1 forward path (the overwhelmingly common slice in
    // real code — vendored platform.libc_ver's window slide, buffer trims)
    // clones one-by-one through Vec::push with a bounds check per element;
    // bulk-copy it. T: Clone stays for the strided path.
    if step > 0 {
        let s = start.max(0) as usize;
        let e = (stop.max(0) as usize).min(items.len()).max(s);
        if step == 1 {
            return items[s..e].to_vec();
        }
        // strided forward: exact-size allocation, single pass
        let n = (e - s).div_ceil(step as usize);
        let mut out = Vec::with_capacity(n);
        let mut i = s;
        while i < e {
            out.push(items[i].clone());
            i += step as usize;
        }
        return out;
    }
    let mut out = Vec::new();
    let mut i = start;
    while i > stop {
        if i >= 0 && i < len {
            out.push(items[i as usize].clone());
        }
        i += step;
    }
    out
}

/// Normalize a possibly-SliceObj subscript into (lo, hi, step) i64s plus a
/// flag whether this was a slice at all. Non-int keys (floats) raise the
/// exact TypeError.
pub fn subscript_key(v: &Value) -> Result<Key, Flow> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::SliceObj => {
            let parts = o.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
            let get_i = |x: &Value| -> Result<Option<i64>, Flow> {
                match x {
                    Value::None => Ok(None),
                    val => val
                        .as_int()
                        .and_then(|i| i.to_i64())
                        .map(Some)
                        .ok_or_else(|| {
                            raise(
                                "TypeError",
                                "slice indices must be integers or None or have an __index__ method".to_string(),
                            )
                        }),
                }
            };
            Ok(Key::Slice {
                lo: get_i(&parts[0])?,
                hi: get_i(&parts[1])?,
                step: get_i(&parts[2])?.unwrap_or(1),
            })
        }
        Value::Int(_) | Value::Bool(_) => {
            // A3: CPython raises IndexError "cannot fit 'int' into an
            // index-sized integer" when the index does not fit a C ssize_t
            // (PyNumber_AsSsize_t with the IndexError override). The old
            // `.unwrap_or(0)` silently read element 0.
            match v.as_int().and_then(|i| i.to_i64()) {
                Some(i) => Ok(Key::Index(i)),
                None => Err(raise(
                    "IndexError",
                    "cannot fit 'int' into an index-sized integer",
                )),
            }
        }
        Value::Float(_) => Ok(Key::Float),
        other => Ok(Key::Other(other.clone())),
    }
}

pub enum Key {
    Index(i64),
    Float,
    Slice {
        lo: Option<i64>,
        hi: Option<i64>,
        step: i64,
    },
    Other(Value),
}

/// 02.08 gap re-verify (issue #19): park the CPython `_GenericAlias.__repr__`
/// text on a `typing._GenericAlias` placeholder. CPython renders
/// `_type_repr(origin)[', '.join(_type_repr(args))]` where `_type_repr` of a
/// type is `module.qualname` with the `builtins` module stripped. Without this
/// the placeholder falls to the default object-at-0x repr (`repr(List[int])`
/// etc. diverge from CPython 3.14).
///
/// LOCKING: takes at most ONE lock at a time (attrs, then released) — this
/// runs inside subscript dispatch on the executor thread; nested/attr-protocol
/// calls here would self-deadlock on the same attrs mutex (hit live: the
/// attr_get_public fallback re-locks o.attrs while our guard is held).
pub fn park_generic_alias_repr(g: &ap_obj::PyObject, origin: &Value, key: &Value) {
    let origin_txt = match origin {
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::UserClass || o.kind == ap_obj::ObjKind::Type =>
        {
            // CPython _type_repr(type) = module.qualname. Read module and
            // qualname from the class value's OWN attrs dict under a single
            // short-lived guard (class creation seeds __module__; UserClass
            // attrs mirror the class ns). NO attr-protocol fallback here —
            // it re-enters this same attrs lock.
            let (mod_v, qual_v) = {
                let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                (
                    attrs.get(&Value::Str(ap_obj::PyString::new("__module__"))),
                    attrs.get(&Value::Str(ap_obj::PyString::new("__qualname__"))),
                )
            };
            let module = mod_v
                .and_then(|v| match v {
                    Value::Str(sv) => Some(sv.as_str().to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| ap_obj::MODULE_NAME.to_string());
            let qualname = qual_v
                .and_then(|v| match v {
                    Value::Str(sv) => Some(sv.as_str().to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| o.name.clone());
            // gh #663 t20: the builtin `object`/`type` roots carry NO dict
            // __module__ (classes.rs gh #434) and their class-VALUE attrs
            // mirror defaults to the MODULE_NAME stamp (__main__) — the old
            // unconditional qualify rendered `type[__main__.type[int]]` vs
            // the oracle's `type[typing.Type[int]]`. A __main__ answer on a
            // module-less root is the default stamp, not a defining module
            // (the gh #434 posture: the roots are builtins).
            let is_builtin_root = matches!(o.name.as_str(), "object" | "type");
            if module == "builtins" || (is_builtin_root && module == ap_obj::MODULE_NAME) {
                qualname
            } else {
                format!("{}.{}", module, qualname)
            }
        }
        other => ap_obj::ops::repr(other).unwrap_or_else(|_| "object".to_string()),
    };
    let args_txt = match key {
        Value::Tuple(tp) => {
            // gh #663 t26: a Callable[ParamSpec, int] subscription parks the
            // params wrapped ([P], int); CPython's _CallableGenericAlias.__repr__
            // renders a param-expr first arg FLAT (`typing.Callable[~P, int]`)
            // while a 1-elem list of a TYPE keeps the bracketed shape
            // (`typing.Callable[[int], str]`). Unwrap a single-element
            // list/tuple whose sole member is a TypeVar/ParamSpec marker.
            let mut elems: &[Value] = &tp.0;
            let unwrapped;
            if elems.len() == 2 {
                let unwrap_single = |v: &Value| -> Option<Value> {
                    match v {
                        Value::List(l) if l.len() == 1 => {
                            let e = &l.items()[0];
                            if crate::methods::is_typevar_marker(e) {
                                Some(e.clone())
                            } else {
                                None
                            }
                        }
                        Value::Tuple(t) if t.0.len() == 1 => {
                            let e = &t.0[0];
                            if crate::methods::is_typevar_marker(e) {
                                Some(e.clone())
                            } else {
                                None
                            }
                        }
                        _ => None,
                    }
                };
                if let Some(flat0) = unwrap_single(&elems[0]) {
                    unwrapped = vec![flat0, elems[1].clone()];
                    elems = &unwrapped;
                }
            }
            elems
                .iter()
                .map(|a| arg_type_repr(a))
                .collect::<Result<Vec<_>, _>>()
                .map(|v| v.join(", "))
                .unwrap_or_default()
        }
        one => arg_type_repr(one).unwrap_or_default(),
    };
    *g.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
        Some(format!("{}[{}]", origin_txt, args_txt));
}

/// _type_repr for a single alias argument: types render module.qualname
/// (builtins stripped); everything else falls back to repr().
fn arg_type_repr(v: &Value) -> Result<String, ap_obj::PyException> {
    if let Value::Obj(o) = v {
        if o.kind == ap_obj::ObjKind::UserClass || o.kind == ap_obj::ObjKind::Type {
            // Type arms answer straight off the class name (builtin types
            // render bare — CPython _type_repr strips the builtins module);
            // UserClass arms route through park_generic_alias_repr with a
            // None key (renders `mod.name[]`, trimmed).
            if o.kind == ap_obj::ObjKind::Type {
                return Ok(o.name.clone());
            }
            let tmp = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "typing._GenericAlias");
            // gh #470: EMPTY-TUPLE key = the "no args" sentinel: the old
            // None key rendered repr(None) = 'None' -> 'X[None]' (the []
            // trim below missed it; CPython _type_repr(type) is just
            // module.qualname). A real `C[None]` subscript keeps its None
            // arg and renders 'None' through the normal path.
            park_generic_alias_repr(&tmp, v, &Value::Tuple(Gc::new(Tuple(Vec::new()))));
            let txt = tmp
                .repr_text
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or_default();
            return Ok(txt.trim_end_matches("[]").to_string());
        }
        // gh #663 t20: a nested typing alias arg (type[List[int]] — the PEP
        // 585 mint's origin is the builtin `type`, the arg is the Opaque
        // `typing._GenericAlias` placeholder for List[int]) renders as its
        // PARKED alias repr (`typing.List[int]`), not the object-at-0x
        // default form. CPython _type_repr delegates to repr(alias).
        // Namespace-kind GenericAlias mints (the PEP 585 face) carry the
        // same parked repr_text — answer both.
        if (o.kind == ap_obj::ObjKind::Opaque && o.name == "typing._GenericAlias")
            || (o.kind == ap_obj::ObjKind::Namespace
                && (o.name == "_GenericAlias" || o.name == "GenericAlias"))
        {
            // gh #663 t20 (the vendored __repr__ face FIRST): a vendored
            // typing alias carrying _name (`Type = _SpecialGenericAlias(
            // type, ..., name='Type')`) renders `typing.{_name}[args]` —
            // CPython _GenericAlias.__repr__ prefers _name over
            // _type_repr(origin) (typing.py:1537). The parked repr_text for
            // these mints goes through park_generic_alias_repr's ORIGIN
            // arm, which renders the builtin `type` root bare (`type[int]`
            // — the gh #434 builtins-strip posture), diverging from the
            // oracle's `typing.Type[int]` nested face. The vendored
            // __repr__ body is parked as the instance's __repr__ attr (a
            // bound method); call it DIRECTLY and use its exact bytes
            // before the repr_text fallback (repr_with_classes would loop
            // back into this same repr_text).
            let rep = {
                let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                attrs
                    .get(&Value::Str(PyString::new("__repr__")))
                    .map(|x| x.clone())
            };
            let rep = match rep {
                Some(rf) => Some(rf),
                // gh #663 t20: the vendored typing._GenericAlias mints are
                // USER-CLASS instances — the __repr__ body lives on the
                // class, not the instance attrs. special_lookup resolves the
                // bound method (CPython: repr(alias) dispatches
                // _GenericAlias.__repr__, which prefers _name over
                // _type_repr(origin)).
                None => crate::classes::special_lookup(
                    &crate::builtins_modules::current_interp()
                        .expect("interp live in arg_type_repr alias arm"),
                    v,
                    "__repr__",
                )
                .map(|(f, _owner)| f),
            };
            if let Some(rf) = rep {
                if let Ok(rv) = crate::interp::call_value_pub3(&rf, &[v.clone()]) {
                    if let Value::Str(sv) = &rv {
                        return Ok(sv.as_str().to_string());
                    }
                }
            }
            if let Some(txt) = o
                .repr_text
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                return Ok(txt);
            }
        }
        // gh #663 t20 (wide net): ANY Obj arg whose repr is the object-at-0x
        // default but which carries __origin__/__args__ is a typing alias —
        // render the CPython _GenericAlias.__repr__ shape from those attrs.
        if let Value::Obj(o) = v {
            let r = ap_obj::ops::repr(v).unwrap_or_default();
            if r.contains(" object at 0x") {
                // Prefer a real __repr__ face on the alias (the PEP 585 mint
                // carries one that renders typing.Type[int] etc.) — call it
                // and use the exact bytes.
                let rep = {
                    let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    attrs
                        .get(&Value::Str(PyString::new("__repr__")))
                        .map(|x| x.clone())
                };
                let rep = match rep {
                    Some(rf) => Some(rf),
                    // gh #663 t20: vendored typing._GenericAlias mints are
                    // USER-CLASS instances — the __repr__ body lives on the
                    // class, not the instance attrs (the instance-attr probe
                    // above misses). special_lookup resolves the bound
                    // method; calling it yields the CPython face
                    // (`typing.Type[int]` — _name preferred over
                    // _type_repr(origin)) BEFORE the __origin__/__args__
                    // render below, which strips the builtins module off the
                    // `type` origin and prints `type[int]`.
                    None => crate::classes::special_lookup(
                        &crate::builtins_modules::current_interp()
                            .expect("interp live in arg_type_repr alias arm"),
                        v,
                        "__repr__",
                    )
                    .map(|(f, _owner)| f),
                };
                if let Some(rf) = rep {
                    if let Ok(rv) = crate::interp::call_value_pub3(&rf, &[v.clone()]) {
                        if let Value::Str(sv) = &rv {
                            return Ok(sv.as_str().to_string());
                        }
                    }
                }
                let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                if let (Some(origin), Some(Value::Tuple(args))) = (
                    attrs.get(&Value::Str(PyString::new("__origin__"))),
                    attrs.get(&Value::Str(PyString::new("__args__"))),
                ) {
                    let args_txt = args
                        .0
                        .iter()
                        .map(arg_type_repr)
                        .collect::<Result<Vec<_>, _>>()?
                        .join(", ");
                    return Ok(format!("{}[{}]", arg_type_repr(&origin)?, args_txt));
                }
            }
        }
    }
    ap_obj::ops::repr(v)
}

/// gh #456 (PEP 585): mint the `types.GenericAlias` for a builtin `type`
/// subscription (`dict[str, int]`, `type[int]`, …) — CPython semantics:
/// __args__ FLATTENED (the subscript args are the elements, not the arg
/// tuple wrapped as one element), Namespace name "GenericAlias" (CPython
/// type(a).__name__), __parameters__ ALWAYS present (() for concrete
/// args), and repr `dict[str, int]` (module-qualified origin via
/// arg_type_repr; builtins stripped). Shared by the Type arm AND the
/// UserClass arm for the builtin `type` ROOT (classes are UserClass-kind
/// in this engine). typing.Dict and the _GenericAlias placeholders are
/// untouched.
pub(crate) fn mint_pep585_alias(o: &Gc<ap_obj::PyObject>, key: &Value) -> Value {
    let ga = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "GenericAlias");
    let args_vec: Vec<Value> = match key {
        Value::Tuple(tp) => tp.0.clone(),
        one => vec![one.clone()],
    };
    {
        let attrs = ga.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(
            Value::Str(PyString::new("__origin__")),
            Value::Obj(o.clone()),
        );
        let _ = attrs.set(
            Value::Str(PyString::new("__args__")),
            Value::Tuple(Gc::new(Tuple(args_vec.clone()))),
        );
        // T1-d: typing._GenericAlias.__getitem__ needs __parameters__
        // (TypeVar members of __args__) to compute substitutions for
        // re-subscription (defer.py
        // (_DeferredListResultListT = list[_DeferredListResultItemT[T]]).
        let mut tvs: Vec<Value> = Vec::new();
        let collect_tvs = |v: &Value, tvs: &mut Vec<Value>| {
            if let Value::Obj(vo) = v {
                if let Some(Value::Str(flag)) = vo
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .first()
                    .cloned()
                {
                    if flag.as_str() == "__ap_typevar__" {
                        tvs.push(v.clone());
                    }
                }
            }
        };
        for av in &args_vec {
            collect_tvs(av, &mut tvs);
        }
        let _ = attrs.set(
            Value::Str(PyString::new("__parameters__")),
            Value::Tuple(Gc::new(Tuple(tvs))),
        );
        // gh #459: CPython types.GenericAlias exposes the Unpack member
        // pair on EVERY alias (generic_alias.c getset list): __unpacked__
        // False and __typing_unpacked_tuple_args__ None for concrete
        // aliases. The vendored typing._eval_type GenericAlias arm reads
        // `t.__unpacked__` unguarded (typing.py:470) — a mint without the
        // member raised AttributeError('object' object has no attribute
        // '__unpacked__'), and pydantic's tuple(genexp) consumption chain
        // (gh #459 wall) hid that raise behind the collectors' silent
        // truncation, surfacing the bogus "Expected two type arguments
        // ... got 1". Park both members False/None (oracle byte).
        let _ = attrs.set(
            Value::Str(PyString::new("__unpacked__")),
            Value::Bool(false),
        );
        let _ = attrs.set(
            Value::Str(PyString::new("__typing_unpacked_tuple_args__")),
            Value::None,
        );
    }
    // CPython GenericAlias.__repr__: `origin[arg, arg]` with _type_repr
    // (module.qualname, builtins stripped). Empty args -> `list[()]`
    // (CPython prints the empty tuple form).
    {
        let args_txt = args_vec
            .iter()
            .map(arg_type_repr)
            .collect::<Result<Vec<_>, _>>()
            .unwrap_or_default()
            .join(", ");
        let inner = if args_vec.is_empty() {
            "()".to_string()
        } else {
            args_txt
        };
        // Origin display: builtin interned Types (dict/list/…) strip the
        // module; a USER-root shape (the builtin `type` here) is bare
        // "type" in CPython too (arg_type_repr defaults module-less
        // Type payloads to __main__, which is WRONG for the PEP 585
        // origin — CPython reprs type[int] as 'type[int]').
        let origin_txt = match o {
            oo if oo.kind == ap_obj::ObjKind::Type || oo.kind == ap_obj::ObjKind::UserClass => {
                // gh #663 t20: the origin module lookup reads oo.attrs FIRST
                // (the mirror rows), then the class payload dict. The builtin
                // `object`/`type` roots carry NO dict __module__ (classes.rs
                // gh #434) and their attrs mirror defaults to the
                // MODULE_NAME stamp (__main__) — qualifying produced
                // `type[__main__.type[int]]` vs the oracle's
                // `type[typing.Type[int]]` / `type[int]` bare faces. Treat a
                // `__main__` answer on a module-less root as module-less
                // (the gh #434 posture: the roots are builtins).
                let module = {
                    let attrs = oo.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    match attrs.get(&Value::Str(PyString::new("__module__"))) {
                        Some(Value::Str(s)) => Some(s.as_str().to_string()),
                        _ => None,
                    }
                }
                .or_else(|| {
                    oo.class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .and_then(|t| match t.dict.get_str("__module__") {
                            Some(Value::Str(s)) => Some(s.as_str().to_string()),
                            _ => None,
                        })
                });
                let is_builtin_root = matches!(oo.name.as_str(), "object" | "type");
                match module {
                    Some(m)
                        if m != "builtins" && !(is_builtin_root && m == ap_obj::MODULE_NAME) =>
                    {
                        format!("{}.{}", m, oo.name)
                    }
                    _ => oo.name.clone(),
                }
            }
            _ => ap_obj::ops::repr(&Value::Obj(o.clone())).unwrap_or_else(|_| "object".to_string()),
        };
        *ga.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(format!("{}[{}]", origin_txt, inner));
    }
    Value::Obj(ga)
}

/// R56: CPython `_type_repr(origin)` — builtin/Type origins strip the
/// module; UserClass keeps the class display face. Mirrors the PEP 585
/// mint's origin rendering (park_generic_alias_repr would default a
/// module-less builtin Type to `__main__.list`).
fn r56_origin_repr(origin: &Value) -> String {
    match origin {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Type => o.name.clone(),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => o.class_display_name_pub(),
        other => ap_obj::ops::repr(other).unwrap_or_else(|_| "object".to_string()),
    }
}

/// R56: re-park the substituted alias repr (`origin[arg, ...]`) with the
/// fresh-args rendering (CPython copy_with re-renders; the source repr
/// still names the TypeVars).
fn r56_repark_alias_repr(g: &ap_obj::PyObject, origin: &Value, new_args: &[Value]) {
    let args_txt = new_args
        .iter()
        .map(arg_type_repr)
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_default()
        .join(", ");
    *g.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
        Some(format!("{}[{}]", r56_origin_repr(origin), args_txt));
}

/// obj[key] read.
/// R56 (gh #600): is this value the engine's `__ap_typevar__` marker?
fn r56_is_typevar(v: &Value) -> bool {
    matches!(v, Value::Obj(o) if {
        o.slice_parts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .first()
            .map(|p| matches!(p, Value::Str(ps) if ps.as_str() == "__ap_typevar__"))
            .unwrap_or(false)
    })
}

/// gh #663 t26: public face of the `__ap_typevar__` marker probe (the
/// Callable repr unwrap in park_generic_alias_repr uses it).
pub fn is_typevar_marker(v: &Value) -> bool {
    r56_is_typevar(v)
}

/// R56: collect the DISTINCT free TypeVars inside one arm in encounter
/// order (identity via the heap-stable payload address — the same
/// `typing.TypeVar` object recurs across arms, CPython __parameters__
/// counts it ONCE).
fn r56_collect_tvs(v: &Value, out: &mut Vec<usize>) {
    if r56_is_typevar(v) {
        let id = ap_obj::value::addr_of_value(v);
        if !out.contains(&id) {
            out.push(id);
        }
        return;
    }
    if let Value::Obj(o) = v {
        let is_alias = (o.kind == ap_obj::ObjKind::Opaque && o.name == "typing._GenericAlias")
            || (o.kind == ap_obj::ObjKind::Namespace
                && (o.name == "_GenericAlias" || o.name == "GenericAlias"));
        if is_alias {
            let args: Vec<Value> = {
                if o.kind == ap_obj::ObjKind::Opaque {
                    let sp = o.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                    match sp.get(1) {
                        Some(Value::Tuple(t)) => t.0.clone(),
                        Some(other) => vec![other.clone()],
                        None => Vec::new(),
                    }
                } else {
                    match o
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("__args__")))
                    {
                        Some(Value::Tuple(t)) => t.0.clone(),
                        _ => Vec::new(),
                    }
                }
            };
            for a in &args {
                r56_collect_tvs(a, out);
            }
        }
    }
}

/// R56: substitute TypeVar occurrences in one union arm through the
/// IDENTITY BINDING map (CPython binds by TypeVar identity: the same
/// TypeVar at several arm positions takes the SAME param value), with a
/// shared positional cursor for first-encounter binding. Non-alias,
/// non-TypeVar arms pass through unchanged.
fn r56_substitute_arm(
    v: &Value,
    kv: &[Value],
    ki: &mut usize,
    binding: &mut Vec<(usize, Value)>,
) -> Value {
    if r56_is_typevar(v) {
        let id = ap_obj::value::addr_of_value(v);
        if let Some((_, bound)) = binding.iter().find(|(bid, _)| *bid == id) {
            return bound.clone();
        }
        if *ki < kv.len() {
            let out = kv[*ki].clone();
            *ki += 1;
            binding.push((id, out.clone()));
            return out;
        }
        return v.clone();
    }
    if let Value::Obj(o) = v {
        let is_alias = (o.kind == ap_obj::ObjKind::Opaque && o.name == "typing._GenericAlias")
            || (o.kind == ap_obj::ObjKind::Namespace
                && (o.name == "_GenericAlias" || o.name == "GenericAlias"));
        if is_alias {
            if o.kind == ap_obj::ObjKind::Opaque {
                let (origin, new_args) = {
                    let sp = o.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                    let origin = sp.first().cloned().unwrap_or(Value::None);
                    let old = match sp.get(1) {
                        Some(Value::Tuple(t)) => t.0.clone(),
                        Some(other) => vec![other.clone()],
                        None => Vec::new(),
                    };
                    let new_args: Vec<Value> = old
                        .iter()
                        .map(|a| r56_substitute_arm(a, kv, ki, binding))
                        .collect();
                    (origin, new_args)
                };
                let g = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "typing._GenericAlias");
                *g.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![
                    origin.clone(),
                    Value::Tuple(Gc::new(Tuple(new_args.clone()))),
                ];
                {
                    let mut at = g.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let _ = at.set(
                        Value::Str(PyString::new("__args__")),
                        Value::Tuple(Gc::new(Tuple(new_args.clone()))),
                    );
                }
                // The substituted alias reprs like a fresh mint (CPython
                // copy_with re-renders): re-park from origin + new args.
                r56_repark_alias_repr(&g, &origin, &new_args);
                return Value::Obj(g);
            }
            // Namespace mint: fresh alias carrying substituted __args__.
            let origin = match o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("__origin__")))
            {
                Some(v) => Some(v.clone()),
                None => None,
            };
            let old = match o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("__args__")))
            {
                Some(Value::Tuple(t)) => t.0.clone(),
                _ => Vec::new(),
            };
            let new_args: Vec<Value> = old
                .iter()
                .map(|a| r56_substitute_arm(a, kv, ki, binding))
                .collect();
            let ga = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, &o.name);
            {
                let attrs = ga.attrs.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(ov) = &origin {
                    let _ = attrs.set(Value::Str(PyString::new("__origin__")), ov.clone());
                }
                let _ = attrs.set(
                    Value::Str(PyString::new("__args__")),
                    Value::Tuple(Gc::new(Tuple(new_args.clone()))),
                );
                let _ = attrs.set(
                    Value::Str(PyString::new("__parameters__")),
                    Value::Tuple(Gc::new(Tuple(Vec::new()))),
                );
            }
            // The substituted alias reprs like a fresh mint — re-park from
            // origin + new args (the source repr still names the TypeVars).
            if let Some(ov) = &origin {
                r56_repark_alias_repr(&ga, ov, &new_args);
            } else if let Some(txt) = o
                .repr_text
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                *ga.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(txt);
            }
            return Value::Obj(ga);
        }
    }
    v.clone()
}

pub fn subscript_get(obj: &Value, key: &Value) -> MResult {
    let k = subscript_key(key)?;
    match (obj, &k) {
        (Value::Str(s), Key::Index(i)) => {
            // D3 (memperf audit 2026-11-06): ASCII fast path — byte index,
            // no Vec<char> materialization per access. `for i in
            // range(len(s)): s[i]` was O(n) per access (O(n^2) per loop);
            // non-ASCII strings fall back to the code-point walk.
            if s.is_ascii() {
                let text = s.as_str(); // Ascii repr: a `str` by construction
                let idx = normalize_index(*i, text.len() as i64)
                    .ok_or_else(|| raise("IndexError", "string index out of range"))?;
                let byte = text.as_bytes()[idx as usize] as char;
                return Ok(Value::Str(PyString::new(byte.to_string())));
            }
            // V016/B2/F1: code-point indexing (WTF-8 safe) — chars() on a
            // surrogate sequence is UB (invalid char). from_code_points
            // stores the single surrogate back as WTF-8.
            let cps = s.code_points();
            let idx = normalize_index(*i, cps.len() as i64)
                .ok_or_else(|| raise("IndexError", "string index out of range"))?;
            Ok(Value::Str(PyString::from_code_points([cps[idx as usize]])))
        }
        (Value::Str(s), Key::Slice { lo, hi, step }) => {
            if *step == 0 {
                return Err(raise("ValueError", "slice step cannot be zero"));
            }
            // D3: ASCII fast path — slice over bytes (same chars), and the
            // common step==1 case borrows the byte range with no per-char
            // collect at all.
            if s.is_ascii() {
                let text = s.as_str(); // Ascii repr: a `str` by construction
                let bytes = text.as_bytes();
                if *step == 1 {
                    let (start, stop, _) = slice_indices(bytes.len() as i64, *lo, *hi, *step)
                        .map_err(|_| raise("IndexError", "string index out of range"))?;
                    let start = start.max(0) as usize;
                    let stop = (stop.max(0) as usize).min(bytes.len());
                    if start >= stop {
                        return Ok(Value::Str(PyString::new(String::new())));
                    }
                    return Ok(Value::Str(PyString::new(text[start..stop].to_string())));
                }
                let out: Vec<u8> = slice_seq(bytes, *lo, *hi, *step);
                return Ok(Value::Str(PyString::from_wtf8(out)));
            }
            // B2/F1 step 11: slice by CODE POINT (a lone surrogate is one).
            let cps = s.code_points();
            let out: Vec<u32> = slice_seq(&cps, *lo, *hi, *step);
            Ok(Value::Str(PyString::from_code_points(out)))
        }
        (Value::Str(_), Key::Float) => Err(raise(
            "TypeError",
            "string indices must be integers, not 'float'",
        )),
        (Value::Bytes(b), Key::Index(i)) => {
            let idx = normalize_index(*i, b.len() as i64)
                .ok_or_else(|| raise("IndexError", "index out of range"))?;
            Ok(Value::Int(Int::from_i64(b[idx as usize] as i64)))
        }
        (Value::Bytes(b), Key::Slice { lo, hi, step }) => {
            if *step == 0 {
                return Err(raise("ValueError", "slice step cannot be zero"));
            }
            let out = slice_seq(b, *lo, *hi, *step);
            Ok(Value::Bytes(Gc::new(out)))
        }
        // gh #234: a non-int/non-slice key on a list raises CPython's
        // `list indices must be integers or slices, not {type}` (reached via
        // operator.itemgetter("a")(list) among others) instead of falling to
        // the generic not-subscriptable arm.
        (Value::List(_), Key::Other(k)) => Err(raise(
            "TypeError",
            format!(
                "list indices must be integers or slices, not {}",
                k.type_name()
            ),
        )),
        (Value::List(l), Key::Index(i)) => {
            let idx = normalize_index(*i, l.len() as i64).ok_or_else(|| {
                if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::IdxDebug) {
                    eprintln!(
                        "APX-IDX-DEBUG: list len={} idx={} (list index out of range)",
                        l.len(),
                        *i
                    );
                    let bt = std::backtrace::Backtrace::force_capture();
                    eprintln!("APX-IDX-BACKTRACE:\n{bt}");
                    crate::interp::LAST_PY_LOC.with(|c| {
                        let (f, l) = &*c.borrow();
                        eprintln!("APX-IDX-PYLOC: {f}:{l}");
                    });
                }
                raise("IndexError", "list index out of range")
            })?;
            Ok(l.get(idx as usize).unwrap_or(Value::None))
        }
        (Value::List(l), Key::Slice { lo, hi, step }) => {
            if *step == 0 {
                return Err(raise("ValueError", "slice step cannot be zero"));
            }
            // gh #600 R93 (the R92 wedge fix, mutator side): the items
            // guard MUST drop before from_vec — from_vec registers the
            // mint, the flush ladder can fire a collect, and the
            // collector's edges_of scans THIS list; a guard held across
            // the mint self-wedged the scan on the (then-blocking)
            // items lock (R92: frozen 33 min, CPU 0.0). Explicit inner
            // block so the drop point is structural (release-optimizer-
            // proof per the lock-discipline rule).
            let out = {
                let items = l.items();
                slice_seq(&items, *lo, *hi, *step)
            };
            Ok(Value::List(PyList::from_vec(out)))
        }
        (Value::Tuple(t), Key::Index(i)) => {
            let idx = normalize_index(*i, t.len() as i64)
                .ok_or_else(|| raise("IndexError", "tuple index out of range"))?;
            Ok(t.0[idx as usize].clone())
        }
        (Value::Tuple(t), Key::Slice { lo, hi, step }) => {
            if *step == 0 {
                return Err(raise("ValueError", "slice step cannot be zero"));
            }
            let out = slice_seq(&t.0, *lo, *hi, *step);
            Ok(Value::Tuple(Gc::new(Tuple(out))))
        }
        (Value::Dict(d), _) => {
            // TIER-ROUTE R1 VERDICT (gh #358/#359): the (Dict, Str) terminal
            // route was BUILT AND MEASURED here and REGRESSED the lane —
            // both candidate terminals (get_str_decidable, then the
            // mono-key probe_cache_get_hashed route the JIT seam rides)
            // ran 0.886-0.902x vs the generic body across 12+ interleaved
            // A/B legs on every str shape (32k distinct keys AND the
            // mono-cache's served 256-key repeated shape). The generic
            // body below is already the cheapest landed route for Str
            // queries (py_hash's on-object cache + one guard-safe probe
            // beat both terminals' extra machinery: the &str memo's
            // HashMap lookup, the ladder tick + stamp + row-miss
            // double-walk). Route verdict per the brief: KEPT TREE (the
            // generic body), arm REMOVED, no dead knob left. The residual
            // str-row gap is the bytecode opcode -> subscript_get hop +
            // probe (emitter-scale inline work — PC campaign class).
            // TIER-ROUTE R3 (gh #358/#359): the (Dict, i64-band Int) arm
            // — TREE-tier parity with the bytecode loop's landed A1 arm.
            // Every non-promoted caller (module-level code, cold paths,
            // tree-fallback bodies) pays the generic probe below with a
            // per-candidate BigUint deep clone on the p09 ~7/8 Big-key
            // domain. `get_i64_raw_arm` answers with pure payload
            // arithmetic. Semantics: an Int key is always hashable (no
            // unhashable path to reproduce); hash rides the exact
            // `hash_i64` band logic; hit = value verbatim; DEFINITIVE
            // miss = the identical KeyError payload (the key object);
            // ABSTAIN (undecidable entry class per #172/#175, kill-switch
            // off, contended try_lock) = fall through to the generic body
            // UNCHANGED. Kill-switch: rides APX_DICT_BC_I64 (the shared
            // A1/B1/R3 A/B surface, default ON).
            if crate::bytecode_interp::bc_i64_arm_enabled() {
                if let Value::Int(i) = &key {
                    if let Some(raw) = i.to_i64() {
                        if raw < ap_obj::int::SMI_MIN || raw > ap_obj::int::SMI_MAX {
                            let h = ap_obj::hash::hash_i64(raw) as u64;
                            match d.get_i64_raw_arm(raw, h) {
                                Ok(Some(v)) => return Ok(v),
                                Ok(None) => {
                                    return Err(Flow::Raise(ExceptionValue::new(
                                        "KeyError",
                                        vec![key.clone()],
                                    )));
                                }
                                Err(()) => {}
                            }
                        }
                    }
                }
            }
            // Unhashable lookup keys raise the dict-key phrasing (V043):
            // outer key type + the offending member type (CPython scans
            // tuples for the first unhashable element).
            // Issue #66: hash ONCE — the old path paid py_hash here for the
            // unhashable check AND again inside d.get() (hash_int's 2^61-1
            // modulo was a visible leaf in the P09 getitem profile).
            // gh #569 family 7: a USER-INSTANCE key hashes through the
            // product __hash__ consult FIRST (py_hash's identity fallback
            // never errs for a UserInstance).
            let h = if matches!(key, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance) {
                if let Some(iv) = crate::builtins_modules::current_interp() {
                    match crate::interp::user_hash_pub(&iv, key) {
                        Some(Ok(h)) => h as u64,
                        // gh #569 wording: the dict READ surface re-phrases
                        // the bare unhashable TypeError with the dict-key
                        // dialect (CPython dict_contains/lookdict).
                        Some(Err(Flow::Raise(e))) => {
                            let inner = e.args.first().and_then(|v| match v {
                                ap_obj::Value::Str(s) => Some(
                                    s.as_str()
                                        .trim_start_matches("unhashable type: '")
                                        .trim_end_matches('\'')
                                        .to_string(),
                                ),
                                _ => None,
                            });
                            if e.class == "TypeError" {
                                if let Some(inner) = inner {
                                    let outer = inner.clone();
                                    return Err(raise(
                                        "TypeError",
                                        format!(
                                            "cannot use '{}' as a dict key (unhashable type: '{}')",
                                            outer, inner
                                        ),
                                    ));
                                }
                            }
                            return Err(Flow::Raise(e));
                        }
                        Some(Err(other)) => return Err(other),
                        None => match ap_obj::ops::hash(key) {
                            Ok(h) => h as u64,
                            Err(_) => {
                                let inner = first_unhashable_type(key)
                                    .unwrap_or_else(|| key_type_name(key));
                                return Err(raise(
                                    "TypeError",
                                    format!(
                                        "cannot use '{}' as a dict key (unhashable type: '{}')",
                                        key_type_name(key),
                                        inner
                                    ),
                                ));
                            }
                        },
                    }
                } else {
                    match ap_obj::ops::hash(key) {
                        Ok(h) => h as u64,
                        Err(_) => {
                            let inner =
                                first_unhashable_type(key).unwrap_or_else(|| key_type_name(key));
                            return Err(raise(
                                "TypeError",
                                format!(
                                    "cannot use '{}' as a dict key (unhashable type: '{}')",
                                    key_type_name(key),
                                    inner
                                ),
                            ));
                        }
                    }
                }
            } else {
                match ap_obj::ops::hash(key) {
                    Ok(h) => h as u64,
                    Err(_) => {
                        let inner =
                            first_unhashable_type(key).unwrap_or_else(|| key_type_name(key));
                        return Err(raise(
                            "TypeError",
                            format!(
                                "cannot use '{}' as a dict key (unhashable type: '{}')",
                                key_type_name(key),
                                inner
                            ),
                        ));
                    }
                }
            };
            // gh #392: identity-before-equality for NaN keys — CPython's
            // lookdict pointer terminal, anchor form. A NaN key lookup
            // answers ONLY the entry whose key anchors the SAME token
            // (anchor equality; per the registry's bits-key contract on
            // `anchor_of_nan`, same-bit-pattern NaNs are one anchor —
            // the runtime's object-identity precision for inline floats).
            // A NaN with a DIFFERENT bit pattern falls through and raises
            // KeyError via the get_hashed miss below (values_eq's Float
            // arm answers false for every NaN pair). V053's
            // any-NaN-matches-any-NaN approximation is retired.
            if matches!(key, Value::Float(f) if f.is_nan()) {
                for (k, v) in d.items() {
                    if let Some((ka, qa)) = ap_obj::dict::nan_identity_pair(&k, key) {
                        if ka == qa {
                            return Ok(v);
                        }
                    } else if crate::interp::value_is_pub(&k, key) {
                        return Ok(v);
                    }
                }
            }
            // gh #638: the checked probe carries a user-__eq__ raise out of
            // the lookup (CPython lookdict aborts with the error).
            match d.get_hashed_checked(key, h) {
                Ok(Some(v)) => Ok(v),
                Ok(None) => Err(Flow::Raise(ExceptionValue::new(
                    "KeyError",
                    vec![key.clone()],
                ))),
                Err(e) => {
                    let mut ev = ExceptionValue::new(&e.class, Vec::new());
                    if !e.message.is_empty() {
                        ev.args =
                            vec![ap_obj::Value::Str(ap_obj::PyString::new(e.message.clone()))];
                    }
                    Err(Flow::Raise(ev))
                }
            }
        }
        // 02.04a (interp bug #7, vendored-stdlib stress): PEP 585 generic
        // alias `list[int]` — types.py reads type(list[int]) at import.
        // v0: a stub GenericAlias value (no runtime generic semantics).
        // 02.08-full part 1: NamedTuple subscript (sys.version_info[:2]).
        (Value::Obj(o), _) if o.kind == ap_obj::ObjKind::NamedTuple => {
            // gh #228: a class __getitem__ override wins first (CPython
            // u[k] calls type(u).__getitem__; platform.uname_result.
            // __getitem__ = tuple(self)[key] = 5 fields + processor).
            {
                let t_opt = o
                    .type_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .and_then(|w| w.upgrade());
                if let Some(t) = t_opt {
                    if let Some((entry, owner)) = t.lookup_with_owner("__getitem__") {
                        let is_native = matches!(&entry, Value::Obj(eo) if eo.kind == ap_obj::ObjKind::BuiltinFn && eo.name.starts_with("__ap_namedtuple_"));
                        let is_default = owner.name == "tuple" || owner.name == "object";
                        if !is_native && !is_default {
                            let interp_rc =
                                crate::builtins_modules::current_interp().ok_or_else(|| {
                                    Flow::Raise(crate::exc_hier::ExceptionValue::new(
                                        "SystemError",
                                        vec![],
                                    ))
                                })?;
                            let bm = ap_obj::PyObject::with_self(
                                ap_obj::ObjKind::BoundMethod,
                                "__getitem__",
                                obj.clone(),
                            );
                            *bm.func.lock().unwrap_or_else(|p| p.into_inner()) =
                                Some(entry.clone());
                            *bm.method_owner.lock().unwrap_or_else(|p| p.into_inner()) =
                                Some(std::sync::Arc::downgrade(&owner));
                            let kv = match &k {
                                Key::Index(i) => Value::Int(ap_obj::Int::from_i64(*i)),
                                Key::Float => {
                                    return Err(raise(
                                        "TypeError",
                                        "tuple indices must be integers or slices, not float",
                                    ));
                                }
                                Key::Slice { lo, hi, step } => {
                                    let sl =
                                        ap_obj::PyObject::new(ap_obj::ObjKind::SliceObj, "slice");
                                    let ints: Vec<Value> = [
                                        lo.map(|x| Value::Int(ap_obj::Int::from_i64(x))),
                                        hi.map(|x| Value::Int(ap_obj::Int::from_i64(x))),
                                        Some(Value::Int(ap_obj::Int::from_i64(*step))),
                                    ]
                                    .into_iter()
                                    .flatten()
                                    .collect();
                                    *sl.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) =
                                        ints;
                                    Value::Obj(sl)
                                }
                                Key::Other(v) => v.clone(),
                            };
                            return match crate::interp::call_value_pub(
                                &interp_rc,
                                &Value::Obj(bm),
                                &[kv],
                                &[],
                            ) {
                                Ok(v) => Ok(v),
                                Err(Flow::Raise(e)) => Err(Flow::Raise(e)),
                                Err(other) => Err(other),
                            };
                        }
                    }
                }
            }
            let vals = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("<values>")))
                .map(|v| match v {
                    Value::List(l) => l.items().to_vec(),
                    _ => Vec::new(),
                })
                .unwrap_or_default();
            match &k {
                Key::Index(idx) => {
                    let i = normalize_index(*idx, vals.len() as i64)
                        .ok_or_else(|| raise("IndexError", "tuple index out of range"))?;
                    Ok(vals[i as usize].clone())
                }
                Key::Slice { lo, hi, step } => Ok(Value::Tuple(Gc::new(Tuple(slice_seq(
                    &vals, *lo, *hi, *step,
                ))))),
                _ => Err(raise(
                    "TypeError",
                    format!(
                        "tuple indices must be integers or slices, not {}",
                        key.type_name()
                    ),
                )),
            }
        }
        // collections.deque subscript (native opaque): negative indices,
        // IndexError "deque index out of range".
        (Value::Obj(o), Key::Index(i))
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "deque" =>
        {
            let (items, _) = crate::builtins_modules::deque_state_pub(obj)?;
            let idx = normalize_index(*i, items.len() as i64)
                .ok_or_else(|| raise("IndexError", "deque index out of range"))?;
            Ok(items[idx as usize].clone())
        }
        (Value::Obj(o), Key::Slice { lo, hi, step })
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "deque" =>
        {
            if *step == 0 {
                return Err(raise("ValueError", "slice step cannot be zero"));
            }
            let (items, _) = crate::builtins_modules::deque_state_pub(obj)?;
            let out = slice_seq(&items, *lo, *hi, *step);
            Ok(crate::builtins_modules::make_deque_pub(out, None))
        }
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::Opaque && o.name == "deque" => {
            Err(raise(
                "TypeError",
                "deque indices must be integers or slices, not str",
            ))
        }
        // 02.08-full p2: re.Match[m] / re.Pattern[...] subscripts.
        (Value::Obj(o), k) if o.kind == ap_obj::ObjKind::Opaque && o.name == "re.Match" => {
            let kv = match k {
                Key::Index(i) => Value::Int(Int::from_i64(*i)),
                Key::Other(v) => v.clone(),
                Key::Float => {
                    return Err(raise(
                        "TypeError",
                        "group() argument must be str or int, not float",
                    ));
                }
                Key::Slice { .. } => {
                    return Err(raise(
                        "TypeError",
                        "group() argument must be str or int, not slice",
                    ));
                }
            };
            crate::builtins_modules::re_dispatch("Match.__getitem__", &[obj.clone(), kv], &[])
        }
        // T1-d: re-subscription of a _GenericAlias alias (list[T][int]) —
        // substitute __parameters__ with the new args (v0 identity sub).
        (Value::Obj(o), _k)
            if o.kind == ap_obj::ObjKind::Namespace
                && (o.name == "_GenericAlias" || o.name == "GenericAlias") =>
        {
            // gh #456: PEP 585 aliases ALWAYS carry __parameters__ (empty
            // when concrete) — only TypeVar-bearing aliases re-substitute;
            // gate on NON-EMPTY, and keep the source alias's name (the
            // PEP 585 mint is "GenericAlias", the placeholder legacy is
            // "_GenericAlias").
            let params_nonempty = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("__parameters__")))
                .map(|pv| match pv {
                    Value::Tuple(t) => !t.0.is_empty(),
                    _ => false,
                })
                .unwrap_or(false);
            if params_nonempty {
                let ga = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, &o.name);
                {
                    let attrs = ga.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let origin = o
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("__origin__")))
                        .unwrap_or(Value::None);
                    let _ = attrs.set(Value::Str(PyString::new("__origin__")), origin);
                    // v0 substitution: walk __args__, replace TypeVar
                    // positions with the subscription args (single-arg form).
                    let old_args = o
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("__args__")));
                    let mut new_args: Vec<Value> = Vec::new();
                    if let Some(Value::Tuple(t)) = &old_args {
                        let kv: Vec<Value> = match key {
                            Value::Tuple(tt) => tt.0.clone(),
                            other => vec![other.clone()],
                        };
                        let mut ki = 0usize;
                        for av in &t.0 {
                            let is_tv = matches!(av, Value::Obj(vo) if {
                                let sp = vo.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                                matches!(sp.first(), Some(Value::Str(ps)) if ps.as_str() == "__ap_typevar__")
                            });
                            if is_tv && ki < kv.len() {
                                new_args.push(kv[ki].clone());
                                ki += 1;
                            } else {
                                new_args.push(av.clone());
                            }
                        }
                    }
                    // gh #456: the substituted alias reprs like a fresh
                    // mint (list[T][int] -> `list[int]` in CPython) —
                    // re-park repr_text from the new args (the source
                    // alias's parked repr still names the TypeVars).
                    // Built BEFORE new_args moves into the attrs write.
                    let substituted_repr = o
                        .repr_text
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone()
                        .and_then(|txt| {
                            txt.find('[').map(|pos| {
                                let origin = txt[..pos].to_string();
                                let args_txt = new_args
                                    .iter()
                                    .map(arg_type_repr)
                                    .collect::<Result<Vec<_>, _>>()
                                    .unwrap_or_default()
                                    .join(", ");
                                format!("{}[{}]", origin, args_txt)
                            })
                        });
                    let _ = attrs.set(
                        Value::Str(PyString::new("__args__")),
                        Value::Tuple(Gc::new(Tuple(new_args))),
                    );
                    // All params substituted → empty __parameters__.
                    let _ = attrs.set(
                        Value::Str(PyString::new("__parameters__")),
                        Value::Tuple(Gc::new(Tuple(Vec::new()))),
                    );
                    if let Some(txt) = substituted_repr {
                        *ga.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(txt);
                    }
                }
                return Ok(Value::Obj(ga));
            }
            // No non-empty __parameters__ (fully-substituted / concrete
            // alias): v0 inert — return a fresh alias carrying the same
            // origin/args (gh #456: keep the source name and carry
            // __parameters__ + the parked repr so dict[str,int][int]-style
            // re-subscription stays CPython-flat in shape).
            let ga = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, &o.name);
            {
                let attrs = ga.attrs.lock().unwrap_or_else(|p| p.into_inner());
                for src_key in ["__origin__", "__args__", "__parameters__"] {
                    if let Some(vv) = o
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new(src_key)))
                    {
                        let _ = attrs.set(Value::Str(PyString::new(src_key)), vv);
                    }
                }
            }
            // gh #456: carry the source alias's parked repr so the inert
            // re-subscription product still renders (oracle raises
            // "not a generic class" here; ours stays v0-inert, but the
            // GENERIC-OBJECT repr must not leak back).
            if let Some(txt) = o
                .repr_text
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                *ga.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(txt);
            }
            Ok(Value::Obj(ga))
        }
        // gh #600 R110 - THE NDARRAY SUBSCRIPT SURFACE (gated
        // APX_CE_R110_SUBSCRIPT, default-OFF): the minted ndarray instance
        // token (UserClass, defining block parked in slice_parts[0], the
        // REAL mint address in slice_parts[1] - the R71 park contract)
        // answers integer indexing by reading NUMPY'S OWN data buffer per
        // the array's descr (type_num/elsize decode, the R106 pattern). No
        // synthesis: the bytes ARE numpy's buffer at [mint+0x10] + idx*elsize.
        // Slices / non-int keys fall through to the existing arms (decline
        // with the standing not-subscriptable error until that band lands).
        (Value::Obj(o), Key::Index(i))
            if o.name == "numpy.ndarray"
                && (o.kind == ap_obj::ObjKind::UserClass
                    || (o.kind == ap_obj::ObjKind::UserInstance
                        && ap_ce::chain_gates::r124_gate_on("APX_CE_R119_INSTANCE")))
                && std::env::var_os("APX_CE_R110_SUBSCRIPT").is_some() =>
        {
            // gh #600 R121 — THE 2-D ROW VIEW (gated APX_CE_R121_ROWVIEW,
            // default-OFF): m[i] on an nd==2 token answers a 1-D row VIEW
            // (our own minted ndarray-shaped block describing the row —
            // numpy's own data buffer, descr and ob_type words, no byte
            // synthesis). A/B: m[0] -> 1-D ndarray, m[0][0] -> 2.0,
            // m[-1][-1] -> 2.0 (oracle-exact for np.matmul(ones,ones)).
            if std::env::var_os("APX_CE_R121_ROWVIEW").is_some() {
                if let Some(v) = ap_ce::state::r121_ndarray_rowview(o, *i) {
                    return Ok(v);
                }
            }
            match ap_ce::state::r110_ndarray_getitem(o, *i) {
                Some(v) => Ok(v),
                None => Err(raise(
                    "TypeError",
                    "'numpy.ndarray' object is not subscriptable".to_string(),
                )),
            }
        }
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::Type => {
            // gh #456 (PEP 585): the builtin `type.__getitem__` mint —
            // shared helper (the UserClass arm routes the builtin `type`
            // ROOT through it too).
            Ok(mint_pep585_alias(o, key))
        }
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::UserClass => {
            // 02.03b: metaclass __getitem__ (enum: Color["GREEN"]).
            if let Some(t) = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                // gh #655 (R5): a REAL PEP 560 __class_getitem__ on the class
                // WINS (CPython's type.__getitem__ consults the class dict
                // BEFORE the placeholder mint) — dataclasses.InitVar defines
                // __class_getitem__ = classmethod returning InitVar(type), and
                // the _is_initvar detection needs `type(x) is InitVar`; the
                // inert typing._GenericAlias placeholder made every
                // `y: InitVar[int]` annotation fall through as a REAL field
                // (c08/c09 regression through the __annotations__ eval arm).
                if let Some((cgi, _)) = t.lookup_with_owner("__class_getitem__") {
                    // gh #600 R104 (the numpy numpy/_typing wall): a class-body
                    // `__class_getitem__ = classmethod(GenericAlias)` row is a
                    // DESCRIPTOR-kind value (descr_kind "classmethod", the
                    // make_descr mint). The pre-fix arm called the descriptor
                    // OBJECT itself — `TypeError: 'object' object is not
                    // callable` (the collections.abc Iterable/Container/...
                    // PEP 585 rows all store this shape; numpy/_typing
                    // `_shape.py:8 SupportsIndex | Sequence[SupportsIndex]`
                    // hit it mid-import). CPython: type.__getitem__ binds the
                    // descriptor (classmethod __get__ on class access ->
                    // func(cls)) then calls — so unwrap func and prepend the
                    // class. statickind: func is the bare callable (no cls).
                    if let Value::Obj(do_) = &cgi {
                        if do_.kind == ap_obj::ObjKind::Descriptor {
                            let dkind = do_
                                .descr_kind
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .clone();
                            let f = do_.func.lock().unwrap_or_else(|p| p.into_inner()).clone();
                            if let Some(f) = f {
                                match dkind.as_deref() {
                                    Some("classmethod") => {
                                        return crate::interp::call_value_pub3(
                                            &f,
                                            &[obj.clone(), key.clone()],
                                        );
                                    }
                                    Some("staticmethod") => {
                                        return crate::interp::call_value_pub3(&f, &[key.clone()]);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    if matches!(cgi, Value::Obj(_)) {
                        return crate::interp::call_value_pub3(&cgi, &[obj.clone(), key.clone()]);
                    }
                }
                if let Some(meta) = t
                    .metaclass
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                {
                    if let Some((gf, _)) = meta.lookup_with_owner("__getitem__") {
                        let is_fn =
                            matches!(&gf, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function);
                        if is_fn {
                            return crate::interp::call_value_pub3(
                                &gf,
                                &[obj.clone(), key.clone()],
                            );
                        }
                    }
                }
                // gh #456: the builtin `type` ROOT is a UserClass-kind
                // value in this engine — CPython type[int] is a real
                // GenericAlias, not the inert placeholder. Gate on the
                // ROOT identity (metaclass of `type` is `type` itself)
                // so a user-defined `class type:` keeps the placeholder.
                if o.name == "type" {
                    let meta_is_self = t
                        .metaclass
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|m| std::ptr::eq(m, &t) || m.name == "type")
                        .unwrap_or(true);
                    if meta_is_self {
                        return Ok(mint_pep585_alias(o, key));
                    }
                }
                // T1 (scrapy fix pass): __class_getitem__ (PEP 560) —
                // `list[int]`-style and `Generic[T]` subscription on classes.
                // v0: return an opaque _GenericAlias placeholder carrying
                // origin + params (real alias semantics are a documented
                // Plan-02 gap; scrapy's annotations only need the object to
                // EXIST and be inert).
                let _is_generic = t.lookup("__class_getitem__").is_some()
                    || t.mro.lock().unwrap().iter().any(|m| m.name == "Generic")
                    || o.name == "Generic";
                // gh #569 family 4 (NamedTuple-call / Generic face): CPython's
                // _generic_class_getitem REJECTS non-TypeVar parameters on
                // Generic itself — `class G(Generic[int])` raises
                // TypeError "Parameters to Generic[...] must all be type
                // variables or parameter specification variables." Our
                // inert placeholder accepted any argument, so the bad base
                // silently built. Raise at the SUBSCRIPTION site (the same
                // place CPython does — the class statement's base eval).
                if o.name == "Generic" {
                    let is_typevar = |p: &Value| -> bool {
                        match p {
                            Value::Obj(po) => po.name.contains("TypeVar"),
                            _ => false,
                        }
                    };
                    let params: Vec<Value> = match &key {
                        Value::Tuple(tp) => tp.0.clone(),
                        one => vec![key.clone()],
                    };
                    if params.iter().any(|p| !is_typevar(p)) {
                        return Err(raise(
                            "TypeError",
                            "Parameters to Generic[...] must all be type variables or parameter specification variables.".to_string(),
                        ));
                    }
                }
                // 02.08-c fix: classes deriving from builtin containers
                // (`class SelectorList(list)`) get PEP 560
                // __class_getitem__ from the C base — parsel's
                // `SelectorList["Selector"]` class-body annotation hits this
                // at import. Default to the alias placeholder for ANY
                // UserClass without an explicit __getitem__ metaclass hook:
                // the subscription result only needs to EXIST and be inert.
                let g = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "typing._GenericAlias");
                // 02.08f (s026): get_origin/get_args read __origin__/__args__
                // — park them as REAL attrs (origin class + params tuple).
                {
                    let params = match &key {
                        Value::Tuple(tp) => tp.0.clone(),
                        one => vec![key.clone()],
                    };
                    let mut at = g.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let _ = at.set(Value::Str(ap_obj::PyString::new("__origin__")), obj.clone());
                    // 02.08f (s026): typing.get_origin probes
                    // isinstance(tp, _BaseGenericAlias) — our placeholder is
                    // an Opaque, so park the marker name via __class__.
                    let _ = at.set(
                        Value::Str(ap_obj::PyString::new("__class__")),
                        // 02.08 gap re-verify (issue #19): the REAL interned
                        // type value (CPython C[int].__class__ is
                        // typing._GenericAlias) — the old string marker
                        // answered a.__class__ == "_GenericAlias".
                        match crate::builtins_modules::current_interp() {
                            Some(rc) => crate::builtins::interned_type(&rc, "typing._GenericAlias"),
                            None => Value::Str(ap_obj::PyString::new("_GenericAlias")),
                        },
                    );
                    let _ = at.set(
                        Value::Str(ap_obj::PyString::new("__args__")),
                        Value::Tuple(Gc::new(ap_obj::value::Tuple(params))),
                    );
                    // 02.08 gap re-verify (issue #19): repr(C[int]) is
                    // `__main__.C[int]` — CPython _GenericAlias.__repr__ =
                    // _type_repr(origin)[', '.join(_type_repr(args))], with
                    // _type_repr(type) = module.qualname ('builtins' module
                    // stripped). Park it as repr_text (default_repr would
                    // render the object-at-0x form).
                    crate::methods::park_generic_alias_repr(&g, &obj, &key);
                }
                *g.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) =
                    vec![obj.clone(), key.clone(), Value::Obj(g.clone())];
                return Ok(Value::Obj(g));
            }
            Err(raise(
                "TypeError",
                format!("'{}' object is not subscriptable", o.name),
            ))
        }
        // 02.08-c: lxml element indexing (r[0], r[-1]) — native surface.
        (Value::Obj(o), _k)
            if o.kind == ap_obj::ObjKind::Opaque
                && (o.name == "lxml.etree._Element" || o.name == "lxml.html.HtmlElement") =>
        {
            let key = crate::builtins::py_str_of(&key.clone())
                .map(|s| s.as_str().to_string())
                .unwrap_or_default();
            match crate::lxml::call_elem(
                "__getitem__",
                &[obj.clone(), Value::Str(ap_obj::PyString::new(key))],
                &[],
            ) {
                Some(r) => r,
                None => Err(raise(
                    "TypeError",
                    format!("'{}' object is not subscriptable", o.name),
                )),
            }
        }
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::BuiltinFn => {
            // T1 (scrapy fix pass): subscripting a builtin marker fn (PEP 560
            // __class_getitem__-style usage) - opaque alias placeholder.
            // 02.08f (s026 repr): the Union marker special-cases to the same
            // _Union value eval_binop::make_union builds — CPython's
            // Union[int, str] repr is `int | str` and __args__ carries the
            // normalized arms; the old inert placeholder repr'd as
            // <typing._GenericAlias object at 0x..> (s026 line 18 divergence).
            if o.name == "Union" || o.name == "_typing.Union" {
                let parts = match &k {
                    Key::Other(Value::Tuple(t)) => t.0.clone(),
                    _ => vec![key.clone()],
                };
                // gh #467: CPython raises for an empty union subscription
                // (Union[()] -> "Cannot take a Union of no types.") before
                // any marker build.
                if parts.is_empty() {
                    return Err(raise("TypeError", "Cannot take a Union of no types."));
                }
                // Flatten nested unions ((X|Y)|Z -> [X, Y, Z]), CPython
                // Union-constructor semantics.
                let mut arms: Vec<Value> = Vec::new();
                for v in parts {
                    if let Value::Obj(vo) = &v {
                        if (vo.kind == ap_obj::ObjKind::Opaque && vo.name == "__union__")
                            || (vo.kind == ap_obj::ObjKind::Namespace && vo.name == "_Union")
                        {
                            arms.extend(
                                vo.slice_parts
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .iter()
                                    .cloned(),
                            );
                            continue;
                        }
                    }
                    arms.push(v);
                }
                return crate::interp::make_union_pub(ap_obj::ObjKind::Namespace, "_Union", arms);
            }
            let g = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "typing._GenericAlias");
            *g.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) =
                vec![obj.clone(), key.clone()];
            // 02.08 gap re-verify (issue #19): same repr surface as the
            // UserClass arm below — typing.List[int] etc. MUST render
            // `typing.List[int]`, not the object-at-0x default form.
            crate::methods::park_generic_alias_repr(&g, &obj, &key);
            Ok(Value::Obj(g))
        }
        // 02.04 completion: weak containers route subscripts through the
        // gcsupport surface (dunder ops, self rides args[0]).
        (Value::Obj(o), _k)
            if o.kind == ap_obj::ObjKind::Opaque
                && crate::gcsupport::is_weak_container(&o.name) =>
        {
            match crate::gcsupport::call_weakref(
                &format!("{}.__getitem__", o.name),
                &[obj.clone(), key.clone()],
                &[],
            ) {
                Some(r) => r,
                None => Err(raise(
                    "TypeError",
                    format!("'{}' object is not subscriptable", obj.type_name()),
                )),
            }
        }
        // T2 (_pydatetime._mktime: `_time.localtime(u)[:6]`): native
        // struct_time subscripts through its <values> field tuple.
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::Opaque && o.name == "struct_time" => {
            match o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("<values>")))
            {
                Some(Value::List(l)) => subscript_get(&Value::List(l.clone()), key),
                _ => Err(raise(
                    "TypeError",
                    "'struct_time' object is not subscriptable",
                )),
            }
        }
        // R56 (gh #600): the union-subscription face — a PEP 604 union
        // carrying TypeVar-bearing arms (numpy _typing._DualArrayLike)
        // SUBSCRIBES like CPython types.UnionType.__getitem__: the params
        // map over the arms with ONE shared positional cursor (alias
        // TypeVar positions consume recursively; bare __ap_typevar__ arms
        // consume directly), and the product re-canonicalizes through
        // make_union_pub (dedup + single-arm collapse). Zero free
        // TypeVars -> the CPython rejection bytes
        // `'{repr} is not a generic class'. WITHOUT this arm the
        // structseq catch-all below subscripted the arms tuple ->
        // TypeError "'tuple' object is not subscriptable" (the
        // numpy/_typing/_array_like.py:80 stop).
        (Value::Obj(o), _k)
            if (o.kind == ap_obj::ObjKind::Opaque && o.name == "__union__")
                || (o.kind == ap_obj::ObjKind::Namespace && o.name == "_Union") =>
        {
            let arms: Vec<Value> = o
                .slice_parts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let union_repr = o
                .repr_text
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or_default();
            let kv: Vec<Value> = match key {
                Value::Tuple(tt) => tt.0.clone(),
                other => vec![other.clone()],
            };
            let mut tvs: Vec<usize> = Vec::new();
            for arm in &arms {
                r56_collect_tvs(arm, &mut tvs);
            }
            let total_tvs = tvs.len();
            if total_tvs == 0 {
                // CPython: a fully-concrete union rejects any subscription.
                return Err(raise(
                    "TypeError",
                    format!("{} is not a generic class", union_repr),
                ));
            }
            if kv.len() < total_tvs {
                return Err(raise(
                    "TypeError",
                    format!(
                        "Too few arguments for {}; actual {}, expected at least {}",
                        union_repr,
                        kv.len(),
                        total_tvs
                    ),
                ));
            }
            if kv.len() > total_tvs {
                return Err(raise(
                    "TypeError",
                    format!(
                        "Too many arguments for {}; actual {}, expected {}",
                        union_repr,
                        kv.len(),
                        total_tvs
                    ),
                ));
            }
            let mut ki = 0usize;
            let mut binding: Vec<(usize, Value)> = Vec::new();
            let out: Vec<Value> = arms
                .iter()
                .map(|arm| r56_substitute_arm(arm, &kv, &mut ki, &mut binding))
                .collect();
            // Re-canonicalize through the shared union ctor (dedup,
            // None->NoneType, single-arm collapse); keep the marker kind.
            let kind = o.kind;
            let name = o.name.clone();
            return crate::interp::make_union_pub(kind, &name, out);
        }
        // T3-S2 (issue #20): re-subscription of the Opaque `typing._GenericAlias`
        // alias placeholder (`Callable[[T, X], T][T]` — pydantic.functional_validators
        // TypeAlias chains, typing._BaseGenericAlias users). The placeholder stores
        // [origin, key] in slice_parts (methods.rs UserClass/BuiltinFn subscript
        // arms); CPython's _GenericAlias.__getitem__ substitutes TypeVar positions
        // with the new args. v0 substitution mirrors the Namespace "_GenericAlias"
        // arm above: replace __ap_typevar__ slots positionally, carry origin/args
        // into a fresh placeholder. WITHOUT this arm the structseq catch-all below
        // subscripted the [origin, key] parts-tuple -> TypeError "'tuple' object is
        // not subscriptable".
        (Value::Obj(o), _k)
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "typing._GenericAlias" =>
        {
            let (origin, old_args) = {
                let sp = o.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                let origin = sp.first().cloned().unwrap_or(Value::None);
                let old_args = match sp.get(1) {
                    Some(Value::Tuple(t)) => t.0.clone(),
                    Some(other) => vec![other.clone()],
                    None => Vec::new(),
                };
                (origin, old_args)
            };
            let kv: Vec<Value> = match key {
                Value::Tuple(tt) => tt.0.clone(),
                other => vec![other.clone()],
            };
            let mut new_args: Vec<Value> = Vec::new();
            let mut ki = 0usize;
            for av in &old_args {
                let is_tv = matches!(av, Value::Obj(vo) if {
                    let sp = vo.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                    matches!(sp.first(), Some(Value::Str(ps)) if ps.as_str() == "__ap_typevar__")
                });
                if is_tv && ki < kv.len() {
                    new_args.push(kv[ki].clone());
                    ki += 1;
                } else {
                    new_args.push(av.clone());
                }
            }
            let g = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "typing._GenericAlias");
            {
                let mut at = g.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = at.set(
                    Value::Str(ap_obj::PyString::new("__origin__")),
                    origin.clone(),
                );
                let _ = at.set(
                    Value::Str(ap_obj::PyString::new("__class__")),
                    // 02.08 gap re-verify (issue #19): the REAL interned type
                    // value (see the UserClass arm above).
                    match crate::builtins_modules::current_interp() {
                        Some(rc) => crate::builtins::interned_type(&rc, "typing._GenericAlias"),
                        None => Value::Str(ap_obj::PyString::new("_GenericAlias")),
                    },
                );
                let _ = at.set(
                    Value::Str(ap_obj::PyString::new("__args__")),
                    Value::Tuple(Gc::new(Tuple(new_args))),
                );
            }
            *g.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![origin, key.clone()];
            // 02.08 gap re-verify (issue #19): re-subscribed aliases keep the
            // CPython repr surface (B = A[T2]; C = B[int] → `__main__.A[int]`).
            {
                let sp = g.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                if let (Some(orig), Some(k)) = (sp.first(), sp.get(1)) {
                    crate::methods::park_generic_alias_repr(&g, orig, k);
                }
            }
            Ok(Value::Obj(g))
        }
        // A-3 item 5: stat_result (opaque, slice_parts-populated) subscripts
        // and slices through slice_parts like a plain sequence.
        // A-4 item 5b: slices return a TUPLE — stat_result and uname_result
        // are structseqs (tuple subclasses), st[:2] must be a tuple in
        // CPython, not a list.
        (Value::Obj(o), _k)
            if o.kind == ap_obj::ObjKind::Opaque
                && !o
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_empty() =>
        {
            let parts = o
                .slice_parts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            subscript_get(&Value::Tuple(Gc::new(Tuple(parts))), key)
        }
        // A-4 item 1: bytearray subscripts — ba[i] → int, ba[a:b] →
        // bytearray (CPython returns the SAME type for a slice).
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::Opaque && o.name == "bytearray" => {
            let data = crate::builtins_modules::bytearray_state(obj)?;
            match subscript_get(&Value::Bytes(Gc::new(data)), key)? {
                Value::Int(n) => Ok(Value::Int(n)),
                Value::Bytes(b) => Ok(crate::builtins_modules::make_bytearray(b.as_ref().clone())),
                other => Ok(other),
            }
        }
        // gh #483: array subscripts — a[i] → element, a[x:y] → same-kind
        // array (the array.rs protocol op carries the exact dialects).
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::Opaque && o.name == "array.array" => {
            let st = crate::array::arr_state(obj)?;
            crate::array::arr_getitem(obj, &st, key)
        }
        // Plan 10 S2: memoryview subscripts — m[i] → element int,
        // m[a:b] → NEW view windowing the same buffer; released views
        // raise the CPython ValueError.
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" => {
            let st = crate::buffers::mv_state(obj)?;
            if st.released {
                return Err(raise(
                    "ValueError",
                    "operation forbidden on released memoryview object",
                ));
            }
            crate::buffers::mv_subscript(&st, obj, key)
        }
        (Value::Obj(o), _k) if o.kind == ap_obj::ObjKind::UserInstance => {
            // gh #222: a USER __getitem__ on the class answers BEFORE payload
            // delegation (CPython tp_subscript is the subclass slot —
            // EntryPoints.__getitem__(str) over its tuple payload). Classes
            // without __getitem__ (AttrsClass payloads) miss the lookup and
            // take the payload path unchanged.
            if let Some(t) = {
                let tr = o
                    .type_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                    .and_then(|w| w.upgrade());
                match tr {
                    Some(t) => Some(t),
                    None => o
                        .class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone(),
                }
            } {
                if let Some((gf, gowner)) = t.lookup_with_owner("__getitem__") {
                    if matches!(&gf, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function) {
                        if let Some(interp) = crate::builtins_modules::current_interp() {
                            interp.super_push((gowner, obj.clone(), false));
                            let r =
                                crate::interp::call_value_pub3(&gf, &[obj.clone(), key.clone()]);
                            interp.super_pop();
                            return r;
                        }
                        return crate::interp::call_value_pub3(&gf, &[obj.clone(), key.clone()]);
                    }
                }
            }
            // T1-d (attr/_make.py): builtin-backed subclass instances carry
            // __ap_tuple_payload__ — subscript/iteration delegate to it
            // (AttrsClass instances ARE tuples).
            if let Some(p) = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("__ap_tuple_payload__")))
            {
                return subscript_get(&p, key);
            }
            // gh #249: a bytes-SUBCLASS instance (UserInstance carrying the
            // __ap_bytes__ payload) subscripts through the payload (CPython:
            // bytes.__getitem__ of the C layout; index -> int, slice ->
            // bytes... CPython returns bytes for slices on subclasses).
            if let Some(Value::Bytes(b)) = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("__ap_bytes__")))
            {
                return subscript_get(&Value::Bytes(b.clone()), key);
            }
            // T2 (pygments _TokenType / traceback StackSummary): tuple- and
            // list-derived instances subscript through their backing builtin.
            // gh #222: a SUBCLASS __getitem__ override wins first (CPython
            // tp_subscript is the subclass slot) — EntryPoints.__getitem__
            // (importlib.metadata) answers str names via select(); the
            // backing-tuple fast path bypassed it entirely.
            if crate::classes::is_tuple_derived_instance(obj) {
                if let Some(t) = {
                    // gh #222: builtin-backed subclass instances may carry the
                    // USER class in class_ref (type_ref can hold the builtin
                    // base); consult both.
                    let g = match obj {
                        Value::Obj(o) => {
                            let tr = o
                                .type_ref
                                .read()
                                .unwrap_or_else(|p| p.into_inner())
                                .clone()
                                .and_then(|w| w.upgrade());
                            match tr {
                                Some(t) => Some(t),
                                None => {
                                    let cr = o
                                        .class_ref
                                        .read()
                                        .unwrap_or_else(|p| p.into_inner())
                                        .clone();
                                    cr
                                }
                            }
                        }
                        _ => None,
                    };
                    g
                } {
                    if let Some((gf, gowner)) = t.lookup_with_owner("__getitem__") {
                        if matches!(&gf, Value::Obj(fo)
                            if fo.kind == ap_obj::ObjKind::Function)
                        {
                            if let Some(interp) = crate::builtins_modules::current_interp() {
                                interp.super_push((gowner, obj.clone(), false));
                                let r = crate::interp::call_value_pub3(
                                    &gf,
                                    &[obj.clone(), key.clone()],
                                );
                                interp.super_pop();
                                return r;
                            }
                            return crate::interp::call_value_pub3(
                                &gf,
                                &[obj.clone(), key.clone()],
                            );
                        }
                    }
                }
                return subscript_get(
                    &Value::Tuple(crate::classes::tuple_backing_or_new(obj)),
                    key,
                );
            }
            if crate::classes::is_list_derived_instance(obj) {
                if let Value::Str(sk) = key {
                    if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::ScopeDebug) {
                        if let Ok(mut f) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open("/tmp/t1listidx.txt")
                        {
                            use std::io::Write;
                            let _ = writeln!(
                                f,
                                "LISTIDX str key={} recv={}",
                                sk.as_str(),
                                obj.type_name()
                            );
                        }
                    }
                }
                // W112: if the class defines its own __getitem__, the
                // Python method must win (pytest Traceback.__getitem__
                // wraps raw entries into TracebackEntry objects; the
                // fast-path returned raw list items instead, so later
                // entry.ishidden()/._rawentry reads crashed with a
                // class receiver).
                // W112 NOTE: list-subclass __getitem__ overrides are NOT
                // dispatched here - calling them needs super() to resolve
                // C-level list.__getitem__, which our super lookup
                // (Python class dicts only) cannot do yet. The list
                // fast-path below keeps Traceback/StackSummary functional
                // (raw items instead of wrapped entries); the ishidden
                // rendering gap in pytest's collection report is the
                // documented remaining gap (NEXT-STEPS round-10).
                return subscript_get(&Value::List(crate::classes::list_backing_or_new(obj)), key);
            }
            // T1-d (typing.NamedTuple): namedtuple instances ARE tuples —
            // index into the declared field order (n[0] == n.<field0>).
            // 02.09b P7 (decision 2): clone the payload out of the guard
            // scope — holding the exclusive lock across the __setitem__
            // call self-deadlocks on the callee's first attr probe of the
            // same class (enum.EnumDict store hang).
            let t = {
                let g = o.type_ref.read().unwrap_or_else(|p| p.into_inner()).clone();
                g.and_then(|w| w.upgrade())
            };
            if let Some(t) = t {
                if let Some(Value::List(fields)) = t
                    .dict
                    .get(&Value::Str(PyString::new("__ap_namedtuple_fields__")))
                {
                    let names: Vec<String> = fields
                        .items()
                        .iter()
                        .filter_map(|v| match v {
                            Value::Str(s) => Some(s.as_str().to_string()),
                            _ => None,
                        })
                        .collect();
                    let k = subscript_key(key)?;
                    if let crate::methods::Key::Index(i) = &k {
                        let idx = if *i < 0 { *i + names.len() as i64 } else { *i };
                        if idx >= 0 && (idx as usize) < names.len() {
                            let fname = &names[idx as usize];
                            if let Some(v) = o
                                .attrs
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .get(&Value::Str(PyString::new(fname.clone())))
                            {
                                return Ok(v);
                            }
                        }
                        return Err(raise("IndexError", "tuple index out of range"));
                    }
                }
            }
            // 02.03b: subscript read on dict-derived instances — the
            // subclass __getitem__ (if any) first, else the backing dict.
            // 02.09b P7 (decision 2): clone the payload out of the guard
            // scope — holding the exclusive lock across the __setitem__
            // call self-deadlocks on the callee's first attr probe of the
            // same class (enum.EnumDict store hang).
            let t = {
                let g = o.type_ref.read().unwrap_or_else(|p| p.into_inner()).clone();
                g.and_then(|w| w.upgrade())
            };
            if let Some(t) = t {
                if crate::classes::is_dict_derived(&t) {
                    if let Some((gf, gowner)) = t.lookup_with_owner("__getitem__") {
                        if matches!(&gf, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function) {
                            // Wave-78: direct ctx push — CID.__getitem__ calls
                            // super().__getitem__ (same as the set/del paths).
                            if let Some(interp) = crate::builtins_modules::current_interp() {
                                interp.super_push((gowner, obj.clone(), false));
                                let r = crate::interp::call_value_pub3(
                                    &gf,
                                    &[obj.clone(), key.clone()],
                                );
                                interp.super_pop();
                                return r;
                            }
                            return crate::interp::call_value_pub3(
                                &gf,
                                &[obj.clone(), key.clone()],
                            );
                        }
                    }
                    if let Some(d) = crate::classes::dict_backing(obj) {
                        return match d.get(key) {
                            Some(v) => Ok(v),
                            None => {
                                // CPython dict-subclass protocol: a __missing__
                                // hook on the subclass answers a missed lookup
                                // (typing._overload_registry = defaultdict(
                                // partial(defaultdict, dict)) depends on it).
                                // Misses without the hook raise KeyError.
                                // gh #222: stage the super context like the
                                // __getitem__ arm above — FreezableDefaultDict
                                // (importlib.metadata) calls zero-arg super()
                                // inside __missing__; an unstaged context died
                                // with "super(): no arguments".
                                if let Some((mf, mowner)) = t.lookup_with_owner("__missing__") {
                                    if matches!(&mf, Value::Obj(fo)
                                        if fo.kind == ap_obj::ObjKind::Function)
                                    {
                                        if let Some(interp) =
                                            crate::builtins_modules::current_interp()
                                        {
                                            interp.super_push((mowner, obj.clone(), false));
                                            let r = crate::interp::call_value_pub3(
                                                &mf,
                                                &[obj.clone(), key.clone()],
                                            );
                                            interp.super_pop();
                                            return r;
                                        }
                                        return crate::interp::call_value_pub3(
                                            &mf,
                                            &[obj.clone(), key.clone()],
                                        );
                                    }
                                }
                                Err(Flow::Raise(ExceptionValue::new(
                                    "KeyError",
                                    vec![key.clone()],
                                )))
                            }
                        };
                    }
                }
                // 02.03 user __getitem__ (S-03-23 read side).
                // gh #222: stage the super context like the __missing__/dict
                // arm above — importlib.metadata._adapters.Message.__getitem__
                // calls zero-arg super().__getitem__; an unstaged context died
                // with "super(): no arguments".
                if let Some((gf, gowner)) = t.lookup_with_owner("__getitem__") {
                    if matches!(&gf, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function) {
                        if let Some(interp) = crate::builtins_modules::current_interp() {
                            interp.super_push((gowner, obj.clone(), false));
                            let r =
                                crate::interp::call_value_pub3(&gf, &[obj.clone(), key.clone()]);
                            interp.super_pop();
                            return r;
                        }
                        return crate::interp::call_value_pub3(&gf, &[obj.clone(), key.clone()]);
                    }
                }
            }
            // W112: dict-backed legacy objects (attrs["__ap_dict__"]) -
            // cacheprovider LF cache reads route through here.
            if let Value::Obj(io) = obj {
                if let Some(Value::Dict(d)) = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_dict__")))
                {
                    match d.get(key) {
                        Some(v) => return Ok(v),
                        None => {
                            // gh #384: bare-object payload (CPython args[0]
                            // IS the key; {key:?} minted Rust Debug text).
                            return Err(Flow::Raise(ExceptionValue::new(
                                "KeyError",
                                vec![key.clone()],
                            )));
                        }
                    }
                }
            }
            Err(raise(
                "TypeError",
                format!("'{}' object is not subscriptable", obj.type_name()),
            ))
        }
        _ => {
            // W112: same fallback for the catch-all (Namespace/'object'
            // -kind dict-backed legacy objects).
            if let Value::Obj(io) = obj {
                if let Some(Value::Dict(d)) = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_dict__")))
                {
                    match d.get(key) {
                        Some(v) => return Ok(v),
                        None => {
                            // gh #384: bare-object payload.
                            return Err(Flow::Raise(ExceptionValue::new(
                                "KeyError",
                                vec![key.clone()],
                            )));
                        }
                    }
                }
            }
            Err(raise(
                "TypeError",
                format!("'{}' object is not subscriptable", obj.type_name()),
            ))
        }
    }
}

/// A-4 item 1: observable type name for dict-key errors — bytearray Objs
/// report 'bytearray', not the Opaque fallback 'object'.
pub fn key_type_name(v: &Value) -> String {
    if let Value::Obj(o) = v {
        if o.kind == ap_obj::ObjKind::Opaque && o.name == "bytearray" {
            return "bytearray".to_string();
        }
    }
    v.type_name().to_string()
}

fn normalize_index(i: i64, len: i64) -> Option<i64> {
    let idx = if i < 0 { i + len } else { i };
    if idx >= 0 && idx < len {
        Some(idx)
    } else {
        None
    }
}

/// obj[key] = v store.
pub fn subscript_set(obj: &Value, key: &Value, v: Value) -> Result<(), Flow> {
    match obj {
        // gh #661 co15: deque index assignment — CPython __setitem__:
        // range-checked item write into the deque (negative indexes wrap;
        // out-of-range raises IndexError 'deque assignment index out of
        // range'; a str key raises the deque's own TypeError dialect). The
        // write goes through the LIVE backing <items> list (deque_items_list)
        // so iterators over the same deque observe it.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "deque" => {
            let k = subscript_key(key)?;
            match k {
                Key::Index(i) => {
                    let (items, maxlen) = crate::builtins_modules::deque_state_pub(obj)?;
                    let idx = normalize_index(i, items.len() as i64)
                        .ok_or_else(|| raise("IndexError", "deque index out of range"))?;
                    let l = crate::builtins_modules::deque_items_list_pub(obj)
                        .ok_or_else(|| raise("TypeError", "expected deque, not receiver"))?;
                    let _ = maxlen;
                    l.set_at(idx as usize, v);
                    Ok(())
                }
                _ => Err(raise(
                    "TypeError",
                    "sequence index must be integer, not 'str'",
                )),
            }
        }
        // gh #483: array item/slice assignment (array.rs ops; CPython
        // coercion + dialects).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "array.array" => {
            let st = crate::array::arr_state(obj)?;
            crate::array::arr_setitem(obj, &st, key, &v)
        }
        // Plan 10 S2: memoryview item assignment — read-only views raise
        // the CPython TypeError; writable views are v0-rejected.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" => {
            let st = crate::buffers::mv_state(obj)?;
            if st.released {
                return Err(raise(
                    "ValueError",
                    "operation forbidden on released memoryview object",
                ));
            }
            if st.readonly {
                return Err(raise("TypeError", "cannot modify read-only memory"));
            }
            // --- sl-460 (gh #460) --- N-D slot-export views: multi-index
            // assignment through the stride face (the method dispatch
            // owns the write-back; payload views keep the v0 reject).
            if st.ndim > 1 && !st.shape.is_empty() {
                let r = crate::buffers::call_memoryview_method(
                    "__setitem__",
                    &[obj.clone(), key.clone(), v.clone()],
                    &[],
                )
                .ok_or_else(|| raise("BufferError", "memoryview: setitem failed (v0)"))?;
                return r.map(|_| ());
            }
            // gh #439: writable 1-D views take the CPython assignment
            // face (item int / equal-span bytes-like slice; write-through
            // to a live bytearray exporter) — the same face the
            // call_memoryview_method path serves.
            crate::buffers::mv_setitem_1d_pub(&st, obj, &key, Some(&v)).map(|_| ())
        }
        // A-4 item 1: bytearray item assignment (ba[0] = 65) and slice
        // replacement (ba[1:2] = b"x", equal-length only at v0).
        // gh #537: a bytes-family SUBCLASS instance (UserInstance carrying
        // the __ap_bytes__ payload) rides the SAME write face —
        // bytearray_state/bytearray_mutate read and write the payload.
        Value::Obj(o)
            if (o.kind == ap_obj::ObjKind::Opaque && o.name == "bytearray")
                || (o.kind == ap_obj::ObjKind::UserInstance
                    && o.attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("__ap_bytes__")))
                        .is_some()
                    && o.class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|t| {
                            t.mro
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .iter()
                                .any(|m| m.name == "bytearray")
                        })
                        .unwrap_or(false)) =>
        {
            let k = subscript_key(key)?;
            // D1 (memperf audit 2026-11-06): in-place item/slice write —
            // validate first against the snapshot length, then mutate the
            // unique buffer without the 3x round trip.
            let snap = crate::builtins_modules::bytearray_state(obj)?;
            match (&k, &v) {
                (Key::Index(i), Value::Int(n)) => {
                    let idx = normalize_index(*i, snap.len() as i64).ok_or_else(|| {
                        raise("IndexError", "bytearray assignment index out of range")
                    })?;
                    let b = n.to_i64().unwrap_or(0);
                    if !(0..=255).contains(&b) {
                        return Err(raise("ValueError", "byte must be in range(0, 256)"));
                    }
                    crate::builtins_modules::bytearray_mutate(obj, |data| {
                        data[idx as usize] = b as u8;
                        Ok(())
                    })
                }
                (Key::Slice { lo, hi, step }, Value::Bytes(nb)) if *step == 1 => {
                    let len = snap.len() as i64;
                    let clamp = |x: i64| -> i64 {
                        let x = if x < 0 { x + len } else { x };
                        x.clamp(0, len)
                    };
                    let start = clamp(lo.unwrap_or(0));
                    let stop = clamp(hi.unwrap_or(len));
                    let span = (stop - start) as usize;
                    if nb.len() != span {
                        return Err(raise(
                            "NotImplementedError",
                            "bytearray slice resize unsupported (v0)",
                        ));
                    }
                    crate::builtins_modules::bytearray_mutate(obj, |data| {
                        data[start as usize..stop as usize].copy_from_slice(nb);
                        Ok(())
                    })
                }
                _ => Err(raise("TypeError", "an integer is required (got type str)")),
            }
        }
        Value::List(l) => {
            let k = subscript_key(key)?;
            let i = match k {
                Key::Index(i) => i,
                // T2 (argparse `positionals[:] = positionals[len(arg_counts):]`):
                // list slice ASSIGNMENT (step==1: replace span with any
                // iterable; step!=1: lengths must match exactly).
                Key::Slice { lo, hi, step } => {
                    let len = l.len() as i64;
                    let clamp = |x: i64| -> i64 {
                        let x = if x < 0 { x + len } else { x };
                        x.clamp(0, len)
                    };
                    if step == 1 {
                        let start = clamp(lo.unwrap_or(0));
                        let stop = clamp(hi.unwrap_or(len));
                        let items: Vec<Value> = match &v {
                            Value::List(src) => src.items().to_vec(),
                            Value::Tuple(t) => t.0.clone(),
                            other => {
                                let it = crate::interp::iterable_of_public(other)?;
                                crate::iter::collect_result(&it)?
                            }
                        };
                        // span items [start, stop) removed, `items` spliced
                        // in at `start`. A4: the old set+push shim dropped
                        // the tail whenever the replacement was SHORTER than
                        // the removed span (a[1:4]='xy' -> [0,'x','y'],
                        // losing the trailing 4) — CPython splices, keeping
                        // every element after the span.
                        let tail: Vec<Value> = l.items().to_vec();
                        l.remove_range(start as usize, stop as usize);
                        for (off, item) in items.into_iter().enumerate() {
                            l.insert_at(start as usize + off, item);
                        }
                        let _ = tail;
                        return Ok(());
                    }
                    let start = clamp(lo.unwrap_or(0));
                    let stop = clamp(hi.unwrap_or(len));
                    let span_len = ((stop - start + step.abs() - 1) / step.abs()).max(0);
                    let items: Vec<Value> = match &v {
                        Value::List(src) => src.items().to_vec(),
                        Value::Tuple(t) => t.0.clone(),
                        other => {
                            let it = crate::interp::iterable_of_public(other)?;
                            crate::iter::collect_result(&it)?
                        }
                    };
                    if items.len() as i64 != span_len {
                        return Err(raise(
                            "ValueError",
                            "attempt to assign sequence of size \
                             X to extended slice of size Y"
                                .to_string(),
                        ));
                    }
                    let mut idx = start;
                    let mut off = 0usize;
                    while (step > 0 && idx < stop) || (step < 0 && idx > stop) {
                        l.set_at(idx as usize, items[off].clone());
                        idx += step;
                        off += 1;
                    }
                    return Ok(());
                }
                other => {
                    let tname = match obj {
                        Value::Obj(ob) => format!("{:?}", ob.kind),
                        _ => "prim".to_string(),
                    };
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("/tmp/t1listidx.txt")
                    {
                        use std::io::Write;
                        let key_repr = match other {
                            Key::Other(v) => format!("Other({})", v.type_name()),
                            Key::Index(i) => format!("Index({})", i),
                            _ => "other".to_string(),
                        };
                        let _ =
                            writeln!(f, "LISTIDX-SET-OTHER other={} objkind={}", key_repr, tname);
                    }
                    return Err(raise("TypeError", "list indices must be integers"));
                }
            };
            let idx = normalize_index(i, l.len() as i64)
                .ok_or_else(|| raise("IndexError", "list assignment index out of range"))?;
            l.set_at(idx as usize, v);
            Ok(())
        }
        Value::Dict(d) => {
            // gh #358/#359 dict-floor C1: hash ONCE. The arm previously paid
            // `contains_key` (a full `hash_of` + guard-safe probe) and then
            // `set` (another `hash_of` + probe) — two hashes and two probe
            // walks per store on the dict-comp/StoreSubscript hot shape.
            // `ap_obj::ops::hash` IS `hash::py_hash` (ops.rs:802) — the
            // exact function `contains_key`/`set` run internally via
            // `Self::hash_of` — and `contains_hashed`/`set_hashed` are
            // the exact guard-safe faces those callers route into, so
            // the observable sequence (watch-event decision probe, insert
            // probe, epoch bump, watcher event) is byte-identical with
            // the redundant hash/probe pair removed. Unhashable key: the
            // hash attempt errs BEFORE any probe or watcher fire (the old
            // first-call failure point), and the arm re-raises the
            // V043/V046-exact TypeError the old body minted (`ops::hash`'s
            // own PyException carries the bare `hash()` phrasing, which
            // is a DIFFERENT byte string — the V043 text is owned here,
            // exactly as it was pre-C1).
            // gh #569 family 7: a USER-INSTANCE key hashes through the
            // product __hash__ consult FIRST — py_hash's identity fallback
            // alone made `d[eq_only_instance] = v` store silently where
            // CPython raises. Native unhashables (list/dict/set) keep the
            // V043 text below.
            let h = if matches!(key, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance) {
                match crate::interp::user_hash_pub(
                    &crate::builtins_modules::current_interp()
                        .ok_or_else(|| raise("SystemError", "no interpreter"))?,
                    key,
                ) {
                    Some(Ok(h)) => h,
                    // gh #569 wording: the dict WRITE surface re-phrases the
                    // bare unhashable TypeError with the dict-key dialect.
                    Some(Err(Flow::Raise(e))) => {
                        let inner = e.args.first().and_then(|v| match v {
                            ap_obj::Value::Str(s) => Some(
                                s.as_str()
                                    .trim_start_matches("unhashable type: '")
                                    .trim_end_matches('\'')
                                    .to_string(),
                            ),
                            _ => None,
                        });
                        if e.class == "TypeError" {
                            if let Some(inner) = inner {
                                let outer = inner.clone();
                                return Err(Flow::Raise(ExceptionValue::msg(
                                    "TypeError",
                                    format!(
                                        "cannot use '{}' as a dict key (unhashable type: '{}')",
                                        outer, inner
                                    ),
                                )));
                            }
                        }
                        return Err(Flow::Raise(e));
                    }
                    Some(Err(other)) => return Err(other),
                    None => match ap_obj::ops::hash(key) {
                        Ok(h) => h,
                        Err(_) => {
                            // V043 exact: outer = the key's own type (bytearray face
                            // via key_type_name), inner = the FIRST unhashable
                            // member for tuple/list keys — the same scan the
                            // subscript_get Dict arm runs.
                            let outer = key_type_name(key);
                            let inner = first_unhashable_type(key).unwrap_or_else(|| outer.clone());
                            return Err(Flow::Raise(ExceptionValue::msg(
                                "TypeError",
                                format!(
                                    "cannot use '{}' as a dict key (unhashable type: '{}')",
                                    outer, inner
                                ),
                            )));
                        }
                    },
                }
            } else {
                match ap_obj::ops::hash(key) {
                    Ok(h) => h,
                    Err(_) => {
                        // V043 exact: outer = the key's own type (bytearray face
                        // via key_type_name), inner = the FIRST unhashable
                        // member for tuple/list keys — the same scan the
                        // subscript_get Dict arm runs. (The pre-C1 body minted
                        // outer twice here — a tuple-with-list STORE key read
                        // `unhashable type: 'tuple'` vs the pinned inner
                        // 'list'; C1 preserved that text verbatim, this
                        // tier-route leaf re-ran the corpus pin and caught it.)
                        let outer = key_type_name(key);
                        let inner = first_unhashable_type(key).unwrap_or_else(|| outer.clone());
                        return Err(Flow::Raise(ExceptionValue::msg(
                            "TypeError",
                            format!(
                                "cannot use '{}' as a dict key (unhashable type: '{}')",
                                outer, inner
                            ),
                        )));
                    }
                }
            };
            let existed = d.contains_hashed(key, h as u64);
            d.set_hashed(key.clone(), v.clone(), h as u64);
            crate::weakrefs::fire_dict_watch(obj, Some(key), Some(&v), if existed { 1 } else { 0 });
            // T5-R53 — THE SCALAR-FAMILY REGISTRY SEED (the ns-dict
            // subscript store face): numerictypes.py:606 fills its module
            // ns with `globals()[key] = allTypes[key]` — a SUBSCRIPT store
            // on the module frame's globals dict, never an attr write or a
            // plain STORE_GLOBAL arm. The scalar tokens' mint-time tp_name
            // is unreadable (name=<???> mint rows), so the registry never
            // sees them; seed HERE keyed on the ns row spelling.
            if let (Value::Str(sk), Value::Obj(vo)) = (key, &v) {
                if crate::classes::scalar_family_row(sk.as_str()) {
                    if let Some(block) =
                        ap_ce::state::static_block_for_class_value(vo).or_else(|| {
                            ap_ce::state::heaptype_block_for_class_value(vo).map(|h2| h2 as usize)
                        })
                    {
                        ap_ce::state::note_dtypemeta_class(
                            &format!("numpy.{}", sk.as_str()),
                            block,
                        );
                        ap_ce::state::note_dtypemeta_class(sk.as_str(), block);
                        ap_ce::state::scalar_family_seeds()
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .insert(block, format!("numpy.{}", sk.as_str()));
                        if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                            eprintln!(
                                "[r53] SCALAR-SUBSCRIPT-SEED name={} block={:#x}",
                                sk.as_str(),
                                block
                            );
                        }
                    }
                }
            }
            Ok(())
        }
        Value::Str(_) => Err(raise(
            "TypeError",
            "'str' object does not support item assignment",
        )),
        Value::Tuple(_) => Err(raise(
            "TypeError",
            "'tuple' object does not support item assignment",
        )),
        // 02.04 completion: weak containers route item stores.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && crate::gcsupport::is_weak_container(&o.name) =>
        {
            match crate::gcsupport::call_weakref(
                &format!("{}.__setitem__", o.name),
                &[obj.clone(), key.clone(), v],
                &[],
            ) {
                Some(Ok(_)) => Ok(()),
                Some(Err(f)) => Err(f),
                None => Ok(()),
            }
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            // 02.03b: __setitem__ on dict-derived instances — the subclass
            // override (EnumDict) runs first; with none, the backing dict
            // takes the write (dict semantics).
            // 02.09b P7 (decision 2): clone the payload out of the guard
            // scope — holding the exclusive lock across the __setitem__
            // call self-deadlocks on the callee's first attr probe of the
            // same class (enum.EnumDict store hang).
            let t = {
                let g = o.type_ref.read().unwrap_or_else(|p| p.into_inner()).clone();
                g.and_then(|w| w.upgrade())
            };
            if let Some(t) = t {
                let overridden = t
                    .lookup_with_owner("__setitem__")
                    .map(|(f, _)| matches!(&f, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function))
                    .unwrap_or(false);
                if overridden {
                    let interp = crate::interp::current_interp_handle();
                    let (sf, owner) = t
                        .lookup_with_owner("__setitem__")
                        .unwrap_or((Value::None, t.clone()));
                    let caller = crate::interp::module_frame_pub();
                    // super() inside __setitem__ (EnumDict -> dict) needs
                    // the defining-class ctx (same channel as bound-method
                    // dispatch).
                    // Wave-78: push the ctx DIRECTLY (not via pending) —
                    // the plain-fn reader can skip pending under borrow
                    // contention, leaving it for the next nested call to
                    // steal. Direct push + builtin_super's skip-sentinel
                    // makes the ctx visible to super() inside __setitem__.
                    interp.super_push((owner, obj.clone(), false));
                    let r = crate::interp::call_value(
                        &interp,
                        &caller,
                        &sf,
                        &[obj.clone(), key.clone(), v],
                        &[],
                    );
                    // Bug fix (2026-11-06 static audit, correctness bug 2):
                    // this was a DOUBLE pop — the second pop ate the
                    // CALLER's super ctx, corrupting any outer zero-arg
                    // super() chain running while a dict-subclass
                    // __setitem__ override dispatches (EnumDict pattern).
                    // One push pairs with exactly one pop.
                    interp.super_pop();
                    return r.map(|_| ());
                }
                if crate::classes::is_dict_derived(&t) {
                    if let Some(d) = crate::classes::dict_backing(obj) {
                        // gh #392: dict-derived instance backing store —
                        // NaN-anchored form (binds the anchor pre-probe).
                        return d.set_nan_anchored(key.clone(), v).map_err(Flow::from_py);
                    }
                }
            }
            // W112: dict-backed legacy objects (attrs["__ap_dict__"]).
            if let Value::Obj(io) = obj {
                if let Some(Value::Dict(d)) = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_dict__")))
                {
                    let _ = d.set(key.clone(), v);
                    return Ok(());
                }
            }
            Err(raise(
                "TypeError",
                format!(
                    "'{}' object does not support item assignment",
                    obj.type_name()
                ),
            ))
        }
        // 02.08-c: Opaque markers accept item stores inertly (lxml
        // FunctionNamespace registry: ns_fns[fname] = func at import).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque => Ok(()),
        _ => Err(raise(
            "TypeError",
            format!(
                "'{}' object does not support item assignment",
                obj.type_name()
            ),
        )),
    }
}

trait Tap: Sized {
    fn tap<F: FnOnce(&Self)>(self, f: F) -> Self {
        f(&self);
        self
    }
}
impl<T> Tap for T {}

/// del obj[key].
pub fn subscript_del(obj: &Value, key: &Value) -> Result<(), Flow> {
    match obj {
        // gh #603 (T8 httpx band): bytearray SLICE deletion — h11's
        // ReceiveBuffer runs `del self._data[:count]` after every extraction;
        // the bytearray payload lives under <data>.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "bytearray" => {
            if let Ok(crate::methods::Key::Slice { lo, hi, step }) =
                crate::methods::subscript_key(key)
            {
                if step == 1 {
                    let data_v = o
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("<data>")))
                        .map(|v| v.clone());
                    if let Some(Value::Bytes(data)) = data_v {
                        let len = data.len() as i64;
                        let lo = lo.unwrap_or(0).max(0).min(len) as usize;
                        let hi = hi.unwrap_or(len).max(0).min(len) as usize;
                        if lo <= hi {
                            let mut out = data.as_ref().to_vec();
                            out.drain(lo..hi);
                            o.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                Value::Str(PyString::new("<data>")),
                                Value::Bytes(Gc::new(out)),
                            );
                            return Ok(());
                        }
                    }
                }
            }
            // gh #603: bytearray INDEX deletion (h11: `del line[-1]`).
            if let Ok(crate::methods::Key::Index(idx)) = crate::methods::subscript_key(key) {
                let data_v = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("<data>")))
                    .map(|v| v.clone());
                if let Some(Value::Bytes(data)) = data_v {
                    let mut out = data.as_ref().to_vec();
                    let len = out.len() as i64;
                    let i = if idx < 0 { idx + len } else { idx };
                    if i < 0 || i >= len {
                        return Err(raise("IndexError", "bytearray index out of range"));
                    }
                    out.remove(i as usize);
                    o.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        Value::Str(PyString::new("<data>")),
                        Value::Bytes(Gc::new(out)),
                    );
                    return Ok(());
                }
            }
            // Other del shapes on the buffer keep the CPython dialect.
            Err(raise(
                "TypeError",
                "bytearray doesn't support item deletion in v0 shim",
            ))
        }
        // gh #483: array item/slice deletion (array.rs op).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "array.array" => {
            let st = crate::array::arr_state(obj)?;
            crate::array::arr_delitem(obj, &st, key)
        }
        Value::List(l) => {
            let k = subscript_key(key)?;
            let i = match k {
                Key::Index(i) => i,
                // Wave-79: list slice deletion (del lst[1:3]) — mirrors
                // the set route's Slice arm. step==1 removes the span;
                // step!=1 removes the projected indices high-to-low so
                // the remaining indices stay valid.
                Key::Slice { lo, hi, step } => {
                    if step == 0 {
                        return Err(raise("ValueError", "slice step cannot be zero"));
                    }
                    let len = l.len() as i64;
                    let clamp = |v: i64| -> i64 {
                        if v < 0 {
                            (v + len).max(0).min(len)
                        } else {
                            v.min(len)
                        }
                    };
                    if step == 1 {
                        let start = clamp(lo.unwrap_or(0));
                        let stop = clamp(hi.unwrap_or(len));
                        for _ in start..stop {
                            l.remove_at(start as usize);
                        }
                    } else {
                        let mut idxs: Vec<i64> = Vec::new();
                        let mut cur = if step > 0 {
                            clamp(lo.unwrap_or(0))
                        } else {
                            clamp(hi.unwrap_or(len)) - 1
                        };
                        let end = if step > 0 {
                            clamp(hi.unwrap_or(len))
                        } else {
                            clamp(lo.unwrap_or(0)) - 1
                        };
                        while cur != end && cur >= 0 && cur < len {
                            idxs.push(cur);
                            cur += step;
                        }
                        idxs.sort_unstable_by(|a, b| b.cmp(a));
                        for ix in idxs {
                            l.remove_at(ix as usize);
                        }
                    }
                    return Ok(());
                }
                _other => {
                    return Err(raise("TypeError", "list indices must be integers"));
                }
            };
            let idx = normalize_index(i, l.len() as i64).ok_or_else(|| {
                if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::IdxDebug) {
                    eprintln!("APX-IDX-DEBUG-DEL: list len={} idx={}", l.len(), i);
                }
                raise("IndexError", "list index out of range")
            })?;
            l.remove_at(idx as usize);
            Ok(())
        }
        Value::Dict(d) => {
            // gh #638/#569: del must probe with the PRODUCT hash (the same
            // face lookups use) — py_hash's identity fallback would del from
            // a slot no lookup reaches for a user-__hash__ key.
            let removed = if matches!(key, ap_obj::Value::Obj(o)
                if o.kind == ap_obj::ObjKind::UserInstance)
            {
                if let Some(iv) = crate::builtins_modules::current_interp() {
                    match crate::interp::user_hash_pub(&iv, key) {
                        Some(Ok(h)) => d.pop_hashed(key, h as u64),
                        Some(Err(Flow::Raise(e))) => return Err(Flow::Raise(e)),
                        Some(Err(other)) => return Err(other),
                        None => d.pop(key),
                    }
                } else {
                    d.pop(key)
                }
            } else {
                d.pop(key)
            }
            .ok()
            .flatten();
            if removed.is_none() {
                return Err(Flow::Raise(ExceptionValue::new(
                    "KeyError",
                    vec![key.clone()],
                )));
            }
            // Plan 10 S2 slice 3: the DELETED event (probed id 2).
            crate::weakrefs::fire_dict_watch(obj, Some(key), None, 2);
            Ok(())
        }
        // 02.04 completion: weak containers route item deletion.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && crate::gcsupport::is_weak_container(&o.name) =>
        {
            match crate::gcsupport::call_weakref(
                &format!("{}.__delitem__", o.name),
                &[obj.clone(), key.clone()],
                &[],
            ) {
                Some(Ok(_)) => Ok(()),
                Some(Err(f)) => Err(f),
                None => Ok(()),
            }
        }
        // T2 (pytest Stash.__delitem__: threadexception cleanup does
        // `del config.stash[key]`): user instances answer del via their
        // class __delitem__, same as the assignment path answers
        // __setitem__.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let interp = crate::builtins_modules::current_interp()
                .ok_or_else(|| raise("TypeError", "no interpreter for __delitem__"))?;
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            let entry = t.as_ref().and_then(|t| t.lookup_with_owner("__delitem__"));
            if let Some((f, owner)) = entry {
                // Wave-78: push the defining-class super ctx DIRECTLY
                // onto super_stack around the __delitem__ call — scrapy
                // CaseInsensitiveDict.__delitem__ calls super().
                //__delitem__, which needs the ctx. (Staging via
                // pending_super_ctx does not work here: call_value_pub
                // bypasses the plain-fn reader that consumes pending, so
                // the next nested plain-fn call — e.g. self._normkey —
                // steals the staged ctx.)
                if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::SuperDbg) {
                    eprintln!("SUPER-DELSTAGE owner={}", owner.name);
                }
                interp.super_push((owner, obj.clone(), false));
                let r =
                    crate::interp::call_value_pub(&interp, &f, &[obj.clone(), key.clone()], &[]);
                interp.super_pop();
                return r.map(|_| ());
            }
            // W112: dict-backed legacy objects - same fallback as
            // the catch-all arm below.
            if let Value::Obj(io) = obj {
                if let Some(Value::Dict(d)) = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_dict__")))
                {
                    let _ = d.pop(key);
                    return Ok(());
                }
            }
            Err(raise(
                "TypeError",
                format!("'{}' object doesn't support item deletion", obj.type_name()),
            ))
        }
        Value::Tuple(_) => Err(raise(
            "TypeError",
            "'tuple' object doesn't support item deletion",
        )),
        Value::Str(_) => Err(raise(
            "TypeError",
            "'str' object doesn't support item deletion",
        )),
        _ => {
            // W112: dict-backed legacy objects (attrs["__ap_dict__"]) -
            // collection-finish hooks del from these (fixtures.py
            // argkey OrderedSets keyed by Items).
            if let Value::Obj(io) = obj {
                if let Some(Value::Dict(d)) = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_dict__")))
                {
                    let _ = d.pop(key);
                    return Ok(());
                }
            }
            // W112: non-UserInstance objects (Namespace/'object'-kind
            // instances with a live __class__) also answer __delitem__.
            let interp = crate::builtins_modules::current_interp();
            if let Some(interp) = interp {
                if let Ok(dv) = crate::classes::attr_get_protocol(&interp, obj, "__delitem__") {
                    let r = crate::interp::call_value_pub(
                        &interp,
                        &dv,
                        &[obj.clone(), key.clone()],
                        &[],
                    );
                    return r.map(|_| ());
                }
            }
            if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::TbDbg) {
                eprintln!("[APDEL2] target={} key={:?}", obj.type_name(), key);
            }
            Err(raise(
                "TypeError",
                format!("'{}' object doesn't support item deletion", obj.type_name()),
            ))
        }
    }
}

/// Method call on a builtin receiver. Returns None when the method name is
/// unknown (caller raises AttributeError).
/// 02.04a fix pass (BUG-B): does `methods::call_method` (or the builtins
/// fallback) route `name` on a builtin receiver? Used by the attribute layer
/// to decide whether `obj.name` binds a BoundMethod. Superset is fine —
/// receiver-shape errors surface at dispatch.
pub fn builtin_method_routed(name: &str) -> bool {
    // Exactly the names with (Value::X, name) arms in call_method.
    matches!(
        name,
        "upper"
            | "lower"
            | "join"
            | "partition"
            | "encode"
            | "decode"
            | "translate"
            | "append"
            | "clear"
            | "keys"
            | "values"
            | "items"
            | "add"
            | "copy"
            | "discard"
            | "set_int_max_str_digits"
            // T1-d (twisted.python.context: setDefault =
            // defaultContextDict.__setitem__) — dict dunder method surface.
            | "__setitem__"
            | "__delitem__"
    )
}

/// gh #86: Levenshtein distance capped at `max` (early-out on rows all >max).
pub(crate) fn lev_lte(a: &str, b: &str, max: usize) -> bool {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    if av.len().abs_diff(bv.len()) > max {
        return false;
    }
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    for (i, &ca) in av.iter().enumerate() {
        let mut cur = vec![i + 1; bv.len() + 1];
        for (j, &cb) in bv.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        if cur.iter().min().map_or(true, |m| *m > max) {
            return false;
        }
        prev = cur;
    }
    prev[bv.len()] <= max
}

/// gh #86: bind `bytes.decode(encoding, errors)` / `str.encode(encoding,
/// errors)` keyword args into positional slots, reproducing CPython's exact
/// TypeErrors (arity, name/position duplication, duplicate keyword, and the
/// unexpected-keyword text with the 3.12+ did-you-mean suggestion).
pub fn bind_codec_kwargs(
    name: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Result<Vec<Value>, Flow> {
    let total = args.len() + kwargs.len();
    if total > 2 {
        let kind = if args.is_empty() {
            "keyword arguments"
        } else {
            "arguments"
        };
        return Err(raise(
            "TypeError",
            format!("{name}() takes at most 2 {kind} ({total} given)"),
        ));
    }
    let slots = ["encoding", "errors"];
    let mut bound: [Option<Value>; 2] = [None, None];
    for (idx, v) in args.iter().enumerate().take(2) {
        bound[idx] = Some(v.clone());
    }
    for (k, v) in kwargs {
        let slot = match k.as_str() {
            "encoding" => 0usize,
            "errors" => 1usize,
            other => {
                let sugg = slots
                    .iter()
                    .find(|s| lev_lte(other, s, 2))
                    .map(|s| format!(". Did you mean '{s}'?"))
                    .unwrap_or_default();
                return Err(raise(
                    "TypeError",
                    format!("{name}() got an unexpected keyword argument '{other}'{sugg}"),
                ));
            }
        };
        if bound[slot].is_some() {
            // occupied by a POSITIONAL arg = name+position collision; by an
            // earlier kw = duplicate keyword (CPython's two distinct texts).
            let is_pos = slot < args.len();
            return Err(raise(
                "TypeError",
                if is_pos {
                    format!(
                        "argument for {name}() given by name ('{k}') and position ({})",
                        slot + 1
                    )
                } else {
                    format!("got multiple values for keyword argument '{k}'")
                },
            ));
        }
        bound[slot] = Some(v.clone());
    }
    // Emit up to the LAST bound slot; an unset encoding with errors set
    // (decode(errors='replace')) is carried as Value::None, which every
    // downstream arm reads as "absent/default".
    let mut merged: Vec<Value> = Vec::with_capacity(2);
    match (bound[0].take(), bound[1].take()) {
        (Some(v), None) => merged.push(v),
        (Some(v0), Some(v1)) => {
            merged.push(v0);
            merged.push(v1);
        }
        (None, Some(v1)) => {
            merged.push(Value::None);
            merged.push(v1);
        }
        (None, None) => {}
    }
    Ok(merged)
}

/// gh #86: CPython's `bytes.decode(encoding, errors)` / `str.encode(encoding,
/// errors)` binding for keyword args. The v0 arms below read the handler
/// positionally ONLY, so `errors='replace'` as a KEYWORD silently ran strict
/// (the decoder arms in mbc.rs are handler-aware but never saw the handler).
/// This merges kwargs into the positional slots AFTER reproducing CPython's
/// exact TypeErrors (arity, name/position duplication, unexpected-keyword
/// with the 3.12+ did-you-mean suggestion, Levenshtein <= 2 vs the two
/// allowed names). Returns None when the receiver/name is out of scope so
/// the caller takes the plain positional route unchanged.
pub fn call_method_kw(
    interp: &Interpreter,
    obj: &Value,
    name: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<MResult> {
    // gh #311: bytes/str translate(table, /, delete=b'') — the shlex quote
    // fast path calls `s.encode().translate(None, delete=safe_chars)`; the
    // kwargs previously fell through call_method (positional-only) and
    // `delete` was silently IGNORED (every string got quoted). Merge the
    // delete kwarg positionally.
    if name == "translate" && matches!(obj, Value::Bytes(_) | Value::Str(_)) && !kwargs.is_empty() {
        let mut merged: Vec<Value> = args.to_vec();
        for (k, v) in kwargs {
            if k == "delete" {
                merged.push(v.clone());
            }
            // CPython translate() has no other kwargs: an unknown kw would
            // raise TypeError; v0 posture keeps ignoring extras.
        }
        return call_method(interp, obj, name, &merged);
    }
    if kwargs.is_empty() || !matches!(name, "decode" | "encode") {
        return call_method(interp, obj, name, args);
    }
    let scoped = matches!(
        (obj, name),
        (Value::Bytes(_), "decode") | (Value::Str(_), "encode")
    );
    if !scoped {
        return call_method(interp, obj, name, args);
    }
    let merged = match bind_codec_kwargs(name, args, kwargs) {
        Ok(m) => m,
        Err(f) => return Some(Err(f)),
    };
    call_method(interp, obj, name, &merged)
}

pub fn call_method(
    interp: &Interpreter,
    obj: &Value,
    name: &str,
    args: &[Value],
) -> Option<MResult> {
    // Issue #9: str-SUBCLASS instances (pygments `class include(str)`) are
    // str values — the str method surface routes through the PAYLOAD.
    {
        let payload = crate::classes::str_derived_payload(obj);
        if let Some(s) = payload {
            let sval = Value::Str(ap_obj::PyString::new(s));
            if let Some(r) = call_method(interp, &sval, name, args) {
                return Some(r);
            }
            return None;
        }
    }
    let r: Option<MResult> = match (obj, name) {
        // gh #331/#343 (http.cookies BaseCookie, concurrent.futures band):
        // dict.__setitem__/__getitem__/__delitem__/get called UNBOUND with a
        // dict-SUBCLASS instance receiver (cookies.py's `M = self[key]` after
        // `dict.__setitem__(self, key, M)`). The (Value::Dict, name) arms
        // below only match a plain dict payload; a UserInstance receiver fell
        // through every arm and the write silently no-op'd. Route through the
        // instance's __ap_dict__ backing (the same store d[k]=v uses).
        (
            Value::Obj(o),
            "__setitem__" | "__getitem__" | "__delitem__" | "get" | "setdefault",
        ) if o.kind == ap_obj::ObjKind::UserInstance => {
            let has_dict_base = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())
                .map(|t| {
                    t.mro
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .iter()
                        .any(|m| m.name == "dict")
                })
                .unwrap_or(false);
            if has_dict_base {
                if let Some(d) = crate::classes::dict_backing(obj) {
                    // gh #333: the UNBOUND form (dict.__getitem__(d, k) —
                    // logging.config's ConvertingDict.__getitem__) carries
                    // the receiver in args[0] AND the receiver param —
                    // one_arg then read the receiver as the key and the
                    // lookup KeyError'd on the instance. Shape-disambiguate:
                    // unbound getitem/delitem = 2 args, setitem = 3.
                    let unbound = match name {
                        "__setitem__" => args.len() >= 3,
                        "__getitem__" | "__delitem__" => args.len() >= 2,
                        _ => false,
                    };
                    let args_eff: &[Value] = if unbound { &args[1..] } else { args };
                    let k = one_arg(args_eff)?.clone();
                    match name {
                        "__setitem__" => {
                            let v = args.get(1).cloned().unwrap_or(Value::None);
                            let existed = d.contains_key(&k);
                            d.set(k.clone(), v.clone()).map_err(Flow::from_py).ok();
                            crate::weakrefs::fire_dict_watch(
                                &Value::Dict(d.clone()),
                                Some(&k),
                                Some(&v),
                                if existed { 1 } else { 0 },
                            );
                            Some(Ok(Value::None))
                        }
                        // gh #384: bare-object KeyError payloads (the
                        // {k:?} mint produced the Rust Debug text).
                        // gh #506: a dict-subclass __missing__ hook answers
                        // the miss first (urllib.parse._Quoter via
                        // escape_path's lru-cached quoter) — the CPython
                        // dict-subclass protocol on the BOUND surface, same
                        // as the subscript path (methods.rs subscript_get).
                        "__getitem__" => match d.get(&k) {
                            Some(v) => Some(Ok(v)),
                            None => {
                                let t = o
                                    .type_ref
                                    .read()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .as_ref()
                                    .and_then(|w| w.upgrade());
                                let missing = t.as_ref().and_then(|t| {
                                    t.lookup_with_owner("__missing__")
                                        .filter(|(mf, _)| {
                                            matches!(mf, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function)
                                        })
                                });
                                match missing {
                                    Some((mf, mowner)) => {
                                        let objv = Value::Obj(o.clone());
                                        let call = || {
                                            crate::interp::call_value_pub3(
                                                &mf,
                                                &[objv.clone(), k.clone()],
                                            )
                                        };
                                        if let Some(interp) =
                                            crate::builtins_modules::current_interp()
                                        {
                                            // gh #497 API: thread-scoped super
                                            // state (the old interpreter-global
                                            // .super_stack Mutex field is gone).
                                            interp.super_push((mowner, objv.clone(), false));
                                            let r = call();
                                            interp.super_pop();
                                            Some(r)
                                        } else {
                                            Some(call())
                                        }
                                    }
                                    None => Some(Err(Flow::Raise(ExceptionValue::new(
                                        "KeyError",
                                        vec![k.clone()],
                                    )))),
                                }
                            }
                        },
                        "__delitem__" => {
                            let gone = d.pop(&k).ok().flatten();
                            if gone.is_some() {
                                crate::weakrefs::fire_dict_watch(
                                    &Value::Dict(d.clone()),
                                    Some(&k),
                                    None,
                                    2,
                                );
                                Some(Ok(Value::None))
                            } else {
                                Some(Err(Flow::Raise(ExceptionValue::new(
                                    "KeyError",
                                    vec![k.clone()],
                                ))))
                            }
                        }
                        "get" => {
                            let dv = args.get(1).cloned().unwrap_or(Value::None);
                            Some(Ok(d.get(&k).unwrap_or(dv)))
                        }
                        _ => {
                            let dv = args.get(1).cloned().unwrap_or(Value::None);
                            if let Some(v) = d.get(&k) {
                                Some(Ok(v))
                            } else {
                                d.set(k.clone(), dv.clone()).map_err(Flow::from_py).ok();
                                Some(Ok(dv))
                            }
                        }
                    }
                } else {
                    // dict-derived instance with no backing dict yet: treat
                    // as an empty dict for reads, seed one for writes.
                    match name {
                        "__getitem__" | "__delitem__" => {
                            let kk = one_arg(args)?.clone();
                            // gh #384: bare-object payload.
                            Some(Err(Flow::Raise(ExceptionValue::new(
                                "KeyError",
                                vec![kk],
                            ))))
                        }
                        "get" => Some(Ok(args.get(1).cloned().unwrap_or(Value::None))),
                        _ => {
                            let d = PyDict::new();
                            let k = one_arg(args)?.clone();
                            let v = args.get(1).cloned().unwrap_or(Value::None);
                            let _ = d.set(k, v.clone());
                            if let Value::Obj(o2) = obj {
                                let _ = o2
                                    .attrs
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .set(
                                        Value::Str(PyString::new("__ap_dict__")),
                                        Value::Dict(d),
                                    );
                            }
                            if name == "__setitem__" {
                                Some(Ok(Value::None))
                            } else {
                                Some(Ok(v))
                            }
                        }
                    }
                }
            } else {
                None
            }
        }
        // fix_bytes: bytes method surface routes through
        // call_builtin_values' pybytes arms (find/count/replace/split/...).
        (Value::Bytes(_), "find")
        | (Value::Bytes(_), "rfind")
        | (Value::Bytes(_), "index")
        | (Value::Bytes(_), "rindex")
        | (Value::Bytes(_), "count")
        | (Value::Bytes(_), "replace")
        | (Value::Bytes(_), "split")
        | (Value::Bytes(_), "rsplit")
        | (Value::Bytes(_), "startswith")
        | (Value::Bytes(_), "endswith")
        | (Value::Bytes(_), "strip")
        | (Value::Bytes(_), "lstrip")
        | (Value::Bytes(_), "rstrip")
        | (Value::Bytes(_), "upper")
        | (Value::Bytes(_), "lower")
        // gh #201: bytes pad surface — route like the other pybytes arms so
        // methods.rs dispatch answers the same names native_attr's table does.
        | (Value::Bytes(_), "ljust")
        | (Value::Bytes(_), "rjust")
        | (Value::Bytes(_), "center")
        | (Value::Bytes(_), "zfill")
        // gh #603 (T8 httpx band): partition family + residual bytes faces.
        | (Value::Bytes(_), "partition")
        | (Value::Bytes(_), "rpartition")
        | (Value::Bytes(_), "expandtabs")
        | (Value::Bytes(_), "removeprefix")
        | (Value::Bytes(_), "removesuffix")
        | (Value::Bytes(_), "casefold")
        | (Value::Bytes(_), "isdigit")
        | (Value::Bytes(_), "isascii")
        | (Value::Bytes(_), "isalpha")
        | (Value::Bytes(_), "isalnum")
        | (Value::Bytes(_), "isspace")
        | (Value::Bytes(_), "istitle")
        | (Value::Bytes(_), "islower")
        | (Value::Bytes(_), "isupper")
        | (Value::Bytes(_), "hex") => {
            let interp2 = crate::builtins_modules::current_interp()?;
            let mut a2: Vec<Value> = vec![obj.clone()];
            a2.extend_from_slice(args);
            crate::builtins_modules::call_builtin_values("pybytes", name, &a2, &[])
        }
        // fix_bytes: the native-receiver __getattribute__ marker (receiver
        // parked via park_getattribute_recv at attr time). Resolve the
        // requested attr on the receiver; AttributeError propagates exactly
        // as CPython's object.__getattribute__ would.
        (Value::Obj(o), "__getattribute__")
            if o.kind == ap_obj::ObjKind::BuiltinFn
                && o.name == "__object_virtual___getattribute____" =>
        {
            let (subject, attr) = match obj {
                Value::Obj(fo) => {
                    let fa = fo.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let recv = fa
                        .get(&Value::Str(PyString::new("<ap_recv>")))
                        .map(|v| v.clone())
                        .unwrap_or_else(|| obj.clone());
                    let attr = fa
                        .get(&Value::Str(PyString::new("<ap_attr>")))
                        .and_then(|v| match v {
                            Value::Str(s) => Some(s.as_str().to_string()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    (recv, attr)
                }
                _ => (obj.clone(), String::new()),
            };
            // fix_bytes: bytes/str/int receivers resolve their method
            // surface through native_attr (call_builtin_values' pybytes
            // arms). attr_get_protocol has no arm for native receivers;
            // on a None/AttributeError result, raise CPython-parity
            // AttributeError.
            let resolved = crate::builtins_modules::native_attr(&subject, &attr);
            Some(match resolved {
                Some(v) => Ok(v),
                None => {
                    let msg = format!(
                        "'{}' object has no attribute '{}'",
                        subject.type_name(),
                        attr
                    );
                    let e = raise("AttributeError", msg);
                    Err(e)
                }
            })
        }
        (Value::Str(s), "upper") => Some(Ok(Value::Str(str_case_fast(&s, true)))),
        (Value::Str(s), "lower") => Some(Ok(Value::Str(str_case_fast(&s, false)))),
        (Value::Str(s), "join") => {
            // fp-join-fast (fast-path 03-rollout): a list is the dominant
            // join input and needs none of the iterable protocol — read
            // `l.items()` directly into borrowed &str pieces and feed the
            // SAME pre-sized writer below. Everything else (tuples,
            // generators, dicts, custom iterables, non-iterables) keeps
            // the generic iterable_of_public path byte-for-byte unchanged.
            // PyList::items() materializes a boxed snapshot for an unboxed
            // Smi list (whose elements are all ints, hence TypeError here)
            // under one lock, so both storage arms are covered.
            let arg = one_arg(args)?;
            if let Value::List(l) = arg {
                // Hold the ItemsRef guard across the write: the borrowed
                // &str pieces point into the snapshot/boxed storage behind
                // it. No user code runs between here and the finish, so
                // the mutable-alias hazard of a joined str subclass cannot
                // materialize (join never calls back into Python).
                let items = l.items();
                // perf-p06: iterate the item slice DIRECTLY (two passes:
                // size+shape check, then write) instead of materializing a
                // Vec<&Value> mirror first — a 48KiB join carries ~860
                // pieces, and the mirror was a heap alloc + second copy of
                // every pointer on the hottest row. The TypeError shape
                // (index + type_name message) is identical.
                let mut total = 0usize;
                let mut all_ascii = s.is_ascii();
                let mut lone: Option<&Gc<PyString>> = None;
                for (n, p) in items.iter().enumerate() {
                    match p {
                        Value::Str(x) => {
                            // gh #366 (J2): single-piece join — CPython's
                            // str_join returns the lone piece ITSELF
                            // (PyUnicode_JoinUnicode: seqlen == 1 ->
                            // return the item with a refcount bump, no
                            // copy, no new object). Mirror the identity:
                            // only fire when the separator contributes
                            // zero pieces besides the one (total is the
                            // item's own length), and the piece is a
                            // plain str (a str-subclass item goes through
                            // the copy like CPython's exact-unicode
                            // check: _PyUnicode_GetExactChecked → copy).
                            if n == 0 {
                                lone = Some(x);
                            }
                            total += x.as_bytes().len();
                            all_ascii &= x.is_ascii();
                        }
                        other => {
                            return Some(Err(raise(
                                "TypeError",
                                format!(
                                    "sequence item {}: expected str instance, {} found",
                                    n,
                                    other.type_name()
                                ),
                            )));
                        }
                    }
                }
                // J2 early-return: exactly one item, plain str — return
                // the same Value (identity preserved, `r is item`), no
                // writer pass, no mint. CPython quirk preserved: a
                // non-empty separator with a 1-item list still returns
                // the item alone (the separator never appears).
                if items.len() == 1 {
                    if let Some(x) = lone {
                        return Some(Ok(Value::Str(x.clone())));
                    }
                }
                return Some(Ok(str_join_writer_items(s, &items, total, all_ascii)));
            }
            // Generic iterable path (unchanged): accepts generators, tuples,
            // dicts, and any user iterable via the public protocol.
            let it = match crate::interp::iterable_of_public(arg) {
                Ok(it) => it,
                Err(Flow::Raise(e)) => return Some(Err(Flow::Raise(e))),
                Err(other) => return Some(Err(other)),
            };
            let parts = match crate::iter::collect_result(&it) {
                Ok(p) => p,
                Err(f) => return Some(Err(f)),
            };
            // D9 (memperf audit 2026-11-06): collect borrowed pieces + one
            // pre-sized String (was: Vec<String> full copies, then strs.join
            // which materialized a THIRD buffer internally).
            let mut refs: Vec<&Value> = Vec::with_capacity(parts.len());
            let mut total = 0usize;
            for (n, p) in parts.iter().enumerate() {
                match p {
                    Value::Str(x) => {
                        total += x.as_bytes().len();
                        refs.push(p);
                    }
                    other => {
                        return Some(Err(raise(
                            "TypeError",
                            format!(
                                "sequence item {}: expected str instance, {} found",
                                n,
                                other.type_name()
                            ),
                        )));
                    }
                }
            }
            Some(Ok(str_join_writer(s, &refs, total)))
        }
        // gh #515: the old arm here was a v0 template walker that DROPPED the
        // format spec ("Spec after ':' — v0 supports only empty/truncate-free
        // specs"): `{0:02X}` rendered decimal. The auto-promote trip
        // (jit_hook.rs CALL_TRIP=4) routes hot bodies through this dispatch
        // (bytecode LoadAttrCall -> call_method), so every format-spec call
        // flipped to decimal at call 5 while the tree tier answered hex —
        // the gh #515 "class-body '{:02X}' reads as decimal" face (the
        // vendored _Quoter.__missing__ quoter is exactly this shape).
        // Delegate to the COMPLETE implementation — the (pystr, format) arm
        // of call_builtin_values (WTF-8 code-point walk + format_value with
        // the full spec mini-language, kwargs included) — with the receiver
        // riding args[0]. call_builtin_values answers Some for every str
        // format shape, so this never falls through to a stale answer.
        (Value::Str(_), "format" | "format_map") => {
            let mut full: Vec<Value> = Vec::with_capacity(args.len() + 1);
            full.push(obj.clone());
            full.extend_from_slice(args);
            let fname = if name == "format" { "format" } else { "format_map" };
            match crate::builtins_modules::call_builtin_values("pystr", fname, &full, &[]) {
                Some(r) => return Some(r),
                None => return None,
            }
        }
        // 02.03b-fix: int method surface (importlib pyc paths: .to_bytes).
        // gh #216: bool receivers accepted — bool IS int (True.to_bytes(1,
        // "big") == b"\x01"). `as_int()` is the numeric view (bool -> Smi).
        (Value::Int(_), "to_bytes") | (Value::Bool(_), "to_bytes") => {
            let len = one_arg(args)
                .and_then(|v| v.as_int())
                .and_then(|i| i.to_i64())
                .unwrap_or(0) as usize;
            let byteorder = args
                .get(1)
                .and_then(|v| match v {
                    Value::Str(x) => Some(x.as_str().to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| "big".to_string());
            // gh #216: the numeric view accepts bool receivers —
            // True.to_bytes(1, "big") == b"\x01".
            let i64v = obj.as_int().and_then(|n| n.to_i64()).unwrap_or(0);
            let mut out = Vec::with_capacity(len.max(0));
            match byteorder.as_str() {
                "little" => {
                    for i in 0..len {
                        out.push(((i64v >> (8 * i)) & 0xff) as u8);
                    }
                }
                _ => {
                    for i in (0..len).rev() {
                        out.push(((i64v >> (8 * i)) & 0xff) as u8);
                    }
                }
            }
            Some(Ok(Value::Bytes(Gc::new(out))))
        }
        // gh #216: bit_length accepts bool receivers too (True.bit_length()
        // == 1). `as_int()` is the numeric view; the Smi arm reproduces the
        // CPython "bits in |v|" definition (0 -> 0, True -> 1).
        (Value::Int(_), "bit_length") | (Value::Bool(_), "bit_length") => {
            let i64v = obj.as_int().and_then(|n| n.to_i64()).unwrap_or(0);
            let i64v = i64v.unsigned_abs();
            Some(Ok(Value::Int(ap_obj::Int::from_i64(
                64 - i64v.leading_zeros() as i64,
            ))))
        }
        // gh #216: numbers-ABC members — int/bool receivers; the read
        // NORMALIZES TO INT (True.real == 1 with type int per oracle:
        // `type(True.numerator) is int`). `conjugate` stays a method and
        // returns the int (not the bool).
        (Value::Int(_) | Value::Bool(_), "real")
        | (Value::Int(_) | Value::Bool(_), "imag")
        | (Value::Int(_) | Value::Bool(_), "numerator")
        | (Value::Int(_) | Value::Bool(_), "denominator")
        | (Value::Int(_) | Value::Bool(_), "conjugate") => {
            let v = obj.as_int().unwrap_or_else(|| ap_obj::Int::from_i64(0));
            let v = match name {
                "imag" => ap_obj::Int::from_i64(0),
                "denominator" => ap_obj::Int::from_i64(1),
                _ => v,
            };
            Some(Ok(Value::Int(v)))
        }
        (Value::Float(x), "real") | (Value::Float(x), "conjugate") => {
            Some(Ok(Value::Float(*x)))
        }
        (Value::Float(_), "imag") => Some(Ok(Value::Float(0.0))),
        // gh #674 pn19: complex method surface — conjugate() flips the
        // imaginary part's sign (CPython complex.conjugate).
        (
            Value::Obj(o),
            "conjugate",
        ) if o.kind == ap_obj::ObjKind::Opaque && o.name == "complex" => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let r = attrs.get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new("real")));
            let i = attrs.get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new("imag")));
            match (r, i) {
                (
                    Some(ap_obj::value::Value::Float(re)),
                    Some(ap_obj::value::Value::Float(im)),
                ) => Some(Ok(crate::builtins_modules::make_complex_value(re, -im))),
                _ => None,
            }
        }
        (Value::Bytes(_), "from_bytes") | (Value::Int(_), "from_bytes") => None,
        (Value::Str(s), "encode") => {
            // gh #186: str.encode signature (encoding='utf-8',
            // errors='strict') — same validation family as bytes.decode.
            if args.len() > 2 {
                return Some(Err(raise(
                    "TypeError",
                    format!(
                        "encode() takes at most 2 arguments ({} given)",
                        args.len()
                    ),
                )));
            }
            let codec = match args.first() {
                None => "utf-8".to_string(),
                Some(Value::Str(x)) => x.as_str().to_string(),
                Some(other) => {
                    return Some(Err(raise(
                        "TypeError",
                        format!(
                            "encode() argument 'encoding' must be str, not {}",
                            value_py_type_name(other)
                        ),
                    )))
                }
            };
            // Issue #13: pass the errors handler through to the mbc engine
            // (str.encode(codec, errors='replace'|'ignore'|...) on the CJK
            // codecs must NOT strict-raise).
            let errors = match args.get(1) {
                None => "strict".to_string(),
                Some(Value::Str(x)) => x.as_str().to_string(),
                Some(other) => {
                    return Some(Err(raise(
                        "TypeError",
                        format!(
                            "encode() argument 'errors' must be str, not {}",
                            value_py_type_name(other)
                        ),
                    )))
                }
            };
            let name = codec.trim().to_ascii_lowercase().replace([' ', '-'], "_");
            if name == "utf_7" {
                // Issue #13: utf_7 routes through the mbc_utf7 engine (the
                // native _codecs.utf_7_* primitives the vendored wrapper
                // binds; CPython str.encode('utf_7') resolves the same way).
                return Some(
                    match crate::mbc::mbc_utf7::utf_7_encode(s.as_bytes(), &errors) {
                        Ok(bs) => Ok(Value::Bytes(Gc::new(bs))),
                        Err(f) => Err(f),
                    },
                );
            }
            if crate::mbc::tables_for_pub(&name).is_some() {
                return Some(match crate::mbc::encode(&name, s.as_bytes(), &errors) {
                    Ok(bs) => Ok(Value::Bytes(Gc::new(bs))),
                    Err(f) => Err(f),
                });
            }
            // V016: route the builtin codecs through the surrogate-aware
            // engine (strict + all builtin error handlers, exact texts).
            match name.as_str() {
                "utf_8" | "utf8" => {
                    return Some(
                        crate::surr_codec::encode_bytes(s.as_bytes(), "utf-8", &errors)
                            .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "ascii" | "us_ascii" => {
                    return Some(
                        crate::surr_codec::encode_bytes(s.as_bytes(), "ascii", &errors)
                            .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "latin_1" | "latin1" | "iso8859_1" | "iso_8859_1" => {
                    return Some(
                        crate::surr_codec::encode_bytes(s.as_bytes(), "latin-1", &errors)
                            .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "utf_16" | "utf16" => {
                    return Some(
                        crate::surr_codec::encode_utfn(
                            s.as_bytes(),
                            "utf-16",
                            &errors,
                            16,
                            true,
                            true,
                        )
                        .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "utf_16_le" | "utf16le" => {
                    return Some(
                        crate::surr_codec::encode_utfn(
                            s.as_bytes(),
                            "utf-16-le",
                            &errors,
                            16,
                            true,
                            false,
                        )
                        .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "utf_16_be" | "utf16be" => {
                    return Some(
                        crate::surr_codec::encode_utfn(
                            s.as_bytes(),
                            "utf-16-be",
                            &errors,
                            16,
                            false,
                            false,
                        )
                        .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "utf_32" | "utf32" => {
                    return Some(
                        crate::surr_codec::encode_utfn(
                            s.as_bytes(),
                            "utf-32",
                            &errors,
                            32,
                            true,
                            true,
                        )
                        .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "utf_32_le" | "utf32le" => {
                    return Some(
                        crate::surr_codec::encode_utfn(
                            s.as_bytes(),
                            "utf-32-le",
                            &errors,
                            32,
                            true,
                            false,
                        )
                        .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                "utf_32_be" | "utf32be" => {
                    return Some(
                        crate::surr_codec::encode_utfn(
                            s.as_bytes(),
                            "utf-32-be",
                            &errors,
                            32,
                            false,
                            false,
                        )
                        .map(|bs| Value::Bytes(Gc::new(bs))),
                    );
                }
                _ => {}
            }
            Some(encode_str(s.as_bytes(), &codec))
        }
        (Value::Str(s), "partition") => {
            let sep = match one_arg(args)? {
                Value::Str(x) => x,
                _ => return Some(Err(raise("TypeError", "must be str"))),
            };
            // B2/F1 step 11: byte-level partition (a lone surrogate in
            // either operand is preserved as its WTF-8 self).
            let sep_b = sep.as_bytes();
            if sep_b.is_empty() {
                return Some(Err(raise("ValueError", "empty separator")));
            }
            let src = s.as_bytes();
            let triple: (&[u8], &[u8], &[u8]) = match find_first_bytes(src, sep_b) {
                Some(p) => (&src[..p], sep_b, &src[p + sep_b.len()..]),
                None => (src, &[], &[]),
            };
            Some(Ok(Value::Tuple(Gc::new(Tuple(vec![
                Value::Str(PyString::from_wtf8(triple.0.to_vec())),
                Value::Str(PyString::from_wtf8(triple.1.to_vec())),
                Value::Str(PyString::from_wtf8(triple.2.to_vec())),
            ])))))
        }
        (Value::Bytes(b), "translate") => {
            // bytes.translate(table[, delete]): v0 covers the w3lib module-level
            // forms — table None (delete-only) and a 256-entry int-map table
            // built by bytes.maketrans.
            let mut out: Vec<u8> = Vec::with_capacity(b.len());
            let table: Option<Vec<Option<u8>>> = match args.first() {
                Some(Value::None) | None => None,
                Some(Value::Bytes(tb)) => {
                    Some(tb.iter().map(|x| Some(*x)).collect::<Vec<Option<u8>>>())
                }
                Some(Value::Dict(d)) => {
                    // int->int mapping dict (bytes.maketrans output shape).
                    let mut m: Vec<Option<u8>> = (0u16..256u16).map(|i| Some(i as u8)).collect();
                    for (k, v) in d.items() {
                        if let (Some(ki), Some(vi)) = (k.as_int(), v.as_int()) {
                            if let (Some(k64), Some(v64)) = (ki.to_i64(), vi.to_i64()) {
                                if (0..256).contains(&k64) && (0..256).contains(&v64) {
                                    m[k64 as usize] = Some(v64 as u8);
                                }
                            }
                        }
                    }
                    Some(m)
                }
                Some(_) => None,
            };
            let mut delete: [bool; 256] = [false; 256];
            // D6 (memperf audit 2026-11-06): bitmap membership (was a Vec
            // with `delete.contains(&byte)` — O(n·m) per translate). The old
            // dead `for (k, kw) in [("delete", true)]` self-loop dropped too.
            if let Some(Value::Bytes(dl)) = args.get(1) {
                for &x in dl.iter() {
                    delete[x as usize] = true;
                }
            }
            for &byte in b.iter() {
                if delete[byte as usize] {
                    continue;
                }
                match &table {
                    Some(m) => {
                        if let Some(Some(mapped)) = m.get(byte as usize) {
                            out.push(*mapped);
                        }
                    }
                    None => out.push(byte),
                }
            }
            Some(Ok(Value::Bytes(Gc::new(out))))
        }
        (Value::Bytes(b), "decode") => {
            if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::DecDbg) {
                let kinds: Vec<String> = args.iter().map(|v| v.type_name().to_string()).collect();
                eprintln!("[DECDBG] args={} kinds={:?}", args.len(), kinds);
            }
            // gh #186: CPython's bytes.decode is METH_FASTCALL with the
            // argument clinic signature (encoding='utf-8', errors='strict'):
            // a >2-arg call raises "decode() takes at most 2 arguments (N
            // given)"; encoding/errors accept ONLY str (exact message
            // decode() argument 'encoding' must be str, not <type>).
            // bind_codec_kwargs carries an UNSET encoding as Value::None
            // (marker for "absent, later slot bound") — that marker must
            // default, not raise; a GIVEN None still raises (probed gh186:
            // decode(errors=None) -> must be str, not None).
            if args.len() > 2 {
                return Some(Err(raise(
                    "TypeError",
                    format!(
                        "decode() takes at most 2 arguments ({} given)",
                        args.len()
                    ),
                )));
            }
            let codec = match args.first() {
                None => "utf-8".to_string(),
                Some(Value::Str(x)) => x.as_str().to_string(),
                // bind_codec_kwargs carries an UNSET encoding (errors=
                // given by keyword) as Value::None — that marker means
                // "absent/default", NOT a literal None argument.
                Some(Value::None) => "utf-8".to_string(),
                Some(other) => {
                    return Some(Err(raise(
                        "TypeError",
                        format!(
                            "decode() argument 'encoding' must be str, not {}",
                            value_py_type_name(other)
                        ),
                    )))
                }
            };
            let errors = match args.get(1) {
                None => "strict".to_string(),
                Some(Value::Str(x)) => x.as_str().to_string(),
                Some(Value::None) if args.first().is_none()
                    || matches!(args.first(), Some(Value::None)) =>
                {
                    // marker-None in slot 0 + None slot 1 = the unset-
                    // encoding marker case (errors= bound by keyword with
                    // encoding absent); a GIVEN errors=None raises
                    // (probed gh186) only when encoding was GIVEN.
                    "strict".to_string()
                }
                Some(Value::None) => {
                    return Some(Err(raise(
                        "TypeError",
                        "decode() argument 'errors' must be str, not None",
                    )))
                }
                Some(other) => {
                    return Some(Err(raise(
                        "TypeError",
                        format!(
                            "decode() argument 'errors' must be str, not {}",
                            value_py_type_name(other)
                        ),
                    )))
                }
            };
            Some(decode_bytes_err(b, &codec, &errors))
        }
        (Value::List(l), "append") => {
            l.append(one_arg(args)?.clone());
            Some(Ok(Value::None))
        }
        (Value::List(l), "clear") => {
            l.clear();
            Some(Ok(Value::None))
        }
        // Wave-108: remaining in-place list surface (StackSummary.reverse in
        // traceback formatting; sort/insert/index/count/extend same family).
        (Value::List(l), "reverse") => {
            // D2 (memperf audit 2026-11-06): single in-place reverse.
            l.reverse_in_place();
            Some(Ok(Value::None))
        }
        (Value::List(l), "sort") => {
            // v0: homogeneous int/str sort with RAW i64/str comparators
            // (CPython's unsafe_long_compare/unsafe_string_compare
            // strategy). ppfix-sort: a MIXED list now raises the
            // CPython-exact TypeError from the generic arm (the old v0
            // arm silently left mixed lists unsorted); non-homogeneous
            // orderable families (float, and int/float/bool mixes) sort
            // through the same generic path as list.sort(key=...) in
            // builtins_modules. `sort` is on builtin_method_routed, so
            // kwargs reach this dispatch (ppfix-sort fixes the old
            // silent no-kwargs arm): key=None = no key, reverse= honored,
            // unknown kwargs raise CPython's exact text.
            // pp2-sort (Fix B): the raw arms extend to all-float and
            // int/bool/float mixes via crate::sortcmp (raw_float_cmp =
            // CPython 3.10+ float total order; mixed_numeric_cmp =
            // values_cmp's exact numeric arms without its TypeError
            // arm). Anything else (strs in the mix, user objects,
            // tuples) falls through to the generic arm UNCHANGED — its
            // exact TypeError texts are gate-pinned.
            use crate::sortcmp::Homog;
            // P08 Smi fast path FIRST: unboxed storage means every element
            // is `Value::Int(Int::Smi)` by the 02.09c write-gate invariant
            // (bools/Bigs demote on write) — Homog::AllInt with an all-Smi
            // payload is PROVEN without a boxing pass. Sort the raw i64
            // array (no Value materialization anywhere; distinct i64s are
            // totally ordered so an unstable sort is observationally
            // identical — equal elements are the same value) and swap the
            // storage back in one lock acquisition. This skips BOTH the
            // double boxed materialization below AND the comparator
            // entirely.
            if let Some(mut raw) = l.raw_smi_snapshot() {
                raw.sort_unstable();
                l.replace_smi_raw(raw);
                return Some(Ok(Value::None));
            }
            // P08: ONE materialization. The old body did `l.items()` for
            // the classify pass, dropped it, then `l.items().to_vec()` —
            // for an unboxed list EACH acquisition materializes a full
            // boxed snapshot, so every sort paid the boxing twice.
            let items_snap = l.items();
            match crate::sortcmp::classify(&items_snap) {
                Homog::AllInt | Homog::AllStr | Homog::AllFloat | Homog::MixedNumeric => {
                    let mut items = items_snap.to_vec();
                    drop(items_snap);
                    let cmp = match crate::sortcmp::classify(&items) {
                        Homog::AllInt => crate::sortcmp::SortCmp::RawInt,
                        Homog::AllStr => crate::sortcmp::SortCmp::RawStr,
                        Homog::AllFloat => crate::sortcmp::SortCmp::RawFloat,
                        _ => crate::sortcmp::SortCmp::MixedNumeric,
                    };
                    let mut cmp_err: Option<Flow> = None;
                    items.sort_by(|a, b| {
                        if cmp_err.is_some() {
                            return std::cmp::Ordering::Equal;
                        }
                        match cmp.cmp(a, b) {
                            crate::sortcmp::CmpOutcome::Ord(ord) => ord,
                            crate::sortcmp::CmpOutcome::Err(f) => {
                                cmp_err = Some(f);
                                std::cmp::Ordering::Equal
                            }
                        }
                    });
                    if let Some(f) = cmp_err {
                        return Some(Err(f));
                    }
                    // P08: one-lock rebuild (was clear + N×append = N+1
                    // lock acquisitions). Boxed arm: the sorted Vec<Value>
                    // IS the new storage.
                    l.replace_items(items);
                    return Some(Ok(Value::None));
                }
                crate::sortcmp::Homog::Other => {
                    // ppfix-sort: a MIXED list is NOT routed by this v0 arm —
                    // returning None lets the caller fall through to the dotted
                    // route (interp.rs BoundMethod: name.contains('.') is false
                    // for "sort", so the attr-get path's BoundMethod has no func
                    // and the call reaches call_named_kw → the pylist "sort"
                    // generic arm in builtins_modules with the REAL kwargs:
                    // key=None = no-key, unknown kwargs raise CPython's exact
                    // text, comparator TypeErrors propagate). This kills both
                    // the silent no-op (bug 2) and the NoneType-not-callable
                    // crash (bug 3) for l.sort().
                    None
                }
            }
        }
        (Value::List(l), "insert") => {
            if args.len() >= 2 {
                let idx_v = args[0].as_int().and_then(|i| i.to_i64()).unwrap_or(0);
                let len = l.len() as i64;
                // A10: CPython clamps the insert index to [-len, len] BEFORE
                // the negative shift: insert(-1, x) on [1,2,3] puts x before
                // the last element ([1,2,x,3]), not at the front. The old
                // `(len + idx_v).max(0)` sent every negative index <= -len
                // (including -1 on short lists) to 0.
                let idx_v = idx_v.clamp(-len, len);
                let idx = if idx_v < 0 {
                    (len + idx_v).max(0)
                } else {
                    idx_v.min(len)
                } as usize;
                // D2 (memperf audit 2026-11-06): in-place insert (was:
                // tail clone + remove_range + re-append).
                l.insert_at(idx.min(l.len()), args[1].clone());
            }
            // A10 (dotted route): `l.insert(...)` reaches call_method as the
            // plain name "insert" (interp.rs BoundMethod arm), NOT through
            // the ("pylist", "insert") native tag — that arm is only for
            // `list.insert(l, ...)` unbound calls (builtins_modules.rs,
            // non-owned). Both routes need the CPython clamp.
            Some(Ok(Value::None))
        }
        (Value::List(l), "extend") => {
            if let Some(other) = args.first() {
                match other {
                    Value::List(o) => {
                        for it in o.items().to_vec() {
                            l.append(it);
                        }
                    }
                    Value::Tuple(t) => {
                        for it in t.0.iter() {
                            l.append(it.clone());
                        }
                    }
                    Value::Str(st) => {
                        // B2/F1 step 11: one code point per element.
                        for cp in st.code_points() {
                            l.append(Value::Str(ap_obj::PyString::from_code_points([cp])));
                        }
                    }
                    _ => {}
                }
            }
            Some(Ok(Value::None))
        }
        (Value::Dict(d), "keys") => {
            // T1-d: return a dict_keys VIEW (membership `in`, iteration) —
            // sysconfig._extend_dict does `key in target_keys`.
            // T1/T2 fix (enum/pluggy): carry the <dict> LIVE back-pointer.
            // L05 (memperf wave M2): NO eager snapshot Vec anymore — the old
            // arm materialized keys()+a PyList payload at view creation and
            // native_iter re-snapshotted on EVERY iterate; now the view is
            // just the back-pointer and iteration reads the dict at iterate
            // time (CPython views are dynamic: insert-after-view is visible).
            let view = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "dict_keys");
            {
                let a = view.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = a.set(Value::Str(PyString::new("<dict>")), Value::Dict(d.clone()));
            }
            Some(Ok(Value::Obj(view)))
        }
        (Value::Dict(d), "values") => {
            let view = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "dict_values");
            {
                let a = view.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = a.set(Value::Str(PyString::new("<dict>")), Value::Dict(d.clone()));
            }
            Some(Ok(Value::Obj(view)))
        }
        (Value::Dict(d), "items") => {
            let view = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "dict_items");
            {
                let a = view.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = a.set(Value::Str(PyString::new("<dict>")), Value::Dict(d.clone()));
            }
            Some(Ok(Value::Obj(view)))
        }
        (Value::Set(s), "add") => {
            // gh #569 family 7: a USER-INSTANCE element hashes through the
            // product consult (None-slot / __eq__-without-__hash__ raise
            // "cannot use 'X' as a set element (unhashable type: 'X')");
            // py_hash's identity fallback would store silently.
            let elem = one_arg(args)?.clone();
            if matches!(&elem, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance) {
                if let Some(iv) = crate::builtins_modules::current_interp() {
                    match crate::interp::user_hash_pub(&iv, &elem) {
                        Some(Ok(_)) => {}
                        // gh #569 wording: the set INSERT surface re-phrases
                        // the bare unhashable TypeError with the set-element
                        // dialect.
                        Some(Err(Flow::Raise(e))) => {
                            let inner = e.args.first().and_then(|v| match v {
                                ap_obj::Value::Str(s) => Some(
                                    s.as_str()
                                        .trim_start_matches("unhashable type: '")
                                        .trim_end_matches('\'')
                                        .to_string(),
                                ),
                                _ => None,
                            });
                            if e.class == "TypeError" {
                                if let Some(inner) = inner {
                                    return Some(Err(raise(
                                        "TypeError",
                                        format!(
                                            "cannot use '{}' as a set element (unhashable type: '{}')",
                                            inner, inner
                                        ),
                                    )));
                                }
                            }
                            return Some(Err(Flow::Raise(e)));
                        }
                        Some(Err(other)) => return Some(Err(other)),
                        None => {
                            let r = s.add(elem).map_err(Flow::from_py);
                            return Some(r.map(|_| Value::None));
                        }
                    }
                }
            }
            let r = s.add(elem).map_err(Flow::from_py);
            Some(r.map(|_| Value::None))
        }
        // 02.04a (interp bug #19): set.copy() (abc cache bookkeeping).
        (Value::Set(s), "copy") => {
            let items: Vec<Value> = s.iter().collect();
            let set = ap_obj::dict::PySet::new();
            for it in items {
                let _ = set.add(it);
            }
            Some(Ok(Value::Set(set)))
        }
        (Value::Frozen(s), "copy") => {
            let items: Vec<Value> = s.iter().collect();
            let set = ap_obj::dict::PySet::new();
            for it in items {
                let _ = set.add(it);
            }
            Some(Ok(Value::Set(set)))
        }
        (Value::Set(s), "discard") => {
            let _ = s.pop_discard(one_arg(args)?);
            Some(Ok(Value::None))
        }
        // 02.03b: set.pop() — enum._find_data_type_ does data_types.pop().
        // CPython pops the "next" element (hash order); single-element v0
        // use is exact. Empty set -> the pinned KeyError.
        (Value::Set(s), "pop") => {
            let first = match s.iter().next() {
                Some(v) => v,
                None => return Some(Err(raise("KeyError", "pop from an empty set"))),
            };
            let _ = s.pop_discard(&first);
            Some(Ok(first))
        }
        (Value::Set(s), "remove") => {
            let k = one_arg(args)?;
            let present = s.contains(k).unwrap_or(false);
            if !present {
                let key_txt = crate::builtins::builtin_repr(std::slice::from_ref(k))
                    .map(|v| match v {
                        Value::Str(x) => x.as_str().to_string(),
                        _ => String::new(),
                    })
                    .unwrap_or_default();
                return Some(Err(raise("KeyError", key_txt)));
            }
            let _ = s.pop_discard(k);
            Some(Ok(Value::None))
        }
        // T1-d: dict.__setitem__/__delitem__ as BOUND methods —
        // scrapy.http.Headers (dict subclass) does
        // `dict.__setitem__(self, ...)` unbound calls; plain dict values
        // also need the method surface for `d.__setitem__` attr reads.
        (Value::Dict(d), "__setitem__") => {
            // gh #331/#343: the TYPE-face `dict.__setitem__` marker binds an
            // empty orphan dict as its __self__ (interned-type method face);
            // the unbound CPython form `dict.__setitem__(receiver, key, val)`
            // arrives here with args[0] = the REAL receiver. When args[0] is
            // a dict payload or a dict-derived instance NOT identical to the
            // bound self, re-point at it (3-arg unbound shape). The plain
            // bound shape `d.__setitem__(k, v)` keeps the 2-arg path below.
            let d = match args.first() {
                Some(Value::Dict(od)) if args.len() >= 3 && !std::sync::Arc::ptr_eq(od, d) => {
                    od.clone()
                }
                Some(Value::Obj(io))
                    if args.len() >= 3
                        && io.kind == ap_obj::ObjKind::UserInstance =>
                {
                    match crate::classes::dict_backing(&args[0]) {
                        Some(bd) => bd,
                        None => d.clone(),
                    }
                }
                _ => d.clone(),
            };
            // Unbound 3-arg shape: key/val are args[1]/args[2]; bound 2-arg
            // shape keeps one_arg/args[1].
            let (k, v) = if args.len() >= 3 {
                (
                    args.get(1).cloned().unwrap_or(Value::None),
                    args.get(2).cloned().unwrap_or(Value::None),
                )
            } else {
                (
                    one_arg(args)?.clone(),
                    args.get(1).cloned().unwrap_or(Value::None),
                )
            };
            // Plan 10 S2 slice 3: watcher events ride the dict-mutation
            // chokepoint (present/absent decides MODIFIED vs ADDED).
            // gh #392: the NaN-anchored store binds the anchor BEFORE the
            // probe (see PyDict::set_nan_anchored).
            let existed = d.contains_key(&k);
            d.set_nan_anchored(k.clone(), v.clone()).map_err(Flow::from_py).ok();
            crate::weakrefs::fire_dict_watch(
                &Value::Dict(d.clone()),
                Some(&k),
                Some(&v),
                if existed { 1 } else { 0 },
            );
            Some(Ok(Value::None))
        }
        (Value::Dict(d), "__delitem__") => {
            let k = one_arg(args)?.clone();
            let gone = d.pop(&k).ok().flatten();
            if gone.is_some() {
                crate::weakrefs::fire_dict_watch(&Value::Dict(d.clone()), Some(&k), None, 2);
            }
            Some(Ok(Value::None))
        }
        // 02.03b: dict.setdefault (EnumDict._ignore_ plumbing).
        (Value::Dict(d), "setdefault") => {
            let k = one_arg(args)?.clone();
            let dv = args.get(1).cloned().unwrap_or(Value::None);
            if let Some(v) = d.get(&k) {
                return Some(Ok(v));
            }
            d.set(k.clone(), dv.clone()).map_err(Flow::from_py).ok();
            crate::weakrefs::fire_dict_watch(&Value::Dict(d.clone()), Some(&k), Some(&dv), 0);
            Some(Ok(dv))
        }
        (Value::Dict(d), "clear") => {
            for k in d.keys() {
                let _ = d.pop(&k).ok().flatten();
            }
            // Plan 10 S2 slice 3: the CLEARED event (key=NULL), probed
            // event id 4.
            crate::weakrefs::fire_dict_watch(&Value::Dict(d.clone()), None, None, 4);
            Some(Ok(Value::None))
        }
        (Value::Dict(d), "get") => {
            let k = one_arg(args)?.clone();
            let dv = args.get(1).cloned().unwrap_or(Value::None);
            // gh #266: the composed route shares the raise-carrying
            // terminal — the raw Dict::get swallow answered the default
            // for an unhashable key.
            Some(crate::methods::dict_get_terminal(d, &k, &dv))
        }
        (Value::Dict(d), "pop") => {
            let k = one_arg(args)?;
            let dv = args.get(1).cloned().unwrap_or(Value::None);
            // gh #638/#569: the pop must hash through the PRODUCT __hash__
            // face (the same face get/contains probe).
            let popped = match k {
                ap_obj::Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
                    if let Some(iv) = crate::builtins_modules::current_interp() {
                        match crate::interp::user_hash_pub(&iv, k) {
                            Some(Ok(h)) => d.pop_hashed(k, h as u64),
                            Some(Err(Flow::Raise(e))) => return Some(Err(Flow::Raise(e))),
                            Some(Err(other)) => return Some(Err(other)),
                            None => d.pop(k),
                        }
                    } else {
                        d.pop(k)
                    }
                }
                _ => d.pop(k),
            };
            match popped {
                Ok(Some(v)) => {
                    crate::weakrefs::fire_dict_watch(&Value::Dict(d.clone()), Some(k), None, 2);
                    Some(Ok(v))
                }
                Ok(None) => Some(Ok(dv)),
                // gh #638: a user __eq__ raise aborts the pop — re-raise the
                // USER exception (class + args), not a SystemError wrap
                // (CPython lookdict bubbles the richcompare error out).
                Err(e) => {
                    let mut ev = ExceptionValue::new(&e.class, Vec::new());
                    if !e.message.is_empty() {
                        ev.args = vec![ap_obj::Value::Str(ap_obj::PyString::new(
                            e.message.clone(),
                        ))];
                    }
                    Some(Err(Flow::Raise(ev)))
                }
            }
        }
        (Value::Dict(d), "popitem") => {
            // T2 (pytest SetupState.teardown_exact): stack.popitem() —
            // CPython LIFO: remove and return the last (key, value) pair;
            // KeyError on an empty dict.
            match d.popitem() {
                Some((k, v)) => Some(Ok(Value::Tuple(Gc::new(Tuple(vec![k, v]))))),
                None => Some(Err(raise("KeyError", "popitem(): dictionary is empty"))),
            }
        }
        // gh #497 (T4 residual face): dict-SUBCLASS instances bind the
        // surface `copy` onto their backing dict (interp attr route), but
        // call_method had no (Dict, "copy") arm — the bind list admitted
        // the name, the dispatch fell through, and the callee resolved to
        // None: opentelemetry Context.copy() died with "'NoneType' object
        // is not callable" inside fastapi's NativeTelemetry.__call__.
        // CPython dict.copy returns a PLAIN shallow copy (subclass ignored).
        (Value::Dict(d), "copy") => {
            let nd = ap_obj::dict::PyDict::new();
            d.foreach(|k, v| {
                let _ = nd.set(k.clone(), v.clone());
            });
            Some(Ok(Value::Dict(nd)))
        }
        (Value::Set(s), "clear") => {
            for it in s.iter().collect::<Vec<_>>() {
                let _ = s.pop_discard(&it);
            }
            Some(Ok(Value::None))
        }
        (Value::Obj(o), "set_int_max_str_digits")
            if o.kind == ap_obj::ObjKind::BuiltinFn && o.name == "sys.set_int_max_str_digits" =>
        {
            Some(
                crate::builtins::call_sys_fn(interp, "set_int_max_str_digits", args)
                    .unwrap_or_else(|| Ok(Value::None)),
            )
        }
        // Wave-82: receiver shapes with NO such method — CPython raises
        // AttributeError at ATTR time; our permissive bind list attached a
        // BoundMethod marker, so answer the shape error HERE (the old
        // fallthrough let the caller treat "unhandled" as a None callee →
        // "'NoneType' object is not callable").
        (Value::Str(_), "decode")
        | (Value::List(_), "decode")
        | (Value::Tuple(_), "decode")
        | (Value::Int(_), "decode")
        | (Value::Dict(_), "decode") => Some(Err(raise(
            "AttributeError",
            format!("'{}' object has no attribute '{}'", obj.type_name(), name),
        ))),
        (Value::Obj(o), _)
            if o.kind == ap_obj::ObjKind::Opaque
                && matches!(
                    o.name.as_str(),
                    "MultibyteIncrementalEncoder" | "MultibyteIncrementalDecoder"
                ) =>
        {
            // Issue #13: the mbc incremental instances' encode/decode ride
            // the codec attr (the wrapper class sets it); route to the mbc
            // engine's buffered incremental surface.
            crate::mbc::mbc_incremental_method_pub(obj, name, args)
        }
        (Value::Obj(o), _) if o.kind == ap_obj::ObjKind::UserInstance => {
            // 02.03: instances dispatch through the class MRO; the v0
            // attrs-only path stays as fallback for legacy shapes.
            match super_user_method(interp, o, name, args) {
                Err(Flow::Raise(e)) if e.class == "AttributeError" => None,
                other => Some(other),
            }
        }
        // W111: dunder surface on builtin VALUES — the 11895 attr arm binds
        // BoundMethod "__len__"/"__iter__"/"__getitem__"/"__contains__" over
        // the receiver; calling it needs a call arm. CPython: dict.__len__
        // is the same slot len() uses.
        (Value::Dict(d), "__len__") => Some(Ok(Value::Int(ap_obj::Int::from_i64(d.len() as i64)))),
        // gh #333: the UNBOUND descriptor form — dict.__getitem__(d, k)
        // binds the dict TYPE as the receiver (see the interp descriptor
        // arm); the REAL dict rides args[0].
        // gh #380: this is the CLASS of call sites, not one name —
        // gh #331/gh #333 landed __getitem__ alone and the sibling unbound
        // dict.__setitem__/__delitem__/__contains__ fetches still died
        // ('NoneType' object is not callable / silently no-op'd) for
        // dict-SUBCLASS receivers (SimpleCookie.__set does
        // dict.__setitem__(self, key, M)). One arm answers the whole
        // family: receiver = args[0], backing via dict_backing (which
        // accepts a plain Dict payload AND a UserInstance __ap_dict__).
        (
            Value::Obj(o),
            "__getitem__" | "__setitem__" | "__delitem__" | "__contains__",
        )
            if o.kind == ap_obj::ObjKind::Type && o.name == "dict" =>
        {
            let recv = match args.first() {
                Some(v) => v,
                None => {
                    return Some(Err(raise(
                        "TypeError",
                        "unbound dict slot needs a dict argument",
                    )))
                }
            };
            let k = match args.get(1) {
                Some(v) => v,
                None => {
                    return Some(Err(raise(
                        "TypeError",
                        format!("{} expected 2 arguments, got 1", name),
                    )))
                }
            };
            let d = match crate::classes::dict_backing(recv) {
                Some(d) => d,
                None => {
                    return Some(Err(raise(
                        "TypeError",
                        format!("'{}' object is not subscriptable", recv.type_name()),
                    )))
                }
            };
            match name {
                // gh #384: the KeyError payload is the BARE OBJECT (CPython:
                // args[0] is the key; str(e) reprs it via
                // ExceptionValue::py_str's KeyError arm). The old
                // format!("{k:?}") minted the RUST Debug text
                // (Str(PyString("nope")) / Int(Smi(42))) as a str arg —
                // e.args[0] printed the debug wrapper instead of the key.
                "__getitem__" => match d.get(k) {
                    Some(v) => Some(Ok(v)),
                    None => Some(Err(Flow::Raise(ExceptionValue::new(
                        "KeyError",
                        vec![k.clone()],
                    )))),
                },
                "__setitem__" => {
                    let v = args.get(2).cloned().unwrap_or(Value::None);
                    let existed = d.contains_key(k);
                    match d.set(k.clone(), v.clone()) {
                        Ok(_) => {
                            crate::weakrefs::fire_dict_watch(
                                &Value::Dict(d.clone()),
                                Some(k),
                                Some(&v),
                                if existed { 1 } else { 0 },
                            );
                            Some(Ok(Value::None))
                        }
                        Err(f) => Some(Err(Flow::from_py(f))),
                    }
                }
                // gh #384: bare-object payload (see the __getitem__ note).
                "__delitem__" => match d.pop(k) {
                    Ok(Some(_)) => {
                        crate::weakrefs::fire_dict_watch(
                            &Value::Dict(d.clone()),
                            Some(k),
                            None,
                            2,
                        );
                        Some(Ok(Value::None))
                    }
                    Ok(None) => Some(Err(Flow::Raise(ExceptionValue::new(
                        "KeyError",
                        vec![k.clone()],
                    )))),
                    // gh #638: a user __eq__ raise aborts the del.
                    Err(e) => Some(Err(Flow::Raise(ExceptionValue::new(
                        "SystemError",
                        vec![ap_obj::Value::Str(ap_obj::PyString::new(format!(
                            "{}: {}",
                            e.class, e.message
                        )))],
                    )))),
                },
                _ => Some(crate::interp::contains(k, &Value::Dict(d.clone())).map(Value::Bool)),
            }
        }
        (Value::Dict(d), "__getitem__") => {
            let k = one_arg(args)?;
            match d.get(k) {
                Some(v) => Some(Ok(v)),
                // gh #384: bare-object payload (CPython args[0] IS the key;
                // the old {k:?} minted the Rust Debug text as a str arg).
                None => Some(Err(Flow::Raise(ExceptionValue::new(
                    "KeyError",
                    vec![k.clone()],
                )))),
            }
        }
        // gh #506: BOUND __getitem__ over a dict-SUBCLASS instance whose
        // MRO carries __missing__ (urllib.parse._Quoter via
        // _byte_quoter_factory -> http.cookiejar.escape_path). The attr
        // face binds the INSTANCE (not the raw backing dict) exactly when
        // this hook exists; the CPython dict-subclass protocol here:
        // backing get -> hit returns, miss calls __missing__ (staging the
        // super context like subscript_get's arm — FreezableDefaultDict
        // precedent, gh #222), no hook => bare KeyError.
        (Value::Obj(io), "__getitem__") if io.kind == ap_obj::ObjKind::UserInstance => {
            let objv = Value::Obj(io.clone());
            if !crate::interp::dict_subclass_has_missing_public(&objv) {
                return None;
            }
            let k = one_arg(args)?;
            let Some(d) = crate::classes::dict_backing(&objv) else {
                return None;
            };
            if let Some(v) = d.get(k) {
                return Some(Ok(v));
            }
            let t = io
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            let Some(t) = t else {
                return Some(Err(Flow::Raise(ExceptionValue::new(
                    "KeyError",
                    vec![k.clone()],
                ))));
            };
            let Some((mf, mowner)) = t.lookup_with_owner("__missing__") else {
                return Some(Err(Flow::Raise(ExceptionValue::new(
                    "KeyError",
                    vec![k.clone()],
                ))));
            };
            if !matches!(&mf, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function) {
                return Some(Err(Flow::Raise(ExceptionValue::new(
                    "KeyError",
                    vec![k.clone()],
                ))));
            }
            let call = |mf: &Value| {
                crate::interp::call_value_pub3(mf, &[objv.clone(), k.clone()])
            };
            if let Some(interp) = crate::builtins_modules::current_interp() {
                // gh #497 API: thread-scoped super state (the old
                // interpreter-global .super_stack Mutex field is gone).
                interp.super_push((mowner, objv.clone(), false));
                let r = call(&mf);
                interp.super_pop();
            Some(r)
            } else {
                Some(call(&mf))
            }
        }
        (Value::Dict(_), "__contains__") => {
            let k = one_arg(args)?;
            // Issue #83: route through the SAME membership engine as the
            // `k in d` op (interp::contains Dict arm: hash-once, strict
            // zero-mint probes, borrowed identity scan, CPython's exact
            // dict-key TypeError text — the old arm called d.get(k),
            // cloning the whole value handle per probe AND silently
            // swallowing unhashable keys CPython raises for; parity with
            // the `in` operator is now by construction).
            Some(crate::interp::contains(k, obj).map(Value::Bool))
        }
        // gh #283: set/frozenset bound __contains__ (difflib's
        // `isbjunk = self.bjunk.__contains__` Shape) had NO call arm —
        // the bound marker fell through and the call died
        // "'NoneType' object is not callable". Same membership engine
        // as the `in` op (the Set arm: identity + NaN + rich-compare
        // fallback).
        (Value::Set(_), "__contains__") | (Value::Frozen(_), "__contains__") => {
            let k = one_arg(args)?;
            Some(crate::interp::contains(k, obj).map(Value::Bool))
        }
        (Value::List(l), "__len__") => Some(Ok(Value::Int(ap_obj::Int::from_i64(l.len() as i64)))),
        // gh #277 (en-route): bound dunder CALLS on builtin values —
        // l.__iter__() returned None (no arm), so dict(section) via the
        // MutableMapping mixin (keys() -> iter(self)) died with
        // 'NoneType' object is not callable. iter() itself routes through
        // iterable_of, which has its own arms; this serves the METHOD
        // surface with the same engine.
        (v, "__iter__") => {
            let it = match crate::interp::iterable_of_public(v) {
                Ok(it) => it,
                Err(f) => return Some(Err(f)),
            };
            let obj = ap_obj::PyObject::new(ap_obj::ObjKind::Iterator, "iterator");
            if let Some(interp) = crate::builtins_modules::current_interp() {
                let id = interp
                    .next_iter_id
                    .fetch_add(2, std::sync::atomic::Ordering::Relaxed);
                *obj.gen_id.lock().unwrap_or_else(|p| p.into_inner()) = Some(id);
                let mut its = interp.iterators.lock().unwrap_or_else(|p| p.into_inner());
                it.table_id.set(Some(id));
                its.insert(id, it);
            }
            Some(Ok(Value::Obj(obj)))
        }
        (Value::Tuple(t), "__len__") => {
            Some(Ok(Value::Int(ap_obj::Int::from_i64(t.0.len() as i64))))
        }
        (Value::Str(s), "__len__") => Some(Ok(Value::Int(ap_obj::Int::from_i64(
            // D9 (memperf audit 2026-11-06): cached code-point count (was:
            // full chars().count() walk per call).
            s.len() as i64,
        )))),
        (Value::Set(s), "__len__") | (Value::Frozen(s), "__len__") => {
            Some(Ok(Value::Int(ap_obj::Int::from_i64(s.len() as i64))))
        }
        _ => None,
    };
    r
}

/// fp-ascii-fast (issue #136): `str.upper`/`str.lower` with a pure-ASCII
/// guard. An all-ASCII payload (cheap `is_ascii` byte scan) maps byte-wise
/// with no `Vec<u32>` code-point materialization — CPython's ASCII case
/// maps are exactly `to_ascii_{upper,lower}` (ASCII has no special-case
/// expansions). Every non-ASCII input (latin-1 accents, astral pairs, lone
/// surrogates) keeps the B2/F1 surrogate-exact code-point walk unchanged,
/// because only that walk can represent U+D800..U+DFFF in a Rust `char`.
fn str_case_fast(s: &Gc<PyString>, upper: bool) -> Gc<PyString> {
    if s.is_ascii() {
        // O(1) repr check — an Ascii payload is pure ASCII (all bytes
        // < 0x80) by construction, and its code points are its bytes.
        let text = s.as_str(); // Ascii repr: a `str` by construction
        let mapped: String = if upper {
            text.to_ascii_uppercase()
        } else {
            text.to_ascii_lowercase()
        };
        return PyString::new(mapped);
    }
    PyString::from_code_points(s.code_points().into_iter().flat_map(|cp| {
        match char::from_u32(cp) {
            Some(c) if upper => c.to_uppercase().map(|c| c as u32).collect::<Vec<u32>>(),
            Some(c) => c.to_lowercase().map(|c| c as u32).collect::<Vec<u32>>(),
            None => vec![cp],
        }
    }))
}

/// gh #186: the PYTHON type name of a value for argument-clinic error text
/// (`type(v).__name__`). Static values use the fast path; Obj values report
/// through PyObject::type_name (user classes named, probed CPython text
/// "must be str, not Weird").
pub fn value_py_type_name(v: &Value) -> String {
    match v {
        // gh #186 probe: the arg-clinic text prints None as "None", not the
        // type name "NoneType".
        Value::None => "None".to_string(),
        Value::Obj(o) => o.type_name(),
        other => other.type_name().to_string(),
    }
}

/// fp-join-fast (perf-p06): the LIST-path writer. Takes the item slice
/// behind the ItemsRef guard directly plus the caller-computed total byte
/// length and all-ASCII verdict (one pass computed both), so the join pays
/// no Vec<&Value> mirror alloc and no second ASCII scan. Byte output is
/// identical to `str_join_writer`'s lanes: the ASCII lane writes the same
/// pre-sized String, the general lane the same WTF-8 buffer.
fn str_join_writer_items(
    sep: &Gc<PyString>,
    items: &[Value],
    total: usize,
    all_ascii: bool,
) -> Value {
    if all_ascii {
        // issue #98 lane: every piece + sep proven ASCII — no surrogate is
        // constructible, so skip the from_wtf8 UTF-8 validation. new_ascii
        // pins the already-established fact (skips `new`'s full-buffer
        // is_ascii rescan — a third pass over a 1MiB join).
        let sep_s = sep.as_str();
        let mut out = String::with_capacity(total + sep_s.len() * items.len().saturating_sub(1));
        for (n, piece) in items.iter().enumerate() {
            if n > 0 {
                out.push_str(sep_s);
            }
            if let Value::Str(x) = piece {
                out.push_str(x.as_str());
            }
        }
        return Value::Str(PyString::new_ascii(out));
    }
    // B2/F1 step 11: pieces are WTF-8 BYTES (a piece may carry a lone
    // surrogate; a `str` cannot). Every non-surrogate piece lands
    // byte-identical to the old writer.
    let sep_b = sep.as_bytes();
    let mut out = Vec::with_capacity(total + sep_b.len() * items.len().saturating_sub(1));
    for (n, piece) in items.iter().enumerate() {
        if n > 0 {
            out.extend_from_slice(sep_b);
        }
        if let Value::Str(x) = piece {
            out.extend_from_slice(x.as_bytes());
        }
    }
    Value::Str(PyString::from_wtf8(out))
}

/// fp-join-fast: the shared pre-sized writer for `str.join` (GENERIC
/// iterable path: generators/tuples/dicts/user iterables via collect).
/// The homogeneous-list path uses `str_join_writer_items` (no mirror Vec).
/// Byte output of the two writers is identical for identical pieces.
fn str_join_writer(sep: &Gc<PyString>, parts: &[&Value], total: usize) -> Value {
    let sep_s = sep.as_str();
    let ascii = sep.is_ascii()
        && parts
            .iter()
            .all(|p| matches!(p, Value::Str(x) if x.is_ascii()));
    if ascii {
        let mut out = String::with_capacity(total + sep_s.len() * parts.len().saturating_sub(1));
        for (n, piece) in parts.iter().enumerate() {
            if n > 0 {
                out.push_str(sep_s);
            }
            if let Value::Str(x) = piece {
                out.push_str(x.as_str());
            }
        }
        // perf-p06: the lane PROVED sep + every piece ASCII; new_ascii
        // skips `new`'s redundant full-buffer is_ascii rescan.
        return Value::Str(PyString::new_ascii(out));
    }
    let sep = sep.as_bytes();
    let mut out = Vec::with_capacity(total + sep.len() * parts.len().saturating_sub(1));
    for (n, piece) in parts.iter().enumerate() {
        if n > 0 {
            out.extend_from_slice(sep);
        }
        if let Value::Str(x) = piece {
            out.extend_from_slice(x.as_bytes());
        }
    }
    Value::Str(PyString::from_wtf8(out))
}

/// B2/F1 step 11: first byte offset of `needle` in `hay` (WTF-8 safe — the
/// needle is a valid sequence, so a match never starts mid-code-point).
/// fp-ascii-fast (issue #136): memchr's SIMD finders answer the same
/// offsets as the old byte-at-a-time window scan.
fn find_first_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > hay.len() {
        return None;
    }
    if needle.len() == 1 {
        return memchr::memchr(needle[0], hay);
    }
    memchr::memmem::find(hay, needle)
}

fn one_arg(args: &[Value]) -> Option<&Value> {
    args.first()
}

/// __len__/__bool__/__str__/__repr__ dispatch on user instances (the v0
/// dunder protocol; full class dispatch is 02.03).
fn super_user_method(
    interp: &Interpreter,
    o: &Gc<ap_obj::PyObject>,
    name: &str,
    args: &[Value],
) -> MResult {
    // Arbitrary method read on an instance: look up __dict__ first.
    if let Some(v) = o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&Value::Str(PyString::new(name)))
    {
        // Bound method call: self is implicit.
        let mut call_args: Vec<Value> = vec![Value::Obj(o.clone())];
        call_args.extend_from_slice(args);
        return crate::interp::call_value_pub(&interp.rc(), &v, &call_args, &[]);
    }
    // 02.08 gap (s029): instance __dict__ miss — consult the CLASS MRO
    // (methodcaller("shout", 3)(thing) dispatches a user method that
    // lives on the class, not the instance dict). Bind over the
    // receiver and forward the parked args.
    let recv = Value::Obj(o.clone());
    if let Some((f, _owner)) = crate::classes::special_lookup(&interp.rc(), &recv, name) {
        let mut call_args: Vec<Value> = vec![recv.clone()];
        call_args.extend_from_slice(args);
        return crate::interp::call_value_pub(&interp.rc(), &f, &call_args, &[]);
    }
    Err(raise(
        "AttributeError",
        format!("'{}' object has no attribute '{}'", o.name, name),
    ))
}

/// bytes.decode(codec).
#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn decode_bytes(b: &[u8], codec: &str) -> MResult {
    decode_bytes_err(b, codec, "strict")
}

/// bytes.decode(codec, errors). W113: the native arms below are strict-only
/// (the runtime ignores `errors`); non-strict modes route through the
/// codec registry so w3lib's errors="replace" decodes like CPython.
pub fn decode_bytes_err(b: &[u8], codec: &str, errors: &str) -> MResult {
    let codec_l = codec.to_ascii_lowercase();
    // Issue #13: utf_7 decode rides the mbc_utf7 engine (the native
    // _codecs.utf_7_decode primitives; CPython bytes.decode('utf_7')).
    if matches!(codec_l.as_str(), "utf-7" | "utf_7" | "utf7" | "u7") {
        return match crate::mbc::mbc_utf7::utf_7_decode(b, errors) {
            Ok(txt) => Ok(Value::Str(PyString::from_wtf8(txt))),
            Err(f) => Err(f),
        };
    }
    // V016: utf-8 decode (ALL error modes) rides the surrogate-aware
    // engine — strict rejects surrogate sequences, surrogatepass keeps
    // them, surrogateescape maps bad bytes to U+DCnn, exact CPython texts.
    if matches!(codec_l.as_str(), "utf-8" | "utf8" | "utf_8") {
        return crate::surr_codec::decode_utf8(b, errors)
            .map(|t| Value::Str(PyString::from_wtf8(t)));
    }
    // V016: utf-16/32 (+le/be) decode with surrogate handling.
    match codec_l.as_str() {
        "utf-16" | "utf16" | "utf_16" => {
            // V016 probed: the BOM selects the endianness AND the error
            // message names the SELECTED codec ('utf-16-le' after an FF FE
            // BOM); positions are ABSOLUTE (BOM bytes count — probed FF FE
            // + truncated surrogate errors at 2-3).
            // #130 (STDLIB-8): the decoder now scans the BOM-stripped
            // body but reports .object as the FULL original bytes with
            // the absolute span (probed 2026-12-01: CPython carries
            // obj=b'\xff\xfe\x00\xd8' start=2 end=4, so e.object[
            // e.start:e.end] is recoverable).
            let (base, le, sel) = if b.starts_with(&[0xFF, 0xFE]) {
                (2usize, true, "utf-16-le")
            } else if b.starts_with(&[0xFE, 0xFF]) {
                (2, false, "utf-16-be")
            } else {
                (0, true, "utf-16-le")
            };
            return crate::surr_codec::decode_utf16_full(&b[base..], b, sel, errors, le, base)
                .map(|t| Value::Str(PyString::from_wtf8(t)));
        }
        "utf-16-le" | "utf16-le" | "utf_16_le" => {
            return crate::surr_codec::decode_utf16(b, "utf-16-le", errors, true)
                .map(|t| Value::Str(PyString::from_wtf8(t)));
        }
        "utf-16-be" | "utf16-be" | "utf_16_be" => {
            return crate::surr_codec::decode_utf16(b, "utf-16-be", errors, false)
                .map(|t| Value::Str(PyString::from_wtf8(t)));
        }
        "utf-32" | "utf32" | "utf_32" => {
            // CPython names the SELECTED endianness in utf-32 errors
            // (probed: no BOM -> 'utf-32-le'; FF FE 00 00 -> 'utf-32-le';
            // 00 00 FE FF -> 'utf-32-be'); #130: .object = full original.
            let (base, le, sel) = if b.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
                (4usize, true, "utf-32-le")
            } else if b.starts_with(&[0x00, 0x00, 0xFE, 0xFF]) {
                (4, false, "utf-32-be")
            } else {
                (0, true, "utf-32-le")
            };
            return crate::surr_codec::decode_utf32_full(&b[base..], b, sel, errors, le, base)
                .map(|t| Value::Str(PyString::from_wtf8(t)));
        }
        "utf-32-le" | "utf32-le" | "utf_32_le" => {
            return crate::surr_codec::decode_utf32(b, "utf-32-le", errors, true)
                .map(|t| Value::Str(PyString::from_wtf8(t)));
        }
        "utf-32-be" | "utf32-be" | "utf_32_be" => {
            return crate::surr_codec::decode_utf32(b, "utf-32-be", errors, false)
                .map(|t| Value::Str(PyString::from_wtf8(t)));
        }
        _ => {}
    }
    // W113: the native arms below are strict-only. utf-8/ascii non-strict
    // modes are implemented here directly (CPython semantics) — the codec
    // registry route would recurse, since the Python utf_8 codec itself
    // calls bytes.decode.
    if errors != "strict" && matches!(codec_l.as_str(), "utf-8" | "utf8") {
        let mut out = String::new();
        let mut rest: &[u8] = b;
        while !rest.is_empty() {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    out.push_str(s);
                    break;
                }
                Err(e) => {
                    let err = e;
                    let valid = err.valid_up_to();
                    let bad = err
                        .error_len()
                        .unwrap_or_else(|| rest.len().saturating_sub(valid).max(1));
                    out.push_str(std::str::from_utf8(&rest[..valid]).unwrap_or(""));
                    match errors {
                        "replace" => out.push('\u{fffd}'),
                        "ignore" | "backslashreplace" => {}
                        _ => {
                            return Err(raise(
                                "UnicodeDecodeError",
                                "'utf-8' codec can't decode bytes: invalid continuation byte"
                                    .to_string(),
                            ));
                        }
                    }
                    rest = &rest[(valid + bad).min(rest.len())..];
                }
            }
        }
        return Ok(Value::Str(PyString::new(out)));
    }
    if errors != "strict" && matches!(codec_l.as_str(), "ascii" | "us_ascii" | "us-ascii") {
        let mut out = String::new();
        for &x in b {
            if x < 0x80 {
                out.push(x as char);
            } else if errors == "replace" {
                out.push('\u{fffd}');
            } else if errors == "backslashreplace" {
                // gh #186: decode backslashreplace emits \xNN PER BYTE.
                out.push_str(&format!("\\x{:02x}", x));
            } else if errors != "ignore" {
                // gh #186 probe: an unknown handler name raises LookupError
                // at the first error (CPython:
                // "unknown error handler name '<name>'").
                if !matches!(
                    errors,
                    "replace" | "backslashreplace" | "ignore" | "surrogateescape" | "surrogatepass"
                ) {
                    return Err(raise(
                        "LookupError",
                        format!("unknown error handler name '{errors}'"),
                    ));
                }
                return Err(raise(
                    "UnicodeDecodeError",
                    format!("'ascii' codec can't decode byte 0x{:02x}", x),
                ));
            }
        }
        return Ok(Value::Str(PyString::new(out)));
    }
    if errors != "strict" {
        // Issue #13: the native mbc engine handles the builtin decode error
        // handlers (replace/ignore) for the CJK codecs; route there first.
        let name = codec.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        if crate::mbc::tables_for_pub(&name).is_some() {
            return match crate::mbc::decode(&name, b, errors) {
                Ok(txt) => Ok(Value::Str(PyString::from_wtf8(txt))),
                Err(f) => Err(f),
            };
        }
        return match fallback_decode(b, codec, errors) {
            Ok(v) => Ok(v),
            Err(e) => Err(Flow::Raise(e)),
        };
    }
    // Issue #13: strict decode of a multibyte CJK codec goes through the
    // native engine (byte-exact errors), falling back to the registry.
    {
        let name = codec.trim().to_ascii_lowercase().replace([' ', '-'], "_");
        if crate::mbc::tables_for_pub(&name).is_some() {
            return match crate::mbc::decode(&name, b, "strict") {
                Ok(txt) => Ok(Value::Str(PyString::from_wtf8(txt))),
                Err(f) => Err(f),
            };
        }
    }
    match codec_l.as_str() {
        "utf-8" | "utf8" => match std::str::from_utf8(b) {
            Ok(s) => Ok(Value::Str(PyString::new(s))),
            Err(_) => Err(raise(
                "UnicodeDecodeError",
                "'utf-8' codec can't decode bytes: invalid continuation byte".to_string(),
            )),
        },
        "ascii" => {
            if b.iter().all(|&x| x < 0x80) {
                Ok(Value::Str(PyString::new(
                    String::from_utf8_lossy(b).as_ref(),
                )))
            } else {
                let bad = b.iter().position(|&x| x >= 0x80).unwrap_or(0);
                Err(crate::exc_hier::unicode_error_flow(
                    "UnicodeDecodeError",
                    format!(
                        "'ascii' codec can't decode byte 0x{:02x} in position {bad}: ordinal not in range(128)",
                        b[bad]
                    ),
                    "ascii",
                    Value::Bytes(Gc::new(b.to_vec())),
                    bad as i64,
                    bad as i64 + 1,
                    "ordinal not in range(128)",
                ))
            }
        }
        "latin-1" | "latin1" | "iso-8859-1" | "iso8859-1" => {
            // 04.01: latin-1 maps every byte to the identical code point.
            let s: String = b.iter().map(|&x| x as char).collect();
            Ok(Value::Str(PyString::new(s)))
        }
        _other => match fallback_decode(b, codec, errors) {
            Ok(v) => Ok(v),
            Err(e) => Err(Flow::Raise(e)),
        },
    }
}

/// W113: bytes.decode of a codec the native arms don't know (cp1252,
/// utf-16, mac_roman, ...). CPython consults the codec registry; route
/// through the vendored `codecs` module's lookup(). Returns the decoded
/// str, or the LookupError CPython would raise for an unknown codec.
fn fallback_decode(b: &[u8], codec: &str, errors: &str) -> Result<Value, ExceptionValue> {
    let unknown = || ExceptionValue::msg("LookupError", format!("unknown encoding: {}", codec));
    let interp = crate::interp::current_interp_handle();
    let codecs_v = match crate::importer::import_module(&interp, "codecs") {
        Ok(v) => v,
        Err(Flow::Raise(e)) => return Err(e),
        Err(_) => return Err(unknown()),
    };
    let lookup = crate::interp::attr_get_public(&interp, &codecs_v, "lookup")
        .ok()
        .flatten()
        .ok_or_else(unknown)?;
    let info = match crate::interp::call_value_pub(
        &interp,
        &lookup,
        &[Value::Str(PyString::new(codec))],
        &[],
    ) {
        Ok(v) => v,
        Err(Flow::Raise(e)) => return Err(e),
        Err(_) => return Err(unknown()),
    };
    let dec = crate::interp::attr_get_public(&interp, &info, "decode")
        .ok()
        .flatten()
        .ok_or_else(unknown)?;
    let data = Value::Bytes(Gc::new(b.to_vec()));
    match crate::interp::call_value_pub(
        &interp,
        &dec,
        &[data, Value::Str(PyString::new(errors))],
        &[],
    ) {
        Ok(r) => {
            // CodecInfo.decode returns (str, consumed).
            match &r {
                Value::Tuple(t) if t.0.len() == 2 => Ok(t.0[0].clone()),
                other => Ok(other.clone()),
            }
        }
        Err(Flow::Raise(e)) => Err(e),
        Err(_) => Err(unknown()),
    }
}
/// gh #427 follow-up: str.encode of a codec the native arms don't know
/// (punycode — encodings/idna.py's ToASCII calls label.encode("punycode")).
/// Mirror of fallback_decode: consult the codec registry (the vendored
/// encodings/punycode.py face) and call its CodecInfo.encode.
fn fallback_encode(text: &[u8], codec: &str, errors: &str) -> Result<Value, ExceptionValue> {
    let unknown = || ExceptionValue::msg("LookupError", format!("unknown encoding: {}", codec));
    let interp = crate::interp::current_interp_handle();
    let codecs_v = match crate::importer::import_module(&interp, "codecs") {
        Ok(v) => v,
        Err(Flow::Raise(e)) => return Err(e),
        Err(_) => return Err(unknown()),
    };
    let lookup = crate::interp::attr_get_public(&interp, &codecs_v, "lookup")
        .ok()
        .flatten()
        .ok_or_else(unknown)?;
    let info = match crate::interp::call_value_pub(
        &interp,
        &lookup,
        &[Value::Str(PyString::new(codec))],
        &[],
    ) {
        Ok(v) => v,
        Err(Flow::Raise(e)) => return Err(e),
        Err(_) => return Err(unknown()),
    };
    let enc = crate::interp::attr_get_public(&interp, &info, "encode")
        .ok()
        .flatten()
        .ok_or_else(unknown)?;
    match crate::interp::call_value_pub(
        &interp,
        &enc,
        &[
            Value::Str(PyString::from_wtf8(text.to_vec())),
            Value::Str(PyString::new(errors)),
        ],
        &[],
    ) {
        Ok(r) => {
            // CodecInfo.encode returns (bytes, consumed).
            match &r {
                Value::Tuple(t) if t.0.len() == 2 => Ok(t.0[0].clone()),
                other => Ok(other.clone()),
            }
        }
        Err(Flow::Raise(e)) => Err(e),
        Err(_) => Err(unknown()),
    }
}

/// str.encode(codec) — lives here (method surface) not in builtins.
///
/// B2/F1 step 11: `s` is WTF-8 BYTES (a lone surrogate is one code point),
/// and every arm is CPython-exact on it.
pub fn encode_str(s: &[u8], codec: &str) -> MResult {
    let codec_l = codec.to_ascii_lowercase();
    match codec_l.as_str() {
        // V016: registered codecs route through the surrogate-aware engine
        // (strict + exact CPython texts). B2/F1: the code-POINT engine, so a
        // lone surrogate raises instead of leaking WTF-8 bytes out.
        "utf-8" | "utf8" => {
            return crate::surr_codec::encode_bytes(s, "utf-8", "strict")
                .map(|bs| Value::Bytes(Gc::new(bs)));
        }
        "ascii" => {
            return crate::surr_codec::encode_bytes(s, "ascii", "strict")
                .map(|bs| Value::Bytes(Gc::new(bs)));
        }
        "unicode_escape" | "raw_unicode_escape" => {
            let cps = ap_obj::wtf8::code_points(s);
            let mut out = String::with_capacity(s.len());
            for cp in cps {
                match cp {
                    0x0a => out.push_str("\\n"),
                    0x09 => out.push_str("\\t"),
                    0x0d => out.push_str("\\r"),
                    0x5c => out.push_str("\\\\"),
                    c if c < 0x80 => out.push(c as u8 as char),
                    c if c <= 0xFF => {
                        out.push_str(&format!("\\x{:02x}", c));
                    }
                    c if c <= 0xFFFF => {
                        out.push_str(&format!("\\u{:04x}", c));
                    }
                    c => {
                        out.push_str(&format!("\\U{:08x}", c));
                    }
                }
            }
            Ok(Value::Bytes(Gc::new(out.into_bytes())))
        }
        "latin-1" | "latin1" | "iso-8859-1" | "iso8859-1" => {
            // 04.01 (six.b: s.encode("latin-1")): latin-1 maps U+0000..U+00FF
            // to the identical byte values. B2/F1: code points, so a lone
            // surrogate reports CPython's ordinal-not-in-range(256) error.
            let cps = ap_obj::wtf8::code_points(s);
            let mut out = Vec::with_capacity(s.len());
            let mut bad: Option<(usize, u32)> = None;
            for (i, cp) in cps.iter().copied().enumerate() {
                if cp > 0xFF {
                    bad = Some((i, cp));
                    break;
                }
                out.push(cp as u8);
            }
            if let Some((pos, cp)) = bad {
                return Err(crate::exc_hier::unicode_error_flow(
                    "UnicodeEncodeError",
                    format!(
                        "'latin-1' codec can't encode character '\\u{:04x}' in position {pos}: ordinal not in range(256)",
                        cp
                    ),
                    "latin-1",
                    Value::Str(PyString::from_wtf8(s.to_vec())),
                    pos as i64,
                    pos as i64 + 1,
                    "ordinal not in range(256)",
                ));
            }
            Ok(Value::Bytes(Gc::new(out)))
        }
        // Issue #13: multibyte CJK codecs route through the native mbc
        // engine (strict + builtin error handlers; exact Unicode{En,De}code
        // Error texts). Codec names normalized like CPython (dashes/spaces).
        other => {
            let name = other.trim().to_ascii_lowercase().replace([' ', '-'], "_");
            if name == "utf_7" {
                // Issue #13: utf_7 rides the mbc_utf7 engine (the native
                // _codecs.utf_7_encode primitives).
                return match crate::mbc::mbc_utf7::utf_7_encode(s, "strict") {
                    Ok(bs) => Ok(Value::Bytes(Gc::new(bs))),
                    Err(f) => Err(f),
                };
            }
            if crate::mbc::tables_for_pub(&name).is_some() {
                return match crate::mbc::encode(&name, s, "strict") {
                    Ok(bs) => Ok(Value::Bytes(Gc::new(bs))),
                    Err(f) => Err(f),
                };
            }
            let _ = other;
            // gh #427 follow-up: unknown-to-native codecs fall back to the
            // codec registry (vendored encodings/ faces) like bytes.decode's
            // W113 fallback — punycode must resolve, not LookupError.
            match fallback_encode(s, other, "strict") {
                Ok(v) => Ok(v),
                Err(e) => Err(Flow::Raise(e)),
            }
        }
    }
}
/// The type name of the first unhashable element reachable in a tuple/list
/// (CPython's dict-key error scans members; V043 pins tuple-with-list).
pub fn first_unhashable_type(key: &Value) -> Option<String> {
    match key {
        Value::Tuple(t) => {
            for e in &t.0 {
                if ap_obj::ops::hash(e).is_err() {
                    return Some(match e {
                        Value::Obj(o) => o.type_name(),
                        other => other.type_name().to_string(),
                    });
                }
                if let Some(inner) = first_unhashable_type(e) {
                    return Some(inner);
                }
            }
            None
        }
        Value::List(l) => {
            for e in l.items().iter() {
                if ap_obj::ops::hash(e).is_err() {
                    return Some(e.type_name().to_string());
                }
            }
            None
        }
        _ => None,
    }
}

/// gh #266: the SHARED terminal for every `d.get(key[, default])` dispatch
/// route (tree fused issue-#39 arm, bytecode LoadAttrCall fast arm, tier-1
/// jit_hook seam, and the composed call_method pydict-get arm). CPython's
/// `dict.get` hashes the key via PyObject_Hash and RAISES on unhashable
/// keys with the dict-key phrasing (same surface as `k in d` — V043's
/// outer/inner split: outer = the key's own type, inner = the first
/// unhashable member for tuples/lists). The old routes called
/// `PyDict::get` raw, whose `hash_of` Err -> None contract silently
/// answered the DEFAULT for an unhashable key. Hashable keys are
/// bit-identical to `d.get(&k).unwrap_or(dv)` (same probe, same answer);
/// the raise is the only behavioral change. ap_obj::PyException::unhashable_dict_key
/// formats the exact CPython text.
pub fn dict_get_terminal(
    d: &ap_obj::dict::PyDict,
    key: &Value,
    default: &Value,
) -> Result<Value, Flow> {
    // TIER-ROUTE R1 VERDICT (gh #358/#359): the (Dict, Str) arm was built
    // and measured here; both candidate terminals regressed the lane
    // (0.89-0.90x, see subscript_get's verdict note). KEPT TREE — removed,
    // no dead knob. The generic walk below is the str route.
    // gh #358 dict-floor B1: the i64-band Int fast arm — the p09 dict.get
    // shape's Big-key route. The generic walk below pays `ops::hash`
    // (full Value dispatch) + `get_hashed`'s Smi-band miss (Big keys are
    // outside `smi_hash_is`) + `read_with_replay`'s clone-per-candidate
    // probe. `get_i64_raw_arm` answers with pure payload arithmetic
    // (same terminal the JIT .get seam rides). Tri-state replay
    // contract: hit = value verbatim; DEFINITIVE miss = the default
    // (exactly the generic `get_hashed -> None -> default` answer);
    // ABSTAIN (undecidable entry class per #172/#175, kill-switch off,
    // contended try_lock) = fall through to the generic walk verbatim.
    // An Int key is always hashable, so the Err(TypeError) unhashable
    // path below is untouched by this arm. Kill-switch: rides
    // APX_DICT_BC_I64 (the bytecode i64-arm knob — same A/B surface,
    // same default ON; the dict.rs terminals keep their own switches).
    if crate::bytecode_interp::bc_i64_arm_enabled() {
        if let Value::Int(i) = key {
            if let Some(raw) = i.to_i64() {
                if raw < ap_obj::int::SMI_MIN || raw > ap_obj::int::SMI_MAX {
                    let h = ap_obj::hash::hash_i64(raw) as u64;
                    match d.get_i64_raw_arm(raw, h) {
                        Ok(Some(v)) => return Ok(v),
                        Ok(None) => return Ok(default.clone()),
                        Err(()) => {}
                    }
                }
            }
        }
    }

    // gh #569 family 7: a USER-INSTANCE key hashes through the product
    // __hash__ consult FIRST (py_hash's identity fallback never errs for
    // a UserInstance, so the Err arm below only ever sees native
    // unhashables).
    if matches!(key, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance) {
        if let Some(iv) = crate::builtins_modules::current_interp() {
            match crate::interp::user_hash_pub(&iv, key) {
                Some(Ok(h)) => match d.get_hashed_checked(key, h as u64) {
                    Ok(v) => return Ok(v.unwrap_or_else(|| default.clone())),
                    // gh #638: a user-__eq__ raise aborts the read.
                    Err(e) => {
                        let mut ev = ExceptionValue::new(&e.class, Vec::new());
                        if !e.message.is_empty() {
                            ev.args =
                                vec![ap_obj::Value::Str(ap_obj::PyString::new(e.message.clone()))];
                        }
                        return Err(Flow::Raise(ev));
                    }
                },
                Some(Err(Flow::Raise(e2))) => return Err(Flow::Raise(e2)),
                Some(Err(other)) => return Err(other),
                None => {}
            }
        }
    }
    match ap_obj::ops::hash(key) {
        Ok(h) => match d.get_hashed_checked(key, h as u64) {
            Ok(v) => Ok(v.unwrap_or_else(|| default.clone())),
            // gh #638: a user-__eq__ raise aborts the read.
            Err(e) => {
                let mut ev = ExceptionValue::new(&e.class, Vec::new());
                if !e.message.is_empty() {
                    ev.args = vec![ap_obj::Value::Str(ap_obj::PyString::new(e.message.clone()))];
                }
                Err(Flow::Raise(ev))
            }
        },
        Err(e) if e.class == "TypeError" => {
            // gh #569 family 7: user-instance keys consult the product
            // __hash__ face before the V043 wording (py_hash's identity
            // fallback never errs for a UserInstance, so this arm only
            // fires for native unhashables — the consult below covers the
            // None-slot / __eq__-without-__hash__ instances).
            if let Some(iv) = crate::builtins_modules::current_interp() {
                match crate::interp::user_hash_pub(&iv, key) {
                    Some(Ok(h)) => {
                        return Ok(d
                            .get_hashed(key, h as u64)
                            .unwrap_or_else(|| default.clone()));
                    }
                    Some(Err(Flow::Raise(e2))) => return Err(Flow::Raise(e2)),
                    Some(Err(other)) => return Err(other),
                    None => {}
                }
            }
            let inner = first_unhashable_type(key).unwrap_or_else(|| key_type_name(key));
            Err(raise(
                "TypeError",
                format!(
                    "cannot use '{}' as a dict key (unhashable type: '{}')",
                    key_type_name(key),
                    inner
                ),
            ))
        }
        Err(e) => Err(Flow::from_py(e)),
    }
}
