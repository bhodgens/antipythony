//! Class machinery (leaf 02.03): class statements, instantiation, the
//! attribute protocol (S-03-09..14), descriptors (S-03-20/21), super()
//! (S-03-17..19), isinstance/issubclass (S-03-31), and special-method
//! dispatch helpers used by interp.rs (S-03-22..26).
//!
//! Layout: a user class is `Value::Obj(PyObject{kind: UserClass})` whose
//! `class_ref` holds the strong `Arc<classes::TypeObject>` payload (name,
//! bases, C3 MRO, class dict, flags). Instances are `UserInstance` values
//! with a `Weak` `type_ref` back-pointer plus per-instance attributes in
//! `attrs` (the compact dict; absent when `__slots__` withholds `__dict__`).
//!
//! Exceptions: builtin exception CLASSES are UserClass values (flagged
//! `is_exception`), created at interpreter entry into `interp.exc_classes`.
//! `raise`/`except` keep the legacy `ExceptionValue` (class NAME + args)
//! plumbing and translate through `exc_class`/`class_name_of`.

use std::sync::Arc;

pub use ap_obj::classes::TypeRef;
use ap_obj::classes::{DescrKind, TypeFlags, TypeObject};
use ap_obj::dict::{PyDict, PySet};
use ap_obj::int::Gc;
use ap_obj::value::{PyList, PyString, Tuple, Value};

use crate::exc_hier::ExceptionValue;
use crate::frame::{Frame, Interpreter};
use crate::interp::{call_value, eval_expr, exec_block, store_name, FnRegistry};
use crate::{builtins, Flow};

type EResult = Result<Value, Flow>;

/// 02.03b: dynamic class creation — the 3-arg `type(name, bases, dict, **kwds)`
/// call (enum._simple_enum drives it). Mirrors exec_class_def's creation tail:
/// metaclass resolution from the bases, a user metaclass __new__ (with the
/// kwargs), set_name hooks, and module-marker registration.
/// T1 (scrapy fix pass): build a REAL traceback chain from interp.tb_frames —
/// vendored traceback.print_exception walks tb.tb_frame.f_code
/// (co_filename/co_name), f_lineno, f_globals and follows tb_next; the old
/// single stub frame had no f_code and no chain. Shared by both exception
/// attr paths (classes.rs class-instance arm + interp.rs Exception arm).
pub fn traceback_value(interp: &crate::frame::Interpreter) -> Value {
    let entries = interp
        .tb_frames
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let script = interp.script_path.clone();
    let mut next: Value = Value::None;
    for (qualname, line, file) in entries.iter().rev() {
        // T2 gate finding 2: per-frame file (empty = script fallback).
        let file = if file.is_empty() { &script } else { file };
        next = tb_node(interp, file, qualname, *line, next);
    }
    if matches!(next, Value::None) {
        next = tb_node(interp, &script, "<module>", 1, Value::None);
    }
    next
}

fn tb_node(
    interp: &crate::frame::Interpreter,
    script: &str,
    qualname: &str,
    line: usize,
    next: Value,
) -> Value {
    let frame = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "<frame>");
    let code = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "<code>");
    {
        let cattrs = code.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = cattrs.set(
            Value::Str(PyString::new("co_filename")),
            Value::Str(PyString::new(script.to_string())),
        );
        let _ = cattrs.set(
            Value::Str(PyString::new("co_name")),
            Value::Str(PyString::new(qualname.to_string())),
        );
        let _ = cattrs.set(
            Value::Str(PyString::new("co_qualname")),
            Value::Str(PyString::new(qualname.to_string())),
        );
        let _ = cattrs.set(
            Value::Str(PyString::new("co_firstlineno")),
            Value::Int(ap_obj::Int::from_i64(line.max(1) as i64)),
        );
        // co_positions(): a BuiltinFn marker call_builtin answers (see the
        // "<code>.co_positions" arm in builtins::call_builtin).
        let _ = cattrs.set(
            Value::Str(PyString::new("co_positions")),
            Value::Obj(ap_obj::PyObject::new(
                ap_obj::ObjKind::BuiltinFn,
                "<code>.co_positions",
            )),
        );
    }
    {
        let attrs = frame.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(Value::Str(PyString::new("f_code")), Value::Obj(code));
        let _ = attrs.set(
            Value::Str(PyString::new("f_lineno")),
            Value::Int(ap_obj::Int::from_i64(line.max(1) as i64)),
        );
        let _ = attrs.set(
            Value::Str(PyString::new("f_globals")),
            Value::Dict(interp.globals.clone()),
        );
        let _ = attrs.set(
            Value::Str(PyString::new("f_locals")),
            Value::Dict(PyDict::new()),
        );
        let _ = attrs.set(Value::Str(PyString::new("f_back")), Value::None);
    }
    let tb = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "<traceback>");
    {
        let attrs = tb.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(Value::Str(PyString::new("tb_frame")), Value::Obj(frame));
        let _ = attrs.set(Value::Str(PyString::new("tb_next")), next);
        let _ = attrs.set(
            Value::Str(PyString::new("tb_lineno")),
            Value::Int(ap_obj::Int::from_i64(line.max(1) as i64)),
        );
        let _ = attrs.set(
            Value::Str(PyString::new("tb_lasti")),
            Value::Int(ap_obj::Int::from_i64(0)),
        );
    }
    Value::Obj(tb)
}

pub fn dynamic_type(
    interp: &Arc<Interpreter>,
    name: &str,
    bases_v: &[Value],
    ns: Gc<PyDict>,
    kwargs: &[(String, Value)],
) -> EResult {
    let mut base_types: Vec<Arc<TypeRef>> = Vec::new();
    for b in bases_v {
        match base_type_ref(interp, b)? {
            Some(t) => base_types.push(t),
            None => {
                return Err(raise(
                    "TypeError",
                    format!("bases must be types, not '{}'", b.type_name()),
                ));
            }
        }
    }
    // Metaclass resolution: most derived among the bases' metaclasses.
    let mut best: Option<Arc<TypeRef>> = None;
    for b in &base_types {
        let bm = b
            .metaclass
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .or_else(|| Some(type_class(interp)));
        match (&best, bm) {
            (None, Some(m)) => best = Some(m),
            (Some(cur), Some(m)) => {
                if !Arc::ptr_eq(cur, &m) {
                    if m.is_subclass(cur) {
                        best = Some(m);
                    } else if !cur.is_subclass(&m) {
                        return Err(raise(
                            "TypeError",
                            "metaclass conflict: the metaclass of a derived class must be a (non-strict) subclass of the metaclasses of all its bases",
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    let resolved = best.unwrap_or_else(|| type_class(interp));
    // gh #501 remainder (new-class-kw row): CPython's type.__init_subclass__
    // rejects leftover class keywords — types.new_class("NC3", (), {"namespace":
    // {...}}) forwards **{'namespace': ...} to type(...) and plain type raises
    // TypeError "'NC3.__init_subclass__() takes no keyword arguments'". The
    // old path silently DROPPED the kwds (the class lost its namespace body).
    // Only the plain-type route raises: a USER metaclass __new__ takes the
    // forwarding path below (kwargs ride the call) and consumes them itself.
    if !kwargs.is_empty()
        && resolved.name == "type"
        && resolved
            .mro
            .lock()
            .unwrap()
            .iter()
            .all(|m| m.name != "ABCMeta" && m.name != "EnumType")
    {
        let has_user_hook = interp
            .globals
            .get(&Value::Str(PyString::new("__init_subclass__")))
            .is_some()
            || base_types.iter().any(|b| {
                b.lookup_with_owner("__init_subclass__")
                    .map(|(_, o)| o.name != "object")
                    .unwrap_or(false)
            });
        if !has_user_hook {
            return Err(raise(
                "TypeError",
                format!("{}.__init_subclass__() takes no keyword arguments", name),
            ));
        }
    }
    // gh #655 (R1): the FUNCTIONAL type() route must parse ns["__slots__"]
    // exactly like the class-statement route (classes.rs make_class step 5)
    // and CPython's type.__new__ — dataclasses._add_slots rebuilds through
    // 3-arg type() with cls_dict["__slots__"], and the hardcoded None minted
    // non-slots classes (c13/c14 RED). Same grammar: bare string = one slot;
    // dict iterates its keys.
    let slots: Option<Vec<String>> = match ns.get(&Value::Str(PyString::new("__slots__"))) {
        Some(v) => {
            let names: Vec<String> = match &v {
                Value::Str(s) => vec![s.as_str().to_string()],
                Value::List(l) => {
                    let mut out = Vec::new();
                    for it in l.items().iter() {
                        match it {
                            Value::Str(s) => out.push(s.as_str().to_string()),
                            other => {
                                return Err(raise(
                                    "TypeError",
                                    format!(
                                        "__slots__ items must be strings, not '{}'",
                                        other.type_name()
                                    ),
                                ));
                            }
                        }
                    }
                    out
                }
                Value::Tuple(t) => {
                    let mut out = Vec::new();
                    for it in &t.0 {
                        match it {
                            Value::Str(s) => out.push(s.as_str().to_string()),
                            other => {
                                return Err(raise(
                                    "TypeError",
                                    format!(
                                        "__slots__ items must be strings, not '{}'",
                                        other.type_name()
                                    ),
                                ));
                            }
                        }
                    }
                    out
                }
                Value::None => vec![],
                // gh #382 residual 4: CPython accepts ANY iterable — a dict
                // iterates its KEYS (statistics.py slot docstrings).
                Value::Dict(d) => {
                    let mut out = Vec::new();
                    for (k, _) in d.items() {
                        match k {
                            Value::Str(sk) => out.push(sk.as_str().to_string()),
                            other => {
                                return Err(raise(
                                    "TypeError",
                                    format!(
                                        "__slots__ items must be strings, not '{}'",
                                        other.type_name()
                                    ),
                                ));
                            }
                        }
                    }
                    out
                }
                other => {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "__slots__ must be a non-empty iterable, not '{}'",
                            other.type_name()
                        ),
                    ));
                }
            };
            Some(names)
        }
        None => None,
    };
    // gh #655 (R2): the class dict ALWAYS carries a __doc__ row (None when
    // the ns had no docstring) — make_dataclass's bare getattr(cls,
    // '__doc__') (vendored dataclasses.py:1242) AttributeErrors without it.
    if ns.get(&Value::Str(PyString::new("__doc__"))).is_none() {
        let _ = ns.set(Value::Str(PyString::new("__doc__")), Value::None);
    }
    let flags = TypeFlags {
        slots,
        is_exception: base_types.iter().any(|t| t.flags.is_exception),
        builtin_exc: false,
    };
    let meta_new_f = resolved
        .lookup_with_owner("__new__")
        .map(|(f, _)| f)
        .filter(is_user_function);
    let t = if let Some(f) = meta_new_f {
        // T1-d fix: the cached class VALUE (make_class_value OVERWRITES the
        // back-pointer, so every metaclass-__new__ creation broke the
        // `type(X) is M2` identity for the metaclass itself).
        let meta_v = class_value_for_public(&resolved);
        let start_owner = resolved.lookup_with_owner("__new__").map(|(_, o)| o);
        let bound = match start_owner.as_ref() {
            Some(ow) => bind_function_owned(&f, meta_v.clone(), Some(ow)),
            None => f.clone(),
        };
        let created = call_value(
            interp,
            &module_frame(interp),
            &bound,
            &[
                Value::Str(PyString::new(name)),
                Value::Tuple(Gc::new(Tuple(bases_v.to_vec()))),
                Value::Dict(ns.clone()),
            ],
            kwargs,
        )?;
        match created {
            Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .ok_or_else(|| raise("SystemError", "created class without payload"))?,
            other => {
                return Err(raise(
                    "TypeError",
                    format!(
                        "{}.__new__ should create an instance, not '{}'",
                        resolved.name,
                        other.type_name()
                    ),
                ));
            }
        }
    } else {
        let t = TypeObject::create(
            name.to_string(),
            name.to_string(),
            base_types.clone(),
            ns,
            flags,
            None,
        )
        .map_err(|e| {
            if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::MroDbg) {
                let bn: Vec<String> = bases_v
                    .iter()
                    .map(|b| match b {
                        Value::Obj(bo) => format!("{}({:?})", bo.name, bo.kind),
                        other => other.type_name().to_string(),
                    })
                    .collect();
                eprintln!("[MRODBG] class={} bases={:?}", name, bn);
            }
            raise("TypeError", ap_obj::classes::mro_error_message(&e))
        })?;
        // T1-d: builtin-base marker (3-arg type("X", (tuple,), body) and
        // class-stmt subclasses of tuple/list/set/str) — instantiate
        // constructs the backing builtin from ctor args.
        for (bv, bt) in bases_v.iter().zip(base_types.iter()) {
            let bname = match bv {
                Value::Obj(bo) if bo.kind == ap_obj::ObjKind::Type => Some(bo.name.clone()),
                _ => None,
            };
            let marker = bname.or_else(|| {
                bt.dict
                    .get(&Value::Str(PyString::new("__ap_builtin_base__")))
                    .and_then(|v| match v {
                        Value::Str(s) => Some(s.as_str().to_string()),
                        _ => None,
                    })
            });
            if let Some(b) = marker {
                // W110 (T2): int subclasses (enum.IntEnum(int, ...)) need
                // the builtin-ctor fallback too — MyInt(1) must build from
                // the arg like tuple/list subclasses do.
                if matches!(
                    b.as_str(),
                    "tuple" | "list" | "dict" | "set" | "str" | "property" | "int"
                ) {
                    let _ = t.dict.set(
                        Value::Str(PyString::new("__ap_builtin_base__")),
                        Value::Str(PyString::new(b)),
                    );
                    break;
                }
            }
        }
        *(t.metaclass.write().unwrap_or_else(|p| p.into_inner())) = Some(resolved.clone());
        t
    };
    if t.metaclass
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .is_none()
    {
        *(t.metaclass.write().unwrap_or_else(|p| p.into_inner())) = Some(resolved.clone());
    }
    let class_v = ap_obj::classes::make_class_value(t.clone());
    // 02.08-c: exec_class_def seeds __module__ from the DEFINING frame's
    // globals __name__ BEFORE calling here; dynamic_type (enum._simple_enum,
    // namedtuple) has no frame context and keeps the builtins default.
    // gh #501 remainder (new-class-ctor row) — gh #569 family 5: the seam
    // the original attempt priced as missing. CPython's type.__new__ reads
    // __module__ from the frame executing the type() CALL (the caller of
    // type_new): types.new_class's body runs INSIDE types.py, so a class
    // created through it reports 'types'. Mirror that: walk py_frames OUT
    // past the interp.rs::call_value frames (they carry the type-value
    // receiver `v`/`f` in scope) to the nearest frame whose globals
    // __name__ differs from the receiver VALUE's own module slot; fall
    // back to that frame's module name. If no such frame exists, the
    // nearest globals __name__ (native context) wins. ZoneInfo (native
    // creation under an importlib frame) keeps its pinned 'zoneinfo'
    // module row: the walk starts ABOVE the receiver-bearing interp
    // frames, so importlib's frame never shadows the creation context.
    if t.dict
        .get(&Value::Str(PyString::new("__module__")))
        .is_none()
    {
        let recv_mod: Option<String> = {
            // The metaclass resolved above: plain `type` carries no
            // __module__ attr row (recv None -> walk enabled); a USER
            // metaclass has its own module context (recv Some -> the
            // call site is that metaclass's caller, not the walk).
            let tv = class_value_for_public(&resolved);
            match &tv {
                Value::Obj(vo) => vo
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__module__")))
                    .and_then(|m| match m {
                        Value::Str(s) => Some(s.as_str().to_string()),
                        _ => None,
                    }),
                _ => None,
            }
        };
        let mut call_site_mod: Option<String> = None;
        if recv_mod.is_none() {
            if let Some(iv) = crate::builtins_modules::current_interp() {
                let st = iv.py_frames.lock().unwrap_or_else(|p| p.into_inner());
                // Walk innermost -> outermost; skip frame-kind lies:
                //  * `<module>` (module_frame shim — claims the RUNNING
                //    script's globals while executing inside a dynamic-ctor
                //    route);
                //  * `class-ns:*` (class BODY — its parent executed the
                //    class stmt; but a parent that is ITSELF a module_frame
                //    shim (nested new_class) keeps the walk going).
                for fr in st.iter().rev() {
                    if fr.is_module {
                        continue;
                    }
                    if let Some(rest) = fr.qualname.strip_prefix("class-ns:") {
                        // The class stmt's call site is the class frame's
                        // parent UNLESS that parent is itself a shim (the
                        // exec_body/exec() inside new_class — then the
                        // honest call site is deeper).
                        if let Some(p) = fr.parent.as_ref() {
                            if !p.is_module {
                                if let Some(Value::Str(mn)) =
                                    p.globals.get(&Value::Str(PyString::new("__name__")))
                                {
                                    call_site_mod = Some(mn.as_str().to_string());
                                    break;
                                }
                            }
                        }
                        let _ = rest;
                        continue;
                    }
                    if let Some(Value::Str(mn)) =
                        fr.globals.get(&Value::Str(PyString::new("__name__")))
                    {
                        call_site_mod = Some(mn.as_str().to_string());
                        break;
                    }
                }
            }
        }
        let module_default = call_site_mod.unwrap_or_else(|| ap_obj::MODULE_NAME.to_string());
        let _ = t.dict.set(
            Value::Str(PyString::new("__module__")),
            Value::Str(PyString::new(module_default)),
        );
    }
    run_set_name_hooks(interp, &class_v, &t)?;
    // gh #655 (R1): mint the slot member descriptors on the FUNCTIONAL
    // type() route (the class-statement route does this right after
    // TypeObject::create; dynamic_type never did, so 3-arg-type() slots
    // classes had no descriptors and instances kept __dict__).
    if let Some(slots) = &t.flags.slots {
        for sname in slots {
            if sname == "__dict__" {
                continue;
            }
            let d = ap_obj::PyObject::new(ap_obj::ObjKind::Descriptor, "member_descriptor");
            *d.descr_kind.lock().unwrap_or_else(|p| p.into_inner()) = Some("member".to_string());
            let _ = t
                .dict
                .set(Value::Str(PyString::new(sname.clone())), Value::Obj(d));
        }
    }
    Ok(class_v)
}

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
    Flow::Raise(ExceptionValue::msg(class, m))
}

/// gh #469(b)/(c): the raise for an attribute MISS on a value whose full
/// protocol route answered None (the tree-walker attr_get Ok(None) tail and
/// the builtin getattr/delattr fallbacks). CPython splits two emitters:
///   * member-descriptor unset-slot read -> QUALIFIED type name in the
///     text (tp_name of a heap type is its qualname) + name/obj set;
///   * generic miss -> bare tp_name + name/obj set (module receivers use
///     the "module 'x' has no attribute 'y'" dialect).
pub fn attr_miss_raise(obj: &Value, name: &str) -> Flow {
    let mut qual_miss = false;
    let mut tname = String::new();
    let mut mod_name: Option<String> = None;
    if let Value::Obj(o) = obj {
        if o.kind == ap_obj::ObjKind::Module {
            mod_name = Some(o.name.clone());
        } else if o.kind == ap_obj::ObjKind::UserClass || o.kind == ap_obj::ObjKind::Type {
            // Class receiver: CPython's type-object miss dialect (bare
            // tp_name; the foreign-class face keeps type_miss_name).
            let owned = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let cn = owned
                .as_ref()
                .map(|t| type_miss_name(&t.name))
                .unwrap_or_else(|| o.name.clone());
            // gh #663 t12: the dir(type) suggestion suffix (CPython
            // _PyErr_Display scans dir(type) for an edit-distance-2 name;
            // '__defaults__' → '__delattr__').
            const TYPE_DIR: [&str; 8] = [
                "__delattr__",
                "__getattribute__",
                "__setattr__",
                "__init_subclass__",
                "__subclasses__",
                "mro",
                "__basicsize__",
                "__flags__",
            ];
            let sugg = TYPE_DIR
                .iter()
                .find(|s| crate::methods::lev_lte(name, s, 1 + name.len() / 3))
                .map(|s| format!(". Did you mean: '{s}'?"))
                .unwrap_or_default();
            return raise_attr_full(
                format!("type object '{cn}' has no attribute '{name}'{sugg}"),
                Some(Value::Str(ap_obj::value::PyString::new(name))),
                Some(obj.clone()),
            );
        } else if o.kind == ap_obj::ObjKind::UserInstance || o.kind == ap_obj::ObjKind::NamedTuple {
            let owned = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            if let Some(t) = owned {
                tname = t.eff_name();
                let entry = t.lookup_with_owner(name).map(|(e, _)| e);
                qual_miss = t.is_slot(name) && entry_is_member_descriptor(&entry);
                if qual_miss {
                    // gh #481/#469 flip: CPython's member-descriptor miss
                    // renders the LIVE qualname face (oracle: post
                    // `RW.__qualname__ = "REWRITTEN"`, RW().z ->
                    // "'REWRITTEN' object has no attribute 'z'").
                    tname = t.eff_qualname();
                }
            } else {
                tname = o.name.clone();
            }
        }
    }
    let msg = if let Some(mn) = mod_name {
        format!("module '{mn}' has no attribute '{name}'")
    } else if tname.is_empty() {
        // Non-user kinds keep the display-type-name rendering the site used
        // before (exception class names, weakref ReferenceType, ...).
        format!(
            "'{}' object has no attribute '{name}'",
            display_type_name(obj)
        )
    } else {
        format!("'{tname}' object has no attribute '{name}'")
    };
    raise_attr_full(
        msg,
        Some(Value::Str(ap_obj::value::PyString::new(name))),
        // CPython never passes None subjects (oracle: None.x -> obj None).
        if matches!(obj, Value::None) {
            None
        } else {
            Some(obj.clone())
        },
    )
}

/// gh #469(b): AttributeError raise sites that KNOW the subject carry CPython
/// 3.14's structured `.name` (the failing identifier) and `.obj` (the looked-
/// on object) alongside the message. Truth matrix (3.14.7 oracle, all rows in
/// .scratch/469-truth.md): instance/class/module attr MISS, the NO__DICT
/// setattr dialect and unset-slot reads carry both; the descriptor rejects
/// ("can't set attribute", "can't delete attribute", readonly attribute), the
/// property no-setter/deleter texts, the bare member-del AttributeError(name)
/// and instance delattr misses carry NEITHER. The exception_instance
/// materializer parks them on the Python instance under __ap_attr_name /
/// __ap_attr_obj; the Exception-kind and UserInstance-family read faces
/// answer e.name/e.obj from them. Messages stay byte-identical — this is
/// purely additive, exactly the gh #458 NameError `.name` shape.
pub fn raise_attr_full(msg: impl Into<String>, name: Option<Value>, obj: Option<Value>) -> Flow {
    let m = msg.into();
    let mut ev = ExceptionValue::msg("AttributeError", m);
    if name.is_some() || obj.is_some() {
        ev.attr_name_obj = Some(Box::new(crate::exc_hier::AttrErrorFace { name, obj }));
    }
    Flow::Raise(ev)
}

// ===========================================================================
// Class payload plumbing
// ===========================================================================

/// The TypeObject payload behind a class Value (None for non-classes).
pub fn type_of(_interp: &Interpreter, v: &Value) -> Option<Arc<TypeRef>> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
            let cached = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if cached.is_some() {
                return cached;
            }
            // t5-addloop: a class-less FOREIGN-TYPE class token (the to_value
            // foreign arm's UserClass mint keyed by the foreign type-image
            // address — e.g. numpy's np.int64 descr singleton crossing back
            // through from_value) that gets CALLED (np.int64(5)) or
            // isinstance/attr-walked. Synthesize an object-derived TypeRef
            // and cache it ON the token — the t5-detach base_type_ref
            // posture — so instantiation/super/isinstance resolve (CPython:
            // the descr's metaclass tp_new; the object-derived instance is
            // the pattern-side approximation).
            if ap_ce::state::is_foreign_type_class_value(o) {
                let flags = TypeFlags {
                    slots: None,
                    is_exception: false,
                    builtin_exc: false,
                };
                if let Ok(t) = TypeObject::create(
                    o.name.clone(),
                    o.name.clone(),
                    vec![object_class(_interp)],
                    PyDict::new(),
                    flags,
                    None,
                ) {
                    *(o.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                    return Some(t);
                }
            }
            cached
        }
        // gh #371: struct_time instances share ONE TypeRef — the payload
        // cached on the interned "time.struct_time" Type PyObject (the
        // module slot value). type_of's generic Opaque fallthrough mints a
        // fresh object-derived TypeRef per call, so `type(t) is
        // time.struct_time` failed. Resolve the module slot's class_ref
        // (identity by construction). Must sit BEFORE the wave-39 arm (an
        // instance built through the Type-call path carries a class_ref
        // pointing at a FRESH payload from that call).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "struct_time" => {
            if let Some(interp) = crate::builtins_modules::current_interp() {
                let slot = crate::builtins::interned_type(&interp, "time.struct_time");
                if let Value::Obj(to) = &slot {
                    let cr = to
                        .class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone();
                    if let Some(t) = cr {
                        return Some(t);
                    }
                }
            }
            // fall through to the generic arms when the interned Type has
            // no payload yet (first touch before any type() probe).
            None
        }
        // T2 (wave-39): stream-derived instances are Opaque carrying the
        // user class ref; super()/isinstance must see the user class.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && o.class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_some() =>
        {
            o.class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        }
        // gh #228: NamedTuple-kind instances carry type_ref (namedtuple
        // subclasses — platform.uname_result and user derivations). Without
        // this arm type_of(x) is None and `type(x)` degenerates to the
        // type_class fallback (<class 'type'>) while x.__class__ answers the
        // real class — the identity split that dropped subclass bodies.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::NamedTuple => o
            .type_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|rc| rc as Arc<TypeRef>),
        _ => None,
    }
}
/// The class of a VALUE: instances via their Weak back-pointer, exception
/// instances via the interned exception classes, builtin values via the
/// interned builtin pseudo-classes (only where a class exists).
pub fn class_of_value(interp: &Interpreter, v: &Value) -> Option<Arc<TypeRef>> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => o
            .type_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|rc| rc as Arc<TypeRef>),
        // gh #228: NamedTuple-kind instances carry type_ref too (a
        // namedtuple-subclass instance inside zero-arg super() — platform.
        // uname_result.__iter__'s super().__iter__() chain). Without this
        // arm super() saw subject class None and the chained lookup died
        // "'object' object has no attribute '__iter__'".
        Value::Obj(o) if o.kind == ap_obj::ObjKind::NamedTuple => o
            .type_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|rc| rc as Arc<TypeRef>),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Exception => o
            .class_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .or_else(|| exc_class(interp, &o.name)),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => o
            .class_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        // T2 (wave-39): stream-derived instances are Opaque carrying the
        // user class ref; super()/isinstance must see the user class.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && o.class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_some() =>
        {
            o.class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        }
        // gh #371: struct_time instances resolve the class VALUE cached on
        // the interned "time.struct_time" Type PyObject (the module slot
        // object) — the shared-payload identity `type(t) is
        // time.struct_time` requires. Sits BEFORE the wave-39 arm (the
        // Type-call construction route stamps a FRESH class_ref per ctor).
        // gh #382 residual 2: the module __loader__ SourceFileLoader
        // instances (the make_source_file_loader_instance Opaque shape)
        // resolve the machinery loader class the same way — type(loader) is
        // _frozen_importlib_external.SourceFileLoader, not `object`.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "SourceFileLoader" => {
            let interp = crate::builtins_modules::current_interp()?;
            let slot = crate::builtins_modules::make_source_file_loader_class("SourceFileLoader");
            let _ = interp;
            if let Value::Obj(to) = &slot {
                let cr = to
                    .class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if cr.is_some() {
                    return cr;
                }
            }
            None
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "struct_time" => {
            if let Some(slot) = crate::importer::sys_modules_get("time") {
                if let Value::Obj(mo) = &slot {
                    if let Some(ns) = &*mo.module_ns.lock().unwrap_or_else(|p| p.into_inner()) {
                        if let Some(Value::Obj(to)) = ns.get_str("struct_time") {
                            let cr = to
                                .class_ref
                                .read()
                                .unwrap_or_else(|p| p.into_inner())
                                .clone();
                            if cr.is_some() {
                                return cr;
                            }
                        }
                    }
                }
            }
            None
        }
        // gh #344: the _ctypes C-TYPE markers carry a CACHED class_ref (the
        // synthesized payload base_type_ref mints) — type(Structure) reads
        // through it so `type(Structure)` is the `type` CLASS VALUE and
        // ctypes._endian's metaclass derivation sees a real type.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::BuiltinFn
                && matches!(
                    o.name.as_str(),
                    "_ctypes._SimpleCData"
                        | "_ctypes.Structure"
                        | "_ctypes.Union"
                        | "_ctypes.Array"
                        | "_ctypes._Pointer"
                        | "_ctypes.CFuncPtr"
                        | "_ctypes.CField"
                ) =>
        {
            base_type_ref(interp, v).ok().flatten()
        }
        _ => None,
    }
}

/// Interned builtin exception CLASS payload by name.
pub fn exc_class(interp: &Interpreter, name: &str) -> Option<Arc<TypeRef>> {
    interp
        .exc_classes
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(name)
        .and_then(|v| type_of(interp, v))
}

/// The exception class VALUE for a name (for except-name reads, raise).
pub fn exc_class_value(interp: &Interpreter, name: &str) -> Option<Value> {
    interp
        .exc_classes
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(name)
        .cloned()
        .or_else(|| {
            // gh #230: VENDORED exception classes (SameFileError/Error/
            // ReadError/... defined by vendored module execs) are runtime
            // user classes, not exc-table payloads. The instance the raise
            // path mints must carry the real class payload so the OSError
            // native attrs (errno/strerror/filename/filename2) resolve
            // through the MRO walk.
            interp
                .user_class_values
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(name)
                .cloned()
        })
}

/// gh #204: the module-qualified display name of an exception class for
/// repr/traceback faces. CPython renders module exceptions qualified
/// (`binascii.Incomplete: msg` in a traceback, `<class 'binascii.Error'>`)
/// while builtins stay bare (`ValueError: msg`) — qualification comes from
/// the class payload's __module__ ("builtins" suppresses, anything else
/// prefixes `module.`). Resolving through the SAME exc_classes table the
/// raise path uses (bare + dotted keys) keeps this generic — no per-module
/// name list. Bare legacy raises ("Incomplete", "Error") hit their dotted
/// sibling payloads via the __module__ dict, so both spellings qualify.
pub fn exc_qualified_name(interp: &Interpreter, class_name: &str) -> String {
    // "mod.Name" raised names already carry the qualifier — trust them only
    // when the module part isn't "builtins".
    if let Some((module, bare)) = class_name.rsplit_once('.') {
        if module != "builtins" {
            let _ = bare;
            return class_name.to_string();
        }
    }
    let table = interp.exc_classes.lock().unwrap_or_else(|p| p.into_inner());
    // Direct hit (bare or dotted key), then the dotted sibling of a bare
    // raise name (any "X.<name>" entry in the table).
    let class_v = table.get(class_name).cloned().or_else(|| {
        table
            .keys()
            .find(|k| k.rsplit('.').next() == Some(class_name))
            .and_then(|k| table.get(k).cloned())
    });
    drop(table);
    if let Some(cv) = class_v {
        // make_class_value stores the payload under class_ref (not
        // type_ref — that field is the Type-kind intern backing).
        let t = match &cv {
            Value::Obj(cvo) => cvo
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            _ => None,
        };
        if let Some(t) = t {
            if let Some(Value::Str(m)) = t.dict.get_str("__module__") {
                let m = m.as_str().to_string();
                if m != "builtins" {
                    return format!("{}.{}", m, class_name);
                }
            }
        }
    }
    class_name.to_string()
}

/// gh #204: qualifier for a CLASS OBJECT (not a raised name) already known
/// to be an exc_classes payload — the bare/dotted keys may not equal the
/// class's own bare name (e.g. binascii.Error registers under "Error" +
/// "binascii.Error", both map to the same payload whose bare name is
/// "Error"). Resolves __module__ off the payload directly.
pub fn exc_qualified_name_for_class(interp: &Interpreter, class_name: &str) -> String {
    let table = interp.exc_classes.lock().unwrap_or_else(|p| p.into_inner());
    let class_v = table.get(class_name).cloned().or_else(|| {
        table
            .values()
            .find(|cv| matches!(cv, Value::Obj(cvo) if cvo.name == class_name))
            .cloned()
    });
    drop(table);
    if let Some(cv) = class_v {
        let t = match &cv {
            Value::Obj(cvo) => cvo
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            _ => None,
        };
        if let Some(t) = t {
            if let Some(Value::Str(m)) = t.dict.get_str("__module__") {
                let m = m.as_str().to_string();
                if m != "builtins" {
                    return format!("{}.{}", m, class_name);
                }
            }
        }
    }
    class_name.to_string()
}

/// Class Value for an exception INSTANCE's class (for type(e) etc.).
pub fn class_value_of_exc(interp: &Interpreter, name: &str) -> Option<Value> {
    exc_class_value(interp, name)
}

// ===========================================================================
// Builtin exception hierarchy as REAL classes (S-03-32)
// ===========================================================================

/// (name, direct parent) edges of the pinned BaseException tree (S-03-32's
/// observed sorted lists + the notable chains). Dependency order.
pub const EXC_TREE: &[(&str, Option<&str>)] = &[
    ("BaseException", None),
    ("Exception", Some("BaseException")),
    ("BaseExceptionGroup", Some("BaseException")),
    ("GeneratorExit", Some("BaseException")),
    ("KeyboardInterrupt", Some("BaseException")),
    ("SystemExit", Some("BaseException")),
    ("ArithmeticError", Some("Exception")),
    ("AssertionError", Some("Exception")),
    ("AttributeError", Some("Exception")),
    ("BufferError", Some("Exception")),
    ("ExceptionGroup", Some("BaseExceptionGroup")),
    ("ImportError", Some("Exception")),
    ("ModuleNotFoundError", Some("ImportError")),
    ("InterpreterError", Some("Exception")),
    ("LookupError", Some("Exception")),
    ("MemoryError", Some("Exception")),
    ("NameError", Some("Exception")),
    ("OSError", Some("Exception")),
    // gh #338 deep band: the socket error family rides the same tree so
    // a NATIVE raise (gai_flow's name-only EV) catches via the registry
    // payload walk (exc_class("gaierror").is_subclass(OSError)) — the
    // vendored socket.py class defs re-exec over these same names, so the
    // UserClass path and this row agree on the MRO. Rows sit AFTER the
    // OSError parent (install_exception_classes requires parents first).
    ("herror", Some("OSError")),
    // gh #602: mmap.error ⊂ OSError (rich/progress imports mmap; the
    // stdlib ecosystem probes `except mmap.error`).
    ("mmap_error", Some("OSError")),
    ("gaierror", Some("OSError")),
    ("timeout", Some("OSError")),
    // 02.04 completion: the OSError family (unittest/gettext chain).
    ("FileNotFoundError", Some("OSError")),
    ("PermissionError", Some("OSError")),
    ("FileExistsError", Some("OSError")),
    ("NotADirectoryError", Some("OSError")),
    ("IsADirectoryError", Some("OSError")),
    ("InterruptedError", Some("OSError")),
    ("ProcessLookupError", Some("OSError")),
    ("TimeoutError", Some("OSError")),
    ("BlockingIOError", Some("OSError")),
    ("ChildProcessError", Some("OSError")),
    ("BrokenPipeError", Some("OSError")),
    ("ConnectionError", Some("OSError")),
    ("ConnectionAbortedError", Some("ConnectionError")),
    ("ConnectionRefusedError", Some("ConnectionError")),
    ("ConnectionResetError", Some("ConnectionError")),
    ("PatternError", Some("Exception")),
    ("EOFError", Some("Exception")),
    ("ReferenceError", Some("Exception")),
    ("RuntimeError", Some("Exception")),
    ("StopAsyncIteration", Some("Exception")),
    ("StopIteration", Some("Exception")),
    ("SyntaxError", Some("Exception")),
    // T1-d (inspect stdlib chain): the SyntaxError subtree.
    ("IndentationError", Some("SyntaxError")),
    ("TabError", Some("IndentationError")),
    // gh #236: CPython 3.12+ incomplete-input — _IncompleteInputError ⊂
    // SyntaxError (codeop._maybe_compile's `except SyntaxError` on the first
    // probe call MUST catch it for the tri-state to resolve to None).
    ("_IncompleteInputError", Some("SyntaxError")),
    ("SystemError", Some("Exception")),
    ("TypeError", Some("Exception")),
    ("ValueError", Some("Exception")),
    // 02.08-lite stdlib exception type (json).
    ("JSONDecodeError", Some("ValueError")),
    // gh #208: _hashlib.UnsupportedDigestmodError ⊂ ValueError (raised by
    // pbkdf2_hmac on an unknown hash name; CPython 3.14 probed).
    ("UnsupportedDigestmodError", Some("ValueError")),
    ("Warning", Some("Exception")),
    ("UnboundLocalError", Some("NameError")),
    ("IndexError", Some("LookupError")),
    ("KeyError", Some("LookupError")),
    ("NotImplementedError", Some("RuntimeError")),
    ("RecursionError", Some("RuntimeError")),
    ("UnicodeError", Some("ValueError")),
    ("UnicodeDecodeError", Some("UnicodeError")),
    ("UnicodeEncodeError", Some("UnicodeError")),
    ("ZeroDivisionError", Some("ArithmeticError")),
    ("OverflowError", Some("ArithmeticError")),
    ("FloatingPointError", Some("ArithmeticError")),
    // Warning subtree (S-03-32's observed sorted children).
    ("BytesWarning", Some("Warning")),
    ("DeprecationWarning", Some("Warning")),
    ("EncodingWarning", Some("Warning")),
    ("FutureWarning", Some("Warning")),
    ("ImportWarning", Some("Warning")),
    ("PendingDeprecationWarning", Some("Warning")),
    ("ResourceWarning", Some("Warning")),
    ("RuntimeWarning", Some("Warning")),
    ("SyntaxWarning", Some("Warning")),
    ("UnicodeWarning", Some("Warning")),
    ("UserWarning", Some("Warning")),
];

/// Create every builtin exception class into interp.exc_classes (called
/// from run_module entry, before any user code).
pub fn install_exception_classes(interp: &Arc<Interpreter>) {
    let mut table = interp.exc_classes.lock().unwrap_or_else(|p| p.into_inner());
    for (name, parent) in EXC_TREE {
        let mut bases: Vec<Arc<TypeRef>> = match parent {
            Some(p) => vec![table
                .get(*p)
                .and_then(|v| type_of(interp, v))
                .expect("parent created first")],
            None => vec![object_class(interp)],
        };
        // CPython: class ExceptionGroup(BaseExceptionGroup, Exception).
        if *name == "ExceptionGroup" {
            if let Some(exc) = table.get("Exception").and_then(|v| type_of(interp, v)) {
                bases.push(exc);
            }
        }
        let flags = TypeFlags {
            slots: None,
            is_exception: true,
            builtin_exc: true,
        };
        let t = TypeObject::create(
            name.to_string(),
            name.to_string(),
            bases,
            PyDict::new(),
            flags,
            None,
        )
        .expect("builtin exc MRO is acyclic");
        // 02.08-full p2: stdlib-exception classes report their home module.
        let exc_module = match *name {
            "PatternError" => "re",
            "JSONDecodeError" => "json",
            "mmap_error" => "mmap",
            _ => "builtins",
        };
        let _ = t.dict.set(
            Value::Str(PyString::new("__module__")),
            Value::Str(PyString::new(exc_module)),
        );
        let v = ap_obj::classes::make_class_value(t);
        table.insert(name.to_string(), v.clone());
        // Shadow the name-Type interns in builtins with the REAL classes
        // (name reads, `except E`, and base-class resolution all see them).
        // 02.05b (audit row 18): a shadowed name invalidates GlobalICs that
        // resolved through builtins — bump the builtins version.
        let _ = interp
            .builtins
            .set(Value::Str(PyString::new(name.to_string())), v);
        ap_obj::versioning::bump_builtins_version();
    }
    // gh #203: stdlib module exceptions that a native face can raise BEFORE
    // the defining module is imported must be registered EAGERLY — the same
    // posture as PatternError/JSONDecodeError above (CPython loads those
    // modules at startup; ours don't run their build faces until import).
    // The base64 native face raises class "binascii.Error" with no binascii
    // import in the process, and struct's call arms never register a payload
    // at all (even post-import): the raised name missed exc_classes, the
    // `except Exception` MRO walk found nothing, and the handler was
    // skipped. Registering the raised NAMES (dotted) is what the catch path
    // reads — the module namespace attrs stay untouched (build_binascii /
    // build_struct reuse or keep their existing surfaces, byte-exact).
    {
        let flags = TypeFlags {
            slots: None,
            is_exception: true,
            builtin_exc: true,
        };
        // binascii.Error ⊂ ValueError (CPython); the class NAME is the bare
        // "Error" (type(e).__name__ == 'Error', matching CPython's qualname
        // and the post-import build_binascii payload this reuses).
        if !table.contains_key("binascii.Error") {
            let value_base = table
                .get("ValueError")
                .and_then(|v| type_of(interp, v))
                .expect("ValueError registered first");
            let binerr = TypeObject::create(
                "Error".to_string(),
                "Error".to_string(),
                vec![value_base],
                PyDict::new(),
                flags.clone(),
                None,
            )
            .expect("binascii.Error MRO");
            let _ = binerr.dict.set(
                Value::Str(PyString::new("__module__")),
                Value::Str(PyString::new("binascii")),
            );
            let bv = ap_obj::classes::make_class_value(binerr);
            // Both spellings: the raised name ("binascii.Error") is what
            // exc_matches resolves; bare "Error" mirrors build_binascii's
            // post-import table state.
            table.insert("Error".to_string(), bv.clone());
            table.insert("binascii.Error".to_string(), bv);
        }
        // struct.error ⊂ Exception (CPython). Only the raised name is
        // registered — struct.error's module attr stays the interned
        // name-Type (repr/issubclass surfaces byte-unchanged).
        if !table.contains_key("struct.error") {
            let exception_base = table
                .get("Exception")
                .and_then(|v| type_of(interp, v))
                .expect("Exception registered first");
            let structerr = TypeObject::create(
                "error".to_string(),
                "error".to_string(),
                vec![exception_base],
                PyDict::new(),
                flags.clone(),
                None,
            )
            .expect("struct.error MRO");
            let _ = structerr.dict.set(
                Value::Str(PyString::new("__module__")),
                Value::Str(PyString::new("struct")),
            );
            let sv = ap_obj::classes::make_class_value(structerr);
            table.insert("struct.error".to_string(), sv);
        }
        // gh #220: _signal.ItimerError ⊂ OSError (CPython 3.14 darwin; the
        // oracle pins the MRO ['ItimerError', 'OSError', 'Exception',
        // 'BaseException'] and __module__ == 'signal' — signal.py re-exports
        // the C module's class under its own module name). Registered
        // EAGERLY: the setitimer error path raises it before any signal
        // import, and `except OSError`/`except Exception` must catch.
        if !table.contains_key("signal.ItimerError") {
            let oserr_base = table
                .get("OSError")
                .and_then(|v| type_of(interp, v))
                .expect("OSError registered first");
            let itimer_err = TypeObject::create(
                "ItimerError".to_string(),
                "ItimerError".to_string(),
                vec![oserr_base],
                PyDict::new(),
                flags.clone(),
                None,
            )
            .expect("ItimerError MRO");
            let _ = itimer_err.dict.set(
                Value::Str(PyString::new("__module__")),
                Value::Str(PyString::new("signal")),
            );
            let iv = ap_obj::classes::make_class_value(itimer_err);
            // Both spellings: the raise path uses the bare "ItimerError"
            // (type(e).__name__ shape), the module face binds the dotted key.
            table.insert("ItimerError".to_string(), iv.clone());
            table.insert("signal.ItimerError".to_string(), iv);
        }
    }
    // `object`/`type` as REAL class values (identity: type(A) is type,
    // c001/c014). Overrides the name-Type interned entries.
    let obj_v = class_value_for(&object_class(interp));
    let _ = interp
        .builtins
        .set(Value::Str(PyString::new("object")), obj_v);
    let type_v = class_value_for(&type_class(interp));
    let _ = interp
        .builtins
        .set(Value::Str(PyString::new("type")), type_v);
    // 02.03 class-machinery builtins (dispatched through
    // interp::class_protocol_builtin). staticmethod/classmethod bind their
    // INTERNED TYPE values so `type(sm) is staticmethod` identity checks in
    // user code hold — vendored enum.py relies on that identity to avoid
    // double-wrapping staticmethods. super/property keep the BuiltinFn
    // marker (their call paths depend on the marker dispatch).
    for n in ["super", "property"] {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, n);
        let _ = interp
            .builtins
            .set(Value::Str(PyString::new(n)), Value::Obj(o));
    }
    for n in ["classmethod", "staticmethod"] {
        let tv = crate::builtins::interned_type(interp, n);
        let _ = interp.builtins.set(Value::Str(PyString::new(n)), tv);
    }
    // NotImplemented singleton (S-03-25 defer marker).
    let ni = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "NotImplemented");
    let _ = interp
        .builtins
        .set(Value::Str(PyString::new("NotImplemented")), Value::Obj(ni));
    // 02.08-full part 1: IOError/EnvironmentError are ALIASES of OSError
    // (identity: IOError is OSError — s001 pin). Re-bind after the real
    // exception classes shadowed the interned name-Types above.
    drop(table);
    if let Some(os_v) = interp.builtins.get(&Value::Str(PyString::new("OSError"))) {
        for alias in ["IOError", "EnvironmentError"] {
            let _ = interp
                .builtins
                .set(Value::Str(PyString::new(alias)), os_v.clone());
        }
        // Registering IOError/EnvironmentError as REAL classes in the exc
        // registry broke unittest's ABC register path (issubclass false-
        // positives) — the builtins alias alone carries the identity pin.
    }
}

/// Direct subclasses recorded for `__subclasses__` (exception tree only in
/// v1; user subclasses append at creation).
pub fn subclasses_of(interp: &Interpreter, name: &str) -> Vec<Value> {
    let table = interp.exc_classes.lock().unwrap_or_else(|p| p.into_inner());
    let is_child = |(_, p): &(&str, Option<&str>)| {
        *p == Some(name)
        // CPython: class ExceptionGroup(BaseExceptionGroup, Exception) —
        // Exception.__subclasses__() includes it (e002/e014).
    };
    let _ = is_child;
    let mut out: Vec<Value> = EXC_TREE
        .iter()
        .filter(|(_, p)| *p == Some(name))
        // PatternError (re.error) IS visible in Exception.__subclasses__():
        // CPython loads `re` (via enum) at startup, so the class exists by
        // the time any user code runs; the e002/e014 pins (regenerated from
        // live 3.14.7) include it. An earlier filter excluded it on the
        // wrong premise that module-defined classes stay invisible.
        .filter_map(|(n, _)| table.get(*n).cloned())
        .collect();
    // ExceptionGroup ALSO derives Exception (dual bases).
    if name == "Exception" {
        if let Some(eg) = table.get("ExceptionGroup") {
            out.push(eg.clone());
        }
    }
    drop(table);
    // User subclasses registered at class-creation time:
    for (child, parent) in interp
        .user_subclasses
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
    {
        if parent == name {
            if let Some(v) = interp
                .user_class_values
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(child)
            {
                out.push(v.clone());
            }
        }
    }
    out.sort_by(|a, b| match (a, b) {
        (Value::Obj(x), Value::Obj(y)) => x.name.cmp(&y.name),
        _ => std::cmp::Ordering::Equal,
    });
    out.dedup_by(|a, b| match (a, b) {
        (Value::Obj(x), Value::Obj(y)) => std::sync::Arc::ptr_eq(x, y),
        _ => false,
    });
    out
}

// ===========================================================================
// Class creation from a class statement (S-03-01..04, S-03-27..29)
// =============================================================// Execute a class statement: bases, body in a fresh n// creation, hooks, name binding in the enclosing scope.enclosing scope.enclosing scope.

// 02.09a P3: CURRENT_CLASS_NS moved to the RuntimeState table
// (runtime_state.rs::CURRENT_CLASS_NS_T). The thread_local aliased when two
// interpreters ran on one thread (audit row: classes.rs:603, class (c)).

/// Public accessor for builtin_exec (builtins.rs).
pub fn current_class_ns() -> Option<Gc<PyDict>> {
    use crate::runtime_state as rs;
    rs::with_active(rs::CURRENT_CLASS_NS_T_acc(), |c| c.clone())
}

pub fn exec_class_def(
    interp: &Arc<Interpreter>,
    frame: &Arc<Frame>,
    c: &ap_ir::item::ClassDef,
    reg: &Arc<FnRegistry>,
    bind_name: &str,
) -> EResult {
    // 1. Bases + explicit metaclass in the ENCLOSING frame (S-03-1).
    let mut bases_v: Vec<Value> = Vec::new();
    // gh #464: the class STATEMENT bases, pre-__mro_entries__ substitution.
    // CPython's __build_class__ keeps `orig_bases` and, whenever
    // update_bases() actually replaced a base, parks them into the class
    // namespace AFTER the body ran and BEFORE the metaclass is called
    // (Python/bltinmodule.c: `if (bases != orig_bases)
    // PyMapping_SetItemString(ns, "__orig_bases__", orig_bases)`). That is
    // the GENERAL source of __orig_bases__ for every alias/function base
    // shape (TypedDict, NamedTuple, Generic[T], List[int], ...); typing's
    // metaclass guards only fill shapes where no substitution happened.
    let mut statement_bases: Vec<Value> = Vec::new();
    let mut bases_replaced = false;
    let mut class_kwargs: Vec<(String, Value)> = Vec::new();
    for b in &c.bases {
        let v = eval_expr(interp, frame, b, reg)?;
        // The lowering encodes non-metaclass class keywords as
        // `__ap_classkw__.<name>(value)` calls — they are NOT bases. The
        // call parked (name, value) on the marker; recover them and pass
        // them through to the metaclass __new__ (enum._simple_enum's
        // boundary=/_simple= ride this path).
        if let Value::Obj(o) = &v {
            if o.kind == ap_obj::ObjKind::BuiltinFn && o.name.starts_with("__ap_classkw__") {
                let parts = o.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                if parts.len() == 2 {
                    if let Value::Str(kn) = &parts[0] {
                        class_kwargs.push((kn.as_str().to_string(), parts[1].clone()));
                    }
                }
                continue;
            }
        }
        // gh #464: this base was written in the class statement, so it
        // belongs in __orig_bases__ regardless of __mro_entries__
        // substitution below (CPython: orig_bases = the RAW args tuple).
        statement_bases.push(v.clone());
        // T1-d (typing.NamedTuple / PEP 560): non-class bases with
        // __mro_entries__ replace themselves in the bases (NamedTuple ->
        // tuple). The replaced base rides __orig_bases__.
        let mut replaced = false;
        let is_user_cls = matches!(&v, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass);
        // T2 (pytest `class CaptureResult(NamedTuple, Generic[AnyStr])`):
        // a _GenericAlias base (Generic[...]/ABC[...]) resolves to its ORIGIN
        // in the bases before the metaclass runs (CPython __mro_entries__ on
        // _GenericAlias) — NamedTupleMeta's `base is not Generic` identity
        // check depends on seeing the origin, not the alias.
        if let Value::Obj(ga) = &v {
            if ga.kind == ap_obj::ObjKind::Opaque && ga.name == "typing._GenericAlias" {
                if let Some(origin) = ga
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .first()
                    .cloned()
                {
                    bases_v.push(origin);
                    bases_replaced = true;
                }
                continue;
            }
        }
        if !is_user_cls {
            if let Value::Obj(bo) = &v {
                // T1-d fix: instance-as-base PEP 560 (zope Interface) —
                // UserInstance bases can carry __mro_entries__ too.
                if bo.kind == ap_obj::ObjKind::Function
                    || bo.kind == ap_obj::ObjKind::BuiltinFn
                    || bo.kind == ap_obj::ObjKind::UserInstance
                {
                    let mut me_opt = bo
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("__mro_entries__")));
                    if me_opt.is_none() && bo.kind == ap_obj::ObjKind::UserInstance {
                        // T1-d: class-level __mro_entries__ must bind to
                        // the INSTANCE (zope Interface shim).
                        if let Some(t) = bo
                            .type_ref
                            .read()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_ref()
                            .and_then(|w| w.upgrade())
                        {
                            if let Some(f) = t.lookup("__mro_entries__") {
                                me_opt = Some(bind_function_owned(&f, v.clone(), Some(&t)));
                            }
                        }
                    }
                    if let Some(me) = me_opt {
                        // CPython passes the FULL original bases tuple
                        // (including this base) — _namedtuple_mro_entries
                        // asserts `NamedTuple in bases`.
                        let mut full = bases_v.clone();
                        full.push(v.clone());
                        let r = call_value(
                            interp,
                            &module_frame(interp),
                            &me,
                            &[Value::Tuple(Gc::new(Tuple(full)))],
                            &[],
                        )?;
                        let entries: Vec<Value> = match r {
                            Value::Tuple(t) => t.0.clone(),
                            Value::List(l) => l.items().to_vec(),
                            _ => vec![],
                        };
                        if !entries.is_empty() {
                            bases_v.extend(entries);
                            // gh #464: a __mro_entries__ substitution —
                            // CPython update_bases() returned a DIFFERENT
                            // tuple, so __build_class__ will park the raw
                            // statement bases as __orig_bases__.
                            bases_replaced = true;
                            replaced = true;
                        }
                    }
                }
            }
        }
        if !replaced {
            // Plan 10 S2 slice 2 (gh #471 restore — the wiring was lost in
            // a later merge): PyCapsule is not subclassable (probed CPython
            // 3.14.7: `type 'PyCapsule' is not an acceptable base type` —
            // the layout-locked extension type; capsules.rs:14-16 posture).
            if matches!(&v, Value::Obj(o) if o.kind == ap_obj::ObjKind::Type && o.name == "PyCapsule")
            {
                return Err(raise(
                    "TypeError",
                    "type 'PyCapsule' is not an acceptable base type",
                ));
            }
            bases_v.push(v);
        }
    }
    // Wave-109 (CPython 3.14 alias-base behavior): `class ZP(Generic[...],
    // Sub[...])` where Sub subclasses Generic — CPython's alias
    // __mro_entries__ drops the explicit Generic (the subclass already
    // pulls it into the MRO; keeping both contradicts base order in C3).
    // Mirror that: drop an explicit Generic base when a LATER base's class
    // chain already contains Generic.
    {
        let mut drop_idx: Vec<usize> = Vec::new();
        for (i, b) in bases_v.iter().enumerate() {
            let is_generic_base = matches!(b, Value::Obj(o)
                if o.name == "Generic"
                    && matches!(o.kind, ap_obj::ObjKind::Type | ap_obj::ObjKind::UserClass));
            if !is_generic_base {
                continue;
            }
            let later_has = bases_v[i + 1..].iter().any(|later| {
                matches!(base_type_ref(interp, later), Ok(Some(t))
                    if t.mro.lock().unwrap().iter().any(|m| m.name == "Generic" && !std::sync::Arc::ptr_eq(m, &t)))
            });
            if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::MroDbg) {
                let lnames: Vec<String> = bases_v[i + 1..]
                    .iter()
                    .map(|later| match base_type_ref(interp, later) {
                        Ok(Some(t)) => format!(
                            "{}[mro={:?}]",
                            t.name,
                            t.mro
                                .lock()
                                .unwrap()
                                .iter()
                                .map(|m| m.name.clone())
                                .collect::<Vec<_>>()
                        ),
                        _ => "<none>".to_string(),
                    })
                    .collect();
                eprintln!("[MRODBG-DROP] generic at {} later={:?}", i, lnames);
            }
            if later_has {
                drop_idx.push(i);
            }
        }
        for i in drop_idx.into_iter().rev() {
            bases_v.remove(i);
        }
    }
    let metaclass_v = match &c.metaclass {
        Some(e) => Some(eval_expr(interp, frame, e, reg)?),
        None => None,
    };

    // 2. Body in a fresh class namespace (S-03-3). The class frame is NOT
    //    an enclosing scope for methods (frontend skips Class scopes); the
    //    `__class__` cell (zero-arg super, S-03-17) is seeded after the
    //    class object exists.
    // 02.04a fix pass: consult the metaclass __prepare__ (PEP 3115) —
    // enum.EnumType returns an EnumDict subclass whose custom behavior
    // (_member_names) EnumType.__new__ requires. The effective metaclass is
    // resolved HERE from the base values (explicit metaclass wins; else the
    // first base whose type carries a metaclass pointer).
    let mut ns: Gc<PyDict> = PyDict::new();
    // 02.03b: the dict-subclass instance __prepare__ returned, if any
    // (EnumDict); rides the class frame for __setitem__ routing.
    let mut prepared_inst: Option<Value> = None;
    {
        let effective_meta: Option<Arc<TypeRef>> = match &metaclass_v {
            Some(m) => base_type_ref(interp, m)?,
            None => {
                let mut found: Option<Arc<TypeRef>> = None;
                for b in &bases_v {
                    if let Some(t) = base_type_ref(interp, b)? {
                        let bm = t
                            .metaclass
                            .read()
                            .unwrap_or_else(|p| p.into_inner())
                            .clone();
                        if let Some(m) = bm {
                            match &found {
                                None => found = Some(m),
                                Some(cur) => {
                                    if !Arc::ptr_eq(cur, &m) && m.is_subclass(cur) {
                                        found = Some(m);
                                    }
                                }
                            }
                        }
                    }
                }
                found
            }
        };
        if let Some(meta) = &effective_meta {
            if let Some((prep, _)) = meta.lookup_with_owner("__prepare__") {
                // 02.03b: enum.EnumType.__prepare__ is a @classmethod — the
                // stored entry is a descriptor, not a bare function. Unwrap
                // classmethod to a cls-bound callable; plain functions pass.
                let prep_fn = match &prep {
                    Value::Obj(o)
                        if o.kind == ap_obj::ObjKind::Descriptor
                            && matches!(
                                o.descr_kind
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .as_deref(),
                                Some("classmethod")
                            ) =>
                    {
                        o.func.lock().unwrap_or_else(|p| p.into_inner()).clone()
                    }
                    _ => {
                        if is_user_function(&prep) {
                            Some(prep.clone())
                        } else {
                            None
                        }
                    }
                };
                if let Some(prep_fn) = prep_fn {
                    let meta_cls_v = class_value_for(meta);
                    let prepared = call_value(
                        interp,
                        &module_frame(interp),
                        &prep_fn,
                        &[
                            meta_cls_v,
                            Value::Str(PyString::new(c.name.clone())),
                            Value::Tuple(Gc::new(Tuple(bases_v.to_vec()))),
                        ],
                        &class_kwargs
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect::<Vec<_>>(),
                    )?;
                    match prepared {
                        Value::Dict(d) => ns = d.clone(),
                        // 02.03b: EnumDict (a dict subclass) instantiates as
                        // a dict-backed user instance. The BACKING dict is
                        // the class-body namespace (reads hit it directly);
                        // the instance rides the frame so STORES route
                        // through its __setitem__ (member tracking).
                        Value::Obj(io) if io.kind == ap_obj::ObjKind::UserInstance => {
                            if let Some(backing) =
                                crate::classes::dict_backing(&Value::Obj(io.clone()))
                            {
                                ns = backing;
                                prepared_inst = Some(Value::Obj(io.clone()));
                            } else {
                                for (k, v) in
                                    io.attrs.lock().unwrap_or_else(|p| p.into_inner()).items()
                                {
                                    let _ = ns.set(k, v);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    let mut class_frame_val = Frame::new_class(frame, ns.clone());
    // 02.04 closure fix: the class-body frame must carry the compile-time
    // scope prefix ("C") so methods register as "C.<locals>.m" — exactly the
    // lowering's scope keys (open_scope pushes the class name, then
    // <locals> for functions). Without it, method frames get ".<locals>.m"
    // (leading dot, no class segment), scope_of misses, and nested defs in
    // methods lose their free-variable cells (argparse's
    // _metavar_formatter is the canonical victim).
    // NOTE(02.04 diagnosis, prior agent): a bare scope_path = c.name broke
    // enum.EnumType.__new__'s locals; that failure mode was the missing
    // parent-path JOIN (module-level classes have an empty parent, so the
    // bare name happened to match there) — the real delta is tested by the
    // metaclass/enum differential suites below.
    // s013/s024 closure fix: the lowering's open_scope pushes "<locals>"
    // between a FUNCTION parent and the class name (outer.<locals>.L), and
    // again for methods (outer.<locals>.L.<locals>.get). The old join here
    // produced "outer.L" — the method's scope_of missed, its frees never
    // wired, and every closure read in a class-body def died NameError
    // (functools.cmp_to_key's K.__lt__, enum member __str__).
    class_frame_val.scope_path = if frame.scope_path.is_empty() {
        c.name.clone()
    } else {
        format!("{}.<locals>.{}", frame.scope_path, c.name)
    };
    // gh #265 / gc018: the class-body frame also carries the TRUE dotted
    // qualname chain (Outer.Inner) — the scope_path above embeds <locals>
    // between class components (required for scope_of matching against the
    // lowerer's scope keys) but CPython's __qualname__ chain has none.
    // Nested class-body defs join frame.qualname (Stmt::LocalDef) instead of
    // the scope_path so method/`__del__` qualnames match CPython byte-exact.
    class_frame_val.qualname = if frame.qualname.is_empty() || frame.qualname == "<module>" {
        c.name.clone()
    } else if frame.class_ns.is_some() {
        // Enclosing CLASS body: dotted chain, no <locals> (Outer.Inner).
        format!("{}.{}", frame.qualname, c.name)
    } else if frame.is_module || frame.qualname.starts_with("<") {
        c.name.clone()
    } else {
        // gh #469(c): enclosing FUNCTION: the qualname chain carries the
        // <locals> marker (i.<locals>.P) so methods defined in the body
        // join the full chain (i.<locals>.P.m).
        qualname_for(frame, &c.name)
    };
    class_frame_val.class_ns_inst = prepared_inst.clone();
    let class_frame = Arc::new(class_frame_val);
    // T1-d: CPython class namespaces carry __module__ (NamedTupleMeta reads
    // ns['__module__'] at class creation).
    if class_frame
        .class_ns
        .as_ref()
        .map(|ns| ns.get(&Value::Str(PyString::new("__module__"))).is_none())
        .unwrap_or(false)
    {
        let modname = frame
            .globals
            .get(&Value::Str(PyString::new("__name__")))
            .unwrap_or_else(|| Value::Str(PyString::new(ap_obj::MODULE_NAME)));
        if let Some(ns) = &class_frame.class_ns {
            let _ = ns.set(Value::Str(PyString::new("__module__")), modname);
        }
    }
    // Wave-104: publish the class ns for 1-arg exec() inside the class body
    // (twisted insults.py `exec(ch + " = _makeSimple(ch, fName)")`).
    // 02.09a P3: storage in the RuntimeState table (see current_class_ns).
    {
        use crate::runtime_state as rs;
        rs::with_active_mut(rs::CURRENT_CLASS_NS_T_acc(), |c| *c = Some(ns.clone()));
    }
    // gh #379: CPython binds the class-body DOCSTRING (first statement is a
    // bare string constant) to `ns["__doc__"]` BEFORE the body runs —
    // email/_policybase.py's @_{extend,append}_docstrings decorators read
    // `attr.__doc__` on every class-dict value (incl. `HeaderRegistry()`
    // instances) and EmailPolicy's `"""+` marker docstring; with the entry
    // missing, instance __doc__ reads AttributeError'd and the whole
    // email.policy import died. Stmt::Line markers interleave — scan past
    // them (same shape as the function __doc__ mint in interp.rs).
    {
        let doc = c.body.iter().find_map(|st| match st {
            ap_ir::Stmt::ExprStmt(ap_ir::Expr::LitStr(s)) => Some(s.clone()),
            _ => None,
        });
        if let Some(doc) = doc {
            if ns.get(&Value::Str(PyString::new("__doc__"))).is_none() {
                let _ = ns.set(
                    Value::Str(PyString::new("__doc__")),
                    Value::Str(PyString::new(doc)),
                );
            }
        }
    }
    let body_res = exec_block(interp, &class_frame, &c.body, reg);
    {
        use crate::runtime_state as rs;
        rs::with_active_mut(rs::CURRENT_CLASS_NS_T_acc(), |c| *c = None);
    }
    body_res?;

    // W110-5 fix (CPython private-name mangling): class-body names of the
    // form `__x` (2+ leading underscores, at most 1 trailing) are stored
    // MANGLED (`_<ClassName>__x`) by CPython. asyncio's Future relies on
    // it: `__asyncio_awaited_by = None` in the class body must be readable
    // as `fut._Future__asyncio_awaited_by` (future_add_to_awaited_by). We
    // keep the UNMANGLED key too (existing readers/behavior intact) and add
    // the mangled alias for each eligible name.
    {
        let cls_name = c.name.as_str();
        let mut aliases: Vec<(String, Value)> = Vec::new();
        for (k, v) in ns.items() {
            let name = match &k {
                Value::Str(s) => s.as_str().to_string(),
                _ => continue,
            };
            // Mangling rule: starts with "__", does NOT start with "___"?
            // CPython: strips at most ONE leading underscore for the count;
            // names with 2+ leading underscores and NOT ending with 2+
            // underscores are mangled. `__x__` (dunder) is exempt.
            if !name.starts_with("__") || name.starts_with("___") {
                continue;
            }
            if name.ends_with("__") {
                continue;
            }
            let mangled = format!("_{}{}", cls_name, name);
            aliases.push((mangled, v.clone()));
        }
        for (mangled, v) in aliases {
            if ns
                .get(&Value::Str(PyString::new(mangled.clone())))
                .is_none()
            {
                let _ = ns.set(Value::Str(PyString::new(mangled)), v);
            }
        }
    }

    // gh #464: __orig_bases__ park (CPython __build_class__, general
    // mechanism — NOT TypedDict-specific). When __mro_entries__
    // substitution rewrote any base, the RAW statement bases are written
    // into the class namespace AFTER the body ran and BEFORE the
    // metaclass is called; type.__new__ then carries them into the class
    // dict, and typing's metaclass guards (`if not hasattr(...)`) correctly
    // decline to overwrite. Shapes with NO substitution (plain heap-class
    // bases) park nothing — CPython's `if (bases != orig_bases)` guard —
    // which is why plain `class C(Base)` only carries __orig_bases__ when
    // the metaclass itself supplies it (TypedDict) or never (plain type).
    if bases_replaced {
        let _ = ns.set(
            Value::Str(PyString::new("__orig_bases__")),
            Value::Tuple(Gc::new(Tuple(statement_bases.clone()))),
        );
    }

    // gh #569 family 4 (Generic __parameters__): CPython Generic.__init_
    // subclasses carry __parameters__ = the TypeVars from the Generic[...]
    // subscript bases (each _GenericAlias base contributes its __args__).
    // Ours parked __orig_bases__ but never derived __parameters__, so
    // G2.__parameters__ AttributeError'd. Only when an alias base exists.
    {
        let mut params: Vec<Value> = Vec::new();
        for b in &statement_bases {
            if let Some(Value::Obj(bo)) = Some(b) {
                if let Some(Value::Tuple(args)) = bo
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__args__")))
                {
                    params.extend(args.0.iter().cloned());
                }
            }
        }
        if !params.is_empty() {
            let _ = ns.set(
                Value::Str(PyString::new("__parameters__")),
                Value::Tuple(Gc::new(Tuple(params))),
            );
        }
    }

    // 3. Resolve base TypeRefs (S-03-1: `class A:` == `class A(object):`).
    let mut base_types: Vec<Arc<TypeRef>> = Vec::new();
    for b in &bases_v {
        match base_type_ref(interp, b)? {
            Some(t) => base_types.push(t),
            None => {
                return Err(raise(
                    "TypeError",
                    format!("bases must be types, not '{}'", b.type_name()),
                ));
            }
        }
    }
    // 02.04a fix pass: the ORIGINAL bases go to the metaclass __new__
    // (CPython semantics: class Enum(metaclass=EnumType) passes () — enum's
    // _get_mixins_ special-cases empty bases; a synthesized object base
    // breaks it).
    let original_bases_v: Vec<Value> = bases_v.clone();
    if base_types.is_empty() {
        base_types.push(object_class(interp));
    }

    // 4. Metaclass resolution (S-03-2). CPython algorithm (type.__new__):
    // the winner is the MOST DERIVED among {explicit metaclass} ∪
    // {type(base) for each base}; the candidates must form a
    // (non-strict) subclass chain or the conflict TypeError fires. The
    // explicit kwarg does NOT win automatically — c032: class C1(PB,
    // metaclass=MA) with PB carried by MB (a subclass of MA) resolves to
    // MB.
    let _resolved_meta: Option<Arc<TypeRef>> = {
        let explicit: Option<Arc<TypeRef>> = match &metaclass_v {
            Some(m) => Some(
                base_type_ref(interp, m)?
                    .ok_or_else(|| raise("TypeError", "metaclass must be a type"))?,
            ),
            None => None,
        };
        // c032: a metaclass must be a CLASS WHOSE TYPE IS TYPE (CPython
        // isinstance(metaclass, type)) — i.e. its MRO contains `type`. A
        // plain class (NotAMeta) is NOT a metaclass: CPython CALLS it with
        // (name, bases, dict) as a plain callable and binds the result
        // ("NotAMeta() takes no arguments" when the signature rejects).
        let explicit_usable = match (&metaclass_v, &explicit) {
            (Some(mv), Some(mt)) => {
                let _ = mv;
                mt.is_subclass(&type_class(interp))
            }
            _ => true,
        };
        if !explicit_usable {
            // Non-type metaclass: call it as a plain callable with the
            // standard (name, bases, ns) shape and bind the result as the
            // class value (the meta-new path below consumes it via the
            // UserClass arm; non-class results bind verbatim downstream).
            let meta_v = metaclass_v.clone().unwrap();
            let ns_v = prepared_inst.clone().unwrap_or(Value::Dict(ns.clone()));
            let name_v = Value::Str(PyString::new(c.name.clone()));
            let bases_vv = Value::Tuple(Gc::new(Tuple(original_bases_v.clone())));
            let created = call_value(
                interp,
                &module_frame(interp),
                &meta_v,
                &[name_v, bases_vv, ns_v],
                &class_kwargs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Vec<_>>(),
            )?;
            return Ok(created);
        }
        let mut best: Option<Arc<TypeRef>> = explicit;
        for b in &base_types {
            let bm = b
                .metaclass
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .or_else(|| Some(type_class(interp)));
            match (&best, bm) {
                (None, Some(m)) => best = Some(m),
                (Some(cur), Some(m)) => {
                    if !Arc::ptr_eq(cur, &m) {
                        if m.is_subclass(cur) {
                            best = Some(m);
                        } else if !cur.is_subclass(&m) {
                            return Err(raise(
                                "TypeError",
                                "metaclass conflict: the metaclass of a derived class must be a (non-strict) subclass of the metaclasses of all its bases",
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        best
    };

    // 5. __slots__ validation (S-03-13/14). A bare string is ONE slot.
    let slots: Option<Vec<String>> = match ns.get(&Value::Str(PyString::new("__slots__"))) {
        Some(v) => {
            let names: Vec<String> = match &v {
                Value::Str(s) => vec![s.as_str().to_string()],
                Value::List(l) => string_items(l)?,
                Value::Tuple(t) => {
                    let mut out = Vec::new();
                    for e in &t.0 {
                        match e {
                            Value::Str(s) => out.push(s.as_str().to_string()),
                            other => {
                                return Err(raise(
                                    "TypeError",
                                    format!(
                                        "__slots__ items must be strings, not '{}'",
                                        other.type_name()
                                    ),
                                ));
                            }
                        }
                    }
                    out
                }
                Value::None => vec![],
                // gh #382 residual 4 (fix-stdlib-sweep2 ruling): CPython
                // accepts ANY iterable for __slots__ — a dict iterates its
                // KEYS (statistics.py NormalDist declares
                // `__slots__ = {'_mu': 'doc', '_sigma': 'doc'}`, 3.14 slot
                // docstrings). Values are ignored by type.__new__.
                Value::Dict(d) => {
                    let mut out = Vec::new();
                    for (k, _) in d.items() {
                        match k {
                            Value::Str(sk) => out.push(sk.as_str().to_string()),
                            other => {
                                return Err(raise(
                                    "TypeError",
                                    format!(
                                        "__slots__ items must be strings, not '{}'",
                                        other.type_name()
                                    ),
                                ));
                            }
                        }
                    }
                    out
                }
                other => {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "__slots__ must be a non-empty iterable, not '{}'",
                            other.type_name()
                        ),
                    ));
                }
            };
            for s in &names {
                if s == "__dict__" {
                    continue;
                }
                // Issue #20 follow-up (T3 S2.5): CPython performs the
                // slots-vs-class-var validation inside type.__new__ — AFTER
                // the metaclass __new__ ran (pydantic's ModelMetaclass pops
                // __pydantic_fields_set__/__extra__/__private__ from the
                // namespace in its no-bases branch BEFORE super().__new__).
                // Checking HERE (pre-metaclass) rejects the BaseModel body
                // CPython accepts. When a user metaclass __new__ drives
                // creation (checked again at step 6b), defer the validation
                // to builtin_type_new (builtins.rs), which sees the FINAL
                // namespace.
                let has_user_meta_new = _resolved_meta
                    .as_ref()
                    .map(|m| {
                        m.lookup("__new__").is_some_and(|f| {
                            matches!(&f, Value::Obj(fo) if fo.kind == ap_obj::ObjKind::Function)
                        })
                    })
                    .unwrap_or(false);
                if has_user_meta_new {
                    continue;
                }
                if ns.contains(&Value::Str(PyString::new(s.clone()))) {
                    return Err(raise(
                        "ValueError",
                        format!("'{s}' in __slots__ conflicts with class variable"),
                    ));
                }
            }
            Some(names)
        }
        None => None,
    };

    // 6. Create (C3 MRO inside; byte-exact errors, S-03-15/16).
    let qualname = qualname_for(frame, &c.name);
    let flags = TypeFlags {
        slots,
        is_exception: base_types.iter().any(|t| t.flags.is_exception),
        builtin_exc: false,
    };
    // 6b. 02.04a (interp bug #17): a USER metaclass __new__ drives creation
    // (ABCMeta.__new__ seeds _abc_cache/_abc_registry; EnumType.__new__
    // converts members). Call it as meta.__new__(meta, name, bases, ns);
    // its super().__new__ lands in builtin type.__new__ (bug #17 impl).
    let meta_new_f: Option<Value> = _resolved_meta
        .as_ref()
        .and_then(|meta| meta.lookup_with_owner("__new__"))
        .map(|(f, _)| f)
        .filter(is_user_function);
    // 02.03b: the owner of the inherited __new__ (CPython zero-arg super()
    // starts at the DEFINING class — the __class__ cell — not at the class
    // the method was reached through). class M2(Meta) with class
    // C(metaclass=M2): resolved meta = M2 but __new__ is defined on Meta;
    // staging start=M2 made super().__new__ re-bind Meta.__new__ to M2
    // (5 positional args -> "takes 4 but 5 given"). start=Meta lands the
    // scan on type.__new__ (unbound builtin), per CPython.
    let meta_new_owner: Option<Arc<TypeRef>> = _resolved_meta
        .as_ref()
        .and_then(|meta| meta.lookup_with_owner("__new__"))
        .and_then(|(_, owner)| {
            if owner.name != _resolved_meta.as_ref().unwrap().name {
                Some(owner)
            } else {
                None
            }
        });
    {
        use crate::runtime_state as rs;
        rs::with_active_mut(rs::CLASS_KWARGS_T_acc(), |c| *c = class_kwargs.clone());
    }
    let t = if let Some(f) = meta_new_f {
        // 02.03b: when __prepare__ returned a dict-subclass instance
        // (EnumDict), the metaclass __new__ receives THE INSTANCE — its
        // attribute surface (_member_names etc.) is what EnumType.__new__
        // reads; the class payload comes from its backing dict.
        let ns_v = prepared_inst.clone().unwrap_or(Value::Dict(ns.clone()));
        let name_v = Value::Str(PyString::new(c.name.clone()));
        let bases_v = Value::Tuple(Gc::new(Tuple(original_bases_v.clone())));
        // T1-d fix: cached VALUE (make_class_value overwrote the
        // metaclass's cached class_value → identity broke).
        let meta_v = _resolved_meta
            .as_ref()
            .map(class_value_for_public)
            .unwrap_or_else(|| Value::None);
        // Zero-arg super() inside the metaclass __new__ body needs the
        // method context. 02.03b: route through the BoundMethod channel
        // (bind_function_owned + the BoundMethod call arm stages the ctx
        // with the DEFINING class as start) — a manual pending_super_ctx
        // stage here was being consumed by an inner plain-fn call's
        // take(), leaving super() inside EnumType.__new__ contextless.
        let start_owner = meta_new_owner
            .clone()
            .unwrap_or_else(|| _resolved_meta.clone().unwrap());
        let bound_f = bind_function_owned(&f, meta_v.clone(), Some(&start_owner));
        let created = call_value(
            interp,
            &module_frame(interp),
            &bound_f,
            &[name_v, bases_v, ns_v],
            &class_kwargs
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<Vec<_>>(),
        );
        let created = created?;
        // 02.03b-fix: the metaclass __new__ CONSUMED the class kwargs
        // (boundary=... etc are its named params; CPython EnumType pops
        // them before super().__new__ — __init_subclass__ sees the EMPTY
        // remainder). type.__new__-level rejections (mk.py's Meta
        // forwarding **kw) surface through builtin_type_new's kwargs arm.
        {
            use crate::runtime_state as rs;
            rs::with_active_mut(rs::CLASS_KWARGS_T_acc(), |c| c.clear());
        }
        match created {
            Value::Obj(ref o) if o.kind == ap_obj::ObjKind::UserClass => {
                let t = o
                    .class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                    .ok_or_else(|| raise("SystemError", "created class without payload"))?;
                t
            }
            other => {
                return Err(raise(
                    "TypeError",
                    format!(
                        "{}.__new__ should create an instance, not '{}'",
                        _resolved_meta
                            .as_ref()
                            .map(|m| m.name.clone())
                            .unwrap_or_default(),
                        other.type_name()
                    ),
                ));
            }
        }
    } else {
        // T2 (pluggy varnames heuristic): CPython's type.__new__ rewrites
        // the __qualname__ of every plain function in the class namespace to
        // "<Class>.<name>" — class-body ALIASES (`rep2 = rep`) share the
        // function object and must be requalified too. pluggy's bound-method
        // detection keys on the dotted qualname.
        {
            let mut keys: Vec<Value> = Vec::new();
            for (k, v) in ns.items() {
                if let Value::Obj(fo) = v {
                    if fo.kind == ap_obj::ObjKind::Function {
                        let dotted = fo
                            .attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get(&Value::Str(PyString::new("__qualname__")))
                            .map(|q| match q {
                                Value::Str(s) => s.as_str().contains('.'),
                                _ => false,
                            })
                            .unwrap_or(false);
                        if !dotted {
                            keys.push(k.clone());
                        }
                    }
                }
            }
            for k in keys {
                if let Some(Value::Obj(fo)) = ns.get(&k) {
                    let fname = fo.name.clone();
                    let _ = fo.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        Value::Str(PyString::new("__qualname__")),
                        // gh #469(c): prefix with the class's DOTTED chain
                        // (qualname, not c.name) so methods of a function-
                        // local class carry "i.<locals>.P.m" (CPython
                        // type_new's concat_class_qualname shape).
                        Value::Str(PyString::new(format!("{}.{}", qualname, fname))),
                    );
                }
            }
        }
        let t = TypeObject::create(
            c.name.clone(),
            qualname,
            base_types.clone(),
            ns.clone(),
            flags,
            None,
        )
        .map_err(|e| {
            if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::MroDbg) {
                let bn: Vec<String> = bases_v
                    .iter()
                    .map(|b| match b {
                        Value::Obj(bo) => format!("{}({:?})", bo.name, bo.kind),
                        other => other.type_name().to_string(),
                    })
                    .collect();
                eprintln!("[MRODBG-CLS] class={} bases={:?}", c.name, bn);
            }
            raise("TypeError", ap_obj::classes::mro_error_message(&e))
        })?;
        // gh #569 family 7 (hash None-slot, implicit half): CPython
        // type.__new__ sets __hash__ = None when __eq__ is defined in the
        // class body WITHOUT __hash__ (slot inheritance: the implicit
        // None lives IN THE CLASS DICT). The ns variable here is the SAME
        // dict the class carries, so park the None row when the body has
        // __eq__ but no __hash__ of its own.
        {
            let has_own = |k: &str| ns.get_str(k).is_some();
            if has_own("__eq__") && !has_own("__hash__") {
                let _ = t
                    .dict
                    .set(Value::Str(PyString::new("__hash__")), Value::None);
            }
        }
        // T1-d: propagate the builtin-base marker — a class deriving from a
        // tuple/list/set/str subclass (directly via 3-arg type() or a class
        // stmt) keeps the backing-builtin construction semantics.
        for bt in &base_types {
            if let Some(Value::Str(b)) = bt
                .dict
                .get(&Value::Str(PyString::new("__ap_builtin_base__")))
            {
                let _ = t.dict.set(
                    Value::Str(PyString::new("__ap_builtin_base__")),
                    Value::Str(b.clone()),
                );
                break;
            }
        }
        // T2 (pytest capture EncodedFile(io.TextIOWrapper)): propagate the
        // stream-base marker so instantiate() routes construction through
        // the native stream ctor.
        for bt in &base_types {
            if let Some(Value::Str(b)) = bt
                .dict
                .get(&Value::Str(PyString::new("__ap_stream_base__")))
            {
                let _ = t.dict.set(
                    Value::Str(PyString::new("__ap_stream_base__")),
                    Value::Str(b.clone()),
                );
                break;
            }
            let bname = bt.name.clone();
            if matches!(
                bname.as_str(),
                "TextIOWrapper"
                    | "BytesIO"
                    | "StringIO"
                    | "BufferedReader"
                    | "BufferedWriter"
                    | "FileIO"
            ) {
                let _ = t.dict.set(
                    Value::Str(PyString::new("__ap_stream_base__")),
                    Value::Str(PyString::new(bname)),
                );
                break;
            }
        }
        // The RESOLVED metaclass rides the payload (type(C), meta hook lookup).
        *(t.metaclass.write().unwrap_or_else(|p| p.into_inner())) = _resolved_meta.clone();
        t
    };
    // T2 (pluggy varnames): the class-body __qualname__ rewrite must cover
    // BOTH creation paths (Session has a Python metaclass → meta-new path).
    // The class dict IS the live namespace; requalify undotted functions.
    {
        let mut keys: Vec<Value> = Vec::new();
        for (k, v) in t.dict.items() {
            if let Value::Obj(fo) = v {
                if fo.kind == ap_obj::ObjKind::Function {
                    let dotted = fo
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("__qualname__")))
                        .map(|q| match q {
                            Value::Str(s) => s.as_str().contains('.'),
                            _ => false,
                        })
                        .unwrap_or(false);
                    if !dotted {
                        keys.push(k.clone());
                    }
                }
            }
        }
        for k in keys {
            if let Some(Value::Obj(fo)) = t.dict.get(&k) {
                let fname = fo.name.clone();
                let _ = fo.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                    Value::Str(PyString::new("__qualname__")),
                    Value::Str(PyString::new(format!("{}.{}", t.name, fname))),
                );
            }
        }
    }
    // 02.04a fix pass: the creating metaclass rides the payload in BOTH
    // creation paths (the else branch set it inline; the meta __new__ path
    // left it None, breaking isinstance(C, EnumType)-style checks and any
    // metaclass hook dispatch on the new class).
    if t.metaclass
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .is_none()
    {
        if let Some(meta) = &_resolved_meta {
            *(t.metaclass.write().unwrap_or_else(|p| p.into_inner())) = Some(meta.clone());
        }
    }
    // Class-1b (gh #327): the _collections_abc-backed stub-class NAMES
    // minted as VENDORED user classes (collections.ChainMap/UserDict/
    // UserList/UserString — v0 dict/list/str bases resolve metaclass
    // `type`) carry the ABCMeta flavor in CPython. When the resolved
    // metaclass is the plain `type` payload, install the ABCMeta flavor
    // so type(C).__name__ / C.__class__ answer ABCMeta the CPython way.
    // Bases/behavior stay untouched (dict-subclass v0 semantics intact).
    {
        let meta_is_plain = t
            .metaclass
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .map(|m| m.name == "type")
            .unwrap_or(true);
        if meta_is_plain
            && crate::builtins::ABC_META_FLAVORED_REPR
                .iter()
                .any(|(n, _)| *n == t.name.as_str())
        {
            *(t.metaclass.write().unwrap_or_else(|p| p.into_inner())) =
                Some(crate::builtins::abcmeta_class(interp));
        }
    }
    let class_v = ap_obj::classes::make_class_value(t.clone());

    // Module marker: builtin exceptions report "builtins" (e010); user
    // classes "__main__" (S-03-04). 02.08-full p2: stdlib-exception classes
    // report their home module (re.error.__module__ == 're').
    // 02.08-c: prefer the DEFINING frame's __name__ (CPython: a class
    // defined in module M reports __module__ == M; enum.global_enum's
    // sys.modules[cls.__module__].__dict__.update depends on it). Builtin
    // exceptions keep their pinned home modules.
    // gh #500: an EXPLICIT class-body `__module__ = "..."` assignment is
    // CPython-authoritative (zoneinfo._zoneinfo.ZoneInfo sets
    // __module__ = "zoneinfo" in its class body while living in the
    // zoneinfo._zoneinfo module) — stamp the defining-module default ONLY
    // when the body left no explicit value.
    let module_name: String = if t.flags.builtin_exc {
        match t.name.as_str() {
            "PatternError" => "re".to_string(),
            "JSONDecodeError" => "json".to_string(),
            _ => "builtins".to_string(),
        }
    } else {
        match t.dict.get(&Value::Str(PyString::new("__module__"))) {
            Some(Value::Str(explicit)) => explicit.as_str().to_string(),
            _ => match frame.globals.get(&Value::Str(PyString::new("__name__"))) {
                Some(Value::Str(modn)) => modn.as_str().to_string(),
                _ => ap_obj::MODULE_NAME.to_string(),
            },
        }
    };
    if t.dict
        .get(&Value::Str(PyString::new("__module__")))
        .is_none()
    {
        let _ = t.dict.set(
            Value::Str(PyString::new("__module__")),
            Value::Str(PyString::new(module_name.clone())),
        );
    }

    // gh #348 deep band (PEP 649): a class WITH annotations synthesizes its
    // __annotate__ marker into the class DICT (CPython 3.14: every
    // annotated class carries a real def in its tp_dict; probe cls4/cls6 —
    // C.__annotate__ answers kind `function`, __qualname__
    // "C.__annotate__", __module__ the defining module, signature
    // "(format, /)"). Classes WITHOUT annotations carry NONE (cls5: D/
    // object/int answer nothing). The marker is a BuiltinFn bound to the
    // class VALUE via slice_parts[0] (the __ap_fn_annotate__ dispatch reads
    // __annotations__ off its receiver); the face rows (kind/name/qualname/
    // repr/dir) come from annotate_marker.rs, with the QUALNAME stamped at
    // mint (f"<name>.__annotate__" — per-class, unlike the shared fn face).
    // Function-scope plain functions with NO annotations carry __annotate__
    // in CPython too, but our marker-with-attrs mint per zero-annotation
    // def is deferred (kept open with the issue).
    if t.dict
        .get(&Value::Str(PyString::new("__annotations__")))
        .is_some()
    {
        let marker = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "__ap_fn_annotate__");
        {
            let mut parts = marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
            if parts.is_empty() {
                parts.push(class_v.clone());
            }
        }
        {
            let mut am = marker.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let _ = am.set(
                Value::Str(PyString::new("__qualname__")),
                Value::Str(PyString::new(format!(
                    "{}.{}.__annotate__",
                    module_name.clone(),
                    c.name
                ))),
            );
            let _ = am.set(
                Value::Str(PyString::new("__module__")),
                Value::Str(PyString::new(module_name.clone())),
            );
        }
        let _ = t.dict.set(
            Value::Str(PyString::new("__annotate__")),
            Value::Obj(marker),
        );
    }
    // Slot members become member descriptors on the class (S-03-13:
    // data descriptors; type(A.__dict__["x"]).__name__ is member_descriptor).
    if let Some(slots) = &t.flags.slots {
        for sname in slots {
            if sname == "__dict__" {
                continue;
            }
            let d = ap_obj::PyObject::new(ap_obj::ObjKind::Descriptor, "member_descriptor");
            *d.descr_kind.lock().unwrap_or_else(|p| p.into_inner()) = Some("member".to_string());
            let _ = t
                .dict
                .set(Value::Str(PyString::new(sname.clone())), Value::Obj(d));
        }
    }

    // 7. Hooks: __set_name__ on ns descriptors, then the parent's
    //    __init_subclass__ with the class kwargs (S-03-27/29 order).
    //    04.01: search the hook across ALL bases' MROs — typing.py's
    //    _SpecialGenericAlias(_NotIterable, _BaseGenericAlias, _root=True)
    //    carries the hook on _Final, reached only through the SECOND base.
    // 02.05b (audit row 11): metaclass hooks may mutate the class surface
    // from user code (`cls.__protocol_attrs__ = ...` in
    // Protocol.__init_subclass__); those writes already route through
    // attr_set_protocol's UserClass arm (above), which bumps both counters.
    // The hook DISPATCH itself is recorded here so the audit row's
    // "affected type" claim stays checkable: the affected type is `cls`
    // (this class), and its counters were seeded fresh this creation.
    run_set_name_hooks(interp, &class_v, &t)?;
    let hook_owner: Option<(Value, String)> = base_types.iter().find_map(|b| {
        b.lookup_with_owner("__init_subclass__")
            .filter(|(_f, owner)| owner.name != "object")
            .map(|(_f, owner)| {
                (
                    attr_on_class_raw(b, "__init_subclass__"),
                    owner.name.clone(),
                )
            })
    });
    if let Some(parent) = base_types.first() {
        let kwargs: Vec<(String, Value)> = {
            use crate::runtime_state as rs;
            rs::with_active(rs::CLASS_KWARGS_T_acc(), |c| c.clone())
        };
        let has_user_hook = hook_owner.is_some();
        if !kwargs.is_empty() && !has_user_hook {
            // CPython (probed 3.14): object.__init_subclass__ rejects
            // class kwargs with the pinned TypeError.
            return Err(raise(
                "TypeError",
                format!("{}.__init_subclass__() takes no keyword arguments", c.name),
            ));
        }
        if hook_owner.is_some() {
            // Bind the parent's hook as an implicit classmethod of cls.
            // A USER def __init_subclass__(cls, ...) is stored as a raw
            // function (CPython wraps it implicitly) — bind cls here.
            let hook = hook_owner
                .as_ref()
                .map(|(h, _)| h.clone())
                .unwrap_or_else(|| attr_on_class_raw(parent, "__init_subclass__"));
            let hook_bound = if matches!(&hook, Value::Obj(o) if o.kind == ap_obj::ObjKind::Function)
            {
                bind_function(&hook, class_v.clone())
            } else {
                hook
            };
            let f = unwrap_classmethod(&hook_bound, class_v.clone());
            // T1 (scrapy fix pass): the user hook runs on EVERY subclass
            // creation (CPython calls __init_subclass__ unconditionally);
            // kwargs (if any) ride along. The old code only invoked it when
            // class kwargs were present, so plain `class B(A)` never ran
            // A.__init_subclass__ (typing's Protocol machinery needs it).
            // The DEFAULT hook (object.__init_subclass__) rejects kwargs
            // with the pinned text (S-03-29); user overrides consume them.
            let kwargs = {
                use crate::runtime_state as rs;
                rs::with_active(rs::CLASS_KWARGS_T_acc(), |c| c.clone())
            };
            // T1 (scrapy fix pass): stage the classmethod super context so
            // zero-arg super() inside the hook resolves (typing:
            // super().__init_subclass__() in Protocol.__init_subclass__).
            if let Some(parent_t) = base_types.first() {
                interp.set_pending_super(((parent_t.clone(), class_v.clone(), true)));
            }
            call_value(
                interp,
                &module_frame(interp),
                &f,
                &[],
                &kwargs
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Vec<_>>(),
            )?;
        }
    }

    // T1 (scrapy fix pass): invoke the user metaclass __init__ (CPython calls
    // type.__new__ -> metaclass __init__(cls, name, bases, dict, **kwds)
    // during class creation; typing's _ProtocolMeta.__init__ sets
    // cls.__protocol_attrs__ here).
    //
    // Bug fix (2026-11-06 static-growth audit, correctness bug 1): the
    // class kwargs must be captured BEFORE the CLASS_KWARGS clear below —
    // the old order cleared the thread-local first, so the metaclass
    // __init__ always observed EMPTY kwargs (CPython passes the full
    // class-statement kwargs here; repro meta_kwargs6: CPython
    // [('Thing', {'flag': 7})], ours [('Thing', {})]).
    let meta_init_kwargs: Vec<(String, Value)> = {
        use crate::runtime_state as rs;
        rs::with_active(rs::CLASS_KWARGS_T_acc(), |c| c.clone())
    };
    {
        use crate::runtime_state as rs;
        rs::with_active_mut(rs::CLASS_KWARGS_T_acc(), |c| c.clear());
    }
    {
        let meta = t
            .metaclass
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(mt) = meta {
            if mt.name != "type" {
                if let Some((minit, minit_owner)) = mt.lookup_with_owner("__init__") {
                    let kwargs: Vec<(String, Value)> = meta_init_kwargs.clone();
                    // Stage the super context: zero-arg super() inside the
                    // metaclass __init__ (typing: super().__init__()).
                    interp.set_pending_super(((minit_owner, class_v.clone(), true)));
                    let _ = call_value(
                        interp,
                        &module_frame(interp),
                        &minit,
                        &[
                            class_v.clone(),
                            Value::Str(PyString::new(c.name.clone())),
                            Value::Tuple(Gc::new(Tuple(
                                base_types.iter().map(class_value_for_public).collect(),
                            ))),
                            Value::Dict(t.dict.clone()),
                        ],
                        &kwargs,
                    );
                }
            }
        }
    }

    // 8. Register user-subclass edges (for __subclasses__).
    for b in &base_types {
        interp
            .user_subclasses
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push((c.name.clone(), b.name.clone()));
    }
    interp
        .user_class_values
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(c.name.clone(), class_v.clone());

    // 9. Seed the __class__ cell for zero-arg super() (S-03-17): every
    //    method defined in this body reads __class__ from its closure.
    crate::interp::seed_class_cell(interp, &class_frame, &class_v);

    // 10. Bind the class name in the enclosing scope (S-03-1).
    // 02.03b: class decorators apply bottom-up (S-02-7 applies to class
    // defs) — enum.py's @_simple_enum(StrEnum) converts a plain class by
    // re-creating it through 3-arg type(); dropping decorators silently
    // left EnumCheck with no members.
    let mut bound_v = class_v.clone();
    for d in c.decorators.iter().rev() {
        let df = eval_expr(interp, frame, d, reg)?;
        bound_v = call_value(interp, &module_frame(interp), &df, &[bound_v], &[])?;
    }
    store_name(interp, frame, bind_name, bound_v, reg)?;
    // 02.08-c: a class defined in module M reports __module__ == M (CPython
    // semantics; enum.global_enum's
    // `sys.modules[cls.__module__].__dict__.update(cls.__members__)` depends
    // on it). Take __name__ from the DEFINING frame's globals — the class
    // body's own ns may not carry it.
    if t.dict
        .get(&Value::Str(PyString::new("__module__")))
        .is_none()
    {
        if let Some(Value::Str(modn)) = frame.globals.get(&Value::Str(PyString::new("__name__"))) {
            let _ = t.dict.set(
                Value::Str(PyString::new("__module__")),
                Value::Str(PyString::new(modn.as_str().to_string())),
            );
        }
    }
    Ok(class_v)
}

/// 02.03b-fix: class kwargs are present when the class statement carried
/// keyword arguments (class A(metaclass=M, foo=1)).
#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn class_kwargs_present(interp: &Interpreter) -> bool {
    let _ = interp;
    {
        use crate::runtime_state as rs;
        rs::with_active(rs::CLASS_KWARGS_T_acc(), |c| !c.is_empty())
    }
}

// 02.09a P3: CLASS_KWARGS moved to the RuntimeState table
// (runtime_state.rs::CLASS_KWARGS_T). The thread_local staged class-body
// kwargs around class construction — aliased when two interpreters ran on
// one thread (audit row: classes.rs:1494, class (c)).

fn qualname_for(frame: &Frame, name: &str) -> String {
    // Top-level: the bare name; nested: dotted (Outer.Inner per S-03-04).
    if !frame.class_qual_prefix.is_empty() {
        return format!("{}.{}", frame.class_qual_prefix, name);
    }
    // gh #469(c): the class's __qualname__ must carry the ENCLOSING qualname
    // chain the same way CPython's compiler emits it — a nested class joins
    // the class-body frame's dotted chain directly (Outer.Inner), a class
    // defined inside a FUNCTION joins "<fn>.<locals>." (the 3.14 oracle
    // renders mk.<locals>.M in the unset-slot AttributeError text, and the
    // property no-setter message uses the same chain). Module/comprehension
    // roots answer the bare name.
    if frame.class_ns.is_some() {
        if frame.qualname.is_empty() || frame.qualname == "<module>" {
            name.to_string()
        } else {
            format!("{}.{}", frame.qualname, name)
        }
    } else if frame.is_module
        || frame.qualname.is_empty()
        || frame.qualname == "<module>"
        || frame.qualname.starts_with("<")
    {
        name.to_string()
    } else {
        // Function frame: CPython chains the class with the <locals>
        // marker (mk.<locals>.M) — the scope_path at Stmt::LocalDef uses
        // the same join for the lowerer's scope table.
        format!("{}.<locals>.{}", frame.qualname, name)
    }
}

fn string_items(l: &Gc<PyList>) -> Result<Vec<String>, Flow> {
    let mut out = Vec::new();
    for e in l.items().iter() {
        match e {
            Value::Str(s) => out.push(s.as_str().to_string()),
            other => {
                return Err(raise(
                    "TypeError",
                    format!(
                        "__slots__ items must be strings, not '{}'",
                        other.type_name()
                    ),
                ));
            }
        }
    }
    Ok(out)
}

/// The TypeRef behind a base-class expression value: user classes, builtin
/// exception classes, `object`, `type`.
pub fn base_type_ref(interp: &Interpreter, v: &Value) -> Result<Option<Arc<TypeRef>>, Flow> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
            // t5-detach follow-on (gh #188 next stop): a FOREIGN-STATIC-TYPE
            // class token (torch._C.TensorBase — the value_conv mint keyed
            // by the foreign type-image address) has NO class_ref. CPython
            // subclasses it freely (`class Tensor(TensorBase)`). Synthesize
            // an object-derived TypeRef and cache it in class_ref (the
            // builtin-base posture at the Type arm below) so subclassing,
            // isinstance and super all resolve. The token identity is
            // preserved (the cache lives ON the token).
            let cached = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if cached.is_none()
                && ap_ce::state::is_foreign_type_class_value(o)
                && exc_class(interp, &o.name).is_none()
            {
                let flags = TypeFlags {
                    slots: None,
                    is_exception: false,
                    builtin_exc: false,
                };
                let t = TypeObject::create(
                    o.name.clone(),
                    o.name.clone(),
                    vec![object_class(interp)],
                    PyDict::new(),
                    flags,
                    None,
                )
                .map_err(|_| raise("TypeError", "cannot synthesize foreign base class"))?;
                *(o.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                return Ok(Some(t));
            }
            let t = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if t.is_none() {
                // Exception classes created by install_exception_classes.
                return Ok(exc_class(interp, &o.name));
            }
            Ok(t)
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Type && o.name == "object" => {
            // s016: a SEEDED interned Type named 'object' (dict_keys reuses
            // the bare Type fallback) carries its own payload in class_ref —
            // honor it before the name shortcut, or issubclass(KeysView, dk)
            // wrongly sees the object root and ABCMeta.register declares an
            // inheritance cycle.
            if let Some(t) = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                return Ok(Some(t));
            }
            Ok(Some(object_class(interp)))
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Type && o.name == "type" => {
            Ok(Some(type_class(interp)))
        }
        // 02.04a fix pass (BUG-A follow-on): `class M(type)` — metaclasses
        // written in Python (_ProtocolMeta(ABCMeta), NamedTupleMeta) must
        // derive the REAL type payload, otherwise super().__new__ inside
        // their bodies resolves against an empty synthesized "type" class
        // and dies with "no attribute '__new__'".
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Type && o.name == "type" => {
            Ok(Some(type_class(interp)))
        }
        // 02.04a (interp bug #11, vendored-stdlib stress): builtin-type bases
        // (enum.py: `class IntEnum(int, Enum)`) — synthesize an object-derived
        // TypeObject carrying the builtin's name (isinstance/issubclass
        // against it stays a documented v0 gap).
        //
        // OOM campaign residual (a) (1648a72): the synthesized base payload
        // is CACHED in the Type PyObject's class_ref slot — a module that
        // subclasses native types in a loop (or a class hierarchy deep in
        // native bases) reuses ONE TypeRef per base type instead of
        // allocating a fresh object-derived clone per resolution.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Type => {
            if let Some(t) = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                return Ok(Some(t));
            }
            let flags = TypeFlags {
                slots: None,
                is_exception: false,
                builtin_exc: false,
            };
            let t = TypeObject::create(
                o.name.clone(),
                o.name.clone(),
                vec![object_class(interp)],
                PyDict::new(),
                flags,
                None,
            )
            .map_err(|_| raise("TypeError", "cannot synthesize builtin base class"))?;
            // gh #598/#599 (str/Enum shared wall): IDENTITY PRESERVATION for
            // interned builtin-base Types. The synthesized payload must not
            // present a DIFFERENT class value than the interned Type PyObject
            // the program holds: `class B(str, Enum)` answers
            // `B.__bases__[0]` through class_value_for(base payload) — a
            // fresh make_class_value here minted a NEW UserClass, so
            // `B.__bases__[0] is str` was False (CPython: True) and
            // enum._find_new_ resolved _new_member_ to the CALLABLE
            // builtins.str instead of the str.__new__ call shape, dying at
            // member creation with "decoding to str: need a bytes-like
            // object". Wire the payload's class_value slot to the matched
            // Type PyObject (install-if-none: make_class_value adopts an
            // existing value) — __bases__/__mro__ faces then carry the SAME
            // object the name `str` binds. Covers every builtin base the W110
            // name table names (int/str/float/bytes/tuple/list/dict/set/
            // frozenset/bool/complex/range/slice/bytearray); non-builtin
            // synthesized bases (threading.Thread, io stubs) keep the legacy
            // fresh-value face (no program-visible name binds them).
            if matches!(
                o.name.as_str(),
                "int"
                    | "str"
                    | "float"
                    | "bytes"
                    | "tuple"
                    | "list"
                    | "dict"
                    | "set"
                    | "frozenset"
                    | "bool"
                    | "complex"
                    | "range"
                    | "slice"
                    | "bytearray"
            ) {
                let existing = t
                    .class_value
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if existing.is_none() {
                    *(t.class_value.write().unwrap_or_else(|p| p.into_inner())) =
                        Some(Value::Obj(o.clone()));
                }
            }
            // Class-1b (gh #327): the _collections_abc-backed stub Types
            // (os.PathLike, io.IOBase family, collections.ChainMap family,
            // ...) carry the ABCMeta flavor — the synthesized payload must
            // too, so vendored subclasses (zipfile.ZipExtFile(BufferedIOBase))
            // resolve their metaclass from the base chain the CPython way.
            if crate::builtins::ABC_META_FLAVORED_REPR
                .iter()
                .any(|(n, _)| *n == o.name.as_str())
            {
                *(t.metaclass.write().unwrap_or_else(|p| p.into_inner())) =
                    Some(crate::builtins::abcmeta_class(interp));
            }
            // T1-d (attr/_make.py): dynamic tuple subclasses
            // (type("XAttributes", (tuple,), body)) must CONSTRUCT from an
            // iterable like tuple() does — mark the synthesized base so
            // instantiate's tuple-storage path engages.
            if matches!(
                o.name.as_str(),
                // W110 (T2): int subclasses (enum.IntEnum(int, Enum)) need
                // the builtin-ctor fallback — MyInt(1) builds from args.
                "tuple" | "list" | "dict" | "set" | "str" | "property" | "int"
                    // gh #537: the bytes-family stratum joins the
                    // builtin-ctor fallback (BA(b'abc') etc).
                    | "bytes" | "bytearray" | "float"
            ) {
                let _ = t.dict.set(
                    Value::Str(PyString::new("__ap_builtin_base__")),
                    Value::Str(PyString::new(o.name.clone())),
                );
            }
            // gh #537: the synthesized bytearray base seeds the MUTABLE
            // surface as bound markers ("bytearray.append" etc — receiver
            // rides args[0] in call_bytearray_method) so subclass instances
            // carry append/extend/__setitem__ (CPython: the base's C
            // methods resolve through the MRO).
            // gh #635: the str/bytes bases likewise seed the __hash__ row
            // (the object-virtual marker): CPython's str/bytes tp_hash IS
            // the payload hash, and without this row a str-subclass whose
            // MRO ALSO carries a later class defining __hash__ (StrEnum:
            // MRO = member -> str -> Enum -> object) resolved Enum's
            // identity-flavored face INSTEAD of the payload hash —
            // hash(SC.A) != hash("a") and `d["a"]` missed an entry stored
            // under SC.A. The marker's payload arm (interp.rs gh #635)
            // answers the wrapped-str/bytes hash for UserInstance keys.
            if matches!(o.name.as_str(), "str" | "bytes" | "bytearray" | "int") {
                let _ = t.dict.set(
                    Value::Str(PyString::new("__hash__")),
                    object_virtual_marker_cached("__object_virtual_hash__"),
                );
            }
            if o.name == "bytearray" {
                for m in [
                    "append",
                    "extend",
                    "insert",
                    "pop",
                    "remove",
                    "clear",
                    "reverse",
                    "copy",
                    "count",
                    "index",
                    "find",
                    "__setitem__",
                    "__delitem__",
                ] {
                    let _ = t.dict.set(
                        Value::Str(PyString::new(m)),
                        crate::builtins_modules::marker(&format!("bytearray.{m}")),
                    );
                }
                // gh #537: super().__init__(v) inside a subclass's user
                // __init__ must reach the virtual INIT marker (the store
                // face — see the __object_virtual_ call arm in builtins.rs)
                // so the buffer arrives AFTER the empty __new__ alloc.
                let _ = t.dict.set(
                    Value::Str(PyString::new("__init__")),
                    object_virtual_marker_cached("__object_virtual___init____"),
                );
            }
            // gh #497 (T4 final wall): `class WorkerThread(threading.Thread)`
            // (anyio's asyncio threadpool — sync FastAPI endpoints run there)
            // gets NO surface from the synthesized base: the native Thread
            // methods live on the Opaque("thread") payload, so subclass
            // instances had no .start and the portal hung forever in
            // future.result(). Seed the base dict with the __ap_threading__.
            // markers (the same bound-marker route the native face rides:
            // classes.rs BindFunc arm + builtins.rs __ap_threading__ call
            // dispatch) and park the instance thread-state at construction
            // (instantiate checks __ap_thread_base__). `run` is the target-
            // call default; a subclass OVERRIDE in its own dict wins (MRO).
            if o.name == "Thread" {
                for m in ["start", "join", "is_alive", "run", "getName", "setName"] {
                    let _ = t.dict.set(
                        Value::Str(PyString::new(m)),
                        crate::builtins_modules::marker(&format!("__ap_threading__.{m}")),
                    );
                }
                let _ = t.dict.set(
                    Value::Str(PyString::new("__init__")),
                    crate::builtins_modules::marker("__ap_threading__.ThreadInit"),
                );
                let _ = t.dict.set(
                    Value::Str(PyString::new("__ap_thread_base__")),
                    Value::Bool(true),
                );
            }
            *(o.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
            Ok(Some(t))
        }
        // T1 (scrapy fix pass): `class Foo(Generic[T])` - the Generic alias
        // placeholder resolves to its ORIGIN (Generic) as the effective base.
        // T1 (scrapy datatypes): the Namespace-shaped _GenericAlias produced
        // by Type.__getitem__ (`UserDict[str, object]`) carries __origin__ in
        // attrs — same treatment.
        Value::Obj(o)
            if (o.kind == ap_obj::ObjKind::Opaque && o.name == "typing._GenericAlias")
                // gh #456: the PEP 585 mint is Namespace "GenericAlias" now.
                || (o.kind == ap_obj::ObjKind::Namespace
                    && (o.name == "_GenericAlias" || o.name == "GenericAlias")) =>
        {
            let origin = if o.kind == ap_obj::ObjKind::Opaque {
                o.slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .first()
                    .cloned()
                    .unwrap_or(Value::None)
            } else {
                o.attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__origin__")))
                    .unwrap_or(Value::None)
            };

            match base_type_ref(interp, &origin)? {
                Some(t) => Ok(Some(t)),
                None => Ok(None),
            }
        }
        // 02.04a (interp bug #2, vendored-stdlib stress): abc.py defines
        // `class abstractclassmethod(classmethod)` — the decorator builtins
        // are BuiltinFn markers, not types. Synthesize an object-derived
        // class so the subclass CREATES; descriptor behavior still rides
        // the decorator path (documented v0 gap: inheriting descriptor
        // semantics from these bases is unsupported).
        // T1 (w3lib.url): `class ParseDataURIResult(NamedTuple)` — the vendored
        // typing.NamedTuple is a FUNCTION; a function base synthesizes an
        // object-derived class (annotation-driven fields are a documented
        // v0 gap; w3lib only instantiates it and reads .data/.headers).
        Value::Obj(o)
            if (o.kind == ap_obj::ObjKind::BuiltinFn || o.kind == ap_obj::ObjKind::Function)
                && matches!(o.name.as_str(), "NamedTuple" | "TypedDict") =>
        {
            let flags = TypeFlags {
                slots: None,
                is_exception: false,
                builtin_exc: false,
            };
            let t = TypeObject::create(
                "NamedTuple".to_string(),
                "NamedTuple".to_string(),
                vec![object_class(interp)],
                PyDict::new(),
                flags,
                None,
            )
            .map_err(|_| raise("TypeError", "cannot synthesize NamedTuple base"))?;
            Ok(Some(t))
        }
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::BuiltinFn
                && matches!(o.name.as_str(), "classmethod" | "staticmethod" | "property") =>
        {
            let flags = TypeFlags {
                slots: None,
                is_exception: false,
                builtin_exc: false,
            };
            let t = TypeObject::create(
                o.name.clone(),
                o.name.clone(),
                vec![object_class(interp)],
                PyDict::new(),
                flags,
                None,
            )
            .map_err(|_| raise("TypeError", "cannot synthesize decorator base class"))?;
            // T1-d (twisted _DeprecatedProperty(property)): subclasses of
            // property construct via the builtin-base path (fget parked).
            if o.name == "property" {
                let _ = t.dict.set(
                    Value::Str(PyString::new("__ap_builtin_base__")),
                    Value::Str(PyString::new("property")),
                );
            }
            Ok(Some(t))
        }
        // gh #344: the _ctypes C-TYPE markers (_SimpleCData/Structure/Union/
        // Array/_Pointer/CFuncPtr/CField) are REAL type objects in CPython —
        // the vendored ctypes.py subclasses them (class c_int(_SimpleCData))
        // and ctypes._endian derives metaclasses from type(Structure).
        // Synthesize the TypeRef CACHED on the marker (one payload per face);
        // the instantiate hook routes subclass construction through the
        // native cdata/funcptr faces.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::BuiltinFn
                && matches!(
                    o.name.as_str(),
                    "_ctypes._SimpleCData"
                        | "_ctypes.Structure"
                        | "_ctypes.Union"
                        | "_ctypes.Array"
                        | "_ctypes._Pointer"
                        | "_ctypes.CFuncPtr"
                        | "_ctypes.CField"
                ) =>
        {
            let bare = o.name.rsplit('.').next().unwrap_or(&o.name).to_string();
            if let Some(t) = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                return Ok(Some(t));
            }
            let flags = TypeFlags {
                slots: None,
                is_exception: false,
                builtin_exc: false,
            };
            let t = TypeObject::create(
                bare.clone(),
                bare,
                vec![object_class(interp)],
                PyDict::new(),
                flags,
                None,
            )
            .map_err(|_| raise("TypeError", "cannot synthesize ctypes base class"))?;
            *(o.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
            Ok(Some(t))
        }
        // T1-d: catch-all — any remaining function-base (BuiltinFn or Function)
        // NOT covered by the descriptor allowlist above synthesizes an
        // object-derived TypeObject named after the function. CPython would
        // TypeError, but the T1 chain policy is create-then-degrade; descriptor
        // inheritance from these bases is a documented v0 gap (docs/lxml-shim.md
        // DEVIATIONS).
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::BuiltinFn || o.kind == ap_obj::ObjKind::Function =>
        {
            let flags = TypeFlags {
                slots: None,
                is_exception: false,
                builtin_exc: false,
            };
            let t = TypeObject::create(
                o.name.clone(),
                o.name.clone(),
                vec![object_class(interp)],
                PyDict::new(),
                flags,
                None,
            )
            .map_err(|_| raise("TypeError", "cannot synthesize function base class"))?;
            Ok(Some(t))
        }
        _ => Ok(None),
    }
}

/// The `object` root class (mro == [object]).
pub fn object_class(interp: &Interpreter) -> Arc<TypeRef> {
    if let Some(t) = interp
        .object_class
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
    {
        return t;
    }
    let t = TypeObject::create(
        "object".to_string(),
        "object".to_string(),
        vec![],
        PyDict::new(),
        TypeFlags::default(),
        None,
    )
    .expect("object mro");
    // gh #569 family 7 (hash None-slot): CPython's object type does NOT
    // carry __hash__ as an inherited-from slot — slot inheritance models
    // "defined on this type" vs "None". Our runtime needs object.__hash__
    // reachable for the identity-hash route, so the row stays — but a
    // USER class body with `__hash__ = None` (or the implicit
    // __eq__-without-__hash__ walk at type.__new__) OVERWRITES the row in
    // the SUBCLASS dict, and lookup finds the subclass row FIRST (MRO
    // order). The None-row marker is honored at the hash() dispatch
    // (interp.rs) — the object row never reads None.
    {
        let _ = t.dict.set(
            Value::Str(PyString::new("__hash__")),
            Value::Obj(ap_obj::PyObject::new(
                ap_obj::ObjKind::BuiltinFn,
                "__object_virtual_hash__",
            )),
        );
        let _ = t.dict.set(
            Value::Str(PyString::new("__eq__")),
            Value::Obj(ap_obj::PyObject::new(
                ap_obj::ObjKind::BuiltinFn,
                "__object_virtual_eq__",
            )),
        );
    }
    let _ = ap_obj::classes::make_class_value(t.clone()); // wire the Value back-pointer
    *interp
        .object_class
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(t.clone());
    t
}

/// The `type` metaclass handle (identity target for metaclass checks).
pub fn type_class(interp: &Interpreter) -> Arc<TypeRef> {
    if let Some(t) = interp
        .type_class
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
    {
        return t;
    }
    let obj = object_class(interp);
    let dict = PyDict::new();
    // 02.04a (interp bug #17): type.__new__ reachable via super().__new__
    // inside user metaclass bodies (ABCMeta/EnumType).
    let _ = dict.set(
        Value::Str(PyString::new("__new__")),
        Value::Obj(ap_obj::PyObject::new(
            ap_obj::ObjKind::BuiltinFn,
            "type.__new__",
        )),
    );
    // Issue #20 (T3 S2.5): type.__instancecheck__ / type.__subclasscheck__
    // are slot wrappers ON `type` in CPython (type.__dict__ carries them;
    // `type.__instancecheck__(cls, obj)` is the documented super()-chain
    // escape hatch). pydantic's chain hits this exactly: typing_extensions
    // _ProtocolMeta.__instancecheck__ calls
    // `type.__instancecheck__(cls, instance)` for the non-protocol root,
    // and pydantic._internal._model_construction builds ModelMetaclass over
    // ABCMeta whose hooks walk back into the type-level slots. The interned
    // `type` type-class dict lacked both names -> AttributeError
    // "'type' object has no attribute '__instancecheck__'".
    // The markers dispatch in interp.rs call_value_inner_impl to the native
    // check (CPython slot-wrapper semantics: identity/MRO walk, no user-MRO
    // re-entry).
    let _ = dict.set(
        Value::Str(PyString::new("__instancecheck__")),
        Value::Obj(ap_obj::PyObject::new(
            ap_obj::ObjKind::BuiltinFn,
            "type.__instancecheck__",
        )),
    );
    // gh #602 (pygments RegexLexerMeta.__call__ executes an EXPLICIT
    // `type.__call__(cls, *args, **kwds)`): the type-class dict must carry a
    // `__call__` marker so the attribute READ answers. Dispatch lives in
    // interp.rs call_value_inner_impl (`o.name == "type.__call__"`); with no
    // parked slice_parts the subject class arrives as args[0] and the
    // remainder are the constructor args (CPython slot semantics:
    // type.__call__(cls, ...) == cls(...)).
    let _ = dict.set(
        Value::Str(PyString::new("__call__")),
        Value::Obj(ap_obj::PyObject::new(
            ap_obj::ObjKind::BuiltinFn,
            "type.__call__",
        )),
    );
    let _ = dict.set(
        Value::Str(PyString::new("__subclasscheck__")),
        Value::Obj(ap_obj::PyObject::new(
            ap_obj::ObjKind::BuiltinFn,
            "type.__subclasscheck__",
        )),
    );
    let t = TypeObject::create(
        "type".to_string(),
        "type".to_string(),
        vec![obj],
        dict,
        TypeFlags::default(),
        None,
    )
    .expect("type mro");
    let _ = ap_obj::classes::make_class_value(t.clone()); // wire the Value back-pointer
    *interp.type_class.lock().unwrap_or_else(|p| p.into_inner()) = Some(t.clone());
    t
}

// ===========================================================================
// Descriptor protocol (S-03-20/21)
// ===========================================================================

/// Classify a class-dict entry as a descriptor: Some(kind).
pub fn descriptor_kind(interp: &Interpreter, v: &Value) -> Option<DescrKind> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => {
            match o
                .descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_deref()
            {
                Some("property") => Some(DescrKind::Property),
                Some("classmethod") => Some(DescrKind::ClassMethod),
                Some("staticmethod") => Some(DescrKind::StaticMethod),
                Some("member") => Some(DescrKind::Property), // slot descriptor: data
                // gh #469(a): namedtuple's _tuplegetter is a data descriptor
                // (__get__ only) — reads dispatch, instance dict never
                // shadows; the WRITE side rejects (descr_set arm).
                Some("tuplegetter") => Some(DescrKind::Property),
                _ => None,
            }
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let t = instance_class(interp, o)?;
            if t.lookup("__get__").is_some() {
                Some(DescrKind::UserDescr)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Is the descriptor DATA (type defines __set__ or __delete__, S-03-20)?
pub fn is_data_descriptor(interp: &Interpreter, v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => matches!(
            o.descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_deref(),
            Some("property") | Some("member") | Some("tuplegetter")
        ),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            matches!(instance_class(interp, o), Some(t) if t.lookup("__set__").is_some() || t.lookup("__delete__").is_some())
        }
        // T1-d fix (attr/_make.py cached_property slots path): a FUNCTION
        // marked as cached_property is a data descriptor — instance reads
        // must dispatch its __get__ instead of falling to instance dict /
        // __getattr__ (which returned the raw fn and broke `c.double`).
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Function
                && o.attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_cached_property__")))
                    .is_some_and(|x| x.is_truthy()) =>
        {
            true
        }
        _ => false,
    }
}

/// gh #468 (setattr side): is the value a descriptor with a WRITABLE face?
/// CPython's setattr test is tp_descr_set (data descriptor), NOT the
/// getattr-side __set__-or-__delete__ test: a __delete__-only descriptor
/// (functools.cached_property) is NON-data for writes — `x.cp = v` over-
/// shadows in the instance dict, and on a slots class it REJECTS with the
/// read-only text (3.14 oracle probe4 row A/B).
pub fn is_settable_descriptor(interp: &Interpreter, v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => matches!(
            o.descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_deref(),
            Some("property") | Some("member") | Some("tuplegetter")
        ),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            matches!(instance_class(interp, o), Some(t) if t.lookup("__set__").is_some())
        }
        _ => false,
    }
}

/// gh #468: is the MRO-first class-dict entry this class's own slot MEMBER
/// descriptor (descr_kind "member" minted in exec_class_def's slot pass)?
/// Replaces the raw `t.is_slot(name)` write test: a child-class property
/// shadowing an inherited slot must route through descr_set, not the slot
/// storage (3.14 oracle T5/T6 rows: the most-derived descriptor wins).
pub fn entry_is_member_descriptor(entry: &Option<Value>) -> bool {
    matches!(
        entry,
        Some(Value::Obj(o))
            if o.kind == ap_obj::ObjKind::Descriptor
                && o.descr_kind
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_deref()
                    == Some("member")
    )
}

/// The class payload of a UserInstance PyObject.
pub fn instance_class(_interp: &Interpreter, o: &Gc<ap_obj::PyObject>) -> Option<Arc<TypeRef>> {
    o.type_ref
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .and_then(|w| w.upgrade())
}

/// Raw class-dict lookup that does NOT invoke descriptors (for
/// unwrapping classmethod/staticmethod payloads).
fn attr_on_class_raw(t: &Arc<TypeRef>, name: &str) -> Value {
    t.lookup(name).unwrap_or(Value::None)
}

/// Invoke a descriptor's __get__ (or return the value unchanged).
/// `obj`: the instance (None-typed Value::None for class access),
/// `owner`: the class Value.
pub fn descr_get(interp: &Arc<Interpreter>, v: &Value, obj: &Value, owner: &Value) -> EResult {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => {
            let f: Value = o
                .func
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or(Value::None);
            // gh #468: clone the kind BEFORE matching — the old
            // `match o.descr_kind.lock()...as_deref()` kept the Mutex
            // guard alive for the whole match block (scrutinee temporary),
            // so a property accessor body that re-reads/re-writes THROUGH
            // the same descriptor (rich's Text.spans setter reads
            // self.spans) deadlocked the non-reentrant std Mutex the
            // moment setters actually ran.
            let dkind = o
                .descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            match dkind.as_deref() {
                Some("staticmethod") => Ok(f),
                Some("classmethod") => call_value(
                    interp,
                    &module_frame(interp),
                    &f,
                    std::slice::from_ref(owner),
                    &[],
                ),
                // gh #469(a): the namedtuple _tuplegetter reads exactly like
                // a property (fget call); only its WRITE face diverges.
                Some("property") | Some("member") | Some("tuplegetter") => {
                    if matches!(obj, Value::None) {
                        // C.p -> the property object itself (S-03-21).
                        Ok(v.clone())
                    } else {
                        // W112: if obj is a UserInstance whose type_ref
                        // upgrade fails (dropped weakref), fget binds
                        // self = the class - the suspected source of
                        // '_rawentry'/'stash' class-receiver misses.
                        if let Value::Obj(io) = obj {
                            if io.kind == ap_obj::ObjKind::UserInstance {
                                let upgrade_ok = io
                                    .type_ref
                                    .read()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .as_ref()
                                    .map(|w| w.upgrade().is_some())
                                    .unwrap_or(false);
                                if !upgrade_ok
                                    && ap_obj::debug_flags::debug_flag(
                                        ap_obj::debug_flags::ApxFlag::TbDbg,
                                    )
                                {
                                    eprintln!(
                                        "[APROP] fget self type_ref DEAD: inst={} class={}",
                                        io.name, o.name
                                    );
                                }
                            }
                        }
                        let fget = o
                            .self_value
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .clone()
                            .unwrap_or(Value::None);
                        if std::env::var_os("APX_CE_TRACE").is_some() {
                            if let Value::Obj(fo) = &fget {
                                eprintln!("[ap-ce] descr_get property fget name={}", fo.name);
                            }
                        }
                        // gh #143 (RT-07): the getter body is ordinary Python
                        // — a nested missing-attribute read INSIDE fget must
                        // see __getattr__ again (CPython: the slot
                        // suppression covers only the top-level slot lookup,
                        // not the descriptor call). The guard restores the
                        // saved suppression depth on every exit path.
                        let _no_hook = crate::interp::getattribute_no_hook_suspend();
                        call_value(
                            interp,
                            &module_frame(interp),
                            &fget,
                            std::slice::from_ref(obj),
                            &[],
                        )
                    }
                }
                _ => Ok(v.clone()),
            }
        }
        Value::Obj(_) if descriptor_kind(interp, v) == Some(DescrKind::UserDescr) => {
            let t = instance_class(
                interp,
                match v {
                    Value::Obj(o) => o,
                    _ => unreachable!(),
                },
            )
            .expect("user descriptor class");
            let g = t.lookup("__get__").expect("checked");
            // gh #143 (RT-07): same rule as the property arm — the user
            // descriptor's __get__ body is ordinary Python; nested attr
            // reads inside it must reach __getattr__.
            let _no_hook = crate::interp::getattribute_no_hook_suspend();
            call_value(
                interp,
                &module_frame(interp),
                &g,
                &[v.clone(), obj.clone(), owner.clone()],
                &[],
            )
        }
        _ => Ok(v.clone()),
    }
}

/// Data-descriptor __set__ / property setter (S-03-10). Returns Err when
/// the descriptor is read-only with the byte-exact message.
pub fn descr_set(
    interp: &Arc<Interpreter>,
    v: &Value,
    obj: &Value,
    val: Value,
    cls_name: &str,
    attr: &str,
) -> Result<(), Flow> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => {
            // gh #468: clone-before-match (see descr_get): a setter body
            // that touches the SAME descriptor must not deadlock the
            // descr_kind Mutex held across the match arm.
            let dkind = o
                .descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            match dkind.as_deref() {
                // gh #469(a): _tuplegetter has no __set__ — CPython's
                // typesetter for a data descriptor without tp_descr_set
                // answers the byte-exact "can't set attribute" (3.14
                // oracle; name/obj stay None).
                Some("tuplegetter") => {
                    Err(raise("AttributeError", "can't set attribute".to_string()))
                }
                Some("property") | Some("member") => {
                    let fset = o
                        .func
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone()
                        .unwrap_or(Value::None);
                    if matches!(fset, Value::None) {
                        return Err(raise(
                            "AttributeError",
                            format!("property '{attr}' of '{cls_name}' object has no setter"),
                        ));
                    }
                    call_value(
                        interp,
                        &module_frame(interp),
                        &fset,
                        &[obj.clone(), val],
                        &[],
                    )
                    .map(|_| ())
                }
                _ => Ok(()),
            }
        }
        Value::Obj(_) if is_data_descriptor(interp, v) => {
            let o = match v {
                Value::Obj(o) => o,
                _ => unreachable!(),
            };
            let t = instance_class(interp, o).expect("user descriptor class");
            let s = t.lookup("__set__").expect("checked");
            call_value(
                interp,
                &module_frame(interp),
                &s,
                &[v.clone(), obj.clone(), val],
                &[],
            )
            .map(|_| ())
        }
        _ => Ok(()),
    }
}

/// Data-descriptor __delete__ / property deleter (S-03-11).
pub fn descr_delete(
    interp: &Arc<Interpreter>,
    v: &Value,
    obj: &Value,
    cls_name: &str,
    attr: &str,
) -> Result<(), Flow> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => {
            // gh #468: clone-before-match (see descr_get) — an fdel body
            // touching the same descriptor must not deadlock descr_kind.
            let dkind = o
                .descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            match dkind.as_deref() {
                // gh #469(a): _tuplegetter has no __delete__ either —
                // "can't delete attribute" (3.14 oracle).
                Some("tuplegetter") => Err(raise(
                    "AttributeError",
                    "can't delete attribute".to_string(),
                )),
                Some("property") | Some("member") => {
                    let fdel = o
                        .dunders
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("fdel")));
                    if let Some(f) = fdel {
                        return call_value(
                            interp,
                            &module_frame(interp),
                            &f,
                            std::slice::from_ref(obj),
                            &[],
                        )
                        .map(|_| ());
                    }
                    Err(raise(
                        "AttributeError",
                        format!("property '{attr}' of '{cls_name}' object has no deleter"),
                    ))
                }
                _ => Ok(()),
            }
        }
        Value::Obj(_) if is_data_descriptor(interp, v) => {
            let o = match v {
                Value::Obj(o) => o,
                _ => unreachable!(),
            };
            let t = instance_class(interp, o).expect("user descriptor class");
            let d = t.lookup("__delete__").expect("checked");
            call_value(
                interp,
                &module_frame(interp),
                &d,
                &[v.clone(), obj.clone()],
                &[],
            )
            .map(|_| ())
        }
        _ => Ok(()),
    }
}

/// Unwrap a classmethod descriptor to a cls-bound callable (plain values
/// pass through).
pub fn unwrap_classmethod(v: &Value, cls: Value) -> Value {
    if let Value::Obj(o) = v {
        if o.kind == ap_obj::ObjKind::Descriptor
            && matches!(
                o.descr_kind
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_deref(),
                Some("classmethod")
            )
        {
            if let Some(f) = o.func.lock().unwrap_or_else(|p| p.into_inner()).clone() {
                return bind_function(&f, cls);
            }
        }
    }
    v.clone()
}

/// Bind a plain function as a bound method with `receiver` (functions pass
/// through unchanged; staticmethods already unwrapped).
pub fn bind_function(f: &Value, receiver: Value) -> Value {
    bind_function_owned(f, receiver, None)
}

/// bind_function + the defining class (zero-arg super start point).
pub fn bind_function_owned(f: &Value, receiver: Value, owner: Option<&Arc<TypeRef>>) -> Value {
    if let Value::Obj(o) = f {
        if o.kind == ap_obj::ObjKind::Function {
            // 02.04: build the PyObject payload FIRST, mutate while owned,
            // then hand it to Gc::new (which registers it with the cycle
            // collector). The old try_unwrap-after-Gc::new shape broke once
            // the registry held a second strong count on fresh objects.
            let m = ap_obj::PyObject {
                kind: ap_obj::ObjKind::BoundMethod,
                kind_override: std::sync::atomic::AtomicU8::new(0),
                name: o.name.clone(),
                fn_id: None,
                self_value: std::sync::Mutex::new(Some(receiver)),
                func: std::sync::Mutex::new(Some(f.clone())),
                ints: std::sync::Mutex::new(Vec::new()),
                slice_parts: std::sync::Mutex::new(Vec::new()),
                attrs: std::sync::Mutex::new(std::sync::Arc::new(
                    ap_obj::dict::PyDict::new_unregistered(),
                )),
                args: std::sync::Mutex::new(Vec::new()),
                cause: std::sync::Mutex::new(None),
                context: std::sync::Mutex::new(None),
                dunders: std::sync::Mutex::new(ap_obj::dict::PyDict::new_unregistered()),
                gen_id: std::sync::Mutex::new(None),
                repr_text: std::sync::Mutex::new(None),
                module_ns: std::sync::Mutex::new(None),
                closure_slot: std::sync::Mutex::new(None),
                defaults: std::sync::Mutex::new(Vec::new()),
                class_ref: std::sync::RwLock::new(None),
                type_ref: std::sync::RwLock::new(None),
                descr_kind: std::sync::Mutex::new(None),
                method_owner: std::sync::Mutex::new(owner.map(std::sync::Arc::downgrade)),
                native_state: std::sync::Mutex::new(None),
                // gh #470: BoundMethod mirrors (never renamed).
                name_slot: std::sync::RwLock::new(None),
                qualname_slot: std::sync::RwLock::new(None),
            };
            let mo = ap_obj::int::Gc::new(m);
            return Value::Obj(mo);
        }
    }
    f.clone()
}

/// A bare module frame for hook/descriptor calls that need no caller scope.
pub fn module_frame(interp: &Arc<Interpreter>) -> Arc<Frame> {
    Arc::new(Frame::new_module(interp.globals.clone()))
}

fn run_set_name_hooks(
    interp: &Arc<Interpreter>,
    cls: &Value,
    t: &Arc<TypeRef>,
) -> Result<(), Flow> {
    run_set_name_hooks_impl(interp, cls, t)
}

/// gh #569 family 3: public seam for builtin_type_new (type.__new__ fires
/// the __set_name__ hooks on the namespace descriptors — the functional
/// enum route rides this).
pub fn run_set_name_hooks_pub(
    interp: &Arc<Interpreter>,
    cls: &Value,
    t: &Arc<TypeRef>,
) -> Result<(), Flow> {
    run_set_name_hooks_impl(interp, cls, t)
}

fn run_set_name_hooks_impl(
    interp: &Arc<Interpreter>,
    cls: &Value,
    t: &Arc<TypeRef>,
) -> Result<(), Flow> {
    for (k, v) in t.dict.items() {
        let name = match &k {
            Value::Str(s) => s.as_str().to_string(),
            _ => continue,
        };
        if let Value::Obj(o) = &v {
            if o.kind == ap_obj::ObjKind::UserInstance {
                if let Some(dt) = instance_class(interp, o) {
                    if let Some(hook) = dt.lookup("__set_name__") {
                        call_value(
                            interp,
                            &module_frame(interp),
                            &hook,
                            &[v.clone(), cls.clone(), Value::Str(PyString::new(name))],
                            &[],
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

// ===========================================================================
// isinstance / issubclass (S-03-31)
// ===========================================================================

/// isinstance(x, T): T a class, tuple, or union-type shape (X|Y lowers to a
/// call in v1 — unions only surface via tuple form).
pub fn value_isinstance(interp: &Interpreter, x: &Value, t: &Value) -> Result<bool, Flow> {
    if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GenDebug) {
        if let Value::Obj(xo) = x {
            let has_cr = xo
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .is_some();
            eprintln!(
                "[VI] xkind={:?} xname={} has_cr={} tname={}",
                xo.kind,
                xo.name,
                has_cr,
                type_name_of_check(t)
            );
        } else {
            eprintln!(
                "[VI] xprim={} tname={}",
                x.type_name(),
                type_name_of_check(t)
            );
        }
    }
    // Union marker (X | Y lowered by the executor): any arm matches.
    if let Value::Obj(o) = t {
        // gh #467: isinstance(union_value, Union-marker) must be TRUE —
        // the vendored typing._eval_type dispatches on
        // `isinstance(t, (_GenericAlias, GenericAlias, Union))`
        // (typing.py:464) and only recurses into a _Union marker's arms
        // when that probe answers True. The builtin-isinstance fast path
        // (interp.rs) has an arm for it; value_isinstance (the classes
        // path the vendored code reaches via builtins.isinstance -> the
        // target-metaclass hook) fell through to
        // "arg 2 must be a type" / False. Mirror the s026 posture.
        let t_is_union_marker = matches!(
            o.kind,
            ap_obj::ObjKind::BuiltinFn | ap_obj::ObjKind::Function
        ) && (o.name == "Union" || o.name == "_typing.Union");
        if t_is_union_marker {
            if let Value::Obj(vo) = x {
                if (vo.kind == ap_obj::ObjKind::Namespace && vo.name == "_Union")
                    || (vo.kind == ap_obj::ObjKind::Opaque && vo.name == "__union__")
                {
                    return Ok(true);
                }
            }
        }
        // Both union shapes: the executor's Opaque "__union__" marker AND
        // the binop arm's Namespace "_Union" (interp.rs). T2 gate finding
        // 1: only the Opaque shape matched here, so isinstance(user_inst,
        // tuple | list) fell through to base_type_ref and TypeErrored.
        if (o.kind == ap_obj::ObjKind::Opaque && o.name == "__union__")
            || (o.kind == ap_obj::ObjKind::Namespace && o.name == "_Union")
        {
            for arm in o
                .slice_parts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
            {
                // gh #467: sequential non-type-member posture (ForwardRef
                // arm reached -> CPython raises the arg-2 TypeError).
                if crate::interp::is_forward_ref_arm(arm) {
                    return Err(raise(
                        "TypeError",
                        "isinstance() arg 2 must be a type, a tuple of types, or a union",
                    ));
                }
                // PEP 604: `X | None` parks None as a Value::None arm —
                // the arm matches NoneType (isinstance(None, int|None)).
                if matches!(arm, Value::None) {
                    if matches!(x, Value::None) {
                        return Ok(true);
                    }
                    continue;
                }
                if value_isinstance(interp, x, arm)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
    }
    match t {
        Value::Tuple(parts) => {
            for p in &parts.0 {
                // gh #467: same sequential non-type-member posture as the
                // union walk — a ForwardRef element reached raises the
                // arg-2 TypeError (isinstance(x, (fr, int)) raises,
                // (int, fr) short-circuits True before reaching it).
                if crate::interp::is_forward_ref_arm(p) {
                    return Err(raise(
                        "TypeError",
                        "isinstance() arg 2 must be a type, a tuple of types, or a union",
                    ));
                }
                if value_isinstance(interp, x, p)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        // typing alias objects (typing.AsyncIterator etc): CPython
        // answers isinstance(x, alias) via the alias __origin__
        // (_BaseGenericAlias.__instancecheck__ -> __subclasscheck__
        // -> issubclass(type(x), origin)). Our alias targets are
        // UserInstances (not types), which the generic path below
        // rejects with TypeError; delegate to the origin instead.
        _ if {
            let rc = crate::interp::current_interp_handle();
            crate::interp::attr_get_public(&rc, t, "__origin__")
                .ok()
                .flatten()
                .is_some()
        } =>
        {
            let rc = crate::interp::current_interp_handle();
            if let Ok(Some(origin)) = crate::interp::attr_get_public(&rc, t, "__origin__") {
                return value_isinstance(interp, x, &origin);
            }
            Ok(false)
        }
        _ => {
            // s014: namedtuple instances ARE tuples (class carries the
            // __tupleclass__ marker set at class creation).
            if let Value::Obj(xo) = x {
                if xo.kind == ap_obj::ObjKind::UserInstance {
                    if let Some(xc) = crate::classes::type_of(interp, x) {
                        if xc
                            .dict
                            .get(&Value::Str(PyString::new("__tupleclass__")))
                            .is_some_and(|v| v.is_truthy())
                            && matches!(
                                t,
                                Value::Obj(to) if to.kind == ap_obj::ObjKind::Type && to.name == "tuple"
                            )
                        {
                            return Ok(true);
                        }
                    }
                }
            }
            // 02.04a fix pass: `isinstance(SomeType, type)` — a builtin/interned
            // type object against the real `type` class (warnings.py
            // isinstance(category, type)).
            if matches!(x, Value::Obj(o) if o.kind == ap_obj::ObjKind::Type || o.kind == ap_obj::ObjKind::UserClass)
            {
                if let Value::Obj(to) = t {
                    if to.kind == ap_obj::ObjKind::UserClass && to.name == "type" {
                        return Ok(true);
                    }
                }
            }
            // T1-d (inspect iscode etc): a Namespace/Opaque payload
            // (<code>, sys.implementation, thread) IS an instance of its
            // interned name-Type.
            if let Value::Obj(xo) = x {
                if matches!(
                    xo.kind,
                    ap_obj::ObjKind::Namespace
                        | ap_obj::ObjKind::Opaque
                        | ap_obj::ObjKind::NamedTuple
                ) {
                    if let Value::Obj(to) = t {
                        if to.kind == ap_obj::ObjKind::Type && to.name == xo.name {
                            return Ok(true);
                        }
                    }
                }
            }
            // 02.04a fix pass: CLASS subject vs a METACLASS target
            // (enum.py _get_mixins_: isinstance(first_enum, EnumType)) —
            // answer via the subject's metaclass chain.
            if let Value::Obj(xo) = x {
                if xo.kind == ap_obj::ObjKind::UserClass {
                    if let Some(xc) = crate::classes::type_of(interp, x) {
                        // T1-d fix (constantly): isinstance(C, C) for a
                        // plain class C (no user metaclass) is FALSE in
                        // CPython — a class is not an instance of itself.
                        // The v0 conflation (subject-vs-target subclass)
                        // made constantly's `_constantType = NamedConstant`
                        // class-body attr pass the NamedConstant isinstance
                        // filter and explode on `_container`.
                        if let Some(tc) = base_type_ref(interp, t)? {
                            if Arc::ptr_eq(&xc, &tc) {
                                let has_user_meta = xc
                                    .metaclass
                                    .read()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .as_ref()
                                    .map(|m| !Arc::ptr_eq(m, &type_class(interp)))
                                    .unwrap_or(false);
                                if !has_user_meta {
                                    return Ok(false);
                                }
                            }
                            if let Some(meta) = xc
                                .metaclass
                                .read()
                                .unwrap_or_else(|p| p.into_inner())
                                .clone()
                            {
                                if meta.is_subclass(&tc) {
                                    return Ok(true);
                                }
                            }
                            // Wave-82: a CLASS subject is an instance of
                            // its METACLASS, never of the class's own MRO.
                            // With no user metaclass the effective
                            // metaclass is `type`; isinstance(T1Spider,
                            // Spider) must be False (issubclass(type,
                            // Spider) is False) — the old
                            // xc.is_subclass(&tc) wrongly walked the
                            // class's own MRO and answered True.
                            if !Arc::ptr_eq(&xc, &tc) {
                                return Ok(false);
                            }
                            return Ok(xc.is_subclass(&tc));
                        }
                        if matches!(t, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass || o.kind == ap_obj::ObjKind::Type)
                        {
                            return Ok(false);
                        }
                    }
                }
            }
            let Some(xc) = type_for_check(interp, x) else {
                // Builtin values: fall back to the name table (S-01 types).
                // W112: Obj subjects created by INSTANTIATING a user class
                // over a native base (class Headers(dict) -> dict-backed
                // instance, not UserInstance) carry class_ref — walk its
                // MRO: CPython answers isinstance via Mapping's structural
                // __subclasshook__, and scrapy Headers.update's Mapping
                // branch died on the miss ('too many values to unpack').
                if let Value::Obj(xo) = x {
                    if let Some(cr) = xo
                        .class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                    {
                        let want = type_name_of_check(t);
                        let mro_names: Vec<String> = cr
                            .mro
                            .lock()
                            .unwrap()
                            .iter()
                            .map(|m| m.name.clone())
                            .collect();
                        // Structural protocol: a dict-rooted class is a
                        // Mapping/MutableMapping/Collection/Iterable/
                        // Sized/Container/Hashable (CPython ABCMeta
                        // __subclasshook__ + registration equivalents).
                        if mro_names.iter().any(|n| n == "dict")
                            && matches!(
                                want,
                                "Mapping"
                                    | "MutableMapping"
                                    | "Collection"
                                    | "Iterable"
                                    | "Container"
                                    | "Sized"
                                    | "Hashable"
                            )
                        {
                            return Ok(true);
                        }
                        if mro_names.iter().any(|n| n == "list")
                            && matches!(
                                want,
                                "MutableSequence"
                                    | "Sequence"
                                    | "Collection"
                                    | "Iterable"
                                    | "Container"
                                    | "Sized"
                            )
                        {
                            return Ok(true);
                        }
                        if mro_names.iter().any(|n| n == "tuple")
                            && matches!(
                                want,
                                "Sequence"
                                    | "Collection"
                                    | "Iterable"
                                    | "Container"
                                    | "Sized"
                                    | "Hashable"
                            )
                        {
                            return Ok(true);
                        }
                        if mro_names.iter().any(|n| n == "str")
                            && matches!(
                                want,
                                "Sequence"
                                    | "Collection"
                                    | "Iterable"
                                    | "Container"
                                    | "Sized"
                                    | "Hashable"
                            )
                        {
                            return Ok(true);
                        }
                    }
                }
                // Issue #97: a PRIMITIVE subject (3, "x", 1.0, ...) against
                // a UserClass ABC target (numbers.Integral etc): CPython
                // resolves isinstance(x, C) as type(C).__instancecheck__ —
                // the ABCMeta C hook consults the _abc registry (numbers.py
                // registers complex/float/int at import). Consult the
                // class's own __instancecheck__ when its metaclass is the
                // vendored ABCMeta (registered-integral instances).
                if let Value::Obj(to) = t {
                    if to.kind == ap_obj::ObjKind::UserClass {
                        let meta_is_abc = base_type_ref(interp, t)?.and_then(|tct| {
                            tct.metaclass
                                .read()
                                .unwrap_or_else(|p| p.into_inner())
                                .as_ref()
                                .map(|m| m.name == "ABCMeta")
                        });
                        if meta_is_abc == Some(true) {
                            let rc2 = crate::interp::current_interp_handle();
                            if let Ok(Some(hook)) =
                                crate::interp::attr_get_public(&rc2, t, "__instancecheck__")
                            {
                                // The vendored hook is a plain function on
                                // ABCMeta resolved through the class VALUE:
                                // attr_get returns it unbound or bound —
                                // mirror the W112 unwrapping.
                                let (fn_v, args2): (Value, Vec<Value>) = match &hook {
                                    Value::Obj(f) if f.kind == ap_obj::ObjKind::BoundMethod => {
                                        (hook.clone(), vec![x.clone()])
                                    }
                                    _ => (hook.clone(), vec![t.clone(), x.clone()]),
                                };
                                let r = crate::interp::call_value_pub(&rc2, &fn_v, &args2, &[])?;
                                return Ok(r.is_truthy());
                            }
                        }
                    }
                }
                return Ok(builtins::type_matches(x, type_name_of_check(t)));
            };
            let Some(tc) = base_type_ref(interp, t)? else {
                // Name-Type target (str/int/...): a user-instance subject is
                // simply not one (no error); only non-type targets error.
                if matches!(t, Value::Obj(o) if o.kind == ap_obj::ObjKind::Type) {
                    return Ok(false);
                }
                // T1 (dataclasses): typing.Union / special-form fn-MARKERS —
                // isinstance is False (v0 tolerance; CPython answers via the
                // metaclass __instancecheck__ the vendored typing lacks).
                let sf_marker = match t {
                    Value::Obj(o) => {
                        // gh #663 t26: a marker INSTANCE (Opaque
                        // "_typing.<Name> instance") isinstance its OWN family
                        // class — the vendored _is_param_expr gate
                        // (typing.py:217) drives _CallableGenericAlias
                        // .__repr__'s flat-vs-bracketed arm. The family match
                        // wins before the marker-false tolerance.
                        let family_matched = matches!(
                            o.name.as_str().trim_start_matches("_typing."),
                            "ParamSpec" | "TypeVar" | "TypeVarTuple" | "NewType"
                        ) && matches!(x, Value::Obj(xo) if xo.kind == ap_obj::ObjKind::Opaque
                            && xo
                                .name
                                .as_str()
                                .trim_start_matches("_typing.")
                                .trim_end_matches(" instance")
                                == o.name.as_str().trim_start_matches("_typing."));
                        !family_matched
                            && matches!(
                                o.kind,
                                ap_obj::ObjKind::BuiltinFn | ap_obj::ObjKind::Function
                            )
                            && (o.name == "Union"
                                || o.name == "_typing.Union"
                                // T2 (typing_extensions 4.16): _TypeVarLikeMeta
                                //.__instancecheck__ delegates to
                                // isinstance(x, typing.ParamSpec/TypeVar/...) —
                                // these ctor MARKERS must answer False (never
                                // raise), or the sentinel/ParamSpec import chain
                                // dies with "'str' object has no attribute
                                // 'setter'" from the except-miss.
                                || matches!(
                                    o.name.as_str(),
                                    "ParamSpec" | "TypeVar" | "TypeVarTuple" | "NewType"
                                )
                                || o.name.starts_with("_typing.ParamSpec")
                                || o.name.starts_with("_typing.TypeVar")
                                || o.name.starts_with("__ap_typing_"))
                    }
                    _ => false,
                };
                if sf_marker {
                    return Ok(false);
                }
                // T1 (scrapy.utils.python): isinstance(func, partial) — the
                // ap functools.partial is the '<partial:...>' marker fn.
                if matches!(t, Value::Obj(to) if to.kind == ap_obj::ObjKind::BuiltinFn
                    && matches!(to.name.as_str(), "partial" | "functools.partial"))
                {
                    let is_partial = matches!(x, Value::Obj(vo) if vo.kind == ap_obj::ObjKind::BuiltinFn
                        && vo.name.starts_with("<partial:"));
                    return Ok(is_partial);
                }
                // gh #386: the _functools face's interned Type keyed
                // "functools.partial" (CPython: _functools.partial IS
                // functools.partial) answers the same probe as
                // isinstance(x, functools.partial): the vendored Python
                // partial class instances (UserInstance named "partial")
                // AND the '<partial:...>' marker fns. interned_type strips
                // the dotted key to the bare name — match both spellings.
                if matches!(t, Value::Obj(to) if to.kind == ap_obj::ObjKind::Type
                    && matches!(to.name.as_str(), "partial" | "functools.partial"))
                {
                    let is_partial = match x {
                        Value::Obj(vo)
                            if vo.kind == ap_obj::ObjKind::BuiltinFn
                                && vo.name.starts_with("<partial:") =>
                        {
                            true
                        }
                        Value::Obj(vo) if vo.kind == ap_obj::ObjKind::UserInstance => {
                            matches!(
                                crate::classes::type_of(interp, x),
                                Some(tc) if tc.name == "partial"
                            )
                        }
                        _ => false,
                    };
                    return Ok(is_partial);
                }
                // W113 (parsel Selector._get_root_type): lxml's element
                // CLASSES are dotted call markers in the shim; real lxml
                // isinstance(x, etree._Element) checks the element types.
                // Answer against the shim's element Opaque names.
                if matches!(t, Value::Obj(to) if to.kind == ap_obj::ObjKind::BuiltinFn
                    && matches!(to.name.as_str(), "_Element" | "lxml.etree._Element" | "HtmlElement" | "lxml.html.HtmlElement"))
                {
                    let is_elem = matches!(x, Value::Obj(xo)
                        if xo.kind == ap_obj::ObjKind::Opaque
                            && (xo.name == "lxml.etree._Element"
                                || xo.name == "lxml.html.HtmlElement"));
                    return Ok(is_elem);
                }
                return Err(raise(
                    "TypeError",
                    "isinstance() arg 2 must be a type, a tuple of types, or a union",
                ));
            };
            if xc.is_subclass(&tc) {
                return Ok(true);
            }
            // T2 (pluggy _static_hook_attr): CPython resolves
            // isinstance(x, C) as type(C).__instancecheck__(C, x) — the
            // hook lives on the TARGET's metaclass, never the subject's.
            // The old arm consulted the SUBJECT class's metaclass, whose
            // chain (NodeMeta/ABCMeta ⊂ type) subclass-matched every
            // user-class target: isinstance(session_instance,
            // AnyUserClass) answered True and pluggy treated Session
            // instances as classes (unbound hookimpls → "missing 1
            // required positional argument: 'self'"). For a plain
            // instance subject with no MRO match, CPython answers False;
            // a target with a custom metaclass hook is handled via
            // class_isinstance's target-metaclass arm.
            if matches!(x, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance) {
                // W112: resolve __instancecheck__ at the PYTHON level via
                // attr_get on the target class - CPython semantics are
                // type(C).__instancecheck__(C, x), and the metaclass
                // pointer path misses user-metaclass classes whose stored
                // meta degenerated to 'type' (collections.abc Mapping in
                // the _collections_abc import flow). ABCMeta.__instance
                // check__ does the structural hook + registration walk.
                let rc = crate::interp::current_interp_handle();
                // CPython consults type(C).__instancecheck__ ONLY (the
                // metaclass), never the class's own MRO - looking up the
                // attr on C itself pulls unrelated hooks (typing
                // _GenericAlias) and breaks their call convention.
                if let Some(meta_v) = (|| {
                    let tcls = crate::interp::attr_get_public(&rc, t, "__class__").ok()??;
                    let hook = crate::interp::attr_get_public(&rc, &tcls, "__instancecheck__")
                        .ok()
                        .flatten()?;
                    // Issue #20 follow-up: the BASE type slot markers
                    // (type.__instancecheck__ seeded in type_class for the
                    // super()-chain escape hatch) are the STRUCTURAL answer
                    // this function itself implements below — consulting
                    // them here loops (marker call -> value_isinstance ->
                    // this arm -> marker call). CPython's slot wrapper is
                    // terminal: skip it and take the local structural path.
                    if matches!(&hook, Value::Obj(ho) if ho.kind == ap_obj::ObjKind::BuiltinFn
                        && matches!(ho.name.as_str(),
                            "type.__instancecheck__" | "type.__subclasscheck__"))
                    {
                        return None;
                    }
                    Some(hook)
                })() {
                    let r =
                        crate::interp::call_value_pub(&rc, &meta_v, &[t.clone(), x.clone()], &[])?;
                    return Ok(r.is_truthy());
                }
                // W112: ABC structural fallback - ABC classes carry
                // __subclasshook__ classmethods (Mapping:
                // _check_methods('__getitem__', ...)) that answer TRUE
                // for any class whose MRO supplies the protocol methods
                // (dict subclasses -> Mapping). Our runtime has no
                // C-level _abc registry, so run the hook directly:
                // t.__subclasshook__(type(x)); NotImplemented -> False.
                // Only for genuine ABCs: the target's metaclass chain
                // must be ABCMeta (a plain class with an unrelated
                // __subclasshook__ must not be consulted).
                let is_abc = base_type_ref(interp, t)?.map(|tc| {
                    let meta_name = tc
                        .metaclass
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|m| m.name.clone())
                        .unwrap_or_else(|| "<none>".to_string());
                    if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::GenDebug) {
                        eprintln!("[SUBHOOK] t={} meta={}", tc.name, meta_name);
                    }
                    meta_name == "ABCMeta"
                });
                if is_abc == Some(true) {
                    if let Ok(Some(subhook)) =
                        crate::interp::attr_get_public(&rc, t, "__subclasshook__")
                    {
                        let xcls = crate::interp::attr_get_public(&rc, x, "__class__")?;
                        if let Some(xcls) = xcls {
                            // The classmethod descr binds cls=t; call the
                            // UNBOUND function with (t, type(x)) via the
                            // descriptor protocol the same way __prepare__
                            // unwraps classmethods.
                            // W112: attr_get may return a BOUND method
                            // (cls already inside) or a raw function. A
                            // bound method takes only (xcls); a raw fn
                            // takes (t, xcls).
                            let (hook_fn, hook_args): (Value, Vec<Value>) = match &subhook {
                                Value::Obj(f) if f.kind == ap_obj::ObjKind::BoundMethod => {
                                    (subhook.clone(), vec![xcls.clone()])
                                }
                                Value::Obj(o)
                                    if o.kind == ap_obj::ObjKind::Descriptor
                                        && matches!(
                                            o.descr_kind
                                                .lock()
                                                .unwrap_or_else(|p| p.into_inner())
                                                .as_deref(),
                                            Some("classmethod")
                                        ) =>
                                {
                                    (
                                        o.func
                                            .lock()
                                            .unwrap_or_else(|p| p.into_inner())
                                            .clone()
                                            .unwrap_or_else(|| subhook.clone()),
                                        vec![t.clone(), xcls.clone()],
                                    )
                                }
                                _ => (subhook.clone(), vec![t.clone(), xcls.clone()]),
                            };
                            let r = crate::interp::call_value_pub(&rc, &hook_fn, &hook_args, &[])?;
                            if r.is_truthy() {
                                return Ok(true);
                            }
                        }
                    }
                }
                // W112 (structural): a dict/list-derived subject class
                // satisfies Mapping/MutableMapping/Sequence/etc via the
                // ABC __subclasshook__ in CPython (dict has __getitem__).
                // Our runtime lost the ABCMeta pointer in the
                // _collections_abc import flow, so run the equivalent
                // structural check directly.
                // gh #386: isinstance(functools.partial(...),
                // _functools.partial) — CPython's _functools.partial IS
                // functools.partial; our interned Type keyed
                // "functools.partial" (bare name "partial") must accept the
                // vendored Python partial-class instances (subject class
                // name "partial"). Resolved via __class__ (type_of's
                // class_ref may be unset on these instances).
                if matches!(type_name_of_check(t), "partial" | "functools.partial") {
                    let rc = crate::interp::current_interp_handle();
                    let cn = (|| {
                        let cv = crate::interp::attr_get_public(&rc, x, "__class__")
                            .ok()
                            .flatten()?;
                        crate::interp::attr_get_public(&rc, &cv, "__name__")
                            .ok()
                            .flatten()
                    })();
                    let name_s = match cn.as_ref() {
                        // __name__ on a class value rides the class-value
                        // marker (Namespace/Type name); strings also accepted
                        // for plain str names.
                        Some(Value::Obj(no)) => Some(no.name.clone()),
                        Some(Value::Str(sv)) => Some(sv.as_str().to_string()),
                        _ => None,
                    };
                    if name_s.as_deref() == Some("partial") {
                        return Ok(true);
                    }
                }
                if let Some(xct) = crate::classes::type_of(interp, x) {
                    if crate::classes::is_dict_derived(&xct)
                        && matches!(
                            type_name_of_check(t),
                            "Mapping"
                                | "MutableMapping"
                                | "Collection"
                                | "Iterable"
                                | "Container"
                                | "Sized"
                                | "Hashable"
                        )
                    {
                        return Ok(true);
                    }
                }
                return Ok(false);
            }
            // Custom metaclass __instancecheck__ (S-03-31; c033 Weird).
            if let Some(meta) = xc
                .metaclass
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                if let Some(hook) = meta.lookup("__instancecheck__") {
                    if matches!(&hook, Value::Obj(f) if f.kind == ap_obj::ObjKind::Function) {
                        let interp_rc = crate::interp::current_interp_handle();
                        let r = crate::interp::call_value_pub(
                            &interp_rc,
                            &hook,
                            &[class_value_for(&xc), x.clone()],
                            &[],
                        )?;
                        return Ok(r.is_truthy());
                    }
                }
            }
            // CLASS subject: isinstance(C, M) consults the metaclass chain
            // (type(C2) is M2 ⊂ M, c014/c032).
            if matches!(x, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass) {
                if let Some(meta) = xc
                    .metaclass
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                {
                    return Ok(meta.is_subclass(&tc));
                }
            }
            Ok(false)
        }
    }
}

/// Type name a check-target reports (class objects report their name).
pub fn type_name_of_check(t: &Value) -> &str {
    match t {
        Value::Obj(o) => o.name.as_str(),
        _ => "",
    }
}

/// The class payload for isinstance's LEFT argument (None -> builtin path).
fn type_for_check(interp: &Interpreter, x: &Value) -> Option<Arc<TypeRef>> {
    match x {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => o
            .type_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|rc| rc as Arc<TypeRef>),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Exception => exc_class(interp, &o.name),
        _ => None,
    }
}

/// issubclass(A, B) over class payloads.
pub fn value_issubclass(interp: &Interpreter, a: &Value, b: &Value) -> Result<bool, Flow> {
    // gh #467 (measured 3.14.7): a union target walks members SEQUENTIALLY
    // like isinstance — `issubclass(int, int|ForwardRef('X'))` is True
    // (int matched first), every walk that REACHES the ForwardRef member
    // raises the arg-2 TypeError (issubclass(str, int|fr), issubclass(
    // int, Union['Q',int])).
    if let Value::Obj(o) = b {
        if (o.kind == ap_obj::ObjKind::Namespace && o.name == "_Union")
            || (o.kind == ap_obj::ObjKind::Opaque && o.name == "__union__")
        {
            let members: Vec<Value> = o
                .slice_parts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            for m in &members {
                if crate::interp::is_forward_ref_arm(m) {
                    return Err(raise(
                        "TypeError",
                        "issubclass() arg 2 must be a class, a tuple of classes, or a union",
                    ));
                }
                let m_is_none = matches!(m, Value::None)
                    || matches!(m, Value::Obj(mo) if mo.kind == ap_obj::ObjKind::Type && mo.name == "NoneType");
                if m_is_none {
                    continue;
                }
                if value_issubclass(interp, a, m)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
    }
    match b {
        Value::Tuple(parts) => {
            for p in &parts.0 {
                // gh #467: sequential non-type-member posture (mirrors the
                // isinstance tuple walk — a ForwardRef element reached
                // raises the arg-2 TypeError, short-circuit wins first).
                if crate::interp::is_forward_ref_arm(p) {
                    return Err(raise(
                        "TypeError",
                        "issubclass() arg 2 must be a class, a tuple of classes, or a union",
                    ));
                }
                if value_issubclass(interp, a, p)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        _ => {
            let Some(ac) = base_type_ref(interp, a)? else {
                return Err(raise("TypeError", "issubclass() arg 1 must be a class"));
            };
            let Some(bc) = base_type_ref(interp, b)? else {
                if matches!(b, Value::Obj(o) if o.kind == ap_obj::ObjKind::Type) {
                    return Ok(false);
                }
                return Err(raise(
                    "TypeError",
                    "issubclass() arg 2 must be a class, a tuple of classes, or a union",
                ));
            };
            // 02.08-full part 1: a USER class is never a subclass of an
            // unrelated LEGACY type via the metaclass hook walk (the ABC
            // register path, e.g. Mapping.register(mappingproxy), probes
            // issubclass(Mapping, dict) and must see FALSE, or the cycle
            // check mis-fires and aborts the _collections_abc import).
            if ac.is_subclass(&bc) {
                return Ok(true);
            }
            if matches!(b, Value::Obj(o) if o.kind == ap_obj::ObjKind::Type)
                && matches!(a, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass)
            {
                return Ok(false);
            }
            // Custom metaclass __subclasscheck__ (S-03-31; c033 WS).
            // 02.04a fix pass (BUG-A): the hook lives on type(b) — CPython
            // resolves issubclass(a, b) as type(b).__subclasscheck__(b, a).
            // The old code consulted a's OWN metaclass and passed (a, a),
            // so _py_abc's register cycle check issubclass(Coroutine,
            // <coroutine type>) evaluated __subclasscheck__(Coroutine,
            // Coroutine) -> True -> "Refusing to create an inheritance
            // cycle" on `import pathlib`.
            if let Some(bct) = base_type_ref(interp, b)? {
                let meta = bct
                    .metaclass
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::DbgHook) {
                    let hn = match &meta {
                        Some(mt) => format!("meta={}", mt.name),
                        None => "no-meta".to_string(),
                    };
                    eprintln!("DBG hook b={} {hn}", bct.name);
                }
                if let Some(meta) = meta {
                    if let Some(hook) = meta.lookup("__subclasscheck__") {
                        if matches!(&hook, Value::Obj(f) if f.kind == ap_obj::ObjKind::Function) {
                            let interp_rc = crate::interp::current_interp_handle();
                            let r = crate::interp::call_value_pub(
                                &interp_rc,
                                &hook,
                                &[class_value_for(&bct), a.clone()],
                                &[],
                            )?;
                            if ap_obj::debug_flags::debug_flag(
                                ap_obj::debug_flags::ApxFlag::DbgHook,
                            ) {
                                eprintln!(
                                    "DBG hook res {} <= {}: {}",
                                    bct.name,
                                    match a {
                                        Value::Obj(o) => o.name.clone(),
                                        other => other.type_name().to_string(),
                                    },
                                    r.is_truthy()
                                );
                            }
                            return Ok(r.is_truthy());
                        }
                    }
                }
            }
            Ok(false)
        }
    }
}

// ===========================================================================
// Special-method type lookup (S-03-22/23): TYPE MRO only, never the
// instance dict.
// ===========================================================================

/// Look a special method up on the value's TYPE (MRO scan). Returns the
/// raw function value (unbound) + defining class.
pub fn special_lookup(
    interp: &Interpreter,
    v: &Value,
    name: &str,
) -> Option<(Value, Arc<TypeRef>)> {
    // Issue #66: EVERY arm below matches Value::Obj (the None fallback is
    // the `_ =>` arm); a non-Obj operand can never hit. Gating here removes
    // TWO RwLock acquisitions per non-Obj operand on every dunder probe
    // (the P09 loop's `hit += 1` / `is not None` paths pay this per step).
    // Behavior-identical by construction.
    if !matches!(v, Value::Obj(_)) {
        return None;
    }
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            // gh #600 R70 - THE DISPATCHER __call__ PRE-ARM: the NEP-18
            // wrapper's class is C-side (the C tp_call lives in numpy's
            // image) — answer the delegation marker BEFORE the class walk
            // (the UserInstance arm's dunder-rejection list filters
            // __call__ out further down).
            if o.name == "numpy._ArrayFunctionDispatcher" && name == "__call__" {
                let marker =
                    ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "__ap_cfn__.dispatcher_call");
                *marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![v.clone()];
                return Some((Value::Obj(marker), object_class(interp)));
            }
            // gh #600 R134 — THE KEEP-DIM REPR PRE-ARM (gated
            // APX_CE_R134_KEEPDIMS_REWRAP): the rewrapped (1,) instance
            // answers __repr__/__str__ from its scalar park before the
            // class walk (its type_ref is unset — the walk would decline
            // and repr falls to the generic form).
            if o.name == "numpy.ndarray"
                && matches!(name, "__repr__" | "__str__")
                && ap_ce::state::r134_kd_marker_parts_first_is_float(o)
                && ap_ce::chain_gates::r124_gate_on("APX_CE_R134_KEEPDIMS_REWRAP")
            {
                if let Some(ap_obj::value::Value::Str(s)) =
                    ap_ce::state::r134_kd_marker_answer(o, name)
                {
                    return Some((Value::Str(s), object_class(interp)));
                }
            }
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())?;
            // T5-R50 — the slot-wrapper dispatch PRE-ARM: object's virtual
            // __eq__/__ne__/__hash__ rows shadow the MRO lookup (the interned
            // numpy.dtype type inherits them), and the object-virtual face
            // answers identity — wrong for dtype instances whose real faces
            // are the image SLOT wrappers. The slotwrap family (identity-
            // gated on the registry) must WIN over the object row.
            if t.name == "numpy.dtype"
                && matches!(
                    name,
                    "__ge__" | "__le__" | "__gt__" | "__lt__" | "__ne__" | "__eq__" | "__hash__"
                )
                && ap_ce::state::foreign_slotwrap_type_named("numpy.dtype")
            {
                let marker = ap_obj::PyObject::new(
                    ap_obj::ObjKind::BuiltinFn,
                    format!("numpy.slotwrapper.{name}"),
                );
                // UNBOUND posture: user_compare calls f(self, other).
                return Some((Value::Obj(marker), t));
            }
            // gh #569 family 6 (Mock magic-method faces): a class-dict row
            // that is a DESCRIPTOR (unittest.mock MagicProxy carries
            // __get__ and creates the child mock on access) binds through
            // __get__(obj, owner) — the raw proxy returned unbound made
            // str(mock) die with "'MagicProxy' object is not callable".
            // CPython's slot machinery binds descriptors on every type
            // lookup; mirror that here. Non-descriptors (plain functions,
            // builtins) keep the (value, owner) shape the callers bind.
            if let Some((f, owner)) = t.lookup_with_owner(name) {
                if let Value::Obj(fo) = &f {
                    if fo.kind == ap_obj::ObjKind::UserInstance {
                        let is_descr =
                            crate::classes::special_lookup(interp, &f, "__get__").is_some();
                        if is_descr {
                            let owner_v = class_value_for_public(&owner);
                            let interp_arc = match crate::builtins_modules::current_interp() {
                                Some(i) => i,
                                None => return Some((f, owner)),
                            };
                            if let Ok(Some(bound)) =
                                crate::interp::attr_get_public(&interp_arc, &f, "__get__")
                            {
                                if let Ok(r) = crate::interp::call_value_pub(
                                    &interp_arc,
                                    &bound,
                                    &[v.clone(), owner_v],
                                    &[],
                                ) {
                                    return Some((r, owner));
                                }
                            }
                        }
                    }
                }
                return Some((f, owner));
            }
            // T5-R50 — the slot-wrapper INSTANCE dispatch face: the dtype
            // instance's class dict is empty (the real faces live in the
            // foreign type image's SLOT wrappers), so the ordering/eq
            // operator path (user_compare's special_lookup) must serve the
            // family marker here or `d1 >= d2` falls to the generic
            // rejection. Identity-gated on the slotwrap registry (the R46
            // name-table derailment lesson).
            if matches!(
                name,
                "__ge__" | "__le__" | "__gt__" | "__lt__" | "__ne__" | "__eq__" | "__hash__"
            ) {
                let owner_v = class_value_for_public(&t);
                let hit = match &owner_v {
                    Value::Obj(cvo) => ap_ce::state::foreign_class_has_slotwrap(cvo, name),
                    _ => None,
                };
                let hit = if hit == Some(true) {
                    hit
                } else if t.name == "numpy.dtype"
                    && ap_ce::state::foreign_slotwrap_type_named("numpy.dtype")
                {
                    Some(true)
                } else {
                    None
                };
                if hit == Some(true) {
                    let marker = ap_obj::PyObject::new(
                        ap_obj::ObjKind::BuiltinFn,
                        format!("numpy.slotwrapper.{name}"),
                    );
                    // UNBOUND posture: user_compare calls f(self, other);
                    // the marker call face handles the 2-arg shape.
                    return Some((Value::Obj(marker), t));
                }
            }
            return None;
        }
        // T1-d fix (incremental/_Inf inside Version tuples): elementwise
        // tuple ordering consults the ORDERING dunders on OBJECT elements
        // (Version.__lt__ → _cmp → _Inf().__lt__/__gt__). UserClass elements
        // answer their class-level dunders bound to the class value.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
            // W111: class-as-instance dunder PROTOCOL lookups (__bool__/
            // __len__/__iter__...) on a USER class must NOT resolve from
            // the class's own MRO — CPython only consults the METACLASS
            // (no metaclass __len__ => assert SomeClass is always True).
            // The MRO scan here made `assert self.pqclass` (pqclass = the
            // DownloaderAwarePriorityQueue class) call its unbound __len__
            // with self=the class -> AttributeError 'pqueues'.
            if name.starts_with("__")
                && name.ends_with("__")
                && matches!(
                    name,
                    "__bool__"
                        | "__len__"
                        | "__iter__"
                        | "__getitem__"
                        | "__contains__"
                        | "__call__"
                        | "__next__"
                        | "__enter__"
                        | "__exit__"
                        | "__eq__"
                        | "__lt__"
                        | "__le__"
                        | "__gt__"
                        | "__ge__"
                        | "__hash__"
                        | "__str__"
                        | "__repr__"
                )
            {
                // 02.08f (s026): a class-dict EXPLICIT assignment wins over
                // the metaclass-only rule (typing.Any sets Any.__repr__ in
                // the class dict; CPython repr(Any) uses it).
                if let Some(t) = o
                    .class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                {
                    let in_dict = t.dict.get(&Value::Str(PyString::new(name))).is_some();
                    if in_dict {
                        return t.lookup_with_owner(name);
                    }
                }
                return None;
            }
            let t = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()?;
            t.lookup_with_owner(name)
        }
        // 02.08-c: lxml elements answer len()/iter() dunders natively.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && (o.name == "lxml.etree._Element" || o.name == "lxml.html.HtmlElement")
                && matches!(name, "__len__" | "__iter__" | "__getitem__") =>
        {
            let marker =
                ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, format!("lxml.elem.{}", name));
            *marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![v.clone()];
            // owner type is unused by the marker dispatch path
            Some((Value::Obj(marker), object_class(interp)))
        }
        // T2 (wave-39): stream-derived user instances (CaptureIO etc) are
        // Opaque stream objects; super().__init__(buffer, ...) must bind
        // the base-stream init marker so the ctor args land in the attrs.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && matches!(
                    o.name.as_str(),
                    "TextIOWrapper"
                        | "BytesIO"
                        | "StringIO"
                        | "BufferedReader"
                        | "BufferedWriter"
                        | "FileIO"
                )
                && name == "__init__" =>
        {
            let marker = ap_obj::PyObject::new(
                ap_obj::ObjKind::BuiltinFn,
                format!("__ap_base_{}__init__", o.name),
            );
            *marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![v.clone()];
            Some((Value::Obj(marker), object_class(interp)))
        }
        // T2 (pytest collection): os.ScandirIterator iterates its cached
        // entries (CPython: scandir's iterator; our __iter__ marker yields
        // the stored list via the call_os surface).
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && o.name == "os.ScandirIterator"
                && name == "__iter__" =>
        {
            let marker =
                ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "os.ScandirIterator.__iter__");
            *marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![v.clone()];
            Some((Value::Obj(marker), object_class(interp)))
        }
        // 02.08 copy-gate (s030): collections.namedtuple classes carry
        // __repr__/_replace/__replace__ native markers in the class dict;
        // NamedTuple-kind instances must resolve them through the same
        // class-dict lookup UserInstance uses (the default `<NT object at>`
        // repr broke copy.replace output byte-parity).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::NamedTuple => {
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())?;
            t.lookup_with_owner(name)
        }
        // gh #600 R70 - THE DISPATCHER __call__ SPECIAL-LOOKUP FACE: the
        // NEP-18 wrapper instance's class is C-side (the C tp_call lives in
        // numpy's image; the UserInstance arm's dunder-rejection list
        // filtered __call__ out before the class-dict seed could answer).
        // CPython: the instance IS callable through the C type's tp_call.
        // Answer a delegation marker carrying the instance; the interp.rs
        // BuiltinFn call arm (__ap_cfn__.dispatcher_call) dispatches to the
        // instance's _implementation.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::UserInstance
                && o.name == "numpy._ArrayFunctionDispatcher"
                && name == "__call__" =>
        {
            let marker =
                ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "__ap_cfn__.dispatcher_call");
            *marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![v.clone()];
            Some((Value::Obj(marker), object_class(interp)))
        }
        _ => None,
    }
}

/// Look a special method up directly on a TYPE handle (MRO scan) — the
/// no-value-dispatch variant of [`special_lookup`] for sites that
/// already hold the `Arc<TypeRef>` (sortcmp's hoisted user-comparator
/// resolution: one lookup per SORT, not per compare).
pub fn special_lookup_typed(
    t: &std::sync::Arc<ap_obj::classes::TypeRef>,
    name: &str,
) -> Option<(Value, Arc<ap_obj::classes::TypeRef>)> {
    t.lookup_with_owner(name)
}

/// `obj.name` full protocol. Returns Err(Flow) only for real errors;
/// misses raise AttributeError with the pinned text (caller distinguishes
/// via the `quiet` form below when it needs Option semantics).
pub fn attr_get_protocol(interp: &Arc<Interpreter>, obj: &Value, name: &str) -> EResult {
    match attr_get_opt(interp, obj, name)? {
        Some(v) => Ok(v),
        // T2 fix: frame-protocol attrs must never AttributeError on ANY
        // object - frame walkers read frame.f_back / frame.f_code during
        // exception unwinds; a miss REPLACES the in-flight exception
        // (pytest Skipped) and derails the runtest protocol.
        None if name == "f_back" && matches!(obj, Value::Obj(_)) => Ok(Value::None),
        None if name == "f_code" && matches!(obj, Value::Obj(_)) => {
            let code = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "<code>");
            {
                let cattrs = code.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = cattrs.set(
                    Value::Str(PyString::new("co_filename")),
                    Value::Str(PyString::new("<antipythony>")),
                );
                let oname = match obj {
                    Value::Obj(o) => o.name.clone(),
                    _ => "<anon>".to_string(),
                };
                let _ = cattrs.set(
                    Value::Str(PyString::new("co_name")),
                    Value::Str(PyString::new(oname)),
                );
                // Wave-57: match the primary code stub's surface —
                // co_positions must resolve to a callable here too,
                // else `tb_frame.f_code.co_positions()` call-sites see
                // None and our runtime raises "'NoneType' object is not
                // callable" mid-unwind (twisted/pytest traceback walks).
                let _ = cattrs.set(
                    Value::Str(PyString::new("co_positions")),
                    Value::Obj(ap_obj::PyObject::new(
                        ap_obj::ObjKind::BuiltinFn,
                        "<code>.co_positions",
                    )),
                );
                let _ = cattrs.set(
                    Value::Str(PyString::new("co_firstlineno")),
                    Value::Int(ap_obj::Int::from_i64(1)),
                );
            }
            Ok(Value::Obj(code))
        }
        None => {
            // T5 opaque-__name__ diagnosis: name the exact object that misses.
            if std::env::var_os("APX_CE_TRACE").is_some() {
                if let Value::Obj(to) = obj {
                    eprintln!(
                        "[t5on] CLASSES-ATTR-MISS kind={:?} obj_name={} attr={}",
                        to.kind, to.name, name
                    );
                }
            }
            Err(crate::classes::attr_miss_raise(obj, name))
        }
    }
}

/// The display type name used in attribute errors (class name for
/// instances; exceptions report their class name).
fn type_name_of(v: &Value) -> String {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => o.name.clone(),
        // gh #469(a): namedtuple instances carry the class name on the
        // payload (oracle: "'Point' object has no attribute 'zzz'" — the
        // baseline degenerated to 'object').
        Value::Obj(o) if o.kind == ap_obj::ObjKind::NamedTuple => o.name.clone(),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Exception => o.name.clone(),
        // gh #502 (getargvalues wording): NamedTuple instances report their
        // CLASS name in attribute errors (CPython: "'ArgInfo' object has no
        // attribute 'varkw'" — the static "object"/"namedtuple" fallback
        // leaks the runtime kind name).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::NamedTuple => o.name.clone(),
        other => other.type_name().to_string(),
    }
}

/// Option-form attribute read (for hasattr / import surfaces).

/// 02.08 gap (s017/s031): slot-wrapper dunder table for interned builtin
/// types. CPython exposes arithmetic/conversion dunders on int/float/etc
/// as wrapper_descriptor objects; ours had no type-level answer, so
/// `getattr(int, "__add__")` raised AttributeError (s017 line 28) and
/// `int.__add__`-style capability probes (numbers ABC registration,
/// operator paths) failed. Only covers names that are NOT already
/// answered elsewhere (__repr__/__str__/__eq__/__hash__ keep their
/// existing surfaces). Returns a Descriptor whose type name is
/// "wrapper_descriptor" (PyObject::type_name Descriptor arm reports
/// self.name).
/// gh #501 remainder: CPython member faces of the frame/traceback/code/
/// property/descriptor TYPE classes. Returns the CPython member KIND name
/// ("getset_descriptor" / "member_descriptor" / "method_descriptor" /
/// "wrapper_descriptor") when `type_name`'s face carries `attr`; None when
/// the pair is not part of the oracle face. Kind truth probed live on
/// /opt/homebrew/bin/python3.14 (3.14.7).
fn descriptor_face_marker(type_name: &str, attr: &str) -> Option<&'static str> {
    const TRACEBACK_GETSETS: &[&str] = &["tb_next", "tb_lineno"];
    const TRACEBACK_MEMBERS: &[&str] = &["tb_frame", "tb_lasti"];
    const FRAME_GETSETS: &[&str] = &[
        "f_back",
        "f_builtins",
        "f_code",
        "f_generator",
        "f_globals",
        "f_lasti",
        "f_lineno",
        "f_locals",
        "f_trace",
        "f_trace_opcodes",
    ];
    const FRAME_MEMBERS: &[&str] = &["f_trace_lines"];
    const FRAME_METHODS: &[&str] = &["clear"];
    const CODE_GETSETS: &[&str] = &[
        "co_code",
        "co_varnames",
        "co_cellvars",
        "co_freevars",
        "co_lnotab",
        "_co_code_adaptive",
    ];
    const CODE_MEMBERS: &[&str] = &[
        "co_argcount",
        "co_consts",
        "co_exceptiontable",
        "co_filename",
        "co_firstlineno",
        "co_flags",
        "co_kwonlyargcount",
        "co_linetable",
        "co_name",
        "co_names",
        "co_nlocals",
        "co_posonlyargcount",
        "co_qualname",
        "co_stacksize",
    ];
    const CODE_METHODS: &[&str] = &[
        "co_branches",
        "co_lines",
        "co_positions",
        "replace",
        "_varname_from_oparg",
    ];
    const PROPERTY_DUNDERS: &[&str] = &[
        "__get__",
        "__set__",
        "__delete__",
        "__set_name__",
        "__getstate__",
    ];
    match type_name {
        "traceback" | "<traceback>" => {
            if TRACEBACK_GETSETS.contains(&attr) {
                Some("getset_descriptor")
            } else if TRACEBACK_MEMBERS.contains(&attr) {
                Some("member_descriptor")
            } else {
                None
            }
        }
        "frame" | "<frame>" => {
            if FRAME_GETSETS.contains(&attr) {
                Some("getset_descriptor")
            } else if FRAME_MEMBERS.contains(&attr) {
                Some("member_descriptor")
            } else if FRAME_METHODS.contains(&attr) {
                Some("method_descriptor")
            } else {
                None
            }
        }
        "code" | "<code>" => {
            if CODE_GETSETS.contains(&attr) {
                Some("getset_descriptor")
            } else if CODE_MEMBERS.contains(&attr) {
                Some("member_descriptor")
            } else if CODE_METHODS.contains(&attr) {
                Some("method_descriptor")
            } else {
                None
            }
        }
        // inspect.isdatadescriptor(C.p) reads type(C.p).__set__; CPython's
        // property type also answers __get__/__delete__ (data descriptor).
        "property" => {
            if PROPERTY_DUNDERS.contains(&attr) {
                Some("wrapper_descriptor")
            } else {
                None
            }
        }
        // int.__add__-family unbound method markers: CPython's
        // method_descriptor TYPE answers __get__ (non-data descriptor).
        "method_descriptor" => {
            if attr == "__get__" {
                Some("wrapper_descriptor")
            } else {
                None
            }
        }
        _ => None,
    }
}

fn slot_wrapper_marker(type_name: &str, attr: &str) -> Option<Value> {
    use ap_obj::value::PyString;
    use ap_obj::{ObjKind, PyObject};
    const NUMERIC_TYPES: &[&str] = &["int", "float", "bool"];
    const SEQ_TYPES: &[&str] = &["str", "bytes", "list", "tuple"];
    const NUMERIC_DUNDERS: &[&str] = &[
        "__add__",
        "__radd__",
        "__sub__",
        "__rsub__",
        "__mul__",
        "__rmul__",
        "__truediv__",
        "__rtruediv__",
        "__floordiv__",
        "__rfloordiv__",
        "__mod__",
        "__rmod__",
        "__divmod__",
        "__rdivmod__",
        "__pow__",
        "__rpow__",
        "__lshift__",
        "__rlshift__",
        "__rshift__",
        "__rrshift__",
        "__and__",
        "__rand__",
        "__or__",
        "__ror__",
        "__xor__",
        "__rxor__",
        "__neg__",
        "__pos__",
        "__abs__",
        "__invert__",
        "__int__",
        "__float__",
        "__index__",
        "__round__",
        "__trunc__",
        "__floor__",
        "__ceil__",
    ];
    const SEQ_DUNDERS: &[&str] = &["__add__", "__mul__", "__rmul__"];
    let is_num = NUMERIC_TYPES.contains(&type_name);
    let is_seq = SEQ_TYPES.contains(&type_name);
    let hit = if is_num {
        NUMERIC_DUNDERS.contains(&attr)
    } else if is_seq {
        SEQ_DUNDERS.contains(&attr)
    } else {
        false
    };
    if hit {
        let w = PyObject::new(ObjKind::Descriptor, "wrapper_descriptor");
        // type(x).__name__ routes through descr_kind (interp.rs type arm
        // 11798); CPython names slot wrappers "wrapper_descriptor".
        *w.descr_kind.lock().unwrap_or_else(|p| p.into_inner()) =
            Some("wrapper_descriptor".to_string());
        Some(Value::Obj(w))
    } else {
        None
    }
}

pub fn attr_get_opt(
    interp: &Arc<Interpreter>,
    obj: &Value,
    name: &str,
) -> Result<Option<Value>, Flow> {
    match obj {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            // T5-R71 — THE NDARRAY INSTANCE METHOD-SURFACE FACE (the
            // x.dot(x) wall, gh #600 R71). The ndarray returned by
            // empty()/ones() crosses as a UserInstance whose CLASS token
            // is the heaptype mint named `heaptype` (the ob_type word is
            // numpy's real PyArray_Type block, recorded at mint). A plain
            // method read (x.dot) must answer numpy's own tp_methods row
            // — BuiltinFn-kind marker `numpy.method.<name>` with the
            // defining block + the INSTANCE parked in slice_parts (the
            // call face blrs numpy's own fn with the instance handle).
            // Identity: address-keyed (find_method_foreign_for_block on
            // the instance's class mint block) — the R47 no-answer-
            // without-the-image rule. Gate: APX_CE_R71_ARRMETHODS (the
            // walk arm's gate; no row exists without the walk).
            if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
                let is_arr_inst = o.name == "numpy.ndarray"
                    && !matches!(name, "__class__" | "__dict__" | "__name__" | "__doc__");
                // gh #600 R134 — THE KEEP-DIM PRE-EMPT (gated
                // APX_CE_R134_KEEPDIMS_REWRAP): the rewrapped (1,) instance
                // (slice_parts[0] = the decoded scalar Float, NOT an Int
                // defining block) answers its surface from its own park
                // BEFORE the block-keyed route (parts[0] is not a block —
                // the row lookup would decline with AttributeError).
                if is_arr_inst
                    && ap_ce::chain_gates::r124_gate_on("APX_CE_R134_KEEPDIMS_REWRAP")
                    && ap_ce::state::r134_kd_marker_parts_first_is_float(o)
                {
                    if let Some(v) = ap_ce::state::r134_kd_marker_answer(o, name) {
                        return Ok(Some(v));
                    }
                    // Not a kd-surface name (e.g. `.sum` unbound fetch IS a
                    // kd name; `.flat` is not) — fall through to the R119
                    // headless face which answers AttributeError CPython-exact.
                }
                if is_arr_inst {
                    // The instance's class mint block: parked in slice_parts[0]
                    // at mint time (the R71 mint face), typed Int.
                    let block_addr = o
                        .slice_parts
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .first()
                        .and_then(|v| match v {
                            Value::Int(i) => Some(i.to_i64().unwrap_or(0) as usize),
                            _ => None,
                        });
                    if let Some(ba) = block_addr {
                        if ba > 0x1000
                            && ap_ce::api::find_method_foreign_for_block(ba, name).is_some()
                        {
                            if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                                eprintln!(
                                    "[r71] INSTANCE-METHOD-FETCH name={} block={ba:#x}",
                                    name
                                );
                            }
                            let marker = ap_obj::PyObject::new(
                                ap_obj::ObjKind::BuiltinFn,
                                format!("numpy.method.{name}"),
                            );
                            {
                                let mut parts =
                                    marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                                parts.push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(
                                    ba as i64,
                                )));
                                // The INSTANCE itself (not a handle int) —
                                // the call face's self conversion.
                                parts.push(obj.clone());
                            }
                            return Ok(Some(Value::Obj(marker)));
                        }
                    }
                }
            }
            // gh #600 R119 — THE HEADLESS-INSTANCE GETSET FACE (gated
            // APX_CE_R119_INSTANCE, the read half of the setattr face).
            // The R119 ndarray instance tokens are HEADLESS UserInstances
            // (identity rides slice_parts, type_ref None). Their attr
            // surface is the defining type's tp_getset IMAGE table
            // (shape/dtype/size/T/... — CPython: instance attr reads walk
            // ob_type's getset rows) plus the walked tp_methods rows.
            // Face: a `name` row on the parked defining block answers the
            // marker `numpy.method.<name>` (the same BuiltinFn shape the
            // method-surface face mints — the call face blrs numpy's own
            // fn with the instance as self; a PyGetSetDef getter is
            // (PyObject*, void*) = a 2-arg C ABI the marker call face
            // handles the same way). Row-existence identity: the walked
            // image (R47 no-answer-without-image rule). A MISS falls to
            // None (the caller raises CPython-exact) instead of the
            // type_ref walk's SystemError. Gate keeps every posture
            // without the env byte-identical.
            if ap_ce::chain_gates::r124_gate_on("APX_CE_R119_INSTANCE")
                && o.type_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .and_then(|w| w.upgrade())
                    .is_none()
                && !matches!(name, "__class__" | "__dict__" | "__name__" | "__doc__")
            {
                let block_addr = o
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .first()
                    .and_then(|v| match v {
                        Value::Int(i) => Some(i.to_i64().unwrap_or(0) as usize),
                        _ => None,
                    });
                if let Some(ba) = block_addr {
                    if ba > 0x1000 {
                        let method_hit =
                            ap_ce::api::find_method_foreign_for_block(ba, name).is_some();
                        let getset_hit = ap_ce::state::foreign_tp_getsets()
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get(&ba)
                            .map(|names| names.iter().any(|n| n == name))
                            .unwrap_or(false);
                        if method_hit || getset_hit {
                            if std::env::var_os("APX_CE_R119_TRACE").is_some() {
                                eprintln!(
                                    "[r119] INSTANCE-GETSET-FETCH name={name} block={ba:#x} method={method_hit} getset={getset_hit}"
                                );
                            }
                            // gh #600 R119 — GETSET-ONLY rows are VALUES on
                            // CPython (x.shape is the tuple, not a bound
                            // method): call numpy's own getter NOW via the
                            // tp_getset ABI (ce_bridge::call_foreign_getset_get,
                            // the (self, closure) contract). Only when the row
                            // is getset-EXCLUSIVE — method rows keep the
                            // marker route (the call face resolves their
                            // METH flags).
                            if getset_hit && !method_hit {
                                let self_handle = ap_ce::state::from_value(&obj.clone());
                                if let Some(r) =
                                    crate::ce_bridge::call_foreign_getset_get(ba, self_handle, name)
                                {
                                    return r.map(Some);
                                }
                                // The getter walk declined — fall through to
                                // the standing miss flow (never guess).
                            } else {
                                let marker = ap_obj::PyObject::new(
                                    ap_obj::ObjKind::BuiltinFn,
                                    format!("numpy.method.{name}"),
                                );
                                {
                                    let mut parts = marker
                                        .slice_parts
                                        .lock()
                                        .unwrap_or_else(|p| p.into_inner());
                                    parts.push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(
                                        ba as i64,
                                    )));
                                    // The INSTANCE itself — the call face's self.
                                    parts.push(obj.clone());
                                }
                                return Ok(Some(Value::Obj(marker)));
                            }
                        }
                    }
                }
                // A miss falls to the standing flow (attrs consult + the
                // CPython-exact None miss) — never an early answer.
            }
            let t = match o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())
            {
                Some(t) => t,
                // W112: dead type_ref (dropped weakref) - the instance
                // keeps its attrs; consult them before giving up so
                // slot/attr reads survive class-weakref drops in
                // long pytest flows (unraisable collector family).
                None => {
                    // Issue #172: never hold the attrs guard across a
                    // generic dict probe — the replayed values_eq can
                    // re-lock this instance's attrs (self-keyed dict).
                    let attrs = {
                        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                        a.clone()
                    }; // attrs guard released here
                    if let Some(v) = attrs.get(&Value::Str(PyString::new(name))) {
                        return Ok(Some(v));
                    }
                    return Ok(None);
                }
            };
            instance_attr(interp, obj, o, &t, name).map(Some)
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
            // T5-R71 — THE HEAPTYPE-CLASS METHOD-SURFACE FACE (the
            // x.dot(x) wall's actual fetch shape, gh #600 R71). The
            // ndarray instance crosses to Python as a CLASS-LESS token
            // whose type_of answers the interned TYPE object named
            // `heaptype` (the mint's tp_name placeholder); every method
            // read (x.dot/x.shape/...) lands on THIS object and the
            // default Type arm AttributeErrors. When the R71 gate is on,
            // the receiver IS the heaptype token, the fetch is NOT an
            // identity/special name, and the name carries a registered
            // FOREIGN image row (the walked ndarray surface), answer
            // numpy.method.<name> (the instance rides args[0] at call
            // time — the unbound shape). Identity: row-existence in the
            // walked registry (the R47 no-answer-without-image rule).
            if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some()
                && (o.name == "heaptype" || o.name == "numpy.ndarray")
                && !matches!(
                    name,
                    "__class__" | "__dict__" | "__name__" | "__doc__" | "__init__" | "__new__"
                )
            {
                // The defining block: parked in slice_parts[0] at the mint
                // (the R71 name-bridge mint); the bare heaptype token (no
                // park) falls back to the walked registry module row.
                let block_addr = o
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .first()
                    .and_then(|v| match v {
                        Value::Int(i) => Some(i.to_i64().unwrap_or(0) as usize),
                        _ => None,
                    });
                let hit = block_addr
                    .filter(|&b| b > 0x1000)
                    .and_then(|b| ap_ce::api::find_method_foreign_for_block(b, name))
                    .or_else(|| {
                        // The bare `heaptype`-named token: the row identity
                        // is module-scoped (the walk keyed numpy.ndarray's
                        // rows under module "numpy") — the R47 rule holds
                        // because the rows only exist after the walk.
                        if o.name == "heaptype" {
                            ap_ce::api::find_method_foreign_module_first(name)
                        } else {
                            None
                        }
                    });
                if let Some((flags, _f)) = hit {
                    if std::env::var_os("APX_CE_R71_TRACE").is_some() {
                        eprintln!(
                            "[r71] CLASS-FETCH name={name} block={:?} flags={flags:#x}",
                            block_addr
                        );
                    }
                    let marker = ap_obj::PyObject::new(
                        ap_obj::ObjKind::BuiltinFn,
                        format!("numpy.method.{name}"),
                    );
                    {
                        let mut parts =
                            marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                        if let Some(b) = block_addr {
                            parts.push(ap_obj::Value::Int(ap_obj::int::Int::from_i64(b as i64)));
                        }
                        // The INSTANCE rides as self: this UserClass token IS
                        // the ndarray crossing (the class-value-shaped
                        // instance mint) — bound-method semantics.
                        parts.push(Value::Obj(o.clone()));
                    }
                    return Ok(Some(Value::Obj(marker)));
                }
            }
            // T5-R54 — THE NUMERICTYPES SCALAR-METHOD FACE, CLASS_REF-AGNOSTIC.
            // The R53 arm sat in the None-class_ref early-return branch, but
            // the scalar tokens carry a POPULATED class_ref by fetch time (the
            // type_of/R49 faces synthesize it on the first __name__ read), so
            // the read routed to class_attr_get and the arm never ran. Gate
            // HERE, before the class_ref dispatch, on the same three-way gate:
            // family spelling + registered token + oracle-slot-backed row.
            // BuiltinFn-kind marker; NO TypeRef synthesis (the R48B lesson).
            if name == "as_integer_ratio" || name == "bit_count" {
                let r54_hit = match name {
                    "as_integer_ratio" => scalar_float_family(&o.name),
                    "bit_count" => scalar_int_family(&o.name),
                    _ => false,
                } && ap_ce::state::is_scalar_family_token(&o.name);
                if r54_hit {
                    if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                        eprintln!("[r53] SCALARMETHOD-FETCH-54 t={} name={}", o.name, name);
                    }
                    return Ok(Some(Value::Obj(ap_obj::PyObject::new(
                        ap_obj::ObjKind::BuiltinFn,
                        format!("numpy.scalarmethod.{name}"),
                    ))));
                }
            }
            // 02.09b P7: RwLock read — reentrant-safe for recursive attr
            // probes on the same class (the pre-flip shared RefCell borrow
            // semantics); the enum/unittest import path self-deadlocked on
            // an exclusive Mutex here.
            let t = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let t = match t {
                Some(t) => t,
                // T5-R46: a FOREIGN-TYPE class token (the to_value mint —
                // numpy's flatiter/generic/ndarray class blocks crossing to
                // Python) carries no class_ref until the first type_of call.
                // A raw attr read (add_newdoc's getattr(flatiter, 'base'))
                // hit the None-class_ref early return and the caller raised
                // "'type' object has no attribute 'base'". Populate the
                // synthesized object-derived TypeRef (the type_of foreign arm
                // — same cache, one identity) and route the read through the
                // class protocol so __base__/__mro__/class surfaces answer.
                None => {
                    // T5-R46 FINAL SHAPE: the foreign-class class-protocol
                    // population proved REGRESSIVE (the numpy.dtypes C
                    // registration band counts 25 → 2 with it active — the
                    // class protocol answering __base__-family names where
                    // the parent build's AttributeError (swallowed by
                    // numpy's own try/except) kept the band byte-identical;
                    // and switching it off segfaults with the other faces
                    // live). Restore the parent-exact early return.
                    //
                    // T5-R48B (the R46-priced residual, NAMED): the
                    // derailment consumer is the __name__ fetch on the
                    // dtypes meta class tokens — 25 tokens x 2 fetches
                    // (trace: APX_CE_R48B_CLASSPROTO + APX_CE_R48B_TRACE,
                    // dtband probe, 50/50 FOREIGN-CLASSPROTOCOL-FETCH
                    // name=__name__, ZERO __base__/getset-family traffic),
                    // and answering it DOTTED (via a synthesized TypeRef
                    // named 'numpy.dtypes.BoolDType') derails the band
                    // 17 -> 8 deterministic 2/2 while answering the SHORT
                    // tail (CPython __name__ semantics: 'BoolDType')
                    // PRESERVES it 17==17 2/2 at the identical stop. The
                    // transient-TypeRef recreation itself also reproduced
                    // the R46 'reverting the population alone SIGSEGV'd'
                    // entanglement (nondeterministic ~1/5 dbg SIGSEGV with
                    // the synth arm live, gate-off clean 10/10) — signal-
                    // exit rule: the TypeRef-synth recreation is STRIPPED;
                    // only the direct short-tail __name__ answer (trace-
                    // gated, zero persistent state) is kept. Priced shape
                    // for the R49 slot-wrapper face: the __name__ arm must
                    // answer CPython-SHORT or not at all.
                    //
                    // T5-R49 (the post-miss wrap divergence, NAMED and
                    // A/B-proven): the consumer of __name__ on the dtype
                    // meta tokens is numpy/dtypes.py:_add_dtype_helper —
                    // the C band calls it once per legacy wrap with the
                    // (dotted) wrapper module path string the .so carries
                    // ('numpy.dtypes.BoolDType', 33 literals at
                    // __cstring 0x29b4c5..), and the helper does
                    //   setattr(dtypes, DType.__name__, DType)
                    //   __all__.append(DType.__name__)
                    // (the 2 fetches per token the R48B trace counted).
                    // The FETCHED STRING IS THE REGISTRATION KEY: dotted
                    // -> setattr('numpy.dtypes.BoolDType') misses the
                    // probe's short-name hasattr. THE ALIAS ARM: the C
                    // table pairs every entry with a SECOND short alias
                    // ('Bool', 'Byte', ..., 25 strings at
                    // __cstring 0x10856..) passed as the helper's `alias`
                    // arg; the helper setattr()s the alias TOO — but only
                    // for the entries whose alias the darwin
                    // set_typeinfo table actually carries (Byte..UInt64
                    // = wraps 2..9 survive under the dotted recreate
                    // because their ALIAS key lands; Bool + wraps
                    // 10..25 die because their alias setattr is gated
                    // off the same name-shape compare). Gate:
                    // APX_CE_R49_DOTTEDNAME flips this arm to answer the
                    // DOTTED o.name (the R48B recreation posture);
                    // APX_CE_R49_TRACE prints the answered shape.
                    let dotted = std::env::var_os("APX_CE_R49_DOTTEDNAME").is_some();
                    if (std::env::var_os("APX_CE_R48B_CLASSPROTO").is_some() || dotted)
                        && name == "__name__"
                        && ap_ce::state::is_foreign_type_class_value(o)
                    {
                        let short = o.name.rsplit('.').next().unwrap_or(&o.name).to_string();
                        let answer = if dotted { o.name.clone() } else { short };
                        if std::env::var_os("APX_CE_R48B_TRACE").is_some()
                            || std::env::var_os("APX_CE_R49_TRACE").is_some()
                        {
                            eprintln!(
                                "[r49] FOREIGN-CLASSPROTOCOL-{}NAME t={} -> {}",
                                if dotted { "DOTTED" } else { "SHORT" },
                                o.name,
                                answer
                            );
                        }
                        return Ok(Some(Value::Str(PyString::new(answer.as_str()))));
                    }
                    // T5-R53 — THE NUMERICTYPES SCALAR-METHOD FACE (the
                    // as_integer_ratio wall, gh #600). numpy's
                    // _add_newdocs_scalars.py float band (line 320:
                    // half/single/double/longdouble x as_integer_ratio +
                    // is_integer) and int band (line 360: the twelve
                    // int/uint spellings x bit_count) fetch the rows via
                    // add_newdoc's tuple branch:
                    //   _add_docstring(getattr(new, attr), docstring)
                    // — the getattr is OUTSIDE numpy's try/except (the try
                    // wraps only the add_docstring C call), so the miss
                    // stops the import parent-exactly. The consumer is the
                    // None-class_ref early-return arm (this arm): the
                    // scalar class tokens never get a TypeRef (numpy never
                    // calls type_of on them), so class_attr_get's R47/R50
                    // image faces never run. THE R46 LESSON, respected: no
                    // NAME-TABLE answer without the image — the gate here
                    // is the dtypemeta registry (note_dtypemeta_class —
                    // populated at the to_value foreign-type mint, the SAME
                    // registration that de-dupes np.float16/np.half to one
                    // Arc) PLUS the token's own tp_name text being a numpy
                    // scalar-family spelling AND the row restricted to the
                    // oracle-slot-backed set. BuiltinFn-kind marker (the
                    // R46 Descriptor-kind SIGBUS lesson); NO TypeRef
                    // synthesis (the R48B signal-exit landmine — this arm
                    // returns the marker directly, the token stays
                    // class-less). The marker dispatch (interp.rs
                    // numpy.scalarmethod.* face) answers the VALUE rows
                    // through the gh #215 pyfloat/pyint faces.
                    if name == "as_integer_ratio" || name == "bit_count" {
                        let r53_hit = match name {
                            "as_integer_ratio" => scalar_float_family(&o.name),
                            "bit_count" => scalar_int_family(&o.name),
                            _ => false,
                        } && ap_ce::state::is_scalar_family_token(&o.name);
                        if r53_hit {
                            if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                                eprintln!("[r53] SCALARMETHOD-FETCH t={} name={}", o.name, name);
                            }
                            return Ok(Some(Value::Obj(ap_obj::PyObject::new(
                                ap_obj::ObjKind::BuiltinFn,
                                format!("numpy.scalarmethod.{name}"),
                            ))));
                        }
                    }
                    let _ = interp;
                    return Ok(None);
                }
            };
            class_attr_get(interp, obj, &t, name).map(Some)
        }
        // W110 (T2): interned builtin Type objects (dict.__bases__,
        // dict.__init__, ...) have no class_ref payload but still answer
        // through class_attr_get — synthesize a native TypeRef whose MRO
        // ends in object (dict/int/etc bases are object in CPython too).
        //
        // NO CACHE HERE (reverted 2026-11-06 sibling WIP): caching the
        // synthesized TypeRef in o.class_ref poisons interned builtin
        // types PERMANENTLY — a later getattr that reaches this arm with
        // a name the synthesized object-only MRO cannot answer silently
        // degrades real class surfaces (repro: `import inspect` then
        // `raise SystemExit(0)` died in enum.py __set_name__ with
        // `_flag_mask_ |= object`; gc_differential unittest-runner
        // failed). The leak this aimed at is covered by the base_type_ref
        // cache arm (classes.rs:1561) for class-creation paths; per-access
        // attr synthesis stays uncached by design — it allocates one
        // throwaway TypeRef per miss, which is MB-scale transient garbage
        // under the GC heap, not the GB-scale permanent-pin class.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Type => {
            let obj_t = object_class(interp);
            // Plan 10 S2 slice 3 (gh #462 restore): the weakref ref type's
            // __name__ is "ReferenceType" (the marker name is the registry
            // key "ref").
            let display = if o.name == "ref" {
                "ReferenceType".to_string()
            } else {
                o.name.clone()
            };
            let t = match TypeObject::create(
                display.clone(),
                display,
                vec![obj_t.clone()],
                PyDict::new(),
                TypeFlags::default(),
                None,
            ) {
                Ok(t) => t,
                Err(_) => return Ok(None),
            };
            // gh #598/#599 (str/Enum shared wall): for interned BUILTIN type
            // names the throwaway payload's faces must present the interned
            // Type PyObject as the class value — __mro__/__bases__ elements
            // answer through class_value_for(payload), and enum.py
            // _find_data_type_ (vendored, W110 band) adds the MRO element to
            // data_types verbatim. Without the wiring, _member_type_ was a
            // fresh `<class '__main__.str'>` UserClass and every
            // `member_type is str` identity check inside enum.py went False
            // (CPython: True) — the downstream _find_new_ substitution then
            // called the builtins.str callable face and member creation died
            // at the 2-arg decode TypeError. Install-if-none (make_class_value
            // adopts an existing value), same discipline as the base_type_ref
            // arm above.
            if matches!(
                o.name.as_str(),
                "int"
                    | "str"
                    | "float"
                    | "bytes"
                    | "tuple"
                    | "list"
                    | "dict"
                    | "set"
                    | "frozenset"
                    | "bool"
                    | "complex"
                    | "range"
                    | "slice"
                    | "bytearray"
            ) {
                let existing = t
                    .class_value
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if existing.is_none() {
                    *(t.class_value.write().unwrap_or_else(|p| p.into_inner())) =
                        Some(Value::Obj(o.clone()));
                }
            }
            // gh #598/#599 second half: `getattr(<interned builtin Type>,
            // '__new__')` must answer the TYPE'S slot face, not the
            // object.__new__ virtual marker. enum._find_new_ probes
            // `getattr(member_type, '__new__')`; answering __object_new2__
            // made its W110 band substitute the builtins CALLABLE
            // (`builtins.str`) as _new_member_, so member creation ran
            // str(cls, 'a') — the 2-arg decode face — and died. Answer the
            // per-type ctor marker (the W113 container-marker twin: tuple
            // already answers __tuple__new__); the interp dispatch arm mints
            // the derived wrapper instance exactly like the tuple face.
            if name == "__new__"
                && matches!(
                    o.name.as_str(),
                    "int"
                        | "str"
                        | "float"
                        | "bytes"
                        | "dict"
                        | "set"
                        | "frozenset"
                        | "bool"
                        | "complex"
                        | "range"
                        | "bytearray"
                )
            {
                let f = ap_obj::PyObject::new(
                    ap_obj::ObjKind::BuiltinFn,
                    format!("{}.__new__", o.name),
                );
                return Ok(Some(Value::Obj(f)));
            }
            let cls_v = ap_obj::classes::make_class_value(t.clone());
            match class_attr_get(interp, &cls_v, &t, name) {
                Ok(v) => Ok(Some(v)),
                Err(_) => {
                    // 02.08 gap (s017/s031): slot-wrapper dunders on interned
                    // builtin types (int.__add__ etc). These currently raise
                    // AttributeError; CPython answers every arithmetic/
                    // conversion dunder with a wrapper_descriptor. Synthesize
                    // a Descriptor marker named "wrapper_descriptor" so
                    // type(int.__add__).__name__ matches CPython; the actual
                    // BINOP dispatch never routes through these markers
                    // (native paths handle arithmetic directly).
                    if let Some(w) = slot_wrapper_marker(&o.name, name) {
                        return Ok(Some(w));
                    }
                    // gh #446: property's type face must answer the descriptor
                    // dunders CALLABLY — typing.NamedTupleMeta runs
                    // `type(val).__set_name__(val, cls, key)` over every
                    // namespace member (httpx's ParseResult carries @property
                    // members), and the old face marker (a bare
                    // wrapper_descriptor with no identity) was not callable ->
                    // TypeError "'object' object is not callable" killed the
                    // class body. The marker name carries WHICH dunder it is
                    // ("property.__set_name__") so the call arm can serve the
                    // face; descr_kind stays "wrapper_descriptor" so type()
                    // keeps reporting CPython's face.
                    if o.name == "property" && name == "__set_name__" {
                        let w = ap_obj::PyObject::new(
                            ap_obj::ObjKind::Descriptor,
                            "property.__set_name__",
                        );
                        *w.descr_kind.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some("wrapper_descriptor".to_string());
                        return Ok(Some(Value::Obj(w)));
                    }
                    // gh #501 remainder: the frame/traceback/code TYPE faces
                    // carry CPython's getset/member/method_descriptor members
                    // (types.TracebackType.tb_next, types.FrameType.f_back/
                    // f_code/f_globals, types.CodeType.co_code, ...). The
                    // auto-classed faces mint empty TypeRefs, so every
                    // hasattr(types.X, member) missed. CPython kind truth
                    // table (probed 3.14.7):
                    //   traceback: tb_next/tb_lineno getset, tb_frame/tb_lasti member
                    //   frame: f_back/f_code/f_locals/f_globals/f_lineno/
                    //          f_lasti/f_trace/f_builtins/f_trace_opcodes/
                    //          f_generator getset, f_trace_lines member,
                    //          clear method_descriptor
                    //   code: co_code/co_varnames/co_cellvars/co_freevars/
                    //         co_lnotab/_co_code_adaptive getset; the rest
                    //         member; co_positions/co_lines/co_branches/
                    //         replace/_varname_from_oparg method_descriptor
                    //   property type: __get__/__set__/__delete__/__set_name__/
                    //          __getstate__ (inspect.isdatadescriptor reads
                    //          type(C.p).__set__)
                    //   method_descriptor type: __get__ only (non-data)
                    //   getset/member descriptor types: (empty member face —
                    //          CPython dir() lists none beyond dunders, but
                    //          the class face EXISTS; markers below mint the
                    //          Descriptor kind so type() routes keep working)
                    // gh #534: property.__set_name__ is a REAL callable in
                    // CPython 3.13+ (method_descriptor that records
                    // prop.__name__); typing.NamedTupleMeta.__new__ does
                    // `set_name = type(val).__set_name__; set_name(val,
                    // nm_tpl, key)` for every namespace entry — handing it
                    // the uncallable Descriptor marker below died with
                    // "'object' object is not callable" on any NamedTuple
                    // carrying a @property. Answer with the dispatcher
                    // marker (builtins::call_builtin arm records __name__).
                    if o.name == "property" && name == "__set_name__" {
                        return Ok(Some(Value::Obj(ap_obj::PyObject::new(
                            ap_obj::ObjKind::BuiltinFn,
                            "<property>.__set_name__",
                        ))));
                    }
                    if let Some(kind) = descriptor_face_marker(&o.name, name) {
                        let w = ap_obj::PyObject::new(ap_obj::ObjKind::Descriptor, kind);
                        *w.descr_kind.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some(kind.to_string());
                        return Ok(Some(Value::Obj(w)));
                    }
                    Ok(None)
                }
            }
        }
        // Wave-58: stream-subclass instances (CaptureIO(TextIOWrapper) &
        // friends) are Opaque carrying a user class_ref. Resolve PYTHON
        // methods from that class FIRST (subclass overrides win —
        // CaptureIO.getvalue must beat the native TextIOWrapper one);
        // misses fall through to the native stream surface below.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && o.class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_some() =>
        {
            let t = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap();
            match instance_attr(interp, obj, o, &t, name) {
                Ok(v) => Ok(Some(v)),
                Err(Flow::Raise(e)) if e.class == "AttributeError" => Ok(None),
                Err(other) => Err(other),
            }
        }
        // W112: dict-backed legacy instances (attrs["__ap_dict__"],
        // kind != UserInstance) answer attr reads from the backing dict
        // before falling through - the 'object'-receiver AttributeError
        // family in the pytest unraisable collector flow. Also consult
        // the receiver's own attrs first: slot writes land in o.attrs,
        // and a class-receiver read (self mis-bound to the class in
        // wrapper teardown) must find them.
        Value::Obj(o) => {
            // 02.08 gap re-verify (issue #19): typing._GenericAlias aliases
            // answer __module__ from the ORIGIN's module (CPython
            // _GenericAlias.__init__ seeds __module__ = origin.__module__).
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "typing._GenericAlias" {
                let hit = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__origin__")))
                    .map(|v| v.clone());
                if let Some(origin) = hit {
                    if let Ok(Some(m)) = attr_get_opt(interp, &origin, "__module__") {
                        return Ok(Some(m));
                    }
                }
                return Ok(Some(Value::Str(PyString::new("typing"))));
            }
            // Plan 10 S2 slice 3 (gh #462 restore): weakref tokens answer
            // __class__ with the interned weakref.ref Type (its __name__
            // reads ReferenceType; CPython: type(weakref.ref(x)).__name__ ==
            // "ReferenceType").
            if o.kind == ap_obj::ObjKind::Opaque
                && (o.name == "_weakref_token" || o.name == "_weakref_proxy")
                && name == "__class__"
            {
                return Ok(Some(crate::builtins::interned_type(interp, "ref")));
            }
            // T5-modattr (gh #94): union products answer the typing.Union
            // class surfaces (CPython 3.14: (int|str).__module__ == 'typing',
            // __name__/__qualname__ == 'Union') on BOTH marker shapes.
            if (o.kind == ap_obj::ObjKind::Opaque && o.name == "__union__")
                || (o.kind == ap_obj::ObjKind::Namespace && o.name == "_Union")
            {
                if name == "__module__" {
                    return Ok(Some(Value::Str(PyString::new("typing"))));
                }
                if matches!(name, "__name__" | "__qualname__") {
                    return Ok(Some(Value::Str(PyString::new("Union"))));
                }
            }
            if let Some(v) = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new(name)))
            {
                return Ok(Some(v));
            }
            if let Some(Value::Dict(d)) = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("__ap_dict__")))
            {
                if let Some(v) = d.get(&Value::Str(PyString::new(name.to_string()))) {
                    return Ok(Some(v));
                }
            }
            // gh #249 (S2 restore): the memoryview Opaque surface — released
            // views raise the CPython ValueError; live views bind from
            // buffers.rs. (The generic fallthrough returned Ok(None) ->
            // AttributeError 'object' object, the alias regression's attr face.)
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" {
                if crate::buffers::is_released(obj)
                    && !matches!(
                        name,
                        "release" | "__exit__" | "__enter__" | "__release_buffer__"
                    )
                {
                    return Err(raise(
                        "ValueError",
                        "operation forbidden on released memoryview object",
                    ));
                }
                if let Some(v) = crate::buffers::memoryview_attr(obj, o, name) {
                    return Ok(Some(v));
                }
            }
            // gh #483: the array.array Opaque surface (methods bind as
            // dotted markers; .typecode/.itemsize are plain values).
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "array.array" {
                if let Some(v) = crate::array::array_attr(obj, name) {
                    return Ok(Some(v));
                }
            }
            Ok(None)
        }
        Value::Bytes(_) | Value::Str(_) | Value::Int(_) | Value::Bool(_)
            if name == "__getattribute__" =>
        {
            // fix_bytes gate: native-type receivers mint a
            // __object_virtual___getattribute____ marker whose call arm
            // resolves the attr on the parked receiver. Bind it here.
            let f = ap_obj::PyObject::new(
                ap_obj::ObjKind::BuiltinFn,
                "__object_virtual___getattribute____",
            );
            {
                let mut sp = f.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
                sp.clear();
                sp.push(obj.clone());
            }
            Ok(Some(Value::Obj(f)))
        }
        _ => Ok(None),
    }
}

/// gh #142 (RT-06): drop SLOT_STORAGE rows whose Weak pin died. The
/// read-side validator in `instance_attr` keeps stale reads from ever
/// happening; this is the bulk reclaim so long-running slot-heavy loops
/// don't accumulate ghost rows between reads. Designed to ride the
/// major-GC eviction sweep like `sre::sre_match_evict_dead` — CALLER NOTE:
/// `threading.rs::evict_stale_tables_inner` (another lane's file) should
/// add `let _ = crate::classes::slot_storage_evict_dead();` beside the
/// existing `sre_match_evict_dead` call; until that lands, evict fires
/// lazily at dead-pin reads and at run teardown
/// (runtime_state::retire_runtime_state).
#[allow(dead_code)] // wired by the threading.rs evict sweep (other lane); see note
pub(crate) fn slot_storage_evict_dead() -> usize {
    use crate::runtime_state as rs;
    let dead: Vec<usize> = rs::with_active(rs::SLOT_STORAGE_PINS_T_acc(), |pins| {
        pins.iter()
            .filter(|(_, p)| p.upgrade().is_none())
            .map(|(k, _)| *k)
            .collect()
    });
    if dead.is_empty() {
        return 0;
    }
    let mut freed = 0usize;
    rs::with_active_mut(rs::SLOT_STORAGE_T_acc(), |m| {
        for k in &dead {
            if m.remove(k).is_some() {
                freed += 1;
            }
        }
    });
    rs::with_active_mut(rs::SLOT_STORAGE_PINS_T_acc(), |p| {
        for k in &dead {
            p.remove(k);
        }
    });
    freed
}

/// S-03-09 on an instance: MRO data descriptor -> instance dict ->
/// non-data descriptor __get__ -> __getattr__ -> AttributeError.
fn instance_attr(
    interp: &Arc<Interpreter>,
    obj: &Value,
    o: &Gc<ap_obj::PyObject>,
    t: &Arc<TypeRef>,
    name: &str,
) -> EResult {
    // gh #600 R134 — THE KEEP-DIM INSTANCE FACE (gated
    // APX_CE_R134_KEEPDIMS_REWRAP): the rewrapped (1,) instance (park =
    // [scalar]) answers its surface BEFORE the MRO walk (the interned
    // numpy.ndarray type carries no sum/shape rows — the walk would miss).
    if ap_ce::chain_gates::r124_gate_on("APX_CE_R134_KEEPDIMS_REWRAP")
        && o.name == "numpy.ndarray"
        && ap_ce::state::r134_kd_marker_parts_first_is_float(o)
    {
        if let Some(v) = ap_ce::state::r134_kd_marker_answer(o, name) {
            return Ok(v);
        }
    }
    // Dunder bookkeeping names answer from the class before everything.
    // gh #468: a fresh lookup of THIS name invalidates any pending
    // descriptor-raise mark from a previous miss (the mark only spans the
    // consumer chain of the lookup that set it).
    crate::interp::desc_raise_clear(name);
    if name == "__class__" {
        return Ok(class_value_for(t));
    }
    // gh #600 R70 - THE DISPATCHER __call__ ATTR FACE: the class is C-side
    // (no runtime class dict; the C tp_call lives in numpy's image). The
    // class-dict seed (instantiate) never runs on this construction route,
    // so answer the delegation marker HERE — bound (instance parked in
    // slice_parts[0]) so `inst(...)` and `type(inst).__call__(inst, ...)`
    // both dispatch through the interp.rs BuiltinFn arm.
    if name == "__call__"
        && o.kind == ap_obj::ObjKind::UserInstance
        && o.name == "numpy._ArrayFunctionDispatcher"
    {
        let marker =
            ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "__ap_cfn__.dispatcher_call");
        {
            let mut parts = marker.slice_parts.lock().unwrap_or_else(|p| p.into_inner());
            if parts.is_empty() {
                parts.push(obj.clone());
            }
        }
        return Ok(Value::Obj(marker));
    }
    if name == "__dict__" {
        if t.has_instance_dict() {
            // vars(obj) is the LIVE dict (mutations visible), not a copy.
            return Ok(Value::Dict(instance_dict_handle(o)));
        }
        // gh #469(b): the no-dict read miss carries name/obj (oracle:
        // `S().__dict__` -> AttributeError with .name='__dict__', .obj=S()).
        return Err(raise_attr_full(
            format!("'{}' object has no attribute '__dict__'", t.name),
            Some(Value::Str(PyString::new("__dict__"))),
            Some(obj.clone()),
        ));
    }
    // Slot members: storage IS the instance dict slot (member descriptors
    // materialize only for introspection; reads/writes are plain) — EXCEPT
    // when the class also has an instance dict (c018 class B: __dict__ slot
    // or dict-carrying base), where attr_set_protocol parked the value in
    // the SLOT_STORAGE registry so vars()/a.__dict__ stay slot-free.
    let slot_read = |name: &str| -> Option<Value> {
        if t.has_instance_dict() {
            use crate::runtime_state as rs;
            let key = std::sync::Arc::as_ptr(o) as *const u8 as usize;
            let slot_name = name.to_string();
            // gh #142 (RT-06): the registry is ADDRESS-keyed and object
            // addresses recycle after GC frees the instance — a row whose
            // Weak pin died belongs to a DEAD occupant of this address, so
            // reading it could hand back a stale slot value (CPython:
            // AttributeError on the fresh instance). Validate the pin on
            // read (the SRE_MATCH_PINS pattern, sre.rs sre_match_evict_dead):
            // dead pin -> drop the ghost row from BOTH tables and answer
            // None. A live pin at this address necessarily pins THIS object
            // (an address cannot be re-handed while its old owner lives),
            // and a never-registered address has no storage row either, so
            // the conservative `true` on pin-absent cannot leak a ghost.
            let pin_alive =
                rs::with_active(rs::SLOT_STORAGE_PINS_T_acc(), |pins| match pins.get(&key) {
                    Some(w) => w.upgrade().is_some(),
                    None => true,
                });
            if !pin_alive {
                rs::with_active_mut(rs::SLOT_STORAGE_T_acc(), |m| {
                    m.remove(&key);
                });
                rs::with_active_mut(rs::SLOT_STORAGE_PINS_T_acc(), |p| {
                    p.remove(&key);
                });
                return None;
            }
            let v = rs::with_active(rs::SLOT_STORAGE_T_acc(), |m| {
                m.get(&key).and_then(|s| s.get(&slot_name)).cloned()
            });
            v
        } else {
            o.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new(name)))
        }
    };
    // gh #468: the MRO-FIRST class-dict entry decides routing (CPython
    // _PyObject_GenericGetAttrWithDict). Computed before the slot fast path:
    // a child-class property shadowing an INHERITED slot must dispatch its
    // fget, not read the raw slot storage (3.14 oracle T5 row).
    let class_entry = t.lookup_with_owner(name).map(|(e, _)| e);
    if let Some(v) = slot_read(name) {
        if t.is_slot(name) && entry_is_member_descriptor(&class_entry) {
            return Ok(v);
        }
    }
    // T2 (pytest exit codes): SystemExit instances answer .code from the
    // constructor arg (CPython: SystemExit() -> None, SystemExit(n) -> n).
    if t.flags.is_exception && name == "code" && t.name == "SystemExit" {
        let argvals: Vec<Value> = match o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new("args")))
        {
            Some(Value::Tuple(t)) => t.0.clone(),
            _ => o.args.lock().unwrap_or_else(|p| p.into_inner()).clone(),
        };
        return Ok(argvals.into_iter().next().unwrap_or(Value::None));
    }
    // T1-d (twisted waker wakeUp): OSError instances answer .errno/
    // .strerror/.filename from the constructor args (errno first).
    // gh #508: an explicitly materialized attr WINS first — CPython's
    // OSError.__new__ strips filename/filename2 from args, so the attrs
    // (written at construction from the consumed slots) carry the face.
    if t.flags.is_exception
        && matches!(
            name,
            "errno" | "strerror" | "filename" | "filename2" | " characters_written"
        )
    {
        {
            let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(v) = a.get(&Value::Str(PyString::new(name))) {
                return Ok(v.clone());
            }
        }
        let name2 = name.trim().to_string();
        let idx = match name2.as_str() {
            "errno" => 0usize,
            "strerror" => 1,
            _ => 2,
        };
        let os_family = matches!(
            t.name.as_str(),
            "OSError"
                | "ConnectionError"
                | "TimeoutError"
                | "BlockingIOError"
                | "InterruptedError"
                | "PermissionError"
                | "FileNotFoundError"
                | "FileExistsError"
                | "NotADirectoryError"
                | "IsADirectoryError"
                | "ProcessLookupError"
                | "ConnectionAbortedError"
                | "ConnectionRefusedError"
                | "ConnectionResetError"
        );
        if os_family {
            // Prefer the instance-dict 'args' (set by BaseException init);
            // the payload o.args may be empty for UserInstance exceptions.
            let argvals: Vec<Value> = match o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("args")))
            {
                Some(Value::Tuple(t)) => t.0.clone(),
                _ => o.args.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            };
            if let Some(v) = argvals.get(idx) {
                return Ok(v.clone());
            }
            return Ok(Value::None);
        }
    }
    // 1. First MRO entry: data descriptor wins over the instance dict.
    // gh #468: the slot suppression applies only when the member
    // descriptor itself IS the MRO-first entry; a property shadowing an
    // inherited slot dispatches its fget (CPython MRO-first dispatch).
    // A descriptor __get__ that raises AttributeError is CPython's
    // not-found SIGNAL: the instance dict is NOT consulted afterwards
    // (the descriptor already beat it), but __getattr__ still runs, and
    // the DESCRIPTOR'S message survives any generic miss rewrite
    // (3.14 oracle P1/P5/probe6 rows).
    let mut descr_miss: Option<String> = None;
    if let Some((entry, def_owner)) = t.lookup_with_owner(name) {
        if is_data_descriptor(interp, &entry)
            && !(t.is_slot(name) && entry_is_member_descriptor(&Some(entry.clone())))
        {
            crate::interp::desc_raise_clear(name);
            // gh #618 (W2): stage the zero-arg super() context for a
            // property getter body — CPython's getter frame carries the
            // __class__ cell (defining class), and super() inside B.x's
            // getter died with "super(): no arguments" because the raw
            // descr_get -> call_value route staged nothing. Same shape as
            // the user_repr / bound-method staging.
            if let Value::Obj(d) = &entry {
                if matches!(
                    d.descr_kind
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_deref(),
                    Some("property") | Some("tuplegetter")
                ) && matches!(
                    &*d.self_value.lock().unwrap_or_else(|p| p.into_inner()),
                    Some(Value::Obj(fo)) if fo.kind == ap_obj::ObjKind::Function
                ) {
                    interp.set_pending_super((def_owner.clone(), obj.clone(), false));
                }
            }
            let r = descr_get(interp, &entry, obj, &class_value_for(t));
            match r {
                Ok(v) => return Ok(v),
                Err(Flow::Raise(ref e)) if e.class == "AttributeError" => {
                    let msg = e
                        .args
                        .first()
                        .and_then(|v| match v {
                            Value::Str(st) => Some(st.as_str().to_string()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    crate::interp::desc_raise_mark(name, &msg);
                    descr_miss = Some(msg);
                }
                Err(other) => return Err(other),
            }
        }
    }
    // 2. Instance dict (skipped once a data descriptor claimed the name —
    // gh #468: CPython never falls back to the dict after a descriptor).
    if descr_miss.is_none() {
        if let Some(v) = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new(name)))
        {
            return Ok(v);
        }
    }
    // gh #458: NameError-family instances (UserInstance flavor — Python-level
    // construction and raise through the class table) answer the `name`
    // getset: an explicit attr/ctor-kwarg already returned above; otherwise
    // derive from the exact "name 'X' is not defined" args[0] the lookup
    // raise sites format (None for UnboundLocalError — CPython keeps its
    // .name None on real unbound-local misses, oracle-pinned 3.14.7 — and
    // for bare raises whose args[0] isn't the lookup form).
    if name == "name" && t.flags.is_exception && exc_mro_has_nameerror(t) {
        // A real `name` on the class MRO (user `class E(NameError): name =
        // 'x'` — CPython MRO lookup finds the class attr before the parent
        // getset) wins over the derived face.
        if t.lookup_with_owner("name").is_none() {
            let argvals: Vec<Value> = match o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("args")))
            {
                Some(Value::Tuple(tp)) => tp.0.clone(),
                _ => o.args.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            };
            if !t
                .mro
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .any(|m| m.name == "UnboundLocalError")
            {
                if let Some(Value::Str(sv)) = argvals.first() {
                    let s = sv.as_str_opt().unwrap_or_default();
                    if let Some(rest) = s.strip_prefix("name '") {
                        if let Some(id) = rest.strip_suffix("' is not defined") {
                            return Ok(Value::Str(PyString::new(id.to_string())));
                        }
                    }
                }
            }
            return Ok(Value::None);
        }
    }
    // gh #469(b): AttributeError-family instances (UserInstance flavor —
    // Python-level construction) answer the 3.14 `name`/`obj` getsets:
    // an explicit attr write already returned via the instance dict; a
    // raise-site value parks under __ap_attr_name/__ap_attr_obj (the
    // exception_instance materializer); anything else is None (CPython:
    // a manual AttributeError('m') has both None — oracle-verified).
    if matches!(name, "name" | "obj")
        && t.flags.is_exception
        && exc_mro_has_attributeerror(t)
        && t.lookup_with_owner(name).is_none()
    {
        let key = if name == "name" {
            "__ap_attr_name"
        } else {
            "__ap_attr_obj"
        };
        if let Some(v) = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new(key)))
        {
            return Ok(v);
        }
        return Ok(Value::None);
    }
    // 3. Non-data descriptor / plain class attribute. Plain functions bind
    // as methods with the runtime instance (S-03-21/30: type(self) binding);
    // the DEFINING class rides the binding (zero-arg super start, S-03-18).
    if let Some((entry, owner)) = t.lookup_with_owner(name) {
        match descriptor_kind(interp, &entry) {
            Some(DescrKind::ClassMethod) => {
                // c.cm -> the CLS-bound method (cls = type(self), S-03-21).
                if let Value::Obj(o) = &entry {
                    let f = o
                        .func
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone()
                        .unwrap_or(Value::None);
                    let cls_v = class_value_for(t);
                    return Ok(bind_function_owned(&f, cls_v, Some(&owner)));
                }
                return Ok(entry);
            }
            Some(kind) => {
                let _ = kind;
                // 02.03b-fix: property.__doc__ (dis.py decorates the
                // namedtuple class fields' docstrings).
                if name == "__doc__"
                    && matches!(&entry, Value::Obj(d) if d.kind == ap_obj::ObjKind::Descriptor)
                {
                    return Ok(Value::None);
                }
                // 02.03b-fix: slot members on an UNSET slot must raise
                // AttributeError (try/except AttributeError lazy-init in
                // pathlib relies on it); the member descriptor has no real
                // fget and descr_get would call None. gh #468: CPython
                // treats that miss as the not-found SIGNAL — when the
                // class defines __getattr__ and we are not inside the
                // slot-read (no-hook) context, the hook still runs (3.14
                // oracle P4: unset slot + __getattr__ -> the fallback
                // answers). Without a hook, the classic raise stands.
                if t.is_slot(name) && entry_is_member_descriptor(&Some(entry.clone())) {
                    let hook_fires = t.lookup_with_owner("__getattr__").is_some()
                        && !crate::interp::getattribute_no_hook_active();
                    if !hook_fires {
                        // gh #600 R134 — the keep-dim face answers BEFORE the
                        // unset-slot raise (the rewrapped instance's surface
                        // rides its own park, not the class slots).
                        if ap_ce::chain_gates::r124_gate_on("APX_CE_R134_KEEPDIMS_REWRAP")
                            && o.name == "numpy.ndarray"
                            && ap_ce::state::r134_kd_marker_parts_first_is_float(o)
                        {
                            if let Some(v) = ap_ce::state::r134_kd_marker_answer(o, name) {
                                return Ok(v);
                            }
                        }
                        if ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::TbDbg) {
                            let dict_keys: Vec<String> = t
                                .dict
                                .items()
                                .iter()
                                .map(|(k, _)| match k {
                                    Value::Str(s2) => s2.as_str().to_string(),
                                    _ => format!("{:?}", k).chars().take(20).collect(),
                                })
                                .collect();
                            eprintln!(
                                "[APSLOT-MISS] t.name={} t.qualname={} name={} dict-keys={:?}",
                                t.name, t.qualname, name, dict_keys
                            );
                        }
                        crate::interp::desc_raise_clear(name);
                        // gh #469(c): the unset-slot miss text carries the
                        // QUALIFIED type name (3.14 oracle: "'mk.<locals>.WQ'
                        // object has no attribute 's'") — slotmember's
                        // PyErr_Format uses the type's qualname-qualified
                        // form, unlike the generic instance-miss sites.
                        return Err(raise_attr_full(
                            format!("'{}' object has no attribute '{}'", t.qualname, name),
                            Some(Value::Str(PyString::new(name))),
                            Some(obj.clone()),
                        ));
                    }
                    let msg = format!("'{}' object has no attribute '{}'", t.qualname, name);
                    crate::interp::desc_raise_mark(name, &msg);
                    descr_miss = Some(msg);
                } else if descr_miss.is_some() {
                    // gh #468: the step-1 data-descriptor dispatch already
                    // claimed this name (and raised) — re-dispatching here
                    // would run fget a SECOND time. Fall to __getattr__.
                } else {
                    match descr_get(interp, &entry, obj, &class_value_for(t)) {
                        Ok(v) => return Ok(v),
                        Err(Flow::Raise(e)) => {
                            // gh #468: a NON-data user descriptor whose
                            // __get__ raises AttributeError is likewise the
                            // not-found signal (CPython falls to
                            // __getattr__; without one the inner message
                            // propagates, never the rewritten top-level
                            // text).
                            if e.class == "AttributeError" {
                                let msg = e
                                    .args
                                    .first()
                                    .and_then(|v| match v {
                                        Value::Str(st) => Some(st.as_str().to_string()),
                                        _ => None,
                                    })
                                    .unwrap_or_default();
                                crate::interp::desc_raise_mark(name, &msg);
                                descr_miss = Some(msg);
                            } else {
                                return Err(Flow::Raise(e));
                            }
                        }
                        Err(other) => return Err(other),
                    }
                }
            }
            None => {
                if is_user_function(&entry) {
                    return Ok(bind_function_owned(&entry, obj.clone(), Some(&owner)));
                }
                // Issue #13: mbc mixin class-dict markers (`__ap_mbc__.decode`
                // BuiltinFns on the interned mixin types) bind as BoundMethods
                // so the interp call arm routes them to the mbc engine (a bare
                // BuiltinFn would NameError in the caller's globals).
                if let Value::Obj(mo) = &entry {
                    if mo.kind == ap_obj::ObjKind::BuiltinFn
                        && (mo.name.starts_with("__ap_mbc__.")
                            // gh #673 (zip/tar band): the io ABC method-default
                            // markers bind to the instance so the io-base arm
                            // receives the receiver at args[0] (GzipFile.tell
                            // -> super().tell() shape; unbound, the handler
                            // saw empty args and answered UnsupportedOperation
                            // unconditionally).
                            || mo.name.starts_with("__ap_io_base_")
                            // gh #673: the BZ2File/LZMAFile method markers
                            // bind to the instance (unbound, the file
                            // engine lost the receiver).
                            || mo.name.starts_with("__ap_bz2_file_")
                            || mo.name.starts_with("__ap_lzma_file_")
                            // 02.08 copy-gate (s030): namedtuple class-level
                            // native methods (_replace/__replace__/__repr__)
                            // bind to the instance — unbound, the handler has
                            // no receiver and reads None fields.
                            || mo.name.starts_with("__ap_namedtuple_")
                            // 10.02: FromSpec method markers bind to the
                            // instance (the C fn receives (self, args) —
                            // unbound, tp-method dispatch loses the receiver).
                            || mo.name.starts_with("__ap_ce__.")
                            // 02RESID-B (s024 enum): object-virtual dunder
                            // markers bind to the instance too. The marker is
                            // a process-global CACHED object with NO receiver;
                            // `E.A.__str__()` (zero-arg bound call) found an
                            // empty slice_parts + empty args -> subject None ->
                            // rendered the string "None" (IntEnum member
                            // .__str__() diverged from CPython's "1").
                            || mo.name.starts_with("__object_virtual_")
                            // gh #497: the seeded Thread-subclass surface
                            // markers ("__ap_threading__.start|join|run|...")
                            // bind to the instance so call_threading_bound
                            // receives the receiver (the unwrap routes to the
                            // parked native Opaque state).
                            || mo.name.starts_with("__ap_threading__.")
                                // gh #537: the seeded bytearray-subclass
                                // surface markers ("bytearray.append|extend|
                                // ...") bind to the instance — the engine
                                // receives the receiver at args[0] (the same
                                // convention as the deque/array markers).
                                || mo.name.starts_with("bytearray."))
                    // __ap_threading__.ThreadInit stays RAW: its args
                    // carry self positionally from the super() scan (the
                    // seeded base-dict __init__ is reached through
                    // super().__init__ inside the subclass ctor).
                    {
                        let bm = ap_obj::PyObject::with_self(
                            ap_obj::ObjKind::BoundMethod,
                            mo.name.clone(),
                            obj.clone(),
                        );
                        *bm.func.lock().unwrap_or_else(|p| p.into_inner()) = Some(entry.clone());
                        return Ok(Value::Obj(bm));
                    }
                }
                return Ok(entry);
            }
        }
    }
    // 02.04a (interp bug #6): exceptions carry __traceback__ (types.py
    // probes it at import: TracebackType = type(exc.__traceback__)).
    // gh #451 (F1): render THIS exception's own recorded chain when the
    // instance carries one (__ap_tb__, written by exception_instance at
    // bind). The old unconditional traceback_value() returned the
    // interpreter-WIDE deque — correct only while the deque still holds
    // this exception's frames. On the bytecode tier exc_enter truncates
    // the deque to the catching frame's entry base at catch time, so a
    // mid-frame __traceback__ read saw just the head (tb_next=None):
    // tree showed the full chain, bc showed 1 frame. Same rule as the
    // interp.rs Exception-kind __traceback__ read arm.
    if t.flags.is_exception && name == "__traceback__" {
        if let Some(Value::List(lst)) = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(ap_obj::value::PyString::new("__ap_tb__")))
        {
            let entries: Vec<(String, usize, String)> = lst
                .items()
                .iter()
                .filter_map(|it| match it {
                    Value::Tuple(tt) if tt.0.len() >= 2 => {
                        let q = match &tt.0[0] {
                            Value::Str(sv) => sv.as_str().to_string(),
                            _ => return None,
                        };
                        let l = tt.0[1].as_int()?.to_i64()? as usize;
                        let f = match tt.0.get(2) {
                            Some(Value::Str(sv)) => sv.as_str().to_string(),
                            _ => String::new(),
                        };
                        Some((q, l, f))
                    }
                    _ => None,
                })
                .collect();
            if !entries.is_empty() {
                let script = interp.script_path.clone();
                return Ok(crate::interp::build_tb_chain(&script, &entries));
            }
            // gh #451 (F2): present-but-empty __ap_tb__ = materialized
            // fresh link never propagated (raise X from Y, Y unraised):
            // CPython __traceback__ is None; no fabricated deque frames.
            return Ok(Value::None);
        }
        return Ok(traceback_value(interp));
    }
    // T1-d (twisted _ModuleProxy): user-defined __getattribute__ on the
    // instance's class intercepts EVERY attr read (CPython data model).
    // object's own __getattribute__ (inherited) does NOT intercept.
    if name != "__getattribute__" && name != "__dict__" && name != "__class__" {
        if let Some((ga, owner)) = t.lookup_with_owner("__getattribute__") {
            let defined_on_self = owner.name != "object";
            if defined_on_self {
                return call_value(
                    interp,
                    &module_frame(interp),
                    &ga,
                    &[obj.clone(), Value::Str(PyString::new(name))],
                    &[],
                );
            }
        }
    }
    // 4. __getattr__ fallback (S-03-09).
    // Issue #20 follow-up: object.__getattribute__ (the SLOT read) must not
    // re-enter __getattr__ — pydantic's BaseModel.__getattr__ probes
    // object.__getattribute__(self, '__pydantic_extra__') inside __getattr__
    // and the re-entry looped to RecursionError.
    if !crate::interp::getattribute_no_hook_active() {
        if let Some((ga, _)) = t.lookup_with_owner("__getattr__") {
            match call_value(
                interp,
                &module_frame(interp),
                &ga,
                &[obj.clone(), Value::Str(PyString::new(name))],
                &[],
            ) {
                Ok(v) => return Ok(v),
                Err(Flow::Raise(e)) if e.class == "AttributeError" => {
                    // gh #344: mark that the user __getattr__ raised for
                    // THIS name and record its message, so the generic
                    // fallback re-raises the ORIGINAL text (CPython
                    // semantics — the dlsym/dunder message survives).
                    let msg = e.args.first().and_then(|v| match v {
                        Value::Str(st) => Some(st.as_str().to_string()),
                        _ => None,
                    });
                    crate::interp::getattr_raised_mark(name, &msg.unwrap_or_default());
                    return Err(Flow::Raise(e));
                }
                Err(other) => return Err(other),
            }
        }
    }
    // gh #260: __format__ answers on plain instances ONLY as a strict face —
    // CPython Plain().__format__(spec) resolves object.__format__: the
    // EMPTY spec returns str(self); any non-empty spec raises
    // TypeError 'unsupported format string passed to Plain.__format__'
    // (type name = the RECEIVER's class, not object). The marker call arm
    // enforces both halves via format_value's strict gate.
    // gh #502 (sig-class row): object.__text_signature__ == "()" — the last
    // leg of inspect.signature(class)'s slot chain (sigcls.from_callable
    // (object) → _signature_from_builtin reads it). Answered BEFORE the
    // allowlist block (the name is not a virtual slot).
    // (instance-side copy kept: object.__text_signature__ reads on
    // instances classify the same way.)
    if t.name == "object" && name == "__text_signature__" {
        return Ok(Value::Str(PyString::new("()")));
    }
    if t.name == "object"
        && matches!(
            name,
            "__init__" | "__new__" | "__str__" | "__repr__" | "__eq__" | "__hash__"
                // T1-d (twisted _deprecateAttribute): object.__setattr__ /
                // object.__getattribute__ read off the object class.
                | "__setattr__" | "__getattribute__"
                // gh #260: strict object.__format__ face (empty spec ok,
                // non-empty spec raises the receiver-named TypeError).
                | "__format__"
        )
    {
        // 02.08 gap (s028): stable marker (see object_virtual_marker_cached).
        return Ok(object_virtual_marker_cached(&format!(
            "__object_virtual_{name}__"
        )));
    }
    // T2 (typing NamedTupleMeta: `nm_tpl.__init_subclass__()`): the implicit
    // subclass hook is readable (and callable) on every class — v0 default
    // is a no-op marker.
    if matches!(name, "__init_subclass__" | "__subclasshook__") {
        let f = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, format!("object.{name}"));
        return Ok(Value::Obj(f));
    }
    // gh #260: a PLAIN instance's __format__ (object.__format__ inherited,
    // no class-dict entry anywhere in the MRO) is the STRICT face: the
    // empty spec returns str(self); any non-empty spec raises
    // TypeError 'unsupported format string passed to T.__format__'
    // (T = the RECEIVER's class name). The marker call arm enforces both
    // halves through format_value's strict gate.
    if name == "__format__"
        && !t
            .mro
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.name != "object" && m.dict.get_str("__format__").is_some())
    {
        // gh #260: PARK the receiver (NOT the shared no-recv cached marker —
        // a bare cached marker here leaves slice_parts empty and the call
        // arm answers the SPEC as its subject).
        let m = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "__object_virtual___format____");
        *m.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![obj.clone()];
        return Ok(Value::Obj(m));
    }
    // T2 (contextlib _BaseExitStack.__exit__): exception-chain dunders
    // must answer on every exception-typed value, defaulting to None.
    // fp-exceptions: a MATERIALIZED chain attr (exception_instance writes
    // __context__/__cause__/__suppress_context__ when a chain exists)
    // wins over the None default — instance attrs were checked in the
    // slot_read above only for slot-backed classes; re-check here for the
    // always-None default firing on a chained exception.
    // gh #489: __suppress_context__ defaults False (a bool in CPython;
    // only `raise ... from None` stores True), the other two stay None.
    if matches!(name, "__context__" | "__cause__" | "__suppress_context__") {
        if let Some(v) = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new(name)))
        {
            return Ok(v);
        }
        // gh #489: __suppress_context__ is a bool (CPython unchained
        // default False); __cause__/__context__ default None stays.
        return Ok(if name == "__suppress_context__" {
            Value::Bool(false)
        } else {
            Value::None
        });
    }
    if name == "_rawentry" && ap_obj::debug_flags::debug_flag(ap_obj::debug_flags::ApxFlag::TbDbg) {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let interesting: Vec<&str> = bt
            .lines()
            .filter(|l| l.contains("ap_run") || l.contains("site-packages"))
            .take(10)
            .collect();
        eprintln!(
            "[APRAW] receiver={} name={}\n{}",
            t.name,
            name,
            interesting.join("\n")
        );
    }
    // gh #230: OSError-subclass instances (vendored SameFileError/Error
    // chains defined at runtime) answer CPython's errno/strerror/filename/
    // filename2 off the constructor args — CPython's OSError.__new__
    // contract. The class-dict has no such members (they live on the C
    // type), so this is the last-chance face before the AttributeError.
    if matches!(name, "errno" | "strerror" | "filename" | "filename2") {
        let mut cur = Some(t.clone());
        let mut hops = 0;
        let mut is_os_err = false;
        while let Some(tt) = cur {
            if tt.name == "OSError" {
                is_os_err = true;
                break;
            }
            hops += 1;
            if hops > 12 {
                break;
            }
            cur = tt.bases.first().cloned();
        }
        if is_os_err {
            // ONE guard scope — the or_else closure re-locking while the
            // first guard is alive deadlocks (std Mutex is non-reentrant).
            let args_v = {
                let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                a.get(&Value::Str(PyString::new("__args__")))
                    .or_else(|| a.get(&Value::Str(PyString::new("args"))))
            };
            if let Some(args_v) = args_v {
                let items: Vec<Value> = match args_v {
                    Value::Tuple(t2) => t2.0.clone(),
                    Value::List(l) => l.items().iter().cloned().collect(),
                    _ => Vec::new(),
                };
                let idx = match name {
                    "errno" => 0,
                    "strerror" => 1,
                    "filename" => 2,
                    _ => 3,
                };
                return Ok(items.get(idx).cloned().unwrap_or(Value::None));
            }
        }
    }
    // gh #344: a user __getattr__ that RAISED for this name must propagate
    // ITS message (CPython semantics) — consume the mark and re-raise with
    // the recorded text instead of the generic "'T' object has no attribute".
    if let Some(msg) = crate::interp::getattr_raised_message(name) {
        if !msg.is_empty() {
            return Err(raise("AttributeError", msg));
        }
    }
    // gh #468: a data-descriptor __get__ that raised for this name — the
    // DESCRIPTOR'S message is the AttributeError CPython propagates (the
    // top-level miss rewrite must NOT replace it). The mark stays PENDING
    // (set on descriptor fire this lookup, cleared at the top of every
    // fresh UserInstance lookup of the name) so the attr_get_opt
    // consumers' swallow arms propagate the Err instead of degrading to
    // a generic miss; the first consumer consumes.
    if let Some(msg) = descr_miss {
        return Err(raise("AttributeError", msg));
    }
    // gh #379: `instance.__doc__` on a class with NO docstring anywhere in
    // its MRO resolves through object to None (CPython: instances inherit
    // type.__doc__; no entry = None, NOT AttributeError).
    // email/contentmanager.py's ContentManager has no docstring and
    // _policybase._extend_docstrings reads attr.__doc__ on the
    // ContentManager() instance the policy carries.
    if name == "__doc__" {
        return Ok(Value::None);
    }
    // gh #602 (rich Style._add runs `self.__new__(Style)`): an instance-side
    // `__new__` READ inherits object.__new__ / the class's allocation slot in
    // CPython — never an AttributeError. Answer the same cached object-new
    // virtual the CLASS-side miss arms hand back; the call site passes the
    // target class explicitly (`self.__new__(Style)` -> args[0] = Style), so
    // parking nothing is correct (matches the enum _find_new_ posture).
    if name == "__new__"
        && !t
            .mro
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.dict.get(&Value::Str(PyString::new("__new__"))).is_some())
    {
        return Ok(object_virtual_marker_cached("__object_new2__"));
    }
    // T5-R50 — the slot-wrapper INSTANCE face (the bound-call shape):
    // d1.__ge__ / d1 == d2 reach instance_attr; the dtype instance's class
    // dict is empty (the real faces live in the foreign image's SLOT
    // wrappers), so serve the family marker bound to the instance here —
    // identity-gated on the slotwrap registry (the R46 name-table
    // derailment lesson; the dtypes band's meta classes carry no slot
    // and keep the parent-exact AttributeError). The gate resolves the
    // FOREIGN class token through the interned numpy.dtype type (the
    // dtype() product's own class value is the interned ctor class, NOT
    // the parked foreign token — the two objects share the name only).
    if o.kind == ap_obj::ObjKind::UserInstance
        && t.name == "numpy.dtype"
        && matches!(
            name,
            "__ge__" | "__le__" | "__gt__" | "__lt__" | "__ne__" | "__eq__" | "__hash__"
        )
    {
        let owner_v = class_value_for_public(t);
        let hit = match &owner_v {
            Value::Obj(cvo) => ap_ce::state::foreign_class_has_slotwrap(cvo, name),
            _ => None,
        };
        let hit = if hit == Some(true) {
            hit
        } else if ap_ce::state::foreign_slotwrap_type_named("numpy.dtype") {
            Some(true)
        } else {
            None
        };
        if hit == Some(true) {
            let m = ap_obj::PyObject::with_self(
                ap_obj::ObjKind::BuiltinFn,
                format!("numpy.slotwrapper.{name}"),
                obj.clone(),
            );
            return Ok(Value::Obj(m));
        }
    }
    // gh #469(b): the generic instance miss carries .name/.obj (bare
    // tp_name in the message per the oracle's generic-miss row).
    Err(raise_attr_full(
        format!("'{}' object has no attribute '{}'", t.name, name),
        Some(Value::Str(PyString::new(name))),
        Some(obj.clone()),
    ))
}

/// The class VALUE for a payload reached via an MRO walk (the back-pointer
/// is set by make_class_value at creation).
/// Public wrapper: the registered class Value for a payload.
pub fn class_value_for_public(t: &Arc<TypeRef>) -> Value {
    class_value_for(t)
}

fn class_value_for(t: &Arc<TypeRef>) -> Value {
    // Two-step: the read borrow must DROP before make_class_value takes
    // the write borrow (same RefCell).
    let existing = t
        .class_value
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    existing.unwrap_or_else(|| ap_obj::classes::make_class_value(t.clone()))
}

/// `C.name` protocol (S-03-12): type slots -> MRO data descriptor
/// __get__(None, C) -> class dict -> metaclass fallback.
/// 02.08 gap (s028): object-virtual dunder markers must be STABLE
/// process-wide objects — pprint._dispatch keys on type(x).__repr__
/// function objects; a fresh marker per access made every dict keyed
/// by them miss (no dict sorting, no width breaking, no recursion
/// detection in pprint, and identity checks `f1 is f2` failing).
pub fn object_virtual_marker_cached(name: &str) -> Value {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Value>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(v) = guard.get(name) {
        return v.clone();
    }
    let f = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, name.to_string());
    guard.insert(name.to_string(), Value::Obj(f.clone()));
    Value::Obj(f)
}

/// T5-R53 — the numpy SCALAR-FAMILY spelling matcher (the tp_name text
/// family): the .so's static scalar type names. `numpy.float16`,
/// `numpy.half`, ... — the CPython abstract-number slot band backs
/// as_integer_ratio/is_integer on exactly the float spellings and
/// bit_count/is_integer on exactly the int spellings (oracle 3.14.7,
/// numpy 2.4.6: `np.floating` itself carries NEITHER row).
pub fn scalar_tail(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_string()
}

pub fn scalar_float_family(name: &str) -> bool {
    matches!(
        scalar_tail(name).as_str(),
        "float16"
            | "half"
            | "float32"
            | "single"
            | "float64"
            | "double"
            | "float128"
            | "longdouble"
    )
}

pub fn scalar_int_family(name: &str) -> bool {
    matches!(
        scalar_tail(name).as_str(),
        "int8"
            | "byte"
            | "uint8"
            | "ubyte"
            | "int16"
            | "short"
            | "uint16"
            | "ushort"
            | "int32"
            | "intc"
            | "uint32"
            | "uintc"
            | "int64"
            | "long"
            | "ulong"
            | "int_"
            | "uint64"
            | "uint_"
            | "longlong"
            | "ulonglong"
            | "intp"
            | "uintp"
    )
}

pub fn scalar_family_spelling(name: &str) -> bool {
    scalar_float_family(name) || scalar_int_family(name)
}

/// T5-R53 — the ns-row-spelling gate for the PYTHON module-ns store face
/// (numerictypes.py:606's `globals()[key] = ...` walk). Same family set
/// as scalar_float_family/scalar_int_family, keyed on the BARE row name
/// (the ns spelling: `float16`, `int8`, ...).
pub fn scalar_family_row(name: &str) -> bool {
    scalar_family_spelling(name)
}

fn class_attr_get(
    interp: &Arc<Interpreter>,
    cls_v: &Value,
    t: &Arc<TypeRef>,
    name: &str,
) -> EResult {
    if std::env::var_os("APX_CE_R46_TRACE").is_some() && name == "identity" {
        let recv = match cls_v {
            Value::Obj(cvo) => format!("kind={:?} name={}", cvo.kind, cvo.name),
            other => format!("{:?}", other.type_name()),
        };
        eprintln!("[r46] class_attr_get(identity) recv={} t={}", recv, t.name);
    }
    // gh #344: ctypes simple-CData subclass classes carry the C-level
    // param-protocol faces (from_param/set_type on pointers) — vendored
    // ctypes.py's _reset_cache does POINTER(c_wchar).from_param =
    // c_char_p.from_param. An inert identity classmethod is the honest
    // v0 face (the C-level arg-conversion contract is a documented gap).
    // gh #502 (sig-class row): object.__text_signature__ == "()" — the
    // last leg of inspect.signature(class)'s slot chain
    // (sigcls.from_callable(object) → _signature_from_builtin reads it).
    if t.name == "object" && name == "__text_signature__" {
        return Ok(Value::Str(PyString::new("()")));
    }
    {
        let is_cd = t
            .mro
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.name == "_SimpleCData" || m.name == "_ctypes._SimpleCData");
        if is_cd && (name == "from_param" || name == "set_type") {
            let m = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "ctypes.from_param");
            return Ok(Value::Obj(m));
        }
    }
    // type's own slots resolve FIRST (S-03-12: __name__, __bases__,
    // __mro__, __qualname__, __dict__ ...).
    match name {
        "__name__" => {
            // 02.08 gap re-verify (issue #19): type(C[int]).__name__ is the
            // BARE class name (_GenericAlias); the interned Type payload
            // carries the module-qualified marker ("typing._GenericAlias").
            if t.name == "typing._GenericAlias" {
                return Ok(Value::Str(PyString::new("_GenericAlias")));
            }
            // gh #486 seam: a HEAP class rename (`E.__name__ = 'W'`) parks
            // in the class dict (attr_set_protocol's UserClass arm) — the
            // read face must follow the live slot, not the mint-time name
            // (3.14 oracle: the post-rename read AND the del-refusal text
            // both render 'W').
            if let Some(Value::Str(s)) = t.dict.get(&Value::Str(PyString::new("__name__"))) {
                return Ok(Value::Str(PyString::new(s.as_str().to_string())));
            }
            // gh #526: live __name__ slot (gh #470 set_name_slot), not the
            // raw mint-time field.
            return Ok(Value::Str(PyString::new(t.eff_name())));
        }
        "__qualname__" => {
            // gh #486 seam: same live-slot follow for __qualname__ renames.
            if let Some(Value::Str(s)) = t.dict.get(&Value::Str(PyString::new("__qualname__"))) {
                return Ok(Value::Str(PyString::new(s.as_str().to_string())));
            }
            // gh #526: answer the LIVE qualname slot (gh #470 slot writes
            // land in slots.qualname via set_name_slot, not the dict) -
            // the raw mint-time field froze the pre-rename face.
            return Ok(Value::Str(PyString::new(t.eff_qualname())));
        }
        // 02.08f (s026): CPython 3.14 classes carry __type_params__ (PEP 695,
        // () for non-generic classes); typing.get_type_hints reads it
        // UNCONDITIONALLY on every base class (`base.__type_params__` at
        // typing.py:2409) — the missing attr broke get_type_hints over any
        // class with a base (s026 line 29 `get_type_hints(NT)`).
        "__type_params__" => {
            let _ = interp;
            return Ok(Value::Tuple(Gc::new(Tuple(Vec::new()))));
        }
        // gh #655 (R2): a class ALWAYS answers __doc__ (None when the class
        // dict carries no docstring — CPython type.tp_doc falls to None).
        // Dynamically-built classes (3-arg type() through builtin_type_new)
        // mint a dict row there, but the class-statement route and every
        // other mint left the attribute MISSING entirely, and CPython-facing
        // code (`getattr(cls, '__doc__')` without a default) AttributeErrors
        // where the oracle yields None.
        "__doc__" => {
            if let Some(v) = t.dict.get(&Value::Str(PyString::new("__doc__"))) {
                return Ok(v);
            }
            let inherited = t.lookup("__doc__");
            return Ok(inherited.unwrap_or(Value::None));
        }
        // 02.08f (s026): CPython 3.14 classes carry __annotations__ — an
        // EMPTY dict when the class has no annotated attrs (typing.py's
        // get_type_hints / _proto_hook probe base.__annotations__ /
        // cls.__dict__.get('_is_protocol') paths; missing attr broke
        // get_overloads/get_type_hints tails of s026).
        "__annotations__" => {
            // gh #20 sweep (PEP 649 order, CPython-exact): a REAL
            // __annotate__ def in the MRO (typing.py's
            // tp_dict.__annotate__ = __annotate__ — a Python function, not
            // our BuiltinFn marker) WINS: CPython's class
            // __annotations__ getset evaluates the merged annotate walk
            // (Child.__annotations__ == {'a': int, 'b': str}). The
            // BuiltinFn-marker rows (exec_class_def's virtual mint, dict
            // __annotate__) mean "no real annotations" — fall through.
            let real_annotate = t.lookup("__annotate__").filter(|v| match v {
                Value::Obj(o) => o.kind == ap_obj::ObjKind::Function,
                _ => false,
            });
            if let Some(f) = real_annotate {
                let interp2 = interp.clone();
                let fv = f;
                let walked = crate::interp::call_value_frame_pub(
                    &interp2,
                    &crate::interp::module_frame_pub(),
                    &fv,
                    &[Value::Int(ap_obj::Int::from_i64(1))],
                    &[],
                )?;
                // gh #20 sweep: the def's own rows carry SOURCE strings /
                // ForwardRef stubs (our class-body AnnAssign arm records
                // source text; CPython's ns rows are already evaluated).
                // Format.VALUE contract: resolve each row against the
                // caller frame's globals (typing's module ns at the read
                // site — int/str/etc resolve there like CPython's eval).
                if let Value::Dict(d) = &walked {
                    let globals = crate::interp::module_frame_pub().globals.clone();
                    let nd = PyDict::new();
                    for (k, v) in d.items() {
                        let resolved = match &v {
                            Value::Str(sv) => crate::builtins::builtin_eval(
                                interp,
                                &[v.clone(), Value::Dict(globals.clone())],
                            )
                            .unwrap_or_else(|_| v.clone()),
                            Value::Obj(o) if o.name == "ForwardRef" => {
                                let arg = o
                                    .attrs
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .get(&Value::Str(PyString::new("__forward_arg__")))
                                    .map(|a| a.clone());
                                match arg {
                                    Some(Value::Str(text)) => crate::builtins::builtin_eval(
                                        interp,
                                        &[Value::Str(text), Value::Dict(globals.clone())],
                                    )
                                    .unwrap_or_else(|_| v.clone()),
                                    _ => v.clone(),
                                }
                            }
                            _ => v.clone(),
                        };
                        let _ = nd.set(k, resolved);
                    }
                    return Ok(Value::Dict(nd));
                }
                return Ok(walked);
            }
            // 02.08f (s026): a class-dict EXPLICIT __annotations__ wins;
            // empty dict only when the class carries none.
            if let Some(d) = t.dict.get(&Value::Str(PyString::new("__annotations__"))) {
                // gh #655 (R5): the class-statement route records rows as
                // SOURCE strings (interp.rs's class-body AnnAssign arm stores
                // dump_expr_inline text). CPython's __annotations__ getset on
                // 3.14 answers the EVALUATED Format.VALUE dict —
                // dataclasses._process_class then sets f.type from these rows
                // and fields(P)[0].type must render `<class 'int'>` (c23 RED:
                // it answered the raw 'int' string). Resolve each string row
                // against the caller frame's globals (the same evaluator the
                // __ap_fn_annotate__ VALUE arm runs); ForwardRef rows eval
                // their forward text; failures keep the source row verbatim.
                if let Value::Dict(d) = &d {
                    let globals = crate::interp::module_frame_pub().globals.clone();
                    let nd = PyDict::new();
                    for (k, v) in d.items() {
                        let resolved = match &v {
                            Value::Str(sv) => crate::builtins::builtin_eval(
                                interp,
                                &[v.clone(), Value::Dict(globals.clone())],
                            )
                            .unwrap_or_else(|_| v.clone()),
                            Value::Obj(o) if o.name == "ForwardRef" => {
                                let arg = o
                                    .attrs
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .get(&Value::Str(PyString::new("__forward_arg__")))
                                    .map(|a| a.clone());
                                match arg {
                                    Some(Value::Str(text)) => crate::builtins::builtin_eval(
                                        interp,
                                        &[Value::Str(text), Value::Dict(globals.clone())],
                                    )
                                    .unwrap_or_else(|_| v.clone()),
                                    _ => v.clone(),
                                }
                            }
                            _ => v.clone(),
                        };
                        let _ = nd.set(k, resolved);
                    }
                    return Ok(Value::Dict(nd));
                }
                return Ok(d);
            }
            return Ok(Value::Dict(PyDict::new()));
        }
        "__module__" => {
            // 02.08 gap re-verify (issue #19): typing._GenericAlias reports
            // its home module (CPython: the class lives in typing; other
            // interned types keep the builtins fallback below).
            if t.name == "typing._GenericAlias" {
                return Ok(Value::Str(PyString::new("typing")));
            }
            // gh #663 t26: the TypeVar-like CLASS mints (type(P) for
            // ParamSpec 'P') report 'typing' — the C accelerator lives in
            // _typing, and _collections_abc._is_param_expr keys
            // `type(obj).__module__ == 'typing'` on this face
            // (collections.abc.Callable[P, int] acceptance). The INSTANCE
            // __module__ (the calling-frame stamp) is a different face.
            if let Some((_, m)) = crate::builtins::MODULE_QUALIFIED_REPR_ONLY
                .iter()
                .find(|(n, _)| t.name == *n)
            {
                return Ok(Value::Str(PyString::new(
                    m.rsplit('.').next().unwrap_or(m).to_string(),
                )));
            }
            // gh #183: the lru_cache wrapper type reports its home module
            // (CPython functools.py initializes the C wrapper type;
            // type(f).__module__ == 'functools' while the WRAPPER INSTANCE's
            // __module__ mirrors the wrapped fn).
            if t.name == "_lru_cache_wrapper" {
                return Ok(Value::Str(PyString::new("functools")));
            }
            // 02.08-full p2: stdlib-exception classes report their home
            // module (re.error.__module__ == 're', json.JSONDecodeError 'json').
            const STDLIB_EXC_MODULES: &[(&str, &str)] = &[("PatternError", "re")];
            // s028: INTERNED BUILTIN types (list/dict/str/int/...) must
            // report __module__ == "builtins" (reprlib's _lookup gate:
            // typename -> expected home module) or the gate falls through
            // to the native truncated instance repr.
            const BUILTIN_TYPE_NAMES: &[&str] = &[
                "object",
                "type",
                "str",
                "bytes",
                "bytearray",
                "int",
                "float",
                "bool",
                "complex",
                "list",
                "tuple",
                "dict",
                "set",
                "frozenset",
                "range",
                "slice",
                "BaseException",
                "Exception",
                "NoneType",
                "module",
                "function",
                "builtin_function_or_method",
                "dict_keys",
                "dict_values",
                "dict_items",
                "mappingproxy",
                "SimpleNamespace",
                "super",
                "property",
                "classmethod",
                "staticmethod",
                "Generator",
                "coroutine",
                "OrderedDict",
                "defaultdict",
                "Counter",
                "ChainMap",
                "UserDict",
                "UserList",
                "UserString",
                // gh #569: CPython's deque lives in the _collections C module
                // re-exported through collections — type(deque).__module__ is
                // 'collections' (oracle 3.14.7), unlike the dict/str family.
                "deque",
                // gh #524: the frame-family C types are BUILTINS
                // (type(tb).__module__ == "builtins", oracle 3.14.7).
                "traceback",
                "frame",
                "code",
            ];
            if t.dict
                .get(&Value::Str(PyString::new("__module__")))
                .is_none()
            {
                // gh #569: deque's home module is 'collections' (the C
                // _collections deque re-exported through the collections
                // face; oracle: collections.deque.__module__ == 'collections')
                // — it must WIN over the builtins table entry above.
                if t.name == "deque" {
                    return Ok(Value::Str(PyString::new("collections")));
                }
                if BUILTIN_TYPE_NAMES.iter().any(|n| *n == t.name) {
                    return Ok(Value::Str(PyString::new("builtins")));
                }
                // 02.08f (s026): collections.abc classes report their home
                // module (CPython repr == "<class 'collections.abc.Callable'>"
                // — typing._should_unflatten_callable_args gates on the
                // origin's __module__).
                if ap_obj::MODULE_NAME != "collections.abc"
                    && matches!(
                        t.name.as_str(),
                        "Callable"
                            | "Hashable"
                            | "Sized"
                            | "Iterable"
                            | "Iterator"
                            | "Container"
                            | "Collection"
                            | "Sequence"
                            | "Mapping"
                            | "MutableMapping"
                            | "Set"
                            | "MutableSet"
                            | "MappingView"
                            | "KeysView"
                            | "ItemsView"
                            | "ValuesView"
                    )
                {
                    return Ok(Value::Str(PyString::new("collections.abc")));
                }
            }
            // gh #434: the process-global object/type ROOT handles (classes.rs
            // object_class/type_class) carry NO dict __module__ — the old
            // fall-through answered the __main__ default and every MRO tuple
            // that embeds the root rendered `<class '__main__.object'>`
            // (mro-i/mro-e pins, binascii.Incomplete et al). CPython: the
            // root is a builtins type (`object.__module__ == 'builtins'`).
            if t.name == "object" || t.name == "type" {
                return Ok(Value::Str(PyString::new("builtins")));
            }
            return Ok(t
                .dict
                .get(&Value::Str(PyString::new("__module__")))
                .unwrap_or_else(|| {
                    Value::Str(PyString::new(
                        STDLIB_EXC_MODULES
                            .iter()
                            .find(|(n, _)| *n == t.name)
                            .map(|(_, m)| m.to_string())
                            .unwrap_or_else(|| ap_obj::MODULE_NAME.to_string()),
                    ))
                }));
        }
        "__bases__" => {
            let mut items: Vec<Value> = t.bases.iter().map(class_value_for).collect();
            if items.is_empty() && t.name != "object" {
                // CPython: BaseException.__bases__ == (<class 'object'>,).
                items.push(class_value_for(&object_class(interp)));
            }
            return Ok(Value::Tuple(Gc::new(Tuple(items))));
        }
        "__base__" => {
            // t5-exec leaf (gh #189 successor chain): numpy's
            // _exceptions.py `_display_as_base` reads cls.__base__.__name__
            // at module-exec time, and the numpy exec slot's npy_import
            // ("numpy._core._exceptions") crossed this during the exec-slot
            // walk. CPython semantics (typeobject.c): the FIRST base in
            // __bases__; a direct base-less class (object itself) answers
            // None. Serve the same fallback as __bases__ (an empty bases
            // list means the direct base is object).
            if t.name == "object" {
                return Ok(Value::None);
            }
            let base = t
                .bases
                .first()
                .map(class_value_for)
                .unwrap_or_else(|| class_value_for(&object_class(interp)));
            return Ok(base);
        }
        "__mro__" => {
            let items: Vec<Value> = t.mro.lock().unwrap().iter().map(class_value_for).collect();
            return Ok(Value::Tuple(Gc::new(Tuple(items))));
        }
        "__dict__" => {
            // mappingproxy façade: reads pass, writes raise (S-03-04).
            return Ok(Value::Dict(t.dict.clone()));
        }
        "__class__" => {
            // s016: a class with a USER metaclass answers __class__ with the
            // metaclass (CPython type(C) semantics). The old arm always
            // answered the interned `type`, degenerating
            // _DeprecateByteStringMeta (vendored _collections_abc) to type —
            // its __instancecheck__ (the ByteString deprecation hook) then
            // never resolved.
            // gh #325/#317 face: classes subclassing the io ABC bases
            // (zipfile.ZipExtFile/_ZipWriteFile, tempfile.SpooledTemporaryFile)
            // have ABCMeta as their metaclass in CPython — C.__class__ (and
            // type(C)) answers ABCMeta.
            if t.mro.lock().unwrap().iter().any(|m| {
                matches!(
                    m.name.as_str(),
                    "BufferedIOBase" | "IOBase" | "RawIOBase" | "TextIOBase"
                )
            }) {
                return Ok(crate::builtins_modules::interned_type_pub("ABCMeta"));
            }
            let meta = t
                .metaclass
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(m) = meta {
                if m.name != "type" {
                    return Ok(class_value_for(&m));
                }
            }
            return Ok(type_class_value(interp));
        }
        "__subclasses__" => {
            // Bound builtin: list direct subclasses (S-03-29/e002 surface);
            // the call site (interp) reads the parked owner name.
            let f = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "__subclasses__");
            *f.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![cls_v.clone()];
            return Ok(Value::Obj(f));
        }
        // T4 (fastapi/pydantic chain: email/_policybase.py
        // _extend_docstrings walks `base.mro()`). CPython exposes
        // type.mro() as a bound method returning a LIST (not the
        // tuple that __mro__ is). The call site (interp, parked owner)
        // reconstructs the list from the payload's live MRO.
        "mro" => {
            let f = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "type.mro");
            *f.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) = vec![cls_v.clone()];
            return Ok(Value::Obj(f));
        }
        _ => {}
    }
    // 1. MRO data descriptor __get__(None, C).
    if let Some((entry, _)) = t.lookup_with_owner(name) {
        if is_data_descriptor(interp, &entry) {
            return descr_get(interp, &entry, &Value::None, cls_v);
        }
    }
    // 2. Plain class-dict entry: non-data descriptors invoke
    //    __get__(None, C); functions stay unbound (S-03-12(3)).
    if let Some((entry, _)) = t.lookup_with_owner(name) {
        // W113 (scrapy SelectorList(list, object_ref)): CPython resolves
        // `cls.__new__` by MRO ORDER — list's slot (tp_new) sits BEFORE a
        // plain user __new__ found lower in the MRO (object_ref.__new__).
        // Our synthesized list/tuple bases carry no dict entry, so the MRO
        // scan lands on the user function and allocation drops the payload
        // (SelectorList(["a","b"]) -> len 0). When a container base precedes
        // the found owner in the MRO and the owner is not itself the
        // container, serve the container marker instead.
        if name == "__new__" {
            if let Some(owner_t) = t.lookup_with_owner(name).map(|(_, o)| o) {
                let mro = t.mro.lock().unwrap();
                let owner_idx = mro.iter().position(|m| Arc::ptr_eq(m, &owner_t));
                let cont_idx = mro
                    .iter()
                    .position(|m| m.name == "list" || m.name == "tuple");
                if let (Some(oi), Some(ci)) = (owner_idx, cont_idx) {
                    if ci < oi {
                        let marker = if mro[ci].name == "list" {
                            "__list__new__"
                        } else {
                            "__tuple__new__"
                        };
                        drop(mro);
                        let f = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, marker);
                        return Ok(Value::Obj(f));
                    }
                }
            }
        }
        return match descriptor_kind(interp, &entry) {
            Some(DescrKind::StaticMethod) => match &entry {
                Value::Obj(o) => Ok(o
                    .func
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
                    .unwrap_or(Value::None)),
                _ => Ok(entry),
            },
            Some(DescrKind::ClassMethod) => {
                // C.cm -> cls-bound method (S-03-21: same cls on C and C());
                // the defining class rides for zero-arg super (c023).
                if let Value::Obj(o) = &entry {
                    let f = o
                        .func
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone()
                        .unwrap_or(Value::None);
                    let owner = t.lookup_with_owner(name).map(|(_, o)| o);
                    return Ok(bind_function_owned(&f, cls_v.clone(), owner.as_ref()));
                }
                Ok(entry)
            }
            Some(_) => descr_get(interp, &entry, &Value::None, cls_v),
            None => Ok(entry),
        };
    }
    // 3. Metaclass attribute lookup (S-03-12(4)): first mro(type(C)) hit,
    //    then metaclass __getattr__.
    if let Some(meta) = t
        .metaclass
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .or_else(|| Some(type_class(interp)))
    {
        if let Some((mv, owner)) = meta.lookup_with_owner(name) {
            // 02.04a (interp bug #16): metaclass-level plain methods read on
            // the class (ABCMeta.register via Hashable.register) bind the
            // CLASS as the receiver, like CPython method descriptors.
            // 02.08-c (zope.interface): `Base.__new__(cls)` where Base's
            // MRO has no own __new__ resolves to object.__new__ in CPython
            // (the metatype is consulted only for names absent from the
            // MRO) — the metaclass __new__ must NOT win the lookup.
            if name == "__new__" {
                let mro_len = t.mro.lock().unwrap().len();
                let mro_has_own_new = t
                    .mro
                    .lock()
                    .unwrap()
                    .iter()
                    .take(mro_len.saturating_sub(1))
                    .any(|c| c.dict.get(&Value::Str(PyString::new("__new__"))).is_some());
                if !mro_has_own_new {
                    // W113 (scrapy cssselect Token(tuple)): tuple/list-derived
                    // classes resolve __new__ to the CONTAINER marker, not the
                    // plain object allocator — CPython returns tuple.__new__
                    // (which builds the payload tuple), and the marker path in
                    // interp allocates a derived instance carrying the payload
                    // under __ap_tuple__ (len/getitem/iter then work).
                    if let Some(marker) = container_new_marker(t) {
                        let f = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, marker);
                        return Ok(Value::Obj(f));
                    }
                    // gh #502 (sig-class row): same identity fix as the
                    // second __new__ arm below — the cached marker keeps
                    // `C.__new__ is object.__new__` True.
                    return Ok(object_virtual_marker_cached("__object_new2__"));
                }
            }
            if is_user_function(&mv) {
                return Ok(bind_function_owned(&mv, cls_v.clone(), Some(&owner)));
            }
            // 02.03b-fix: metaclass-level PROPERTIES invoke on the class
            // (EnumType.__members__: cls.__members__ returns the member
            // mapping; returning the raw descriptor made len(cls.__members__)
            // die with "object of type 'object' has no len()").
            let is_prop = matches!(&mv, Value::Obj(d)
                if d.kind == ap_obj::ObjKind::Descriptor
                    && d.descr_kind.lock().unwrap_or_else(|p| p.into_inner()).as_deref() == Some("property"));
            if is_prop {
                let meta_cls_v = class_value_for(&meta);
                return descr_get(interp, &mv, cls_v, &meta_cls_v);
            }
            // 02.08-c (zope.interface): `Base.__new__(cls)` where Base's
            // MRO has no own __new__ must resolve to object.__new__ (found
            // in the MRO in CPython), NOT the metaclass __new__ (CPython
            // consults the metatype only for names absent from the MRO).
            // Same for the type.__new__ marker case below.
            if name == "__new__" {
                let mro_len2 = t.mro.lock().unwrap().len();
                let mro_has_own_new = t
                    .mro
                    .lock()
                    .unwrap()
                    .iter()
                    .take(mro_len2.saturating_sub(1))
                    .any(|c| c.dict.get(&Value::Str(PyString::new("__new__"))).is_some());
                if !mro_has_own_new {
                    // gh #502 (sig-class row): inspect.signature(class) tests
                    // `obj_new is object.__new__` — the fresh-marker mint
                    // broke identity (each read made a new BuiltinFn). The
                    // cached virtual marker is process-stable (the SAME
                    // object object.__new__ answers through), so the
                    // slot-chain probe resolves to
                    // sigcls.from_callable(object) → '()' like CPython.
                    return Ok(object_virtual_marker_cached("__object_new2__"));
                }
            }
            // 02.03b: C.__new__ on a user class (enum member creation:
            // enum_class._new_member_(enum_class, ...)) must ALLOCATE an
            // instance of C — the metaclass type.__new__ marker would try
            // to build a CLASS. The __object_new__ marker allocates the
            // parked subject.
            if name == "__new__"
                && matches!(&mv, Value::Obj(mo) if mo.kind == ap_obj::ObjKind::BuiltinFn && mo.name == "type.__new__")
            {
                // 02.03b: object.__new__(enum_class) — park NOTHING; the
                // call site passes the receiving class as args[0] and the
                // handler allocates THAT class (getattr(obj, '__new__')
                // during enum._find_new_ must not freeze `object` as the
                // subject). gh #502: cached marker (identity face, same
                // seam as the two __new__ arms above).
                return Ok(object_virtual_marker_cached("__object_new2__"));
            }
            // hp-forloop (s031 gate): a metaclass-level CLASSMETHOD read on
            // the class must bind cls (CPython: A.hook where hook is a
            // @classmethod on Meta is a method bound to A). The raw
            // classmethod descriptor leaked through and later call sites
            // raised "'object' object is not callable" (abc.ABCMeta's
            // __subclasshook__ chain; the `_hook` repro). Same unwrap the
            // __prepare__ arm applies (classes.rs __prepare__).
            if let Value::Obj(d) = &mv {
                if d.kind == ap_obj::ObjKind::Descriptor
                    && matches!(
                        d.descr_kind
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_deref(),
                        Some("classmethod")
                    )
                {
                    if let Some(f) = d.func.lock().unwrap_or_else(|p| p.into_inner()).clone() {
                        return Ok(bind_function(&f, cls_v.clone()));
                    }
                }
            }
            return Ok(mv);
        }
        if let Some(ga) = meta.lookup("__getattr__") {
            return call_value(
                interp,
                &module_frame(interp),
                &ga,
                &[cls_v.clone(), Value::Str(PyString::new(name))],
                &[],
            );
        }
    }
    // 02.04: inspect.isabstract probes type.__flags__ (int bit mask); 0 =
    // no TPFLAGS — every v1 type is concrete.
    if name == "__flags__" {
        return Ok(Value::Int(ap_obj::Int::from_i64(0)));
    }
    // 02.04a (interp bug #4, vendored-stdlib stress): object's virtual
    // methods answer at class level (types.py reads object.__init__ and
    // object().__str__ for WrapperDescriptorType etc).
    // gh #348 deep band: USER CLASSES in CPython 3.14 carry __annotate__
    // ONLY when annotated (cls5: an unannotated D answers
    // hasattr(D, "__annotate__") == False; object/int likewise) — the
    // virtual marker must NOT fire for __annotate__ when the class (or any
    // MRO dict) has no real entry AND the class carries no annotations.
    // TypedDict's tp_dict.__annotate__ (a REAL def set by vendored
    // typing.py) is a class-dict hit at step 2 and never reaches here.
    let annotate_virtual_ok = name != "__annotate__"
        || t.lookup("__annotate__").is_none()
            && t.dict
                .get(&Value::Str(PyString::new("__annotations__")))
                .is_none();
    if annotate_virtual_ok
        && matches!(
            name,
            "__init__"
                | "__new__"
                | "__str__"
                | "__repr__"
                | "__eq__"
                // T1 (http.cookies Morsel: `__ne__ = object.__ne__`): __ne__ joins
                // the object-virtual allowlist.
                // 02.08f (s026): type.__ne__ must NEGATE identity (typing.py's
                // is_protocol gate ); the virtual marker answers
                // identity-eq so Ne needs its own negated marker.
                | "__ne__"
                | "__hash__"
                // 02.08f (s026 TypedDict): _TypedDictMeta.__annotate__ walks
                // base.__annotate__ on every base; object must carry a marker
                // that answers None-equivalent (no annotations) instead of
                // AttributeError.
                | "__annotate__"
                | "__doc__"
                | "__format__"
                | "__reduce_ex__"
                | "__sizeof__"
                | "__dir__"
                | "__getattribute__"
                | "__setattr__"
                | "__delattr__"
                | "__reduce__"
                // 02.03b-fix: _py_abc.__subclasscheck__ probes
            // cls.__subclasshook__ (object's classmethod default: None).
                | "__subclasshook__"
        )
        && t.mro.lock().unwrap().iter().any(|m| m.name == "object")
    {
        if name == "__doc__" {
            return Ok(Value::None);
        }
        if name == "__subclasshook__" {
            // object.__subclasshook__ is a classmethod returning
            // NotImplemented (the _py_abc.__subclasscheck__ probe
            // compares `ok is not NotImplemented`). Marker: the call
            // site ignores its args and yields the singleton.
            let f = ap_obj::PyObject::new(
                ap_obj::ObjKind::BuiltinFn,
                "__object_virtual___subclasshook____",
            );
            return Ok(Value::Obj(f));
        }
        // 02.08 gap (s028): stable marker (see object_virtual_marker_cached).
        return Ok(object_virtual_marker_cached(&format!(
            "__object_virtual_{name}__"
        )));
    }
    // 02.04a (interp bug #4c): types.py reads FunctionType.__code__ and
    // FunctionType.__globals__ at import (GetSet/MemberDescriptorType).
    if t.name == "function" && matches!(name, "__code__" | "__globals__") {
        let stub = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "<stub>");
        return Ok(Value::Obj(stub));
    }
    // T2 (typing NamedTupleMeta `nm_tpl.__init_subclass__()`): the implicit
    // subclass hook is readable (and callable) on every class — v0 default
    // is a no-op marker. __subclasshook__ rides the same default.
    if matches!(name, "__init_subclass__" | "__subclasshook__") {
        let f = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, format!("object.{name}"));
        return Ok(Value::Obj(f));
    }
    // T5-R46 — THE NUMPY CLASS GETSET FACE (the '.base' wall, live-named:
    // [r46] pin — receiver UserClass 'numpy.flatiter', name 'base', the
    // class_attr_get walk Ok(None)). add_newdoc's getattr(<class>, <getset>)
    // fetches the tp_getset DESCRIPTOR off the class (numpy._core
    // _add_newdocs: flatiter.base / generic.{T,base,data,dtype,flags,flat,
    // imag,real,itemsize,ndim,shape,size,strides} / ndarray.{base,data,
    // dtype,flags,flat,imag,itemsize,nbytes,ndim,real,shape,size,strides,T,
    // mT,ctypes,__array_interface__,__array_priority__,__array_struct__} /
    // dtype.{alignment,byteorder,char,descr,fields,flags,hasobject,
    // isbuiltin,isnative,isalignedstruct,itemsize,kind,metadata,name,names,
    // num,shape,ndim,str,...}). The foreign-type class token's synthesized
    // TypeRef dict is empty, so every fetch missed. Answer the family names
    // with a Descriptor marker named "getset_descriptor" — CPython's
    // type(C).__name__ for these members; _add_docstring only gates on
    // EXISTENCE (it attaches the docstring through our add_docstring face).
    // Gate: the class VALUE is a foreign-type class token (numpy.flatiter /
    // numpy._core._multiarray_umath._array_converter / the scalar classes)
    // — the token text varies by mint route, so the identity gate is the
    // foreign-class registry, not the name prefix.
    let cls_is_foreign = match cls_v {
        Value::Obj(cvo) => ap_ce::state::is_foreign_type_class_value(cvo),
        _ => false,
    };
    // The interned numpy.ufunc CLASS (numeric.py: `ufunc = type(sin)` mints
    // it via builtin_type's interned_type face — NOT a foreign token): its
    // members fetch the same way (add_newdoc('numpy._core','ufunc',
    // ('identity'/'nargs'/.../('reduce')/...))).
    let cls_is_ufunc = t.name == "ufunc";
    let getset_face_on = std::env::var_os("APX_CE_R46_GETSET_OFF").is_none();
    // T5-R46 FINAL SHAPE: the getset face serves the INTERNED ufunc class only.
    // The foreign-class variant (flatiter.base/generic.coords/…) advanced the
    // probe wall but regressed the numpy.dtypes C registration band (25 → 2)
    // AND segfaulted when paired with the clsref revert — the AttributeError
    // the parent build raises there is swallowed by numpy's own try/except,
    // so parent-exact behavior for foreign classes is the safe posture
    // (those walls are priced to the R47 round doc).
    if getset_face_on
        && cls_is_ufunc
        && matches!(
            name,
            "T" | "mT" | "base" | "ctypes" | "data" | "dtype" | "flags" | "flat" | "imag"
                | "real" | "itemsize" | "nbytes" | "ndim" | "shape" | "size" | "strides"
                | "alignment" | "byteorder" | "char" | "descr" | "fields" | "hasobject"
                | "isbuiltin" | "isnative" | "isalignedstruct" | "kind" | "metadata"
                | "name" | "names" | "num" | "str" | "subdtype" | "__array_interface__"
                | "__array_priority__" | "__array_struct__" | "type"
                // dtype's comparison/rich dunders (add_newdoc fetched the same way)
                | "__ge__" | "__le__" | "__gt__" | "__lt__" | "__ne__" | "__eq__"
                | "__hash__" | "__len__" | "__getitem__" | "__setitem__" | "__repr__"
                | "__str__" | "__call__" | "__class__" | "__reduce__" | "__reduce_ex__"
                | "__setstate__" | "__deepcopy__" | "__copy__" | "__divmod__"
                // flatiter / nditer / broadcast / busdaycalendar /
                // _array_converter getsets (add_newdoc fetched them the same
                // way; the '.coords' wall is flatiter's second getset,
                // '.scalar_input' is _array_converter's).
                | "coords" | "index" | "operands" | "iters" | "nd" | "numiter"
                | "weekmask" | "holidays" | "scalar_input" | "as_arrays" | "result_type"
                | "wrap"
                // ufunc getsets + methods (the class-level members;
                // _add_newdocs fetches them off the ufunc CLASS).
                | "identity" | "nargs" | "nin" | "nout" | "ntypes" | "types" | "signature"
                | "reduce" | "accumulate" | "reduceat" | "outer" | "at" | "resolve_dtypes"
                | "_resolve_dtypes_and_context" | "_get_strided_loop"
        )
    {
        // T5-R46 segv lesson (live A/B): the marker kind must be BuiltinFn —
        // a Descriptor-kind marker crossing into numpy's C add_docstring
        // (module_fn _multiarray_umath.add_docstring → find_method → numpy's
        // own arr_add_docstring, which Py_TYPE-dispatches the receiver)
        // crashed 3/3 SIGSEGV, while the BuiltinFn-marker receivers (the 26
        // function/method docstring attaches earlier in the same band) pass.
        // The dotted marker name rides the same dispatch shape.
        let w = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, format!("numpy.getset.{name}"));
        return Ok(Value::Obj(w));
    }
    // T5-R46 — THE UFUNC-AS-OBJECT TOKEN FACE (live-named via the
    // interned_type(object) backtrace pin: the ns 'ufunc' entry in
    // numpy._core is a class value whose class_ref TypeRef is named
    // "object" but is NOT the interned builtins object class — the
    // type(sin) product captured before the ufunc instance tokens carried
    // their real type name). add_newdoc's getattr(new, 'identity') on it
    // AttributeError'd. Serve the ufunc member surface on this impostor
    // (identity keyed: the REAL interned object class is excluded).
    let is_interned_object = match cls_v {
        Value::Obj(cvo) => interp
            .type_objects
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get("object")
            .map(|iv| match iv {
                Value::Obj(ivo) => {
                    std::sync::Arc::as_ptr(ivo) as *const u8 as usize
                        == std::sync::Arc::as_ptr(cvo) as *const u8 as usize
                }
                _ => false,
            })
            .unwrap_or(false),
        _ => false,
    };
    let impostor_face_on = std::env::var_os("APX_CE_R46_IMPOSTOR_OFF").is_none();
    if impostor_face_on
        && t.name == "object"
        && !is_interned_object
        && matches!(
            name,
            "identity"
                | "nargs"
                | "nin"
                | "nout"
                | "ntypes"
                | "types"
                | "signature"
                | "reduce"
                | "accumulate"
                | "reduceat"
                | "outer"
                | "at"
                | "resolve_dtypes"
                | "_resolve_dtypes_and_context"
                | "_get_strided_loop"
        )
    {
        let w = ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, format!("numpy.ufunc.{name}"));
        return Ok(Value::Obj(w));
    }
    // T5-R47 — THE FOREIGN-CLASS tp_getset IMAGE FACE (the '.base' wall,
    // the band-safe mechanism R46 priced). add_newdoc('numpy._core',
    // 'flatiter', ('base', …)) fetches the tp_getset DESCRIPTOR off the
    // foreign-type class token; the parent build's AttributeError here is
    // what kept the probe at this stop. THE R46 LESSON: a NAME-TABLE face
    // plus class_ref population answered __base__-family names during
    // numpy's dtypes C registration band (where the parent's AttributeError
    // is swallowed by numpy's try/except) and derailed the band 25 → 2.
    // THE BAND-SAFE SHAPE: the answer is gated on the REAL C image — the
    // block's own tp_getset table (walked at park time into
    // state::foreign_tp_getsets, keyed by block address) must carry a row
    // NAMED exactly `name`. The dtypes band's foreign meta classes carry no
    // tp_getset rows named base/coords/T/…, so this face stays silent there
    // and the parent-exact AttributeError (swallowed, registration-preserving)
    // is raised — while numpy's own flatiter/generic/ndarray/dtype images,
    // which DO carry those rows, answer. NO class_ref population: the token
    // keeps its parent-exact None class_ref posture; this arm runs BEFORE
    // the class protocol is consulted, in class_attr_get, so the protocol
    // never answers anything.
    let getset_image_on = std::env::var_os("APX_CE_R47_GETSET_OFF").is_none();
    if getset_image_on {
        if let Value::Obj(cvo) = cls_v {
            let has = ap_ce::state::foreign_class_has_getset(cvo, name);
            if std::env::var_os("APX_CE_R47_TRACE").is_some() && name == "base" {
                eprintln!("[r47] has_getset t={} name={} -> {:?}", t.name, name, has);
            }
            if let Some(true) = has {
                // The BuiltinFn-marker kind (the R46 segv lesson, live A/B):
                // a Descriptor-kind marker crossing into numpy's C
                // add_docstring Py_TYPE dispatch crashed 3/3; BuiltinFn
                // markers pass. The dotted name rides the same dispatch
                // shape; _add_docstring only gates on EXISTENCE.
                if std::env::var_os("APX_CE_R47_TRACE").is_some() {
                    eprintln!(
                        "[r47] class_attr_get IMAGE-GETSET t={} name={}",
                        t.name, name
                    );
                }
                let w = ap_obj::PyObject::new(
                    ap_obj::ObjKind::BuiltinFn,
                    format!("numpy.getset.{name}"),
                );
                return Ok(Value::Obj(w));
            }
        }
    }
    // T5-R50 — THE FOREIGN-CLASS SLOT-WRAPPER FACE (the __ge__ wall). The
    // slot dunders live in NO tp_methods/tp_getset/tp_members table (R49
    // ground truth: tp_richcompare is a raw fn pointer @0xc8 in the type
    // image), so the R47 image-getset face above can never answer them.
    // The face keys on tp_richcompare being NON-NULL in the block image
    // (parked at SetItemString time into state::foreign_slotwrappers) AND
    // the identity gate holding — the dtypes band's foreign meta classes
    // (richcompare NULL) keep the parent-exact AttributeError, which
    // numpy's try/except swallows registration-preservingly (the R46
    // derailment mechanism stays priced). BuiltinFn-kind marker (the R46
    // segv lesson — Descriptor-kind markers crash add_docstring's Py_TYPE
    // dispatch). NO TypeRef synthesis (the R48B debug-binary landmine).
    let slotwrap_face_on = std::env::var_os("APX_CE_R50_SLOTWRAP_OFF").is_none();
    if slotwrap_face_on {
        if let Value::Obj(cvo) = cls_v {
            let family = matches!(
                name,
                "__ge__"
                    | "__le__"
                    | "__gt__"
                    | "__lt__"
                    | "__ne__"
                    | "__eq__"
                    | "__hash__"
                    | "__repr__"
                    | "__str__"
            );
            if family {
                let has = ap_ce::state::foreign_class_has_slotwrap(cvo, name);
                if let Some(true) = has {
                    if std::env::var_os("APX_CE_R50_TRACE").is_some() {
                        eprintln!("[r50] class_attr_get SLOTWRAP t={} name={}", t.name, name);
                    }
                    let w = ap_obj::PyObject::new(
                        ap_obj::ObjKind::BuiltinFn,
                        format!("numpy.slotwrapper.{name}"),
                    );
                    return Ok(Value::Obj(w));
                }
            }
        }
    }
    if std::env::var_os("APX_CE_R46_TRACE").is_some() {
        eprintln!(
            "[r46] class_attr_get MISS t={} name={} foreign={}",
            t.name,
            name,
            cls_is_foreign || t.name == "ufunc"
        );
    }
    // gh #469(b): the class-level miss carries name + the class object.
    // gh #663 t12: + the dir(type) suggestion suffix.
    const TYPE_DIR: [&str; 8] = [
        "__delattr__",
        "__getattribute__",
        "__setattr__",
        "__init_subclass__",
        "__subclasses__",
        "mro",
        "__basicsize__",
        "__flags__",
    ];
    let sugg = TYPE_DIR
        .iter()
        .find(|s| crate::methods::lev_lte(name, s, 1 + name.len() / 3))
        .map(|s| format!(". Did you mean: '{s}'?"))
        .unwrap_or_default();
    Err(raise_attr_full(
        format!(
            "type object '{}' has no attribute '{}'{}",
            type_miss_name(&t.name),
            name,
            sugg
        ),
        Some(Value::Str(PyString::new(name))),
        Some(cls_v.clone()),
    ))
}

fn type_class_value(interp: &Interpreter) -> Value {
    let t = type_class(interp);
    class_value_for(&t)
}

// ===========================================================================
// Attribute SET / DELETE (S-03-10/11)
// ===========================================================================

/// gh #470: type.__setattr__ `C.__name__ = s` / `C.__qualname__ = s` are
/// SLOT writes (CPython typeobject.c special_cases them), NOT dict entries:
/// no dict key appears (`'__name__' in vars(C)` stays False), the non-str
/// value raises "can only assign string to {C.__name__}.__name__, not
/// '{type}'", and both class-version counters bump (AttrIC discipline —
/// dict-keyed identity surfaces recompute off the payload name). Writes
/// land on BOTH faces: the TypeObject payload (slot read arms:
/// class_attr_get, type_of) and the class PyObject mirror (repr, union
/// arm_repr, and every `o.name` identity read via PyObject::eff_name).
/// 3.14 oracle truth (Q1/Q2/R2/R3): the two slots are INDEPENDENTLY live —
/// repr/instance-repr follow __qualname__, __name__ reads follow __name__.
/// gh #486: the gh #470 seam lost CPython's Py_TPFLAGS_IMMUTABLETYPE gate
/// — the intercept fires for NON-heap (static/builtin) type payloads too,
/// so `int.__name__ = 'x'` lands on a slot nobody reads instead of
/// raising. CPython's type_set_name/type_set_qualname refuse every static
/// type: the object/type roots (empty bases — minted before `object`
/// exists) and the builtin exception classes (flags.builtin_exc —
/// ValueError et al. are C static; their Python SUBCLASSES are heap and
/// stay renamable, the _TypedDictMeta repair path included).
fn is_static_type_payload(
    interp: &Interpreter,
    t: &std::sync::Arc<ap_obj::classes::TypeRef>,
) -> bool {
    // Name-list matching is NOT used for payload faces: `class int: pass` /
    // `type('D',(),{})` are renamable HEAP types in CPython (the name list
    // guards payload-less Type Values only). The static faces are the
    // cached object/type roots (ptr-eq — an empty-bases test would
    // false-positive on bare type() mints) plus the builtin exception
    // classes, restricted to __module__ == 'builtins' (CPython 3.14: the
    // builtins exceptions are true static types — reject — while the
    // FromSpec module exceptions json.JSONDecodeError / re.PatternError /
    // binascii.Error / _hashlib.UnsupportedDigestmodError are heap and
    // stay renamable, oracle-probed).
    if std::sync::Arc::ptr_eq(t, &object_class(interp))
        || std::sync::Arc::ptr_eq(t, &type_class(interp))
    {
        return true;
    }
    // Builtin exceptions are C static (reject); Python-defined module
    // exceptions minted over the same flags (json.JSONDecodeError,
    // struct.error, _IncompleteInputError) are heap in CPython 3.14 and
    // stay renamable — the __module__ face separates them. PatternError
    // is a true C static (re) despite its module face.
    if t.name == "PatternError" {
        return true;
    }
    t.flags.builtin_exc
        && matches!(
            t.dict.get(&Value::Str(PyString::new("__module__"))),
            Some(Value::Str(s)) if s.as_str() == "builtins"
        )
}

/// gh #486: the CPython-simple-namespace identity (the MRO-name match of
/// gh #445 rejected USER classes named SimpleNamespace — CPython gates on
/// the builtin TYPE, so match the interning pair the subclass check sees:
/// __name__ == 'SimpleNamespace' minted in module 'types').
fn is_cpython_simple_namespace_type(t: &ap_obj::classes::TypeRef) -> bool {
    t.name == "SimpleNamespace"
        && matches!(
            t.dict.get(&Value::Str(PyString::new("__module__"))),
            Some(Value::Str(s)) if s.as_str() == "types"
        )
}

/// gh #487: MRO walk for the readonly-__dict__ C namespace (the builtin
/// AND every subclass — CPython's getset descriptor is inherited).
/// Identity per the issue: pointer-eq against the LIVE types.SimpleNamespace
/// root from the module cache (the real CPython subclass check), with the
/// __module__+'__name__' interning pair as the fallback when the cache
/// hasn't materialized. A USER class named SimpleNamespace matches neither.
pub fn sn_readonly_mro(t: &std::sync::Arc<ap_obj::classes::TypeRef>) -> bool {
    let root = crate::builtins_modules::module_from_cache("types").and_then(|mv| {
        let ns = match &mv {
            Value::Obj(mo) => mo
                .module_ns
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            _ => None,
        }?;
        let sn = ns.get(&Value::Str(PyString::new("SimpleNamespace")))?;
        match &sn {
            Value::Obj(so) => so
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .or_else(|| {
                    so.type_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .and_then(|w| w.upgrade())
                }),
            _ => None,
        }
    });
    t.mro
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|m| {
            root.as_ref().is_some_and(|r| std::sync::Arc::ptr_eq(r, m))
                || is_cpython_simple_namespace_type(m)
        })
}

/// gh #486: the name-slot DEL refusal (CPython type_set_name has NO del
/// arm: static roots answer the set-shape text via slotdeallocated, heap
/// types answer "cannot delete" with the LIVE __name__ face).
pub fn name_slot_del_refusal(
    interp: &Interpreter,
    t: &std::sync::Arc<ap_obj::classes::TypeRef>,
    name: &str,
) -> Option<Flow> {
    if !matches!(name, "__name__" | "__qualname__") {
        return None;
    }
    Some(if is_static_type_payload(interp, t) {
        immutable_name_refusal("set", name, &type_miss_name(&t.name))
    } else {
        immutable_name_refusal("delete", name, &t.eff_name())
    })
}

/// gh #486: the SET-side immutable refusal for payload-less ObjKind::Type
/// Values (interned static C-type faces) and the delattr builtin route.
pub fn type_obj_name_slot_refusal(op: &str, attr: &str, t_name: &str) -> Option<Flow> {
    if !matches!(attr, "__name__" | "__qualname__") || !is_static_type_obj_name(t_name) {
        return None;
    }
    Some(immutable_name_refusal(op, attr, &type_miss_name(t_name)))
}

/// gh #486 (3.14 oracle): the byte-exact immutable-type refusals —
/// SET (and DEL of a static root) print "cannot set" (type_set_name has no
/// del arm for statics; slotdeallocated fires the set-shape text), DEL of
/// a heap type prints "cannot delete". The name face: statics print their
/// tp_name (dotted spec names per the type_miss_name dialect — CPython
/// 3.14 `del collections.OrderedDict.__name__` shows the dotted tp_name);
/// heap types print the LIVE __name__ slot (post-rename 'W' row).
fn immutable_name_refusal(op: &str, attr: &str, eff: &str) -> Flow {
    raise(
        "TypeError",
        format!("cannot {op} '{attr}' attribute of immutable type '{eff}'"),
    )
}

/// gh #486: interned C-type names reachable as ObjKind::Type Values
/// (pybind/typelayout faces — the payload-minted roots above cover the
/// class-value faces). Every name here is a C static type in CPython, so
/// the gate never rejects a renamable heap type.
fn is_static_type_obj_name(name: &str) -> bool {
    // Builtin exceptions are static C types; the three stdlib module
    // exceptions minted over EXC_TREE flags are heap in CPython 3.14
    // (renamable — keep them out of the static face list).
    if crate::interp::is_builtin_exc_name_pub(name)
        && !matches!(
            name,
            "JSONDecodeError" | "UnsupportedDigestmodError" | "_IncompleteInputError"
        )
    {
        return true;
    }
    matches!(
        name,
        "int"
            | "float"
            | "complex"
            | "bool"
            | "str"
            | "bytes"
            | "bytearray"
            | "list"
            | "tuple"
            | "dict"
            | "set"
            | "frozenset"
            | "range"
            | "slice"
            | "memoryview"
            | "object"
            | "type"
            | "property"
            | "classmethod"
            | "staticmethod"
            | "super"
            | "function"
            | "builtin_function_or_method"
            | "method"
            | "cell"
            | "dict_keys"
            | "dict_values"
            | "dict_items"
            | "mappingproxy"
            | "NoneType"
            | "coroutine"
            | "generator"
            | "BaseException"
            | "Exception"
            | "ValueError"
            | "TypeError"
            | "KeyError"
            | "IndexError"
            | "AttributeError"
            | "NameError"
            | "RuntimeError"
            | "StopIteration"
            | "OSError"
    )
}

fn gh470_name_slot_set(
    interp: &Interpreter,
    t: &std::sync::Arc<ap_obj::classes::TypeRef>,
    name: &str,
    v: Value,
) -> Result<(), Flow> {
    // gh #486: immutable-type gate BEFORE the str-type check (CPython
    // refuses `int.__name__ = 5` with the immutable text, not the
    // non-string text).
    if is_static_type_payload(interp, t) {
        return Err(immutable_name_refusal(
            "set",
            name,
            &type_miss_name(&t.name),
        ));
    }
    let s = match &v {
        Value::Str(sv) => sv.as_str().to_string(),
        other => {
            return Err(raise(
                "TypeError",
                format!(
                    "can only assign string to {}.{}, not '{}'",
                    t.eff_name(),
                    name,
                    other.type_name()
                ),
            ));
        }
    };
    let is_name = name == "__name__";
    t.set_name_slot(&s, is_name);
    if let Some(cv) = t
        .class_value
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
    {
        if let Value::Obj(o) = cv {
            o.set_name_slot(&s, is_name);
        }
    }
    t.bump_class_versions();
    Ok(())
}

pub fn attr_set_protocol(
    interp: &Arc<Interpreter>,
    obj: &Value,
    name: &str,
    v: Value,
) -> Result<(), Flow> {
    // 02.03b: attribute writes on builtin str/int/bytes values (enum member
    // creation: `member._value_ = value` where member is a str from
    // str.__new__) — v0 value model has no per-value storage; the write is
    // a documented no-op.
    // gh #216 exception: the numbers-ABC members (real/imag/numerator/
    // denominator/conjugate) are read-only descriptors on int/float/bool —
    // CPython raises AttributeError "<type> object attribute '<name>' is
    // read-only" ("attribute 'real' of 'float' objects is not writable" for
    // float members per the 3.14.7 oracle). The enum-member escape
    // (`_value_`, dunder names) stays a no-op.
    if matches!(
        obj,
        Value::Str(_) | Value::Int(_) | Value::Bool(_) | Value::Bytes(_)
    ) {
        if matches!(
            name,
            "real" | "imag" | "numerator" | "denominator" | "conjugate"
        ) && !name.starts_with("__")
        {
            return Err(raise(
                "AttributeError",
                format!(
                    "'{}' object attribute '{}' is read-only",
                    obj.type_name(),
                    name
                ),
            ));
        }
        return Ok(());
    }
    // gh #216: float members likewise read-only (different message shape).
    if let Value::Float(_) = obj {
        if matches!(
            name,
            "real" | "imag" | "numerator" | "denominator" | "conjugate"
        ) && !name.starts_with("__")
        {
            return Err(raise(
                "AttributeError",
                format!("attribute '{name}' of 'float' objects is not writable"),
            ));
        }
    }
    // T1-d (attrs closure rewrite): cell objects with cell_contents writes
    // update the LIVE closure cell via the CELL_BACKING registry.
    if let Value::Obj(o) = obj {
        if o.kind == ap_obj::ObjKind::Namespace && o.name == "cell" && name == "cell_contents" {
            let key = std::sync::Arc::as_ptr(o) as usize;
            // 02.09a P3: storage in the RuntimeState table.
            let live = {
                use crate::runtime_state as rs;
                rs::with_active(rs::CELL_BACKING_T_acc(), |reg| reg.get(&key).cloned())
            };
            if let Some(cell) = live {
                if matches!(v, Value::None) {
                    *cell.lock().unwrap_or_else(|p| p.into_inner()) = None;
                } else {
                    *cell.lock().unwrap_or_else(|p| p.into_inner()) = Some(v);
                }
                return Ok(());
            }
        }
    }
    // T1 (scrapy fix pass): class-attribute writes on UserClasses
    // (typing: `cls.__protocol_attrs__ = ...` inside __init_subclass__).
    // Land in the class dict so MRO lookups see them.
    // 02.05b (audit row 16/11): a class-attr write IS type.__setattr__ —
    // bump both class counters (namespace surgery invalidates AttrICs
    // keyed on this class and, through chain_surgery_version, every
    // subclass).
    if let Value::Obj(o) = obj {
        if o.kind == ap_obj::ObjKind::UserClass {
            // gh #486: the interned object/type ROOTS are immutable static
            // types in CPython — a __name__/__qualname__ write raises the
            // byte-exact TypeError (the Python SUBCLASSES of object/type,
            // metaclasses included, are heap and stay renamable; oracle:
            // `class M(type): M.__name__ = 'MM'` succeeds).
            if gh486_is_name_slot(name) {
                let is_root = o
                    .class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .is_some_and(|t| {
                        std::sync::Arc::ptr_eq(t, &object_class(interp))
                            || std::sync::Arc::ptr_eq(t, &type_class(interp))
                    });
                if is_root {
                    let eff = o
                        .class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|t| type_miss_name(&t.name))
                        .unwrap_or_else(|| o.name.clone());
                    return Err(gh486_name_slot_refusal("set", name, &eff));
                }
            }
            // 02.08 (s024): metaclass __setattr__ dispatch (EnumType.
            // __setattr__ raises "cannot reassign member") — CPython
            // class-attr writes go through type(cls).__setattr__. Dispatch
            // ONLY for enum classes (they carry _member_map_); plain
            // classes keep the plain class-dict write (dispatching
            // everything made super().__setattr__ recurse forever).
            let is_enum_class = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|t| {
                    t.dict
                        .get(&Value::Str(PyString::new("_member_map_")))
                        .is_some()
                })
                .unwrap_or(false);
            if is_enum_class {
                // Rust-side member-reassign guard (mirrors
                // EnumType.__setattr__): dispatching the Python body
                // recursed — our zero-arg super() inside the vendored
                // __setattr__ re-resolved to the same Python function.
                let member_map = o
                    .class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .and_then(
                        |t| match t.dict.get(&Value::Str(PyString::new("_member_map_"))) {
                            Some(v) => Some(v.clone()),
                            None => None,
                        },
                    );
                if let Some(Value::Dict(mm)) = member_map {
                    if mm.get_str(name).is_some() {
                        return Err(raise(
                            "AttributeError",
                            format!("cannot reassign member '{}'", name),
                        ));
                    }
                }
            }
            let t = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .or_else(|| {
                    o.type_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .and_then(|w| w.upgrade())
                });
            // T5 ENTRIES (gh #84): class-attr writes on class Values with NO
            // payload (the C-face class-attr face: pybind's enum_base::init
            // writes __entries + member attrs on the class handle; the
            // typelayout-minted population carries no TypeObject yet).
            // Synthesize the object-derived payload (the Type-arm pattern,
            // cached in class_ref) so the write lands in a walk-visible
            // class dict instead of evaporating on the PyObject attrs of a
            // throwaway conversion.
            let t = match t {
                Some(t) => Some(t),
                None => {
                    let flags = TypeFlags {
                        slots: None,
                        is_exception: false,
                        builtin_exc: false,
                    };
                    match TypeObject::create(
                        o.name.clone(),
                        o.name.clone(),
                        vec![object_class(interp)],
                        PyDict::new(),
                        flags,
                        None,
                    ) {
                        Ok(t) => {
                            *(o.class_ref.write().unwrap_or_else(|p| p.into_inner())) =
                                Some(t.clone());
                            Some(t)
                        }
                        Err(_) => None,
                    }
                }
            };
            if let Some(t) = t {
                // gh #470: `C.__name__ = s` / `C.__qualname__ = s` are type
                // SLOTS (CPython type.__setattr__ special-cases them), NOT
                // dict entries. The metaclass post-mint rename (typing_extensions.
                // _TypedDictMeta: `type.__new__(..., 'Protocol', ...)` then
                // `tp_dict.__name__ = name`) parked in the dict while every
                // identity face kept answering the mint-time 'Protocol' —
                // pydantic's TypedDict-in-union dispatch missed (T4 wall).
                if matches!(name, "__name__" | "__qualname__") {
                    return gh470_name_slot_set(interp, &t, name, v);
                }
                let _ = t.dict.set(Value::Str(PyString::new(name.to_string())), v);
                t.bump_class_versions();
                return Ok(());
            }
        }
    }
    // 02.03b-fix: interned-type attr writes (ast.py: Tuple.dims = property)
    // park on the PyObject; attr_get's Type arm reads them back.
    // 02.05b (audit row 16): same invalidation discipline for interned
    // types (PyObject-attr-backed surfaces — their read arms consult
    // o.attrs, so the write bumps the TypeObject payload's counters when
    // reachable; the read path keys AttrICs on the payload counters).
    if let Value::Obj(o) = obj {
        if o.kind == ap_obj::ObjKind::Type {
            // gh #486: Type-kind Values are interned STATIC C-type faces
            // (every mint site names a CPython C static type) — CPython's
            // type_set_name refuses them with the immutable-type TypeError
            // BEFORE the str check; the old arm parked the write on
            // o.attrs where a later read answered the live slot value.
            if matches!(name, "__name__" | "__qualname__") {
                return Err(immutable_name_refusal(
                    "set",
                    name,
                    &type_miss_name(&o.name),
                ));
            }
            let _ = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new(name.to_string())), v);
            if let Some(t) = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            {
                t.bump_class_versions();
            }
            return Ok(());
        }
    }
    match obj {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            // gh #600 R119 — THE HEADLESS-CLASS INSTANCE SETATTR FACE (gated
            // APX_CE_R119_INSTANCE). The R119 ndarray instance tokens (and
            // the tp_alloc-family mints generally) are HEADLESS UserInstances:
            // their identity rides slice_parts (the defining-type block),
            // type_ref is None — there IS no runtime class object. numpy's
            // _override___module__ writes ufunc.__module__ through the Opaque
            // setattr face; the same band must not SystemError on these
            // tokens ("instance without class" killed the numpy import with
            // the face armed). CPython: setattr on ANY instance writes the
            // instance dict — park on the token attrs (the same economy the
            // Opaque tokens use). Gate keeps every posture without the env
            // byte-identical.
            if ap_ce::chain_gates::r124_gate_on("APX_CE_R119_INSTANCE")
                && o.type_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .and_then(|w| w.upgrade())
                    .is_none()
            {
                let _ = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new(name.to_string())), v);
                return Ok(());
            }
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())
                .ok_or_else(|| raise("SystemError", "instance without class"))?;
            // gh #487: the vendored types.SimpleNamespace (and every
            // subclass — CPython's readonly getset descriptor is
            // inherited) rejects `inst.__dict__ = d` with AttributeError
            // "readonly attribute". The gate is TYPE IDENTITY against the
            // live root, never the display name — a USER class named
            // SimpleNamespace must not hit this reject.
            if name == "__dict__" && gh487_sn_readonly_mro(&t) {
                return Err(raise("AttributeError", "readonly attribute".to_string()));
            }
            // __setattr__ override wins (S-03-11 last clause) — EXCEPT while
            // an object.__setattr__ marker delegation is on the stack: the
            // marker IS the default slot body (CPython's
            // object.__setattr__(obj, ...) never re-enters type(obj).__setattr__;
            // the vendored mappingproxy shim calls it from inside its own
            // override and would recurse forever).
            if !object_setattr_bypass_active() {
                if let Some((sa, owner)) = t.lookup_with_owner("__setattr__") {
                    // The default object.__setattr__ is not materialized; only
                    // user overrides dispatch here.
                    if is_user_function(&sa) {
                        // T1 (scrapy fix pass): stage the method super context so
                        // zero-arg super() inside __setattr__ works (typing.py's
                        // _BaseGenericAlias.__setattr__ calls super().__setattr__).
                        interp.set_pending_super(((owner, obj.clone(), false)));
                        let r = call_value(
                            interp,
                            &module_frame(interp),
                            &sa,
                            &[obj.clone(), Value::Str(PyString::new(name)), v],
                            &[],
                        )
                        .map(|_| ());
                        return r;
                    }
                }
            }
            // gh #445: `inst.__dict__ = d` is object.c's dictdescr_set —
            // it REBINDS the instance namespace (vars()/attr reads/writes
            // route through d afterwards; a non-dict value raises TypeError
            // with the exact CPython text). Intercept BEFORE the slot arm:
            // a class declaring `__dict__` in __slots__ (pydantic BaseModel)
            // must rebind the instance dict, not park the value in
            // SLOT_STORAGE — CPython's __dict__ slot IS the namespace
            // (a getset descriptor), not member storage.
            if name == "__dict__" && (t.has_instance_dict() || t.is_slot("__dict__")) {
                // gh #445/#487: CPython's SimpleNamespace (and every
                // subclass — the read-only getset descriptor is inherited)
                // rejects __dict__ writes with AttributeError "readonly
                // attribute" (3.14 oracle-verified). gh #487: the gate is
                // the TYPE IDENTITY pair (__name__ == 'SimpleNamespace'
                // minted in module 'types'), not the bare MRO name — a
                // USER class named SimpleNamespace rebinds freely on the
                // 3.14 oracle.
                if sn_readonly_mro(&t) {
                    return Err(raise("AttributeError", "readonly attribute".to_string()));
                }
                return instance_dict_rebind(o, v);
            }
            // gh #468: CPython _PyObject_GenericSetAttrWithDict order —
            // the MRO-FIRST class-dict entry is the descriptor; a data
            // descriptor (__set__ present: property with setter, slot
            // member descriptor, user __set__ class) is dispatched BEFORE
            // the __slots__ membership check and BEFORE the no-__dict__
            // rejection. (gh #445's __dict__ rebind branch intercepts
            // above, before this whole block.)
            let entry = t.lookup_with_owner(name).map(|(e, _)| e);
            // Slot member write: CPython's memberdescr __set__ storage —
            // only when the member descriptor IS the MRO-first hit (a
            // child-class property shadowing an inherited slot wins the
            // descriptor dispatch instead, 3.14 oracle T5 row). The
            // storage layout is unchanged from #445/c018: with an
            // instance dict the value parks in the SLOT_STORAGE registry
            // keyed by instance address (vars() stays slot-free — c018
            // class B); the no-dict case keeps the legacy attrs layout
            // (storage IS o.attrs — c018 class A).
            if entry_is_member_descriptor(&entry) {
                if t.has_instance_dict() {
                    use crate::runtime_state as rs;
                    let key = std::sync::Arc::as_ptr(o) as *const u8 as usize;
                    let v2 = v.clone();
                    rs::with_active_mut(rs::SLOT_STORAGE_T_acc(), |m| {
                        m.entry(key).or_default().insert(name.to_string(), v2);
                    });
                    // gh #142 (RT-06): `insert`, NOT `or_insert` — a ghost
                    // pin from a recycled-address's previous occupant must
                    // be REFRESHED to pin this live object, or the read-side
                    // validator would drop the new owner's rows (sre.rs
                    // match_table_insert refreshes its pin the same way).
                    let pin = std::sync::Arc::downgrade(o);
                    rs::with_active_mut(rs::SLOT_STORAGE_PINS_T_acc(), |p| {
                        p.insert(key, pin);
                    });
                    return Ok(());
                }
                return o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new(name)), v)
                    .map_err(Flow::from_py);
            }
            // Data descriptor __set__ (instance dict NOT consulted):
            // property/member (member handled above) or a user class with
            // __set__. is_settable_descriptor is the setattr-side test
            // (CPython checks tp_descr_set, not __delete__); a
            // __delete__-only descriptor (functools.cached_property) is
            // NON-data for writes and falls to the dict/reject tail.
            if let Some(e) = entry.as_ref() {
                if is_settable_descriptor(interp, e) {
                    // gh #469(c): CPython renders the property no-setter
                    // message with the class's QUALIFIED name (oracle:
                    // "property 'x' of 'mk.<locals>.WQ' object has no
                    // setter"), tp_qualname-backed and rewrite-visible.
                    return descr_set(interp, e, obj, v, &t.qualname, name);
                }
            }
            // gh #498 face 3: a Thread-SUBCLASS instance carries the public
            // `daemon` face as a plain instance-dict attr (thread_init's
            // mirror). CPython's Thread.daemon is a getset whose __set__
            // validates BEFORE accepting: once the thread has started,
            // `t.daemon = ...` raises RuntimeError('cannot set daemon
            // status of active thread'). The plain attrs write here
            // skipped that gate. Intercept on the instance setattr path
            // for Thread-derived instances (same wording as the native
            // Opaque setter, threading_call native_thread_attr_set).
            if name == "daemon"
                && t.mro
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .iter()
                    .any(|m| m.name == "Thread")
            {
                // The instance's native state parks under __ap_thread_obj__
                // (thread_init). A thread that never initialized (Plain(Thread))
                // has no started entry — accept the write like the ctor default.
                let started = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_thread_obj__")))
                    .and_then(|tv| match tv {
                        Value::Obj(to) => {
                            let addr = Arc::as_ptr(&to).addr();
                            Some(crate::threading::entry_for_pub(addr).is_some())
                        }
                        _ => Some(false),
                    })
                    .unwrap_or(false);
                if started {
                    return Err(raise(
                        "RuntimeError",
                        "cannot set daemon status of active thread",
                    ));
                }
            }
            // Non-descriptor (or non-data descriptor) value: the instance
            // dict answers it when the class carries one…
            // gh #600 R70 - THE DISPATCHER WRAPPER-ATTR FACE: the NEP-18
            // wrapper's C-side class carries tp_members=[] (NO instance
            // dict) yet CPython still accepts update_wrapper's setattr
            // writes onto the instance (CPython type maps arbitrary attr
            // storage for C types with tp_getattro/tp_setattro planes).
            // The diag5.log probe: the R69/R70 call faces read
            // _implementation off THIS attrs store — accept the write for
            // this family (mirrors the ctypes._FuncPtr value-model face).
            if o.name == "numpy._ArrayFunctionDispatcher" {
                return o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new(name)), v)
                    .map_err(Flow::from_py);
            }
            if t.has_instance_dict() {
                return o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new(name)), v)
                    .map_err(Flow::from_py);
            }
            // …and a slots-only class rejects with CPython's TWO dialects
            // (3.14 oracle): a shadowed class-dict entry reads as
            // "'T' object attribute 'n' is read-only"; an unknown name
            // keeps the classic no-__dict__ text (S-03-13).
            if entry.is_some() {
                return Err(raise(
                    "AttributeError",
                    format!("'{}' object attribute '{}' is read-only", t.name, name),
                ));
            }
            // gh #469(b): the setattr-reject dialect carries name/obj (oracle
            // set-nonfield row); the message stays bare tp_name.
            Err(raise_attr_full(
                format!(
                    "'{}' object has no attribute '{}' and no __dict__ for setting new attributes",
                    t.name, name
                ),
                Some(Value::Str(PyString::new(name))),
                Some(obj.clone()),
            ))
        }
        // 02.03b: module-attribute writes (warnings: `_wm._filters_version
        // += 1` where _wm is the warnings module object).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Module => {
            // gh #445/#488: module.__dict__ is a read-only getset in CPython
            // (3.14 oracle: `AttributeError: readonly attribute`).
            if name == "__dict__" {
                return Err(raise("AttributeError", "readonly attribute".to_string()));
            }
            // T5-R53 — THE SCALAR-FAMILY REGISTRY SEED (the PYTHON ns
            // store face): numerictypes.py:606 fills its module ns with
            // `globals()[key] = allTypes[key]` — a PYTHON-level module
            // attr write. The scalar tokens' mint-time tp_name is
            // unreadable (name=<???> mint rows), so the registry never
            // sees them; seed HERE keyed on the ns row spelling. The
            // value is the token's own class Value (the ns identity).
            if scalar_family_row(name) {
                if let Value::Obj(vo) = &v {
                    if let Some(block) = ap_ce::state::heaptype_block_for_class_value(vo) {
                        ap_ce::state::note_dtypemeta_class(
                            &format!("numpy.{name}"),
                            block as usize,
                        );
                        ap_ce::state::note_dtypemeta_class(name, block as usize);
                        ap_ce::state::scalar_family_seeds()
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .insert(block as usize, format!("numpy.{name}"));
                        if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                            eprintln!(
                                "[r53] SCALAR-NSSTORE-SEED name={} block={:#x}",
                                name, block as usize
                            );
                        }
                    }
                }
            }
            let ns = o.module_ns.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(ns) = &*ns {
                ns.set(Value::Str(PyString::new(name)), v)
                    .map_err(Flow::from_py)
            } else {
                Err(raise(
                    "AttributeError",
                    format!("module '{}' has no namespace", o.name),
                ))
            }
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
            // Class-attribute write: plain dict set (C.x = 5 succeeds even
            // over a property — S-03-10 observed).
            let Some(t) = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            else {
                return Err(raise("SystemError", "class without payload"));
            };
            // gh #470: slot-write posture (see the live intercept in the
            // UserClass block of attr_set_protocol above; this late arm is
            // only reached when that block early-returns).
            if matches!(name, "__name__" | "__qualname__") {
                return gh470_name_slot_set(interp, &t, name, v);
            }
            t.dict
                .set(Value::Str(PyString::new(name)), v)
                .map_err(Flow::from_py)?;
            // 02.05b (audit row 16): type.__setattr__ bumps BOTH counters —
            // method add/remove is the hot AttrIC invalidator.
            t.bump_class_versions();
            Ok(())
        }
        // 02.04a (interp bug #1b): functions accept arbitrary attribute
        // writes (CPython function.__dict__) — vendored stdlib does
        // `splitext.__doc__ = genericpath._splitext.__doc__` at import.
        // T1-d: BuiltinFn markers too (typing._make_nmtuple:
        // `nm_tpl.__new__.__annotate__ = fn` — object.__new__ is a marker).
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Function || o.kind == ap_obj::ObjKind::BuiltinFn =>
        {
            // gh #445: for PYTHON functions, `f.__dict__ = d` is the real
            // func_dict slot write — REBIND. BuiltinFn markers keep the
            // plain store (runtime bookkeeping rides their attrs and CPython
            // rejects __dict__ writes on C callables anyway).
            if name == "__dict__" && o.kind == ap_obj::ObjKind::Function {
                return instance_dict_rebind(o, v);
            }
            o.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new(name)), v)
                .map_err(Flow::from_py)
        }
        // 02.03b-fix: descriptor attr writes (dis.py decorates the namedtuple
        // fields: _Instruction.opname.__doc__ = "...") park on the object;
        // the descriptor __doc__ read arm already prefers o.attrs.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set(Value::Str(PyString::new(name)), v)
            .map_err(Flow::from_py),
        // 02.07: threading.local per-thread namespace writes; Thread
        // name/daemon writes route through the native surface.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && matches!(o.name.as_str(), "_local" | "thread") =>
        {
            crate::threading_call::native_thread_attr_set(obj, name, v)
        }
        // 02.08-c: lxml element instance writes (el.text = ..., el.tail = ...).
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && (o.name == "lxml.etree._Element" || o.name == "lxml.html.HtmlElement") =>
        {
            crate::lxml::elem_attr_set(obj, name, v)
        }
        // T2 (contextlib/pluggy exception chaining): native exception
        // values accept chain-dunder writes (__context__/__cause__/
        // __suppress_context__/__traceback__) — stored in attrs so the
        // matching read arms (interp 9992 family) see them.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::NamedTuple => {
            // gh #469(a): CPython's namedtuple fields are _tuplegetter
            // data descriptors — a FIELD write always rejects with the
            // byte-exact "can't set attribute" (3.14 oracle: p.x = 5
            // raises even though our payload historically parked it in
            // attrs, diverging from the <values> tuple; a Sub(Point)
            // subclass keeps the rejection through the INHERITED fields).
            // Extra-name writes keep the gh #228 attrs-store (the vendored
            // cached_property-on-uname_result posture — documented
            // divergence vs the CPython no-__dict__ dialect, pinned XFAIL).
            let owned = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            let field_hit = {
                owned.as_ref().is_some_and(|t| {
                    t.mro
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .iter()
                        .any(|m| {
                            matches!(
                                m.dict.get(&Value::Str(PyString::new(
                                    "__ap_namedtuple_fields__"
                                ))),
                                Some(Value::List(l)) if l.items().iter().any(|x| matches!(
                                    x,
                                    Value::Str(xs) if xs.as_str() == name
                                ))
                            )
                        })
                })
            };
            if field_hit {
                return Err(raise("AttributeError", "can't set attribute".to_string()));
            }
            // gh #469(a): the NT class itself (generated __slots__ == ())
            // answers unknown-name writes with the no-__dict__ dialect
            // (oracle set-nonfield row); a class-stmt SUBCLASS has the
            // usual instance dict and stores (oracle sub-addattr row), as
            // does the vendored platform.uname_result cached_property path.
            let nt_nodict = owned.as_ref().is_some_and(|t| {
                t.dict
                    .get(&Value::Str(PyString::new("__ap_nt_no_dict__")))
                    .is_some()
            });
            if nt_nodict {
                let tname = owned
                    .as_ref()
                    .map(|t| t.name.clone())
                    .unwrap_or_else(|| o.name.clone());
                return Err(raise_attr_full(
                    format!(
                        "'{tname}' object has no attribute '{name}' and no __dict__ for setting new attributes",
                    ),
                    Some(Value::Str(PyString::new(name))),
                    Some(obj.clone()),
                ));
            }
            o.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new(name)), v)
                .map_err(Flow::from_py)
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Exception => {
            // gh #212 (copytree regression): CPython exceptions carry a
            // __dict__ and accept ANY attribute write (shutil's
            // _rmtree_safe_fd_step does `err.filename = path` before
            // re-raising through onexc). Accept the OSError family's
            // public face names into the instance dict alongside the
            // chain dunders.
            if matches!(name, "errno" | "strerror" | "filename" | "filename2")
                // gh #469(b): 3.14's AttributeError name/obj getsets are
                // writable from Python (oracle: e.name = 'w' succeeds).
                || (matches!(name, "name" | "obj") && o.name == "AttributeError")
                || matches!(
                    name,
                    "__context__" | "__cause__" | "__suppress_context__" | "__traceback__"
                        // gh #466 (PEP 678): __notes__ is a plain instance-
                        // dict attribute — CPython exceptions carry a
                        // __dict__ and `e.__notes__ = [...]` is legal (and
                        // what add_note itself does lazily).
                        | "__notes__"
                )
                || name.starts_with("__ap_")
            {
                // W112: allow runtime bookkeeping dunders (__ap_tb__ and
                // friends) on legacy Exception-kind instances. CPython
                // exceptions carry a __dict__ and accept any attribute;
                // the strict allow-list here silently broke the tb
                // carry-back (exception_instance wrote __ap_tb__, the
                // Python-visible setattr/read path rejected it).
                let _ = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new(name.to_string())), v);
                return Ok(());
            }
            Err(raise(
                "AttributeError",
                format!("'{}' object has no attribute '{}'", o.name, name),
            ))
        }
        // ModuleSpec namespaces (importer pre-exec seeds + machinery
        // make_module_spec): six.py:987 (PEP 451) WRITES
        // __spec__.submodule_search_locations on every module — namespace
        // objects must accept attribute writes into their attrs (CPython:
        // ModuleSpec is a plain class with instance __dict__).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Namespace => {
            // gh #445: __dict__ writes on namespace-backed objects split
            // by what CPython's type does with the slot:
            //   * SimpleNamespace / builtin C namespaces: __dict__ is a
            //     read-only getset — AttributeError "readonly attribute"
            //     (3.14 oracle-verified for set, del, and non-dict alike).
            //   * plain-Python-shaped instances (ModuleSpec, traceback
            //     frames, …): __dict__ is the instance namespace slot —
            //     REBIND, same rules as a UserInstance.
            if name == "__dict__" {
                if matches!(o.name.as_str(), "SimpleNamespace" | "monitoring.events") {
                    return Err(raise("AttributeError", "readonly attribute".to_string()));
                }
                return instance_dict_rebind(o, v);
            }
            // gh #523 follow-up (the pydantic chain wall): the PEP 585 /
            // typing._GenericAlias namespace mints reject arbitrary attr
            // writes with the oracle type-name dialect — CPython's
            // types.GenericAlias has no instance dict, so setattr raises
            // "'types.GenericAlias' object has no attribute '<name>' and no
            // __dict__ for setting new attributes" (3.14.7 first-hand; the
            // __doc__ row answers the read-only dialect). The old fallthrough
            // silently accepted the writes, which let functools.update_wrapper
            // proceed past __module__ and die later with a wrong-shaped
            // "'object' object has no attribute '__dict__'".
            if matches!(o.name.as_str(), "GenericAlias" | "_GenericAlias") {
                if name == "__doc__" {
                    return Err(raise(
                        "AttributeError",
                        "'types.GenericAlias' object attribute '__doc__' is read-only".to_string(),
                    ));
                }
                return Err(raise_attr_full(
                    format!(
                        "'types.GenericAlias' object has no attribute '{name}' and no __dict__ for setting new attributes",
                    ),
                    Some(Value::Str(PyString::new(name))),
                    Some(obj.clone()),
                ));
            }
            o.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new(name)), v)
                .map_err(Flow::from_py)
        }
        // T5-modattr (gh #94 round 2): CPython functions/builtin methods and
        // Opaque markers all carry a __dict__ and accept arbitrary attr
        // writes (torch/__init__.py:1091 `__obj.__module__ = "torch"` over
        // the dir(_C) loop; CPython Opaque-equivalents — pybind11 objects —
        // are attribute-writeable too). The old catch-all raised on any
        // non-Function receiver, and the __pycmethod__/Opaque mints from
        // the dlopen bridge hit it, killing the whole torch import.
        Value::Obj(o) => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set(Value::Str(PyString::new(name)), v)
            .map_err(Flow::from_py),
        other => Err(raise(
            "AttributeError",
            format!("'{}' object has no attribute '{}'", other.type_name(), name),
        )),
    }
}

fn is_user_function(v: &Value) -> bool {
    matches!(v, Value::Obj(o) if o.kind == ap_obj::ObjKind::Function)
}

/// gh #673: is `v` a native module ctor marker (`__ap_<mod>_file_init__`
/// shape)? Returns the marker name for the dispatch site.
fn inf_marker_module(v: &Value) -> Option<String> {
    match v {
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::BuiltinFn
                && (o.name.starts_with("__ap_bz2_file_")
                    || o.name.starts_with("__ap_lzma_file_")) =>
        {
            Some(o.name.clone())
        }
        _ => None,
    }
}

pub fn attr_del_protocol(interp: &Arc<Interpreter>, obj: &Value, name: &str) -> Result<(), Flow> {
    match obj {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::NamedTuple => {
            // gh #469(a): CPython namedtuple delete matrix (3.14 oracle):
            //   del p.x   -> AttributeError "can't delete attribute" (the
            //                tuplegetter has no __delete__; name/obj None)
            //   del p.foo  -> the no-__dict__ setattr-dialect text with
            //                name='foo', obj=p
            let owned = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            let is_field = owned.as_ref().is_some_and(|t| {
                t.mro
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .iter()
                    .any(|m| {
                        matches!(
                            m.dict.get(&Value::Str(PyString::new("__ap_namedtuple_fields__"))),
                            Some(Value::List(l)) if l.items().iter().any(|x| matches!(
                                x,
                                Value::Str(xs) if xs.as_str() == name
                            ))
                        )
                    })
            });
            if is_field {
                return Err(raise(
                    "AttributeError",
                    "can't delete attribute".to_string(),
                ));
            }
            let tname = owned
                .as_ref()
                .map(|t| t.name.clone())
                .unwrap_or_else(|| o.name.clone());
            // gh #469(a): Sub(Point) (a real class stmt) has the usual
            // instance dict — its del-miss is the plain UserInstance text
            // (oracle: name/obj None); the NT class itself (__slots__ == ()
            // face) answers the no-__dict__ dialect with both.
            let nt_nodict = owned.as_ref().is_some_and(|t| {
                t.dict
                    .get(&Value::Str(PyString::new("__ap_nt_no_dict__")))
                    .is_some()
            });
            if nt_nodict {
                return Err(raise_attr_full(
                    format!(
                        "'{}' object has no attribute '{}' and no __dict__ for setting new attributes",
                        tname, name
                    ),
                    Some(Value::Str(PyString::new(name))),
                    Some(obj.clone()),
                ));
            }
            if o.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pop(&Value::Str(PyString::new(name)))
                .map(|r| r.is_none())
                .unwrap_or(false)
            {
                return Err(raise(
                    "AttributeError",
                    format!("'{}' object has no attribute '{}'", tname, name),
                ));
            }
            Ok(())
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())
                .ok_or_else(|| raise("SystemError", "instance without class"))?;
            // gh #487 del parity: the vendored SimpleNamespace namespace is
            // a readonly C getset — `del ns.__dict__` raises AttributeError
            // "readonly attribute" (3.14 oracle). Identity gate, never the
            // bare name.
            if name == "__dict__" && gh487_sn_readonly_mro(&t) {
                return Err(raise("AttributeError", "readonly attribute".to_string()));
            }
            // __delattr__ override (S-03-11).
            if let Some((da, _)) = t.lookup_with_owner("__delattr__") {
                if is_user_function(&da) {
                    return call_value(
                        interp,
                        &module_frame(interp),
                        &da,
                        &[obj.clone(), Value::Str(PyString::new(name))],
                        &[],
                    )
                    .map(|_| ());
                }
            }
            // gh #445: del inst.__dict__ (CPython dictdescr_del / object.c
            // dictdescr_dealloc) RESETS the namespace to a fresh empty
            // dict — the old dict object survives independently and later
            // attribute writes land in the new one. A slots class without
            // a dict rejects with the setattr-rejection text (verified on
            // the 3.14 oracle). __delattr__ overrides already dispatched
            // above.
            if name == "__dict__" {
                // CPython rejects deleting the namespace of BaseException
                // instances and functions (TypeError "cannot delete
                // __dict__"); SimpleNamespace-style C namespaces report the
                // readonly AttributeError (3.14 oracle-verified).
                if t.mro
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .iter()
                    .any(|m| m.name == "BaseException")
                {
                    return Err(raise("TypeError", "cannot delete __dict__".to_string()));
                }
                // gh #487: identity-pair gate (see the set arm) — a USER
                // class named SimpleNamespace deletes __dict__ normally.
                if sn_readonly_mro(&t) {
                    return Err(raise("AttributeError", "readonly attribute".to_string()));
                }
                if t.has_instance_dict() || t.is_slot("__dict__") {
                    *o.attrs.lock().unwrap_or_else(|p| p.into_inner()) = PyDict::new();
                    return Ok(());
                }
                // gh #469(b): the no-__dict__ setattr/delattr dialect carries
                // name/obj (oracle: e.obj is the subject, e.name the ident).
                return Err(raise_attr_full(
                    format!(
                        "'{}' object has no attribute '__dict__' and no __dict__ for setting new attributes",
                        t.name
                    ),
                    Some(Value::Str(PyString::new("__dict__"))),
                    Some(obj.clone()),
                ));
            }
            // Data descriptor with __delete__ (S-03-11) — gh #468: the
            // MRO-FIRST class entry decides (a child property shadowing an
            // inherited slot deletes through its fdel, not the slot).
            if let Some((entry, _)) = t.lookup_with_owner(name) {
                // c018: slot members ARE deletable (CPython member descriptors
                // define __delete__ — `del c.y` clears the slot; a later read
                // raises AttributeError). Dispatch BEFORE the is_data_descriptor
                // property arm, which would report "no deleter".
                if t.is_slot(name)
                    && matches!(&entry, Value::Obj(d) if d.kind == ap_obj::ObjKind::Descriptor
                        && d.descr_kind
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_deref()
                            == Some("member"))
                {
                    // No-dict class: slot value lives in attrs; has-dict
                    // class: in the SLOT_STORAGE registry.
                    let removed = if t.has_instance_dict() {
                        use crate::runtime_state as rs;
                        let key = std::sync::Arc::as_ptr(o) as *const u8 as usize;
                        let mut removed = false;
                        rs::with_active_mut(rs::SLOT_STORAGE_T_acc(), |m| {
                            if let Some(s) = m.get_mut(&key) {
                                removed = s.remove(name).is_some();
                            }
                        });
                        removed
                    } else {
                        o.attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .pop(&Value::Str(PyString::new(name)))
                            .map(|r| r.is_some())
                            .unwrap_or(false)
                    };
                    if !removed {
                        // gh #468 (3.14 oracle probe9): member_descriptor
                        // __delete__ on an UNSET slot raises the BARE-name
                        // AttributeError (AttributeError('b')), unlike the
                        // read-side "'Q' object has no attribute 'b'".
                        return Err(raise("AttributeError", name.to_string()));
                    }
                    return Ok(());
                }
                // gh #468: __delete__-bearing entry (property fdel or a user
                // class defining __delete__) dispatches BEFORE any dict/miss
                // handling (CPython object.c delattr descriptor route).
                let entry_is_data_del = is_data_descriptor(interp, &entry);
                let has_del = match &entry {
                    Value::Obj(d) if d.kind == ap_obj::ObjKind::Descriptor => d
                        .dunders
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .contains(&Value::Str(PyString::new("fdel"))),
                    Value::Obj(d) if d.kind == ap_obj::ObjKind::UserInstance => {
                        instance_class(interp, d)
                            .is_some_and(|dt| dt.lookup("__delete__").is_some())
                    }
                    _ => false,
                };
                if entry_is_data_del {
                    // gh #469(a): the namedtuple _tuplegetter has no
                    // __delete__ — CPython's typedeldel answers the
                    // descriptor reject text, NOT the property no-deleter
                    // dialect (3.14 oracle: del Sub(Point)(1,2).x).
                    if matches!(&entry, Value::Obj(d) if d.kind == ap_obj::ObjKind::Descriptor
                        && d.descr_kind
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_deref()
                            == Some("tuplegetter"))
                    {
                        return Err(raise(
                            "AttributeError",
                            "can't delete attribute".to_string(),
                        ));
                    }
                    if has_del {
                        // gh #469(c): qualname (see the descr_set call site).
                        return descr_delete(interp, &entry, obj, &t.qualname, name);
                    }
                    // 3.14 oracle (probe2 row D): a USER data descriptor
                    // (class with __set__, no __delete__) answers the bare
                    // "__delete__" text; property keeps its property-specific
                    // message.
                    if matches!(&entry, Value::Obj(d) if d.kind == ap_obj::ObjKind::UserInstance) {
                        return Err(raise("AttributeError", "__delete__".to_string()));
                    }
                    // gh #469(c): qualname in the property deleter text.
                    return Err(raise(
                        "AttributeError",
                        format!(
                            "property '{name}' of '{}' object has no deleter",
                            t.qualname
                        ),
                    ));
                }
                // Non-data class entry (function/classmethod/staticmethod/
                // plain class var): on a dict class, del removes only an
                // INSTANCE-dict shadow (the class attr itself is undeletable
                // via instances — the dict-pop miss below reports exactly
                // that). On a slots-only class CPython answers the read-only
                // dialect (3.14 oracle probe5 row C/E); an unknown name on a
                // slots class keeps the setattr-dialect suffix (row B).
                if !t.has_instance_dict() {
                    return Err(raise(
                        "AttributeError",
                        format!("'{}' object attribute '{}' is read-only", t.name, name),
                    ));
                }
            } else if !t.has_instance_dict() {
                // gh #469(b): delattr-reject dialect carries name/obj.
                return Err(raise_attr_full(
                    format!(
                        "'{}' object has no attribute '{}' and no __dict__ for setting new attributes",
                        t.name, name
                    ),
                    Some(Value::Str(PyString::new(name))),
                    Some(obj.clone()),
                ));
            }
            // Instance dict must hold the name (deleting an INHERITED attr
            // reports the instance class — S-03-11).
            if o.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pop(&Value::Str(PyString::new(name)))
                .map(|r| r.is_none())
                .unwrap_or(false)
            {
                return Err(raise(
                    "AttributeError",
                    format!("'{}' object has no attribute '{}'", t.name, name),
                ));
            }
            Ok(())
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
            let Some(t) = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
            else {
                return Err(raise("SystemError", "class without payload"));
            };
            // gh #486: type_set_name has NO delete arm — `del C.__name__`
            // is a TypeError on EVERY type (static roots answer the
            // set-shape text, heap types "cannot delete" with the LIVE
            // __name__ face), before any dict-pop miss.
            if let Some(f) = name_slot_del_refusal(interp, &t, name) {
                return Err(f);
            }
            if t.dict
                .pop(&Value::Str(PyString::new(name)))
                .map(|r| r.is_none())
                .unwrap_or(false)
            {
                // gh #469(b): class delattr miss carries name + the class.
                return Err(raise_attr_full(
                    format!(
                        "type object '{}' has no attribute '{}'",
                        type_miss_name(&t.name),
                        name
                    ),
                    Some(Value::Str(PyString::new(name))),
                    Some(obj.clone()),
                ));
            }
            // 02.05b (audit row 16): delattr-on-class is the remove half of
            // type.__setattr__ — same counter pair.
            t.bump_class_versions();
            Ok(())
        }
        // T2 (pytest -> pygments lexers/formatters __init__ swap):
        // `del newmod.newmod` on a ModuleType subclass instance — the module
        // NAMESPACE is the attribute store (setattr on modules routes there),
        // so delattr must unbind from module_ns too. CPython's module.__delattr__
        // raises AttributeError when absent — same message shape as the read
        // path ("module' object has no attribute").
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Module => {
            // gh #445/#488 del parity: module.__dict__ is read-only (del:
            // AttributeError "readonly attribute" on the 3.14 oracle).
            if name == "__dict__" {
                return Err(raise("AttributeError", "readonly attribute".to_string()));
            }
            let ns = o
                .module_ns
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .ok_or_else(|| {
                    // gh #469(b): module delattr miss carries name + module.
                    crate::classes::raise_attr_full(
                        format!("'module' object has no attribute '{}'", name),
                        Some(Value::Str(PyString::new(name))),
                        Some(obj.clone()),
                    )
                })?;
            if ns
                .pop(&Value::Str(PyString::new(name)))
                .map(|r| r.is_none())
                .unwrap_or(false)
            {
                // gh #469(b): module delattr miss carries name + module.
                return Err(raise_attr_full(
                    format!("'module' object has no attribute '{}'", name),
                    Some(Value::Str(PyString::new(name))),
                    Some(obj.clone()),
                ));
            }
            Ok(())
        }
        // gh #445 del-parity for the namespace-carrying object kinds:
        //   * python functions: del f.__dict__ raises TypeError
        //     "cannot delete __dict__" (3.14 oracle).
        //   * SimpleNamespace / builtin C namespaces: AttributeError
        //     "readonly attribute".
        //   * plain-shaped Namespace instances (ModuleSpec…): reset the
        //     store, same as a UserInstance rebind.
        Value::Obj(o) if name == "__dict__" && o.kind == ap_obj::ObjKind::Function => {
            Err(raise("TypeError", "cannot delete __dict__".to_string()))
        }
        // gh #603 (T8 httpx band): del f.<name> on a python FUNCTION —
        // CPython func_dealloc routes through the function's __dict__
        // (f.__click_params__ = [] … del f.__click_params__ in click's
        // decorators). The set arm already accepts arbitrary names into
        // f.__dict__; the delete arm must pop from the same store. A miss
        // keeps the plain AttributeError text (no name/obj — functions'
        // dictdescr_del keeps the bare dialect).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Function => {
            // gh #638: pop is Result<Option<_>, _> — a user-__eq__ raise
            // during the guard-released replay must abort the delete (it
            // is not a miss); unwrap via ok().flatten() keeps the miss
            // (Ok(None)) on the plain AttributeError path.
            if o.attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .pop(&Value::Str(PyString::new(name)))
                .ok()
                .flatten()
                .is_none()
            {
                return Err(raise(
                    "AttributeError",
                    format!("'function' object has no attribute '{}'", name),
                ));
            }
            Ok(())
        }
        Value::Obj(o) if name == "__dict__" && o.kind == ap_obj::ObjKind::Namespace => {
            if matches!(o.name.as_str(), "SimpleNamespace" | "monitoring.events") {
                return Err(raise("AttributeError", "readonly attribute".to_string()));
            }
            *o.attrs.lock().unwrap_or_else(|p| p.into_inner()) = PyDict::new();
            Ok(())
        }
        // gh #486: Type-kind faces are interned static C types — a
        // __name__/__qualname__ delete is a TypeError (set-shape text,
        // CPython slotdeallocated), before the generic no-attr miss.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Type => {
            if let Some(f) = type_obj_name_slot_refusal("set", name, &o.name) {
                return Err(f);
            }
            Err(raise(
                "AttributeError",
                format!("'{}' object has no attribute '{}'", o.type_name(), name),
            ))
        }
        // gh #497 (T4 wall): `del threadlocals.current_token` in anyio's
        // claim_worker_thread — the _local namespace is the attribute
        // store; a miss raises CPython's '_thread._local' text.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "_local" => {
            let addr = std::sync::Arc::as_ptr(o).addr();
            if crate::threading::local_del(addr, name) {
                Ok(())
            } else {
                Err(raise(
                    "AttributeError",
                    format!("'_thread._local' object has no attribute '{name}'"),
                ))
            }
        }
        other => Err(raise(
            "AttributeError",
            format!("'{}' object has no attribute '{}'", other.type_name(), name),
        )),
    }
}

// ===========================================================================
// Instantiation (S-03-05..08)
// ===========================================================================

/// `C(*args, **kwargs)` for user classes: __new__ -> isinstance check ->
/// __init__ (S-03-06); arity fast-path errors (S-03-07); __init__ returning
/// non-None raises (S-03-08).
pub fn instantiate(
    interp: &Arc<Interpreter>,
    cls: &Value,
    t: &Arc<TypeRef>,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> EResult {
    // Metaclass __call__ override wraps instantiation (S-03-28).
    // 02.03b: forward the constructor args/kwargs (EnumType.__call__(cls,
    // value, ...) — the old call passed only cls, dropping `value`).
    // T2 (pytest NodeMeta._create): a super().__call__ route must SKIP the
    // metaclass override (CPython type.__call__ allocates directly); the
    // marker `_ap_supercall` on the thread side marks that route.
    let skip_meta_call = crate::interp::supercall_flag_take();
    if !skip_meta_call {
        if let Some(meta) = t
            .metaclass
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
        {
            if let Some((call, _)) = meta.lookup_with_owner("__call__") {
                // gh #602: the type-class dict now seeds a `type.__call__`
                // BuiltinFn marker (the pygments attr-face fix). When `type`
                // ITSELF is the resolved metaclass, that marker IS the lookup
                // hit — it must NOT route here (the static-builtin arm would
                // call it with the bare constructor args, where args[0] is
                // not a class → SystemError). CPython: type.__call__ in this
                // position IS the default allocation path — fall through.
                if matches!(&call, Value::Obj(mo)
                    if mo.kind == ap_obj::ObjKind::BuiltinFn && mo.name == "type.__call__")
                {
                    // fall through to normal instantiation
                } else if is_user_function(&call) {
                    let mut full = vec![cls.clone()];
                    full.extend_from_slice(args);
                    return call_value(interp, &module_frame(interp), &call, &full, kwargs);
                } else if !matches!(call, Value::None) {
                    let is_static_builtin = matches!(&call, Value::Obj(bo)
                        if bo.kind == ap_obj::ObjKind::Type
                            || bo.kind == ap_obj::ObjKind::BuiltinFn
                            || bo.kind == ap_obj::ObjKind::Function);
                    if is_static_builtin {
                        return call_value(interp, &module_frame(interp), &call, args, kwargs);
                    }
                }
            }
        }
    }
    // 02.08 gap (s031): ABC abstract-method enforcement — CPython's
    // object.__new__ raises TypeError when __abstractmethods__ is
    // non-empty. Message format (3.14): single method → "...without an
    // implementation for abstract method 'foo'"; multiple →
    // "...without implementations for abstract methods 'a', 'b'".
    {
        let abs_set: Vec<String> = {
            let mut names: Vec<String> = Vec::new();
            if let Some(Value::Frozen(fs)) = t
                .dict
                .get(&Value::Str(PyString::new("__abstractmethods__")))
            {
                for v in fs.iter() {
                    if let Value::Str(s) = v {
                        names.push(s.as_str().to_string());
                    }
                }
            }
            names
        };
        if !abs_set.is_empty() {
            let mut sorted_names = abs_set.clone();
            sorted_names.sort();
            let quoted: Vec<String> = sorted_names.iter().map(|n| format!("'{}'", n)).collect();
            let msg = if sorted_names.len() == 1 {
                format!(
                    "Can't instantiate abstract class {} without an implementation for abstract method {}",
                    t.name, quoted[0]
                )
            } else {
                format!(
                    "Can't instantiate abstract class {} without implementations for abstract methods {}",
                    t.name,
                    quoted.join(", ")
                )
            };
            return Err(raise("TypeError", msg));
        }
    }
    // 02.03b: 3-arg type(name, bases, dict, **kwds) — dynamic class
    // creation (enum._simple_enum). The `type` payload has no real
    // __new__/__init__ plumbing for the arity-3 form.
    if t.name == "type" && args.len() >= 3 {
        let name = match args.first() {
            Some(Value::Str(s)) => s.as_str().to_string(),
            _ => String::new(),
        };
        let bases_v: Vec<Value> = match args.get(1) {
            Some(Value::Tuple(tup)) => tup.0.clone(),
            Some(Value::List(l)) => l.items().to_vec(),
            _ => vec![],
        };
        let ns = match args.get(2) {
            Some(Value::Dict(d)) => d.clone(),
            _ => PyDict::new(),
        };
        return dynamic_type(interp, &name, &bases_v, ns, kwargs);
    }

    // 02.03b: collections.namedtuple classes (marked __ap_namedtuple_fields__)
    // construct instances positionally into per-field attrs.
    // T1-d: walk the MRO — namedtuple SUBCLASSES (urllib SplitResult) carry
    // the marker on the parent class dict.
    let fields_v_opt = {
        let mut hit = t
            .dict
            .get(&Value::Str(PyString::new("__ap_namedtuple_fields__")));
        if hit.is_none() {
            for m in t.mro.lock().unwrap().iter() {
                if let Some(v) = m
                    .dict
                    .get(&Value::Str(PyString::new("__ap_namedtuple_fields__")))
                {
                    hit = Some(v);
                    break;
                }
            }
        }
        hit
    };
    if let Some(fields_v) = fields_v_opt {
        let fields: Vec<String> = match &fields_v {
            Value::List(l) => l
                .items()
                .iter()
                .filter_map(|v| match v {
                    Value::Str(x) => Some(x.as_str().to_string()),
                    _ => None,
                })
                .collect(),
            _ => vec![],
        };
        // gh #569: the class's __ap_namedtuple_defaults__ list fills the
        // RIGHTMOST missing fields (CPython __new__.__defaults__ zips the
        // last len(defaults) fields with the values).
        let defaults: Vec<Value> = t
            .dict
            .get(&Value::Str(PyString::new("__ap_namedtuple_defaults__")))
            .and_then(|v| match v {
                Value::List(l) => Some(l.items().to_vec()),
                _ => None,
            })
            .unwrap_or_default();
        let default_of = |i: usize| -> Option<Value> {
            if defaults.is_empty() {
                return None;
            }
            let skip = fields.len() - defaults.len();
            if i >= skip {
                defaults.get(i - skip).cloned()
            } else {
                None
            }
        };
        // s014: CPython namedtuple instances carry the NamedTuple payload
        // kind (methods.rs subscript, builtin_len <values>, tuple-eq, repr).
        // alloc_instance makes UserInstance — construct directly with the
        // NamedTuple kind (kind is not assignable through the Arc'd PyObject).
        let obj = {
            let o = ap_obj::PyObject::new(ap_obj::ObjKind::NamedTuple, t.name.clone());
            *(o.type_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(Arc::downgrade(t));
            Value::Obj(o)
        };
        if let Value::Obj(io) = &obj {
            let kwmap: Vec<(String, Value)> = kwargs.to_vec();
            // gh #569 instantiation faces (oracle wording + CPython binding
            // ORDER): positional overflow FIRST, then the KW walk (unknown
            // keyword / multiple-values in kwarg order — an unknown kw beats
            // a missing field), then the missing-args report. With-defaults
            // classes use the takes-from-M-to-N form.
            if args.len() > fields.len() {
                if defaults.is_empty() {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "{}.__new__() takes {} positional arguments but {} were given",
                            t.name,
                            fields.len() + 1,
                            args.len() + 1
                        ),
                    ));
                }
                return Err(raise(
                    "TypeError",
                    format!(
                        "{}.__new__() takes from {} to {} positional arguments but {} were given",
                        t.name,
                        fields.len() - defaults.len() + 1,
                        fields.len() + 1,
                        args.len() + 1
                    ),
                ));
            }
            let mut values: Vec<Option<Value>> = vec![None; fields.len()];
            for (i, v) in args.iter().enumerate().take(fields.len()) {
                values[i] = Some(v.clone());
            }
            for (k, v) in &kwmap {
                match fields.iter().position(|f| f == k) {
                    Some(i) => {
                        if values[i].is_some() {
                            return Err(raise(
                                "TypeError",
                                format!(
                                    "{}.__new__() got multiple values for argument '{}'",
                                    t.name, k
                                ),
                            ));
                        }
                        values[i] = Some(v.clone());
                    }
                    None => {
                        return Err(raise(
                            "TypeError",
                            format!(
                                "{}.__new__() got an unexpected keyword argument '{}'",
                                t.name, k
                            ),
                        ));
                    }
                }
            }
            let mut missing: Vec<&String> = Vec::new();
            for (i, f) in fields.iter().enumerate() {
                if values[i].is_none() {
                    match default_of(i) {
                        Some(d) => values[i] = Some(d),
                        None => missing.push(f),
                    }
                }
            }
            if !missing.is_empty() {
                return Err(raise(
                    "TypeError",
                    match missing.len() {
                        1 => format!(
                            "{}.__new__() missing 1 required positional argument: '{}'",
                            t.name, missing[0]
                        ),
                        2 => format!(
                            "{}.__new__() missing 2 required positional arguments: '{}' and '{}'",
                            t.name, missing[0], missing[1]
                        ),
                        _ => {
                            let (last, head) = missing.split_last().unwrap();
                            format!(
                                "{}.__new__() missing {} required positional arguments: {} and '{}'",
                                t.name,
                                missing.len(),
                                head.iter().map(|m| format!("'{m}'")).collect::<Vec<_>>().join(", "),
                                last
                            )
                        }
                    },
                ));
            }
            let values: Vec<Value> = values
                .into_iter()
                .map(|v| v.unwrap_or(Value::None))
                .collect();
            for (v, f) in values.iter().zip(fields.iter()) {
                let _ = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new(f.clone())), v.clone());
            }
            // s014: CPython namedtuples are tuples — methods.rs subscript,
            // len(), iter() and tuple-eq all read the parked <values> list.
            // Without it n[0]/len(n)/n == (1, 2) failed while n.a/n.b worked.
            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                Value::Str(PyString::new("<values>")),
                crate::builtins_modules::list(values),
            );
        }
        return Ok(obj);
    }

    // T2 (pytest capture EncodedFile(io.TextIOWrapper)): a class deriving
    // from a native stream type constructs via the native base ctor
    // (CPython TextIOWrapper(buffer, ...)) — marker or MRO base-name check
    // (the base's generic __init__/__new__ markers make the user-override
    // detection unreliable here).
    let stream_base: Option<String> = t
        .dict
        .get(&Value::Str(PyString::new("__ap_stream_base__")))
        .and_then(|v| match v {
            Value::Str(s) => Some(s.as_str().to_string()),
            _ => None,
        })
        .or_else(|| {
            t.mro.lock().unwrap().iter().find_map(|m| {
                m.dict
                    .get(&Value::Str(PyString::new("__ap_stream_base__")))
                    .and_then(|v| match v {
                        Value::Str(s) => Some(s.as_str().to_string()),
                        _ => None,
                    })
                    .or_else(|| {
                        if matches!(
                            m.name.as_str(),
                            "TextIOWrapper"
                                | "BytesIO"
                                | "StringIO"
                                | "BufferedReader"
                                | "BufferedWriter"
                                | "FileIO"
                        ) {
                            Some(m.name.clone())
                        } else {
                            None
                        }
                    })
            })
        });

    let new_lookup = t
        .lookup_with_owner("__new__")
        .filter(|(v, _)| !matches!(v, Value::None));
    // W113 (scrapy SelectorList(list, object_ref)): CPython's type_call
    // uses tp_new from the MRO — list's allocator sits BEFORE a plain
    // user __new__ inherited from a lower base (object_ref.__new__), and
    // object_ref.__new__ is never called. When a container base precedes
    // the found __new__ owner, treat __new__ as absent so the builtin-
    // base fast path below builds the backing list/tuple from the ctor
    // args (payload was previously dropped -> SelectorList([...]) len 0).
    let new_lookup = match new_lookup {
        Some((nv, owner)) => {
            let shadowed = matches!(&nv, Value::Obj(fo)
                if fo.kind == ap_obj::ObjKind::Function)
                && {
                    let mro = t.mro.lock().unwrap();
                    let owner_idx = mro.iter().position(|m| std::sync::Arc::ptr_eq(m, &owner));
                    let cont_idx = mro
                        .iter()
                        .position(|m| m.name == "list" || m.name == "tuple");
                    matches!(owner_idx.zip(cont_idx), Some((oi, ci)) if ci < oi)
                };
            if shadowed {
                None
            } else {
                Some((nv, owner))
            }
        }
        None => None,
    };
    let init_lookup = t
        .lookup_with_owner("__init__")
        .filter(|(v, _)| !matches!(v, Value::None))
        // gh #537: the synthesized bytearray base seeds the virtual INIT
        // marker (the super().__init__(v) store face) — that is NOT a user
        // override; treat it as absent so the no-override fast path (which
        // parks the ctor payload at __new__ time) still engages.
        .filter(|(v, _)| !matches!(v, Value::Obj(vo) if vo.kind == ap_obj::ObjKind::BuiltinFn && vo.name == "__object_virtual___init____"));
    let init_f = init_lookup.as_ref().map(|(v, _)| v.clone());
    // T2: a python __init__ on a native-stream subclass (CaptureIO
    // (io.TextIOWrapper)) supplies the buffer via super().__init__(buf)
    // AFTER allocation — do NOT run the native ctor with the outer
    // (possibly empty) args first.
    if let Some(sb) = stream_base.as_ref().filter(|_| init_f.is_none()).cloned() {
        let native = builtins::interned_type(interp, &sb);
        let r = call_value(interp, &module_frame(interp), &native, args, kwargs)?;
        // gh #673: the native stream ctor mints a bare stream Opaque whose
        // class payload is the BASE (type(E(BufferedReader)) answered the
        // base face, CPython answers the subclass). Re-tag the result with
        // the SUBCLASS class_ref when the MRO proves derivation.
        if let Value::Obj(oo) = &r {
            if let Some(Value::Obj(cv)) = interp
                .type_objects
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&t.name)
                .cloned()
            {
                *(oo.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                let _ = cv;
            }
        }
        return Ok(r);
    }
    let new_f = new_lookup.as_ref().map(|(v, _)| v.clone());
    // CPython 3.14 observed (e013): when BOTH __new__ and __init__ are
    // inherited from the same ancestor, the ancestor's __new__ is NOT
    // invoked for the subclass (recorded expected bytes govern).

    // Exception classes: BaseException.__init__ stores args; instances
    // carry the class payload back-ref so except-as / isinstance see the
    // real class (e001/e007).
    if t.flags.is_exception && init_f.as_ref().is_none_or(|f| !is_user_function(f)) {
        // gh #41: CPython's OSError.__new__ applies the errno->subclass
        // dispatch table (exceptions.c get_oserror) at CONSTRUCTION: any
        // direct OSError(errno, ...) call with a mapped errno returns the
        // SUBCLASS instance (FileNotFoundError etc.), not OSError. Mirror
        // the io_flow table in builtins_modules.rs exactly (same darwin
        // errno numbers; ground-truthed vs CPython 3.14.7 OSError(N)).
        if t.name == "OSError" {
            if let Some(eno) = args
                .first()
                .and_then(|v| v.as_int())
                .and_then(|n| n.to_i64())
            {
                // gh #41: ONE shared darwin errno table (see
                // exc_hier::os_error_subclass_for_errno), used here and by
                // io_flow / call_type_ctor so the three sites can never
                // drift (`""` == plain OSError, no mapping).
                let mapped = crate::exc_hier::os_error_subclass_for_errno(eno).unwrap_or("");
                if !mapped.is_empty() {
                    // Recurse into instantiate with the subclass payload so
                    // the instance carries the subclass class_ref (type(e)
                    // and isinstance see FileNotFoundError).
                    let table = interp.exc_classes.lock().unwrap_or_else(|p| p.into_inner());
                    if let Some(sub_v) = table.get(mapped).cloned() {
                        drop(table);
                        if let Some(sub_t) = type_of(interp, &sub_v) {
                            // gh #508: recursion re-enters with the FULL args
                            // (incl. the path) so the mapped subclass gets
                            // the same trim + filename face as the direct arm.
                            return instantiate(interp, &sub_v, &sub_t, args, kwargs);
                        }
                    }
                }
            }
        }
        let obj = alloc_instance(t);
        {
            let Value::Obj(io) = &obj else { unreachable!() };
            // gh #508: CPython's OSError.__new__ strips filename/filename2
            // from .args once consumed — OSError(2, 'msg', '/p') shows
            // args=(2, 'msg') with .filename='/p'. Trim for the whole OSError
            // family (direct ctor + the errno-mapped recursion, whose re-entry
            // lands here with a subclass name and the FULL arg vector).
            let os_family_face = {
                let mut cur = Some(t.clone());
                let mut hops = 0;
                let mut hit = false;
                while let Some(tt) = cur {
                    if tt.name == "OSError" {
                        hit = true;
                        break;
                    }
                    hops += 1;
                    if hops > 12 {
                        break;
                    }
                    cur = tt.bases.first().cloned();
                }
                hit
            };
            let argv = if os_family_face && args.len() >= 3 {
                Value::Tuple(Gc::new(Tuple(args[..2].to_vec())))
            } else {
                Value::Tuple(Gc::new(Tuple(args.to_vec())))
            };
            let _ = io
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new("args")), argv);
            // gh #458: NameError/UnboundLocalError accept the structured
            // `name=` keyword (CPython NameError(name='x') getset). Park it
            // as an instance attr so the read faces (instance_attr here,
            // attr_get's Exception arm in interp.rs) answer e.name; CPython
            // does NOT fold it into args (NameError('m', name='n').args ==
            // ('m',) — oracle-pinned).
            if crate::classes::exc_mro_has_nameerror(t) {
                if let Some((_, nv)) = kwargs.iter().find(|(k, _)| k == "name") {
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("name")), nv.clone());
                }
            }
            // gh #469(b): AttributeError('m', name='n'[, obj=o]) — CPython
            // 3.14 stores the structured name/obj getsets WITHOUT folding
            // them into args (oracle: args stays ('m',)). Park under the
            // materializer keys so both read faces answer them.
            if crate::classes::exc_mro_has_attributeerror(t) {
                if let Some((_, nv)) = kwargs.iter().find(|(k, _)| k == "name") {
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("__ap_attr_name")), nv.clone());
                }
                if let Some((_, ov)) = kwargs.iter().find(|(k, _)| k == "obj") {
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("__ap_attr_obj")), ov.clone());
                }
            }
            // gh #508: materialize the filename face from the consumed slots
            // BEFORE they are trimmed out of args (CPython: .filename=//
            // .filename2 read back exactly what __new__ consumed).
            if os_family_face && args.len() >= 3 {
                let mut a = io.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = a.set(
                    Value::Str(PyString::new("filename")),
                    args.get(2).cloned().unwrap_or(Value::None),
                );
                let _ = a.set(
                    Value::Str(PyString::new("filename2")),
                    args.get(3).cloned().unwrap_or(Value::None),
                );
            }
            *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
            // CPython: BaseExceptionGroup(...) with all-Exception excs
            // derives to ExceptionGroup (e008).
            if t.name == "BaseExceptionGroup" {
                let all_exc = args.get(1).is_some_and(|ex| match ex {
                    Value::List(l) => l.items().iter().all(|e| {
                        class_of_value_here(e)
                            .is_some_and(|c| c.is_subclass(&exception_payload(interp, "Exception")))
                    }),
                    _ => false,
                });
                if all_exc {
                    let eg = interp
                        .exc_classes
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get("ExceptionGroup")
                        .cloned();
                    if let Some(eg) = eg {
                        if let Some(egt) = type_of(interp, &eg) {
                            return instantiate(interp, &eg, &egt, args, kwargs);
                        }
                    }
                }
            }
            // ExceptionGroup surface: .message/.exceptions (e008).
            if t.name == "ExceptionGroup" || t.name == "BaseExceptionGroup" {
                if let Some(m) = args.first() {
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("message")), m.clone());
                }
                if let Some(ex) = args.get(1) {
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("exceptions")), ex.clone());
                }
            }
        }
        return Ok(obj);
    }

    // S-03-07 fast path: object.__new__ + not-overridden __init__ with
    // args -> "C() takes no arguments".
    // 04.01 (placed BEFORE the fast path): ModuleType-derived classes
    // (types.ModuleType = type(sys)) take (name, doc=None) — six.py's
    // Module_six_moves_urllib(types.ModuleType) is constructed at module
    // scope. CPython's ModuleType.__new__ consumes the name; mirror that:
    // allocate the instance, set __name__/__doc__.
    // 02.08-c fix: `type(sys)("name")` DIRECTLY (types.ModuleType("x")) —
    // the interned module-type payload. Same allocation as the subclass path.
    let is_module_type =
        t.name == "module" || t.mro.lock().unwrap().iter().any(|b| b.name == "module");
    // t5-addloop: a FOREIGN-TYPE class token (the to_value foreign arm's
    // UserClass mint — numpy's np.int64 descr singletons et al) called with
    // args. CPython constructs the scalar through the descr's metaclass
    // tp_new; the pattern-side face stores the arg as the instance's
    // __value__ (the same backing the GenericAlloc ce-instance arm parks)
    // so the import chain's scalar constructions don't error out.
    let is_foreign_class_token = new_f.is_none()
        && init_f.is_none()
        && !args.is_empty()
        && matches!(cls, Value::Obj(vo) if ap_ce::state::is_foreign_type_class_value(vo));
    if is_foreign_class_token {
        // gh #600 R106 — THE SCALAR-CTOR VALUE FACE (the :822 right
        // operand). CPython's scalar-type call (`float32(2.0)` in
        // _sanity_check) answers a numpy SCALAR whose numeric ops work;
        // our Value model has no numpy-scalar kind, and the generic face
        // below answers a UserInstance whose '-' display names 'object'.
        // Mirror the C-side token face (ce_bridge scalar_type_ctor_value's
        // "the scalar-construction arm answers the raw value"): when the
        // token is a REGISTERED scalar family and the call carries exactly
        // one numeric arg, answer that arg's numeric Value (Bool->Int, the
        // same identity-economy the C bridge token face uses). Gated
        // APX_CE_R106_SCALARRESULT (the same A/B arm as the crossing).
        if ap_ce::chain_gates::r124_gate_on("APX_CE_R106_SCALARRESULT")
            && args.len() == 1
            && matches!(cls, Value::Obj(vo) if {
                let n = vo.name.as_str();
                crate::classes::scalar_family_spelling(&format!("numpy.{n}"))
                    && ap_ce::state::is_scalar_family_token(n)
            })
        {
            let numeric = match args.first() {
                Some(v @ (Value::Int(_) | Value::Float(_))) => Some(v.clone()),
                Some(Value::Bool(b)) => Some(Value::Int(ap_obj::int::Int::from_i64(if *b {
                    1
                } else {
                    0
                }))),
                _ => None,
            };
            if let Some(v) = numeric {
                if std::env::var_os("APX_CE_R106_TRACE").is_some() {
                    let nm = match cls {
                        Value::Obj(vo) => vo.name.clone(),
                        _ => String::new(),
                    };
                    eprintln!("[r106] SCALAR-CTOR name={nm} -> numeric value");
                }
                return Ok(v);
            }
        }
        let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
        *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
            Some(std::sync::Arc::downgrade(t));
        *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
        if let Some(first) = args.first() {
            let _ = io
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new("__value__")), first.clone());
        }
        // t5-scalar R43 — THE DTYPE() CTOR FACE (this arm): the
        // `dtype(<scalar class>)` call lands HERE (the class VALUE is a
        // foreign-type token — "numpy.dtype" is exactly that). Park the
        // scalar's singleton descr block so the interp attr face answers
        // kind/itemsize/type/isnative from the real C descr (numpy's
        // _type_aliases/_scalar_type_key getset reads at import).
        if t.name == "numpy.dtype" {
            if let Some(arg0) = args.first() {
                // The scalar-class token -> its DTypeMeta BLOCK (the
                // to_value foreign-classify face cached the token under
                // block_class_values keyed by block address; the Arc-
                // identity reverse bridge finds the block for THIS value)
                // -> the singleton descr (+0x3A8, probed tail).
                let mut singleton: usize = 0;
                if let Value::Obj(o) = arg0 {
                    if let Some(b) = ap_ce::state::heaptype_block_for_class_value(o) {
                        // SAFETY: registry block is numpy-mapped; +0x3A8 is
                        // the probed PyArray_DTypeMeta singleton tail.
                        let s = unsafe {
                            std::ptr::read_unaligned((b as usize + 0x3A8) as *const usize)
                        };
                        // Plausibility gate: 8-aligned mapped pointer only
                        // (a mis-hit singleton hands the attr face garbage
                        // to walk — the signal-exit hazard).
                        if s > 0x1000 && s & 0x7 == 0 && s < 0x1000000000000 {
                            singleton = s;
                        }
                    }
                }
                if singleton == 0 {
                    // Name-spelling fallback (str args / unmatched tokens):
                    // try the registry's spellings — the raw name, the
                    // CamelCase-with-DType class spellings (int8 ->
                    // Int8DType; longdouble -> LongDoubleDType), under both
                    // the numpy.dtypes. and bare numpy. prefixes.
                    let arg_name = match arg0 {
                        Value::Obj(o) => o.name.clone(),
                        Value::Str(s2) => s2.as_str().to_string(),
                        _ => String::new(),
                    };
                    let mut camel = String::new();
                    let mut chars = arg_name.rsplit('.').next().unwrap_or("").chars();
                    if let Some(f) = chars.next() {
                        camel.push(f.to_ascii_uppercase());
                        camel.push_str(chars.as_str());
                        // numpy's own convention: longdouble -> LongDouble,
                        // clongdouble -> CLongDouble (the interior cap).
                        for (lo, hi) in
                            [("longdouble", "LongDouble"), ("clongdouble", "CLongDouble")]
                        {
                            if camel.eq_ignore_ascii_case(lo.replace("long", "").as_str()) {
                                // handled by the generic push below
                            }
                        }
                        if let Some(pos) = camel.rfind("double") {
                            if camel[..pos].ends_with("long") && !camel[..pos].ends_with("Long") {
                                camel = format!("{}Long{}", &camel[..pos - 4], &camel[pos..]);
                            }
                        }
                    }
                    for candidate in [
                        arg_name.clone(),
                        format!("numpy.dtypes.{}DType", camel),
                        format!("numpy.{}DType", camel),
                        format!("numpy.{}", camel),
                        format!("numpy.dtypes.{}DType", arg_name),
                        format!("numpy.{}DType", arg_name),
                    ] {
                        if let Some(meta) = ap_ce::state::dtypemeta_class_block(&candidate) {
                            // SAFETY: registry block is numpy-mapped; +0x3A8
                            // is the probed singleton tail.
                            let s =
                                unsafe { std::ptr::read_unaligned((meta + 0x3A8) as *const usize) };
                            if s > 0x1000 && s & 0x7 == 0 && s < 0x1000000000000 {
                                singleton = s;
                                break;
                            }
                        }
                    }
                    // Case-insensitive last-segment sweep (the registry keys
                    // carry the wrap's own spelling — "numpy.LongdoubleDType"
                    // for our cc-first-up mints; numpy's own LongDoubleDType —
                    // either answers the same scalar family).
                    if singleton == 0 && !arg_name.is_empty() {
                        let last = arg_name.rsplit('.').next().unwrap_or(&arg_name);
                        // t5-scalar R44: the DETERMINISTIC VALIDATED sweep
                        // (sorted keys + fault-free ob_type->tp_name probe
                        // per candidate) replaces the nondeterministic
                        // HashMap walk — complex64 was parking on a wrap
                        // block whose +0x3A8 tail is not the wired descr.
                        // Fallback: the descr-instance cluster face (the
                        // real Complex64 class never crossed to_value; its
                        // exec-band descr singleton did).
                        if let Some(s) = ap_ce::state::validated_singleton_for_spelling(last)
                            .or_else(|| ap_ce::state::validated_singleton_from_descr_cluster(last))
                        {
                            singleton = s;
                        }
                    }
                }
                if std::env::var_os("APX_CE_R43_TRACE").is_some() {
                    let dbg_name = match arg0 {
                        Value::Obj(o) => format!("Obj({})", o.name),
                        Value::Str(s2) => format!("Str({})", s2.as_str()),
                        other => format!("{:?}", other.type_name()),
                    };
                    eprintln!("[r43] dtype-ctor arm: singleton={singleton:#x} arg={dbg_name}");
                }
                if singleton > 0x1000 && ap_ce::state::descr_singleton_plausible(singleton) {
                    let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        Value::Str(PyString::new("__ap_descr_block__")),
                        Value::Int(ap_obj::Int::from_i64(singleton as i64)),
                    );
                }
            }
        }
        return Ok(Value::Obj(io));
    }
    if is_module_type && new_f.is_none() && init_f.is_none() {
        // Allocate a REAL module object (six.moves must pass ObjKind::Module
        // checks in the importer's submodule adoption + attr protocol);
        // __name__/__doc__ go into the module NAMESPACE (module attr reads
        // resolve through module_ns, not attrs).
        let io = ap_obj::PyObject::new(
            ap_obj::ObjKind::Module,
            match args.first() {
                Some(Value::Str(name)) => name.as_str().to_string(),
                _ => "module".to_string(),
            },
        );
        let ns = ap_obj::dict::PyDict::new();
        if let Some(Value::Str(name)) = args.first() {
            let _ = ns.set(
                Value::Str(PyString::new("__name__")),
                Value::Str(name.clone()),
            );
        }
        if let Some(doc) = args.get(1) {
            let _ = ns.set(Value::Str(PyString::new("__doc__")), doc.clone());
        }
        *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
            Some(std::sync::Arc::downgrade(t));
        *io.module_ns.lock().unwrap_or_else(|p| p.into_inner()) = Some(ns);
        return Ok(Value::Obj(io));
    }
    // gh #344: ctypes simple-CData subclasses (c_int/c_double/... from the
    // vendored ctypes.py class bodies) construct through the native cdata
    // face: the instance is an Opaque over the CVal registry with the
    // SUBCLASS's name as the type (CPython: type(c_int(5)) is c_int, and
    // its repr <c_int(5)> uses the subclass name). Detection: the MRO
    // carries _SimpleCData (the _ctypes base).
    let is_cdata_sub = t
        .mro
        .lock()
        .unwrap()
        .iter()
        .any(|m| m.name == "_SimpleCData" || m.name == "_ctypes._SimpleCData");
    if is_cdata_sub {
        let tname = t.name.clone();
        let init_v = args.first();
        return crate::ctypes_mod::make_cdata(&tname, init_v);
    }
    // gh #344: CFuncPtr subclasses (CFUNCTYPE(restype, *argtypes) prototypes,
    // CDLL._FuncPtr). Construction with (function-address,) or (name, dll)
    // parks the callable on an Opaque; CALLING the instance routes through
    // the _FuncPtr call arm. No-arg prototype instantiation is inert.
    let is_funcptr_sub = t
        .mro
        .lock()
        .unwrap()
        .iter()
        .any(|m| m.name == "CFuncPtr" || m.name == "_ctypes.CFuncPtr" || m.name == "_CFuncPtr");
    if is_funcptr_sub {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "ctypes._FuncPtr");
        if let Some(v) = args.first() {
            // The vendored CDLL.__getitem__ constructs _FuncPtr((name, dll)).
            // Resolve the symbol NOW (dlsym) so the instance carries the
            // live <addr> + <sym> the call-through face reads; the dll
            // handle rides args[1].
            if let Value::Tuple(t) = v {
                let sym_name = match t.0.first() {
                    Some(Value::Str(st)) => Some(st.as_str().to_string()),
                    _ => None,
                };
                let handle = match t.0.get(1) {
                    Some(Value::Obj(dll)) => dll
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("_handle")))
                        .and_then(|hv| match hv {
                            Value::Int(n) => n.to_i64().map(|x| x as u64),
                            _ => None,
                        }),
                    _ => None,
                };
                if let (Some(sym), Some(hkey)) = (sym_name, handle) {
                    match crate::ctypes_mod::dlsym_pub(hkey, &sym) {
                        Ok(addr) => {
                            let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                            let _ = a.set(
                                Value::Str(PyString::new("<sym>")),
                                Value::Str(PyString::new(sym)),
                            );
                            let _ = a.set(
                                Value::Str(PyString::new("<addr>")),
                                Value::Int(ap_obj::Int::from_i64(addr)),
                            );
                        }
                        Err(msg) => {
                            // CPython's _FuncPtr((name, dll)) ctor raises
                            // AttributeError with the dlsym text — the
                            // CDLL.__getattr__ contract the t5_ctypes
                            // differential pins (A2).
                            let _ = o;
                            return Err(raise("AttributeError", msg));
                        }
                    }
                }
            } else {
                let _ = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new("<proto_addr>")), v.clone());
            }
        }
        // Inherit the class-level _argtypes_/_restype_ (CFUNCTYPE sets them).
        for an in ["_argtypes_", "_restype_"] {
            if let Some(cv) = t.dict.get(&Value::Str(PyString::new(an))) {
                let _ = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new(an)), cv.clone());
            }
        }
        return Ok(Value::Obj(o));
    }
    // T1-d (attr/_make.py _make_attr_tuple_class + twisted
    // _DeprecatedProperty): tuple/list/set/str/dict/property subclasses
    // with NO user __new__/__init__ construct their backing builtin from
    // the args instead of erroring "takes no arguments".
    if new_f.is_none()
        && init_f.is_none()
        && (!args.is_empty()
            || !kwargs.is_empty()
            // gh #249: B() with NO args still builds the empty bytes
            // payload (CPython: bytes() == b'').
            // gh #537: same zero-arg ctor face for the whole bytes-family
            // stratum — S() == '' (str payload), BA() == bytearray(b''),
            // I() == 0 (int payload) — CPython's tp_new zero-arg defaults.
            || (args.is_empty()
                && kwargs.is_empty()
                && t.mro.lock().unwrap().iter().any(|m| {
                    matches!(
                        m.name.as_str(),
                        "bytes" | "bytearray" | "str" | "int" | "float"
                    )
                })))
    {
        let builtin: Option<String> = t
            .dict
            .get(&Value::Str(PyString::new("__ap_builtin_base__")))
            .and_then(|v| match v {
                Value::Str(s) => Some(s.as_str().to_string()),
                _ => None,
            })
            // W111: enum member classes build via a SYNTHESIZED int/str base
            // (a USER class named "int" without the dict marker). The mro
            // names the builtin chain — detect it here so the member
            // construction builds from the value arg instead of raising
            // "takes no arguments" (http.client.responses .phrase chain).
            .or_else(|| {
                const BUILTIN_NAMES: &[&str] = &[
                    "tuple",
                    "list",
                    "dict",
                    "set",
                    "str",
                    "int",
                    "float",
                    "bytes",
                    "bytearray",
                    "frozenset",
                ];
                t.mro.lock().unwrap().iter().find_map(|m| {
                    if BUILTIN_NAMES.contains(&m.name.as_str()) {
                        Some(m.name.clone())
                    } else {
                        None
                    }
                })
            });
        if let Some(builtin) = builtin {
            // T1-d (namedtuple SplitResult(5 args)): ALL-positional args
            // become the tuple payload fields.
            // W110 (T2): enum-style ctor calls int(cls, value) — CPython's
            // int.__new__(cls, value) ignores the cls arg. Drop a leading
            // class-valued arg so int(IE, 1) builds from 1.
            let args_eff: Vec<Value> = match args {
                [a, rest @ ..]
                    if rest.len() == 1
                        && matches!(a, Value::Obj(ao) if ao.kind == ap_obj::ObjKind::UserClass || ao.kind == ap_obj::ObjKind::Type) =>
                {
                    rest.to_vec()
                }
                other => other.to_vec(),
            };
            // F-STRUCT-1 chain (gate-1a): kwargs-only ctor calls (or any
            // arg shape) fall back to the BASE builtin call itself —
            // CPython dict(**kw) / dict(mapping, **kw) semantics. The
            // old [one]/[a,b,c,d,e] payload shapes left D(kwargs) with
            // payload None -> TypeError "takes no arguments".
            let payload = match args_eff.as_slice() {
                // gh #249: bytes() with NO args is the empty buffer
                // (CPython: B() == b'').
                // gh #537: the zero-arg defaults for the rest of the family
                // (S() == '', BA() == bytearray(b''), I() == 0, F() == 0.0).
                [] if builtin == "bytes" && kwargs.is_empty() => {
                    Some(Value::Bytes(Gc::new(Vec::new())))
                }
                // gh #537: BA() with NO args still builds the empty buffer
                // as a REAL instance of BA (the base-Opaque fallthrough
                // would return a plain bytearray, losing type(BA()) == BA).
                [] if builtin == "bytearray" && kwargs.is_empty() => {
                    Some(Value::Bytes(Gc::new(Vec::new())))
                }
                [] if builtin == "str" && kwargs.is_empty() => Some(Value::Str(PyString::new(""))),
                [] if builtin == "int" && kwargs.is_empty() => {
                    Some(Value::Int(ap_obj::Int::from_i64(0)))
                }
                [] if builtin == "float" && kwargs.is_empty() => Some(Value::Float(0.0)),
                [one] => Some(one.clone()),
                [a, b, c, d, e] if !kwargs.iter().any(|_| true) => {
                    Some(Value::Tuple(Gc::new(Tuple(vec![
                        a.clone(),
                        b.clone(),
                        c.clone(),
                        d.clone(),
                        e.clone(),
                    ]))))
                }
                [] if !kwargs.is_empty() && builtin == "dict" => Some(Value::Dict(PyDict::new())),
                _ => None,
            };
            if let Some(p) = payload {
                let built = match builtin.as_str() {
                    // gh #222: tuple subclass ctor from ANY single iterable
                    // (EntryPoints(tuple-genexpr) in importlib.metadata) —
                    // route through builtin_tuple (drains generators/other
                    // iterables like CPython tuple(x)).
                    "tuple" => crate::builtins::call_builtin(
                        interp,
                        "tuple",
                        std::slice::from_ref(&p),
                        &[],
                    )
                    .ok()
                    .or_else(|| match &p {
                        Value::Tuple(tup) => Some(Value::Tuple(tup.clone())),
                        Value::List(l) => Some(Value::Tuple(Gc::new(Tuple(l.items().to_vec())))),
                        _ => None,
                    }),
                    "list" => crate::builtins::builtin_list(std::slice::from_ref(&p)).ok(),
                    "set" => {
                        crate::builtins::call_builtin(interp, "set", std::slice::from_ref(&p), &[])
                            .ok()
                    }
                    // T2 (pygments `class include(str)` + enum `_inherit`):
                    // str subclasses construct from the single arg like
                    // CPython str(obj).
                    "str" => {
                        crate::builtins::call_builtin(interp, "str", std::slice::from_ref(&p), &[])
                            .ok()
                    }
                    // dict subclass: dict(mapping-or-iterable, **kw).
                    // F-STRUCT-1 gate-1 fix: the kwargs must ride the
                    // builtin call too (CPython dict(**kw) merges into the
                    // payload; `class TD(TypedDict)` + ConfigDict(**kw)
                    // construct with kwargs-only). The old call dropped
                    // kwargs -> payload None for kwargs-only ctor calls ->
                    // TypeError "takes no arguments".
                    "dict" => crate::builtins::call_builtin(interp, "dict", &args_eff, kwargs).ok(),
                    // W110 (T2): int subclasses (enum members) construct
                    // from the value arg like CPython int(x).
                    "int" => {
                        crate::builtins::call_builtin(interp, "int", std::slice::from_ref(&p), &[])
                            .ok()
                    }
                    // gh #249: bytes subclasses construct like CPython
                    // bytes(...) — B() empty, B(3) zero-fill, B([104,105])
                    // ints, B('abc') TypeError, B(-1) ValueError. The error
                    // cases must PROPAGATE (the .ok() swallow would leave
                    // them silently succeeding with no payload).
                    "bytes" => Some(crate::builtins::call_builtin(
                        interp,
                        "bytes",
                        std::slice::from_ref(&p),
                        &[],
                    )?),
                    // gh #537: bytearray subclasses construct like CPython
                    // bytearray(...) — BA() empty, BA(3) zero-fill,
                    // BA([1,2]) ints, BA('abc', 'utf-8') decode, BA(None)
                    // TypeError. The base ctor's error cases PROPAGATE (the
                    // wording is the BASE ctor's — CPython names the
                    // builtins type in subclass ctor errors too), and the
                    // built value parks as the bytes-model payload below.
                    "bytearray" => Some(crate::builtins::call_builtin(
                        interp,
                        "bytearray",
                        std::slice::from_ref(&p),
                        &[],
                    )?),
                    // property(fget): the fget rides the descriptor.
                    "property" => {
                        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Descriptor, "property");
                        *o.descr_kind.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some("property".to_string());
                        *o.self_value.lock().unwrap_or_else(|p| p.into_inner()) = Some(p.clone());
                        Some(Value::Obj(o))
                    }
                    // gh #537: float subclasses construct from the value arg
                    // like CPython float(x) (F(2.5) == 2.5, F() == 0.0).
                    "float" => crate::builtins::call_builtin(
                        interp,
                        "float",
                        std::slice::from_ref(&p),
                        &[],
                    )
                    .ok(),
                    _ => None,
                };
                if let Some(v) = built {
                    let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
                    *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
                        Some(std::sync::Arc::downgrade(t));
                    *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
                    // T2 (pygments _TokenType): keep a TUPLE-typed backing so
                    // the derived-instance protocol (len/slice/contains/+)
                    // can see the ctor contents; the payload below answers
                    // subscript/iter for the attr-style consumers.
                    if matches!(builtin.as_str(), "tuple" | "list" | "str") {
                        if let Some(items) = match &v {
                            Value::Tuple(tup) => Some(tup.0.clone()),
                            Value::List(l) => Some(l.items().to_vec()),
                            Value::Str(sv) => {
                                // str subclasses park the string under
                                // __ap_str__ so eq/repr/concat normalize.
                                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                    Value::Str(PyString::new("__ap_str__")),
                                    Value::Str(sv.clone()),
                                );
                                None
                            }
                            _ => None,
                        } {
                            let backing = if builtin == "tuple" {
                                Value::Tuple(Gc::new(Tuple(items)))
                            } else {
                                Value::List(ap_obj::value::PyList::from_vec(items))
                            };
                            let key = if builtin == "tuple" {
                                "__ap_tuple__"
                            } else {
                                "__ap_list__"
                            };
                            let _ = io
                                .attrs
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .set(Value::Str(PyString::new(key)), backing);
                        }
                    }
                    // Wave-72: dict-derived instances carry their backing
                    // under __ap_dict__ so dict_backing()/pydict arms
                    // (pop/get/items) resolve (logging ConvertingDict).
                    if builtin == "dict" {
                        let _ = io
                            .attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .set(Value::Str(PyString::new("__ap_dict__")), v.clone());
                    }
                    // gh #617 sibling sweep: set/frozenset-derived instances
                    // park their backing under __ap_set__ so the len/contains/
                    // iter/repr faces resolve (CPython: the subclass instance
                    // IS a set; the old shape parked NOTHING and `len(S([1,2]))`
                    // died "object of type 'S' has no len()").
                    if matches!(builtin.as_str(), "set" | "frozenset") {
                        let _ = io
                            .attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .set(Value::Str(PyString::new("__ap_set__")), v.clone());
                    }
                    // W111: int-derived instances park the numeric payload
                    // under __ap_int__ — hash(member) == hash(value)
                    // (IntEnum members key dicts by numeric value).
                    if builtin == "int" {
                        let _ = io
                            .attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .set(Value::Str(PyString::new("__ap_int__")), v.clone());
                    }
                    // gh #249: bytes-derived instances park the buffer under
                    // __ap_bytes__ — isinstance(x, bytes) True, repr/eq/str
                    // render the bytes payload (b'ab'), hash == bytes hash.
                    if builtin == "bytes" {
                        let _ = io
                            .attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .set(Value::Str(PyString::new("__ap_bytes__")), v.clone());
                    }
                    // gh #537: bytearray-derived instances park the buffer
                    // under __ap_bytes__ as the RAW bytes (the bytes-model
                    // payload the len/eq/iter/repr faces read — CPython: the
                    // instance IS a bytearray, whose buffer view is plain
                    // bytes). The class face rides __ap_class_name__ so the
                    // repr spells bytearray(b'..') (the __ap_bytes__ repr arm
                    // alone would render the bare b'..' bytes spelling).
                    if builtin == "bytearray" {
                        let data: Option<Value> = match &v {
                            Value::Obj(bo)
                                if bo.kind == ap_obj::ObjKind::Opaque && bo.name == "bytearray" =>
                            {
                                bo.attrs
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .get(&Value::Str(PyString::new("<data>")))
                                    .map(|d| d.clone())
                            }
                            _ => None,
                        };
                        if let Some(Value::Bytes(d)) = data {
                            let mut repr = t.name.clone();
                            repr.push('(');
                            repr.push_str(&ap_obj::str_repr::bytes_repr(&d));
                            repr.push(')');
                            {
                                let mut rt = io.repr_text.lock().unwrap_or_else(|p| p.into_inner());
                                if rt.is_none() {
                                    *rt = Some(repr);
                                }
                            }
                            let _ = io
                                .attrs
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .set(Value::Str(PyString::new("__ap_bytes__")), Value::Bytes(d));
                        }
                    }
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("__ap_tuple_payload__")), v);
                    return Ok(Value::Obj(io));
                }
            }
            // gh #537: multi-arg shapes (BA('abc', 'utf-8'), I('ff', 16),
            // S(b'ab', 'utf-8')) don't fit the single-payload molds above —
            // fall through to the BASE builtin ctor with the FULL args and
            // kwargs so the accepted-arity behavior is oracle-exact. The
            // ctor's own errors PROPAGATE with the base's wording (CPython
            // names the builtins type in subclass ctor errors: BA(5, 6) ->
            // "bytearray() argument 'encoding' must be str, not int").
            if matches!(
                builtin.as_str(),
                "bytes" | "bytearray" | "int" | "str" | "float"
            ) {
                let mut cargs: Vec<Value> = args.to_vec();
                if let [a, rest @ ..] = cargs.as_slice() {
                    // int(cls, value): drop a leading class-valued arg (the
                    // W110 shape) so int(C, 'ff', 16) builds from ('ff', 16).
                    if rest.len() == 2
                        && matches!(a, Value::Obj(ao) if ao.kind == ap_obj::ObjKind::UserClass)
                        && builtin == "int"
                    {
                        cargs = rest.to_vec();
                    }
                }
                let base = crate::builtins::call_builtin(interp, &builtin, &cargs, kwargs)?;
                // gh #537: bytearray subclasses must get a REAL instance of
                // the SUBCLASS (type(BA('abc','utf-8')) == BA) — wrap the
                // base-shaped value into the UserInstance + payload model
                // (buffer under __ap_bytes__, repr spelled with the
                // subclass name), the same shape the single-arg molds
                // produce above.
                if builtin == "bytearray" {
                    if let Value::Obj(bo) = &base {
                        if bo.kind == ap_obj::ObjKind::Opaque && bo.name == "bytearray" {
                            let data = bo
                                .attrs
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .get(&Value::Str(PyString::new("<data>")))
                                .map(|d| d.clone());
                            if let Some(Value::Bytes(d)) = data {
                                let io = ap_obj::PyObject::new(
                                    ap_obj::ObjKind::UserInstance,
                                    t.name.clone(),
                                );
                                *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
                                    Some(std::sync::Arc::downgrade(t));
                                *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) =
                                    Some(t.clone());
                                let mut repr = t.name.clone();
                                repr.push('(');
                                repr.push_str(&ap_obj::str_repr::bytes_repr(&d));
                                repr.push(')');
                                *io.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
                                    Some(repr);
                                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                    Value::Str(PyString::new("__ap_bytes__")),
                                    Value::Bytes(d),
                                );
                                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                    Value::Str(PyString::new("__ap_tuple_payload__")),
                                    base.clone(),
                                );
                                return Ok(Value::Obj(io));
                            }
                        }
                    }
                }
                return Ok(base);
            }
            return Err(raise(
                "TypeError",
                format!("{}() takes no arguments", t.name),
            ));
        }
        return Err(raise(
            "TypeError",
            format!("{}() takes no arguments", t.name),
        ));
    }
    // __init__ overridden but __new__ is object's: args reach __new__ and
    // the binding error surfaces from THERE (S-03-07 observed).
    if let Some(nf) = &new_f {
        // Custom __new__: call with (cls, *args).
        let mut new_args: Vec<Value> = vec![cls.clone()];
        new_args.extend_from_slice(args);
        // super() inside __new__ starts after the DEFINING class of
        // __new__ (c003: Base.__new__'s super lands on object). Staged for
        // call_function (its plain-fn sentinel lands first).
        let new_start = new_lookup
            .as_ref()
            .map(|(_, o)| o.clone())
            .unwrap_or_else(|| t.clone());
        interp.set_pending_super(((new_start, cls.clone(), true)));
        let obj = call_value(interp, &module_frame(interp), nf, &new_args, kwargs);
        let obj = qualify_newinit_error(obj, "__new__", &t.name)?;
        // B2/F1 (issue #48): a str-derived class whose __new__ built the
        // instance through the base str ctor must BE its string. Our
        // super().__new__(cls, v) shim re-enters instantiate for the same
        // class instead of calling str.__new__'s slot directly, so the
        // arg text is parked here (CPython: str.__new__(cls, v) stores it).
        if let Value::Obj(io) = &obj {
            if io.kind == ap_obj::ObjKind::UserInstance
                && t.mro.lock().unwrap().iter().any(|m| m.name == "str")
                && io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_str__")))
                    .is_none()
            {
                let text = match args.first() {
                    Some(Value::Str(s)) => s.clone(),
                    Some(other) => {
                        PyString::new(crate::builtins::py_str_of(other).unwrap_or_default())
                    }
                    None => PyString::new(String::new()),
                };
                let _ = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new("__ap_str__")), Value::Str(text));
            }
        }
        // isinstance(obj, cls) decides whether __init__ runs (S-03-06).
        // gh #249: the BYTES mirror of the str shim above — a bytes-derived
        // class whose __new__ built the instance via bytes.__new__(cls, v)
        // must carry the payload (CPython: bytes.__new__ stores it). The
        // B2/F1 str shim parks __ap_str__; park __ap_bytes__ here when the
        // super().__new__ re-entry left the payload unparked.
        if let Value::Obj(io) = &obj {
            // gh #537: the bytearray twin of the bytes shim — the mro check
            // accepts either base and bytearray-derived instances get the
            // subclass-spelled repr_text too.
            let bytes_family = t
                .mro
                .lock()
                .unwrap()
                .iter()
                .any(|m| m.name == "bytes" || m.name == "bytearray");
            if io.kind == ap_obj::ObjKind::UserInstance
                && bytes_family
                && io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_bytes__")))
                    .is_none()
            {
                let data = match args.first() {
                    Some(Value::Bytes(b)) => Some(Value::Bytes(b.clone())),
                    Some(Value::Str(s)) => {
                        Some(Value::Bytes(Gc::new(s.as_str().as_bytes().to_vec())))
                    }
                    _ => None,
                };
                if let Some(data) = data {
                    let is_ba = t.mro.lock().unwrap().iter().any(|m| m.name == "bytearray");
                    if is_ba {
                        if let Value::Bytes(d) = &data {
                            let mut repr = t.name.clone();
                            repr.push('(');
                            repr.push_str(&ap_obj::str_repr::bytes_repr(d));
                            repr.push(')');
                            *io.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(repr);
                        }
                    }
                    let _ = io
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .set(Value::Str(PyString::new("__ap_bytes__")), data);
                }
            }
        }
        if value_isinstance(interp, &obj, cls)? {
            if let Some(inf) = &init_f {
                let mut init_args: Vec<Value> = vec![obj.clone()];
                init_args.extend_from_slice(args);
                let init_start = init_lookup
                    .as_ref()
                    .map(|(_, o)| o.clone())
                    .unwrap_or_else(|| t.clone());
                interp.set_pending_super(((init_start, obj.clone(), false)));
                let r = call_value(interp, &module_frame(interp), inf, &init_args, kwargs);
                // 02.03b: call_function balances the staged ctx itself; the
                // extra pop here removed the ENCLOSING frame's context
                // (EnumType.__new__'s super() died after a nested
                // EnumDict(...) instantiation).
                let r = qualify_newinit_error(r, "__init__", &t.name)?;
                check_init_return(&r, inf)?;
            }
        }
        return Ok(obj);
    }
    // gh #537: a bytes/bytearray/int/str SUBCLASS WITH a user __init__
    // override (no user __new__) still gets the BASE __new__'s allocation +
    // payload (CPython: BA2(b'zz') stores the buffer then runs BA2.__init__
    // on it). Build the base-shaped instance first (the same ctor faces the
    // no-override fast path above routes through), then run the user
    // __init__ on it below (init_f falls through to the shared arm).
    if new_f.is_none()
        && init_f.is_some()
        && t.mro.lock().unwrap().iter().any(|m| {
            matches!(
                m.name.as_str(),
                "bytes" | "bytearray" | "int" | "str" | "float"
            )
        })
    {
        let base_name = if t.mro.lock().unwrap().iter().any(|m| m.name == "bytearray") {
            "bytearray"
        } else if t.mro.lock().unwrap().iter().any(|m| m.name == "bytes") {
            "bytes"
        } else if t.mro.lock().unwrap().iter().any(|m| m.name == "int") {
            "int"
        } else if t.mro.lock().unwrap().iter().any(|m| m.name == "float") {
            "float"
        } else {
            "str"
        };
        // gh #537: build the base-shaped value WITH the ctor args (the
        // buffer parks on the instance even when the user __init__ is a
        // no-op — the common vendored pattern `BA2(b'zz')` with an
        // __init__ that only stashes attrs stays usable). int keeps its
        // args too (the numeric payload rides __new__).
        let base_built = crate::builtins::call_builtin(interp, base_name, args, &[])?;
        // Wrap the base-shaped value into a UserInstance of THE SUBCLASS
        // (type(BAI(b'zz')) == BAI) carrying the base payload, then run the
        // user __init__ on it (CPython: BA2.__init__ receives the allocated
        // instance; super().__init__(v) re-enters the base init face).
        let obj = {
            let io = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
            *(io.type_ref.write().unwrap_or_else(|p| p.into_inner())) =
                Some(std::sync::Arc::downgrade(t));
            *(io.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(t.clone());
            match &base_built {
                Value::Int(n) => {
                    let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        Value::Str(PyString::new("__ap_int__")),
                        Value::Int(n.clone()),
                    );
                }
                // gh #537: bytearray(b'zz') builds the Opaque bytearray —
                // extract its <data> buffer for the __ap_bytes__ payload
                // (the bytes-model face the repr/len/eq arms read).
                Value::Obj(bo) if bo.kind == ap_obj::ObjKind::Opaque && bo.name == "bytearray" => {
                    let data = bo
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&Value::Str(PyString::new("<data>")))
                        .map(|d| d.clone());
                    if let Some(Value::Bytes(d)) = data {
                        let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                            Value::Str(PyString::new("__ap_bytes__")),
                            Value::Bytes(d.clone()),
                        );
                        let mut repr = t.name.clone();
                        repr.push('(');
                        repr.push_str(&ap_obj::str_repr::bytes_repr(&d));
                        repr.push(')');
                        *io.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(repr);
                    }
                }
                Value::Bytes(d) => {
                    let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        Value::Str(PyString::new("__ap_bytes__")),
                        Value::Bytes(d.clone()),
                    );
                    if base_name == "bytearray" {
                        let mut repr = t.name.clone();
                        repr.push('(');
                        repr.push_str(&ap_obj::str_repr::bytes_repr(d));
                        repr.push(')');
                        *io.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(repr);
                    }
                }
                Value::Str(s) => {
                    let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        Value::Str(PyString::new("__ap_str__")),
                        Value::Str(s.clone()),
                    );
                }
                _ => {}
            }
            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                Value::Str(PyString::new("__ap_tuple_payload__")),
                base_built.clone(),
            );
            Value::Obj(io)
        };
        if let Some(inf) = &init_f {
            if is_user_function(inf) {
                let mut a = vec![obj.clone()];
                a.extend_from_slice(args);
                let init_start = init_lookup
                    .as_ref()
                    .map(|(_, o)| o.clone())
                    .unwrap_or_else(|| t.clone());
                interp.set_pending_super(((init_start, obj.clone(), false)));
                let r = call_value(interp, &module_frame(interp), inf, &a, kwargs);
                let r = qualify_newinit_error(r, "__init__", &t.name)?;
                check_init_return(&r, inf)?;
            }
        }
        return Ok(obj);
    }
    // gh #600 R70 - THE DISPATCHER CLASS-DICT SEED (the callable() face):
    // overrides.py's `if not verify and not getattr(implementation,
    // "__text_signature__", None): public_api.__signature__ =
    // inspect.signature(dispatcher)` walks callable(public_api) — the
    // runtime's callable() reads the CLASS dict's __call__, which was
    // empty (the C tp_call lives in numpy's image) and the whole
    // __signature__ face died "is not a callable object" (diag3.log
    // bytes). Seed a delegated __call__ BuiltinFn marker on the CLASS
    // dict: callable() now answers true, and the marker's call arm
    // (call_functools_update_wrapper dispatch table) delegates to the
    // instance's _implementation (the R69/R70 call face's contract
    // served through the standard dispatch).
    if t.name == "numpy._ArrayFunctionDispatcher" {
        let call_marker =
            ap_obj::PyObject::new(ap_obj::ObjKind::BuiltinFn, "__ap_cfn__.dispatcher_call");
        *(call_marker.func.lock().unwrap_or_else(|p| p.into_inner())) = Some(Value::None);
        t.dict.set(
            Value::Str(PyString::new("__call__")),
            Value::Obj(call_marker),
        );
    }
    let mut obj = alloc_instance(t);
    // gh #600 R69 - THE _ArrayFunctionDispatcher CTOR FACE (the copyto
    // array_function band; the post-Stop-A wall, named live this round:
    // _sanity_check's ones() -> multiarray.copyto died "'numpy.
    // _ArrayFunctionDispatcher' object is not callable"). CPython:
    // numpy._core.overrides constructs _ArrayFunctionDispatcher(dispatcher,
    // implementation) - the C tp_init stores arg1 as the instance's
    // _implementation attr and the C tp_call dispatches the call to it after
    // the (empty on our runtime) __array_function__ override walk.
    // Face (a): at construction, park args[1] (the implementation) under the
    // CPython-real attr name _implementation on the instance attrs.
    if t.name == "numpy._ArrayFunctionDispatcher" && matches!(cls, Value::Obj(_)) {
        if std::env::var_os("APX_CE_R69_TRACE").is_some() {
            eprintln!(
                "[r69] dispatcher CTOR FACE t.name={:?} nargs={}",
                t.name,
                args.len()
            );
        }
        if args.len() >= 2 {
            if let Value::Obj(io) = &obj {
                let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                    Value::Str(PyString::new("_implementation")),
                    args[1].clone(),
                );
            }
        }
    }
    // t5-scalar R43 — THE DTYPE() CTOR FACE (the _dtype.py `__str__`
    // successor wall): numpy's import band calls `dtype(<class token>)`
    // dozens of times (_type_aliases: `dtype(longdouble_type).itemsize`,
    // `sctype_list.sort(key=lambda x: dtype(x).itemsize)`;
    // numerictypes._scalar_type_key: `dtype(typ).kind/.itemsize`). The
    // generic alloc made a bare UserInstance with NO descr backing, and
    // the first getset read died "AttributeError: 'numpy.dtype' object
    // has no attribute 'itemsize'". CPython's legacy_dtype_default_new
    // answers the SCALAR TYPE's singleton descr; park its block address
    // on the instance (attrs["__ap_descr_block__"]) so the R43 attr face
    // (interp::attr_get) serves kind/itemsize/type/isnative/... from the
    // real C descr.
    if t.name == "numpy.dtype" && matches!(cls, Value::Obj(_)) {
        if let Some(arg0) = args.first() {
            // The scalar class token -> its singleton descr block. The
            // token names the class ("int8"/"numpy.int8"/DType-class
            // spellings); the dtypemeta registry's suffix match resolves
            // both (the dtypemeta_class_block matcher).
            let arg_name = match arg0 {
                Value::Obj(o) => o.name.clone(),
                Value::Str(s2) => s2.as_str().to_string(),
                _ => String::new(),
            };
            if !arg_name.is_empty() {
                if let Some(meta) = ap_ce::state::dtypemeta_class_block(&arg_name) {
                    // SAFETY: registry block is numpy-mapped; +0x3A8 is the
                    // probed PyArray_DTypeMeta singleton tail.
                    let singleton =
                        unsafe { std::ptr::read_unaligned((meta + 0x3A8) as *const usize) };
                    // t5-scalar R44: park only VALIDATED singletons (the
                    // fault-free ob_type->tp_name probe — a wrap block's
                    // unwired tail or a mis-hit name-tail word declines
                    // here and never poisons the attr face's C walk).
                    if singleton > 0x1000 && ap_ce::state::descr_singleton_plausible(singleton) {
                        if let Value::Obj(io) = &obj {
                            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                Value::Str(PyString::new("__ap_descr_block__")),
                                Value::Int(ap_obj::Int::from_i64(singleton as i64)),
                            );
                        }
                    }
                } else {
                    // Exact key missed: the deterministic validated sweep
                    // (sorted keys, per-candidate plausibility probe).
                    let last = arg_name.rsplit('.').next().unwrap_or(&arg_name);
                    if let Some(singleton) = ap_ce::state::validated_singleton_for_spelling(last) {
                        if let Value::Obj(io) = &obj {
                            let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                                Value::Str(PyString::new("__ap_descr_block__")),
                                Value::Int(ap_obj::Int::from_i64(singleton as i64)),
                            );
                        }
                    }
                }
            }
        }
    }
    // T2 (wave-39, pytest CaptureIO(TextIOWrapper)): a stream-base
    // subclass instance must BE a stream so native stream method
    // dispatch works on it (native_attr keys on ObjKind::Opaque +
    // o.name). Replace the fresh UserInstance with a stream object
    // carrying the user class refs; the user __init__ then runs on it.
    if let Some(sb) = &stream_base {
        let kind = match sb.as_str() {
            "BytesIO" | "StringIO" => "BytesIO",
            _ => "TextIOWrapper",
        };
        if let Value::Obj(old_o) = &obj {
            let fresh = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, kind);
            *(fresh.type_ref.write().unwrap_or_else(|p| p.into_inner())) = old_o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let cr = old_o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or_else(|| t.clone());
            *(fresh.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(cr);
            {
                let attrs = fresh.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = attrs.set(
                    Value::Str(PyString::new("<buf>".to_string())),
                    Value::Bytes(Gc::new(vec![])),
                );
                let _ = attrs.set(
                    Value::Str(PyString::new("<pos>".to_string())),
                    Value::Int(ap_obj::Int::from_i64(0)),
                );
                let _ = attrs.set(
                    Value::Str(PyString::new("<encoding>".to_string())),
                    Value::Str(PyString::new("utf-8".to_string())),
                );
                let _ = attrs.set(
                    Value::Str(PyString::new("<closed>".to_string())),
                    Value::Bool(false),
                );
            }
            obj = Value::Obj(fresh);
        }
    }
    if let Some(inf) = &init_f {
        if is_user_function(inf) {
            let mut a = vec![obj.clone()];
            a.extend_from_slice(args);
            let init_start2 = init_lookup
                .as_ref()
                .map(|(_, o)| o.clone())
                .unwrap_or_else(|| t.clone());
            interp.set_pending_super(((init_start2, obj.clone(), false)));
            let r = call_value(interp, &module_frame(interp), inf, &a, kwargs);
            // 02.03b: call_function balances the staged ctx itself (see the
            // custom-__new__ path note).
            let r = qualify_newinit_error(r, "__init__", &t.name)?;
            check_init_return(&r, inf)?;
        } else if inf_marker_module(inf).is_some() && (!args.is_empty() || !kwargs.is_empty()) {
            // gh #673: a NATIVE module ctor marker (__ap_<mod>_file_init__ —
            // bz2.BZ2File / lzma.LZMAFile) parked on the class dict: the
            // marker call face receives (self, *args) like CPython's
            // tp_init. Previously this fell into the generic
            // "takes no arguments" wall. Call through call_value_pub (the
            // BuiltinFn marker dispatch handles __ap_bz2_file_*__ names).
            let mut a: Vec<Value> = vec![obj.clone()];
            a.extend_from_slice(args);
            let kw2: Vec<(String, Value)> = kwargs.to_vec();
            let r = crate::interp::call_value_pub(interp, inf, &a, &kw2);
            let r = qualify_newinit_error(r, "__init__", &t.name)?;
            check_init_return(&r, inf)?;
        } else if !args.is_empty() || !kwargs.is_empty() {
            // gh #600 R70 - THE _ArrayFunctionDispatcher CTOR-PARK FACE (the
            // R69-priced continuation, bytes live c1.log: the generic
            // `{}() takes no arguments` rejection fired at
            // numpy/_core/multiarray.py:1085's
            // `_ArrayFunctionDispatcher(dispatcher, implementation)` build,
            // so the R69 ctor face (parked under a user __init__) never ran
            // and the R69 call face read has_impl=false -> the TypeError
            // wall at numeric.py:233). CPython: the C tp_init stores arg1
            // (the implementation fn) as the instance's _implementation
            // attr and returns None. Face: mint the instance, park
            // args[1], return it (no __init__ exists on this runtime class
            // — the C-side contract is served directly).
            if t.name == "numpy._ArrayFunctionDispatcher" {
                if std::env::var_os("APX_CE_R69_TRACE").is_some() {
                    eprintln!(
                        "[r70] dispatcher CTOR-PARK FACE t.name={:?} nargs={}",
                        t.name,
                        args.len()
                    );
                }
                if args.len() >= 2 {
                    if let Value::Obj(io) = &obj {
                        let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                            Value::Str(PyString::new("_implementation")),
                            args[1].clone(),
                        );
                    }
                }
                // gh #600 R70: park the ctor ARGS too (the ce-bridge
                // class-token mint path reaches this arm with args[1] =
                // the CLASS TOKEN `numpy._ArrayFunctionDispatcher`, not the
                // implementation — the decorated `def copyto` lives in the
                // caller frame's namespace). CPython's
                // functools.update_wrapper(public_api, implementation) is
                // then served by reading _implementation at
                // update_wrapper(f, wrapped, f._implementation) time.
                if let Value::Obj(io) = &obj {
                    let av: Vec<Value> = args.to_vec();
                    let _ = io.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                        Value::Str(PyString::new("__ap_ctor_args__")),
                        Value::List(ap_obj::value::PyList::from_vec(av)),
                    );
                }
                return Ok(obj);
            }
            // Inherited __init__ that is object's + args: binding error
            // text surfaces from the (virtual) __init__.
            return Err(raise(
                "TypeError",
                format!("{}() takes no arguments", t.name),
            ));
        }
    } else if !args.is_empty() || !kwargs.is_empty() {
        return Err(raise(
            "TypeError",
            format!("{}() takes no arguments", t.name),
        ));
    }
    Ok(obj)
}

fn check_init_return(r: &Value, f: &Value) -> Result<(), Flow> {
    if matches!(r, Value::None) {
        return Ok(());
    }
    let fname = match f {
        Value::Obj(o) => o.name.clone(),
        _ => "__init__".to_string(),
    };
    let _ = fname;
    Err(raise(
        "TypeError",
        format!(
            "__init__() should return None, not '{}'",
            crate::classes::display_type_name(r)
        ),
    ))
}

/// Allocate a bare instance of `t` (dict-enabled classes get their attrs
/// dict via PyObject's default).
pub fn alloc_instance(t: &Arc<TypeRef>) -> Value {
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::UserInstance, t.name.clone());
    if std::env::var_os("APX_CE_R43_TRACE").is_some() && t.name == "numpy.dtype" {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = bt
            .lines()
            .filter(|l| l.contains("ap_run::") || l.contains("ap_ce::"))
            .take(12)
            .collect();
        eprintln!("[r43] alloc_instance numpy.dtype bt={}", frames.join(" | "));
    }
    *(o.type_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(Arc::downgrade(t));
    // 02.03b: dict-subclass instances carry a REAL backing dict in
    // attrs["__ap_dict__"] (EnumDict and friends): item traffic routes
    // through it, attribute traffic through attrs as before.
    if is_dict_derived(t) {
        let _ = o.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
            Value::Str(PyString::new("__ap_dict__")),
            Value::Dict(PyDict::new()),
        );
    }
    if !t.has_instance_dict() {
        // Slots-only: leave attrs empty; writes are rejected before the
        // dict is consulted.
    }
    Value::Obj(o)
}

/// Does this class derive from the builtin `dict`? (02.03b: the synthesized
/// dict base from `class X(dict)` carries the name "dict" and descends from
/// object directly — the marker we key the backing-dict model on.)
pub fn is_dict_derived(t: &Arc<TypeRef>) -> bool {
    t.mro.lock().unwrap().iter().any(|m| m.name == "dict")
}

/// The backing dict of a dict-derived instance (None for other values).
pub fn dict_backing(v: &Value) -> Option<Gc<PyDict>> {
    match v {
        // gh #380: the unbound dict-slot arms (methods.rs / interp call
        // markers) receive PLAIN dicts too — `dict.__setitem__(d, k, v)` on
        // a Value::Dict receiver must route to the same backing the bound
        // `d[k] = v` writes. Accept the Dict payload directly.
        Value::Dict(d) => Some(d.clone()),
        Value::Obj(o) => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new("__ap_dict__")))
            .and_then(|d| match d {
                Value::Dict(d) => Some(d.clone()),
                _ => None,
            }),
        _ => None,
    }
}

/// T1 (scrapy fix pass): the seeded __module__ of a UserClass value (the
/// class dict's __module__ if present).
pub fn userclass_module(v: &Value) -> Option<Value> {
    match v {
        Value::Obj(o) => {
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())?;
            t.dict.get(&Value::Str(PyString::new("__module__")))
        }
        _ => None,
    }
}

/// T1 (scrapy fix pass): is this a UserInstance whose class MRO carries a
/// synthesized `list` base (e.g. traceback.StackSummary(list))? The dict
/// twin is is_dict_derived keyed on the class TypeRef.
pub fn is_list_derived_instance(v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            match o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())
            {
                Some(t) => t.mro.lock().unwrap().iter().any(|m| m.name == "list"),
                None => false,
            }
        }
        _ => false,
    }
}

/// Issue #9: the string payload of a str-SUBCLASS instance (pygments
/// `class include(str)`) — the builtin-base ctor parks it under __ap_str__.
/// CPython: the instance IS the string; eq/hash/len/str/repr all answer from
/// the payload. None for non-str-derived instances.
pub fn str_derived_payload(v: &Value) -> Option<String> {
    // B2/F1: `None` for a payload carrying a lone surrogate (a `str` cannot
    // hold it) — callers that must be exact use the PyString accessor below.
    str_derived_payload_pystr(v).and_then(|p| p.as_str_opt().map(|s| s.to_string()))
}

/// Issue #9 (B2/F1 step 11): the raw `__ap_str__` payload of a str-derived
/// instance — WTF-8 carrier intact, so `len`/`repr` are code-point correct
/// even when the payload holds a lone surrogate (CPython: the instance IS
/// that str).
pub fn str_derived_payload_pystr(v: &Value) -> Option<ap_obj::Gc<PyString>> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let is_str_derived = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())
                .map(|t| t.mro.lock().unwrap().iter().any(|m| m.name == "str"))
                .unwrap_or(false);
            if !is_str_derived {
                return None;
            }
            match o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&Value::Str(PyString::new("__ap_str__")))
            {
                Some(Value::Str(s)) => Some(s.clone()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Issue #9: does this class payload's MRO carry a synthesized `str` base?
/// (The custom-__new__ super().__new__(cls, v) chain needs the MRO check
/// alone — the instance payload isn't parked yet at that point.)
pub fn str_derived_payload_of_class(t: &TypeRef) -> Option<()> {
    if t.mro.lock().unwrap().iter().any(|m| m.name == "str") {
        Some(())
    } else {
        None
    }
}

/// T2 (pytest -> pygments token.py `_TokenType(tuple)`): is this a
/// UserInstance whose class MRO carries a synthesized `tuple` base? CPython
/// tuple subclasses ARE tuples: len/index/slice/iter/contains/eq/`+` all
/// behave tuple-wise. The dict/list twins above key the same model.
/// W113 (scrapy cssselect Token(tuple)): when a user class derives from
/// tuple/list and its MRO has no own __new__, class attribute lookup must
/// serve the CONTAINER allocation marker (handled in interp's BuiltinFn
/// dispatch, `__tuple__new__` / `__list__new__`) instead of the plain
/// object allocator — CPython resolves `cls.__new__` to tuple.__new__
/// there, which materializes the payload the derived instance carries.
/// Returns 'static marker name or None (no container base in MRO).
fn container_new_marker(t: &Arc<TypeRef>) -> Option<&'static str> {
    let has = |n: &str| t.mro.lock().unwrap().iter().any(|m| m.name == n);
    if has("tuple") {
        Some("__tuple__new__")
    } else if has("list") {
        Some("__list__new__")
    } else {
        None
    }
}

pub fn is_tuple_derived_instance(v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            match o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())
            {
                Some(t) => t.mro.lock().unwrap().iter().any(|m| m.name == "tuple"),
                None => false,
            }
        }
        _ => false,
    }
}

/// The backing tuple of a tuple-derived instance, creating it (empty) on
/// first use. Stored under attrs["__ap_tuple__"] (mirrors list_backing_or_new).
pub fn tuple_backing_or_new(v: &Value) -> Gc<Tuple> {
    if let Value::Obj(o) = v {
        if let Some(Value::Tuple(t)) = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new("__ap_tuple__")))
        {
            return t.clone();
        }
        let t = Gc::new(Tuple(Vec::new()));
        let _ = o.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
            Value::Str(PyString::new("__ap_tuple__")),
            Value::Tuple(t.clone()),
        );
        return t;
    }
    Gc::new(Tuple(Vec::new()))
}

/// gh #617: the backing set of a set/frozenset-derived instance (None when
/// the instance carries no parked set payload). Stored under
/// attrs["__ap_set__"] by the W110 synthesized-base ctor.
pub fn set_backing(v: &Value) -> Option<Gc<PySet>> {
    match v {
        Value::Set(s) => Some(s.clone()),
        Value::Obj(o) => o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new("__ap_set__")))
            .and_then(|s| match s {
                Value::Set(s) => Some(s.clone()),
                Value::Frozen(s) => Some(s.clone()),
                _ => None,
            }),
        _ => None,
    }
}

/// Is `v` a UserInstance whose class MRO carries a synthesized `set` (or
/// `frozenset`) base?
pub fn is_set_derived_instance(v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => o
            .type_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade())
            .map(|t| {
                t.mro
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|m| m.name == "set" || m.name == "frozenset")
            })
            .unwrap_or(false),
        _ => false,
    }
}

/// gh #615/#617: does this container-derived instance carry a backing whose
/// repr face should render through the builtin form? Returns Some(items)
/// when the default `<T object at 0x...>` form must be replaced.
pub fn container_derived_repr_items(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade())?;
            let mro = t.mro.lock().unwrap();
            let base = mro.iter().find_map(|m| {
                const NAMES: &[&str] = &["tuple", "list", "dict", "set", "frozenset"];
                NAMES.iter().find(|n| m.name == **n).map(|n| n.to_string())
            });
            drop(mro);
            let base = base?;
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            match base.as_str() {
                "tuple" => attrs
                    .get(&Value::Str(PyString::new("__ap_tuple__")))
                    .and_then(|b| match b {
                        Value::Tuple(t) => Some(t.0.to_vec()),
                        _ => None,
                    }),
                "list" => attrs
                    .get(&Value::Str(PyString::new("__ap_list__")))
                    .and_then(|b| match b {
                        Value::List(l) => Some(l.items().to_vec()),
                        _ => None,
                    }),
                "dict" => {
                    // Presence marker: the renderer reads live pairs via
                    // dict_backing().
                    attrs
                        .get(&Value::Str(PyString::new("__ap_dict__")))
                        .map(|_| Vec::new())
                }
                "set" | "frozenset" => attrs
                    .get(&Value::Str(PyString::new("__ap_set__")))
                    .map(|_| Vec::new()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// gh #615/#617 companion to container_derived_repr_items: which builtin
/// form the repr renders ("tuple" | "list" | "dict" | "set").
pub fn container_derived_kind(v: &Value) -> &'static str {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            if let Some(t) = t {
                let mro = t.mro.lock().unwrap();
                for m in mro.iter() {
                    match m.name.as_str() {
                        "tuple" => return "tuple",
                        "list" => return "list",
                        "dict" => return "dict",
                        "set" | "frozenset" => return "set",
                        _ => {}
                    }
                }
            }
            "object"
        }
        _ => "object",
    }
}
/// The backing list of a list-derived instance, creating it (empty) on first
/// use. Stored under attrs["__ap_list__"].
pub fn list_backing_or_new(v: &Value) -> Gc<PyList> {
    if let Value::Obj(o) = v {
        if let Some(Value::List(l)) = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&Value::Str(PyString::new("__ap_list__")))
        {
            return l.clone();
        }
        let l = PyList::new();
        let _ = o.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
            Value::Str(PyString::new("__ap_list__")),
            Value::List(l.clone()),
        );
        return l;
    }
    PyList::new()
}

/// The display type name for error messages: instances/exceptions report
/// their CLASS name (dynamic), everything else the static type name.
pub fn display_type_name(v: &Value) -> String {
    match v {
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::UserInstance || o.kind == ap_obj::ObjKind::Exception =>
        {
            o.name.clone()
        }
        // Plan 10 S2 slice 2 (gh #471 restore — wiring lost in a later
        // merge): capsule instances report "PyCapsule" (the Opaque name IS
        // the CPython type name; the generic fallback says "object" — the
        // P8 attr-miss + P7 weakref-miss dialect rows).
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "PyCapsule" => {
            "PyCapsule".to_string()
        }
        // Plan 10 S2 slice 3 (gh #462 restore): weakref tokens report their
        // CPython class name — `weakref.RefType` in the type() surface
        // renders as "ReferenceType" (CPython: type(weakref.ref(x)).__name__
        // == "ReferenceType"; proxies report "ReferenceType" too — the
        // driver's W4 gate only needs the token class distinct from plain
        // objects, and both spellings ride ONE arm).
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque
                && (o.name == "_weakref_token" || o.name == "_weakref_proxy") =>
        {
            "ReferenceType".to_string()
        }
        // gh #502 (type2kind wording): Descriptor instances report their
        // descr_kind face ("property"/"classmethod"/"staticmethod") —
        // CPython: "'property' object has no attribute '__members__'".
        // The static Descriptor type name is the raw object face.
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => o
            .descr_kind
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .unwrap_or_else(|| "object".to_string()),
        other => other.type_name().to_string(),
    }
}

/// gh #487: the readonly-`__dict__` C-namespace gate — IDENTITY, not the
/// display name. The gate is the LIVE types.SimpleNamespace root TypeRef
/// (resolved through the module cache each call; cheap dict lookups), and
/// a class matches when its MRO contains that EXACT Arc (subclasses
/// inherit the readonly getset descriptor in CPython). A USER class that
/// merely happens to be named SimpleNamespace matches neither the pointer
/// nor the interning pair (name + defining module 'types') and stays
/// writable.
fn gh487_sn_readonly_mro(t: &TypeRef) -> bool {
    let root = crate::importer::sys_modules_get("types").and_then(|mv| {
        let ns = match &mv {
            Value::Obj(mo) => mo
                .module_ns
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
            _ => None,
        }?;
        let sn = ns.get(&Value::Str(PyString::new("SimpleNamespace")))?;
        match &sn {
            Value::Obj(so) => so
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .or_else(|| {
                    so.type_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .and_then(|w| w.upgrade())
                }),
            _ => None,
        }
    });
    t.mro
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|m| {
            root.as_ref().is_some_and(|r| Arc::ptr_eq(r, m))
                // Fallback when the module cache hasn't materialized the
                // root yet: the interning pair (__name__ in module 'types')
                // still identifies the vendored class, never a user class
                // (whose __module__ is its defining module).
                || (m.name == "SimpleNamespace"
                    && matches!(
                        m.dict.get(&Value::Str(PyString::new("__module__"))),
                        Some(Value::Str(s)) if s.as_str() == "types"
                    ))
        })
}

/// gh #486: the name-slot faces — CPython's type.__setattr__ special-cases
/// `__name__`/`__qualname__` and REFUSES them on immutable (static/builtin)
/// types with a byte-exact TypeError; the DELETE side is refused on EVERY
/// type (type_set_name has no del arm): statics answer the SET-shape text
/// (slotdeallocated), heap types the delete-shape text with the LIVE
/// __name__ face (post-rename). 3.14.7 oracle rows: int/str/list/tuple/
/// NoneType/object/type + builtins exceptions reject sets with their
/// tp_name (dotted spec names per type_miss_name); `del E.__name__` after
/// `E.__name__ = 'W'` prints 'W'; `del int.__name__` prints the SET text.
fn gh486_name_slot_refusal(op: &str, attr: &str, eff: &str) -> Flow {
    raise(
        "TypeError",
        format!("cannot {op} '{attr}' attribute of immutable type '{eff}'"),
    )
}

/// gh #486: is `name` a type name-slot write on a STATIC (non-heap) type?
/// On this tree the static faces are the interned Type-kind PyObjects
/// (int, str, dict, the builtin exceptions, ...); Python-defined classes
/// are UserClass payloads and stay renamable (heap).
fn gh486_is_name_slot(name: &str) -> bool {
    name == "__name__" || name == "__qualname__"
}

/// T5 ENTRIES (gh #84): the type-miss name dialect — CPython prints tp_name,
/// which for C-created types is the FULL dotted spec name ("collections.
/// OrderedDict") and bare for Python user classes. Resolve the registered
/// FromSpec full name when one exists (ap-run side twin of ce_objproto's).
pub(crate) fn type_miss_name(t_name: &str) -> String {
    ap_ce::slots::spec_index_for_class_name(t_name)
        .and_then(|idx| ap_ce::slots::record_clone(idx))
        .map(|r| r.name)
        .unwrap_or_else(|| t_name.to_string())
}

/// gh #445: rebind an instance's namespace to `v` (CPython object.c
/// dictdescr_set / inst_dict_setslot semantics).
///
///   * `v` is a plain dict (exact `dict`, a `dict` subclass instance, or a
///     `mappingproxy`? — NO: CPython rejects mappingproxy with the same
///     TypeError) — replace the instance namespace so `a.__dict__ is d`,
///     writes to `d` show through attribute reads, and attribute writes
///     land in `d`.
///   * `v` is not a dict — raise TypeError with the byte-exact CPython
///     text: `__dict__ must be set to a dictionary, not a '<type>'`.
///
/// Layout: `PyObject.attrs` IS the instance namespace (a Gc<PyDict> handle
/// every read/write arm re-locks). Rebinding therefore SWAPS the handle in
/// place: the new namespace must be the same `Gc<PyDict>` cell the rest of
/// the runtime reads (`instance_dict_handle`, the read arms, vars()). A
/// dict-subclass value (`Value::Obj` with `__ap_dict__` backing) has no
/// exact-PyDict cell to hand back; CPython keeps routing through its item
/// protocol, but our store assumes an exact PyDict, so seed the attrs cell
/// with the subclass's current entries and keep it (a snapshot — identity
/// `a.__dict__ is d` then reports the plain-dict copy; accepted divergence,
/// disclosed in the leaf verdict).
fn instance_dict_rebind(o: &Gc<ap_obj::PyObject>, v: Value) -> Result<(), Flow> {
    // Non-dict rejection FIRST (CPython validates before touching the
    // namespace): every exact-dict shape plus a Value::Obj carrying a
    // __ap_dict__ backing (dict subclass) are acceptable; anything else
    // raises with type_name_of's display name ('str', 'int', 'NoneType',
    // 'list', 'mappingproxy', ...).
    let new_dict: Gc<PyDict> = match &v {
        Value::Dict(d) => d.clone(),
        // dict subclass: CPython keeps routing through the subclass's item
        // protocol; our store is an exact PyDict, so bind the namespace to
        // the subclass's backing dict — writes to the instance and to the
        // dict object both land in the same cell (a.__dict__ is d still
        // diverges: d is the Obj wrapper, not the PyDict).
        Value::Obj(_) => match dict_backing(&v) {
            Some(d) => d,
            None => return Err(non_dict_type_error(&v)),
        },
        _ => return Err(non_dict_type_error(&v)),
    };
    // Swap the live namespace handle. Every attrs reader locks o.attrs
    // fresh, so the swap is immediately visible; AttrIC InstDict entries
    // re-probe the live attrs dict on hit (see ic.rs AttrIc.v doc), so no
    // counter bump is required for correctness.
    *o.attrs.lock().unwrap_or_else(|p| p.into_inner()) = new_dict;
    Ok(())
}

/// gh #445/#468/#469 follow-up: `object.__setattr__(inst, name, v)` is the
/// SAME slot CPython's dictdescr/inst_setattr route compiles plain `inst.n =
/// v` to — the marker call must exercise the identical _PyObject_GenericSetAttrWithDict
/// discipline, not a raw attrs store. Delegates to attr_set_protocol
/// (member-descriptor slot store, data-descriptor descr_set BEFORE the
/// slots/no-__dict__ rejects, __dict__ rebind, gh #469 namedtuple/name-obj
/// faces); the protocol's per-kind arms own every receiver kind exactly as
/// the plain-assignment route does.
pub fn object_setattr_slot(
    interp: &Arc<Interpreter>,
    obj: &Value,
    name: &str,
    v: Value,
) -> Result<(), Flow> {
    // CPython's object.__setattr__ IS the default slot body — calling it
    // must NOT re-dispatch the receiver's __setattr__ override (the vendored
    // mappingproxy shim's `object.__setattr__(self, '_mapping', d)` inside
    // its own __setattr__ recursed forever when this delegate routed back
    // through the override arm). Bypass flag: set around the delegation, the
    // UserInstance override arm consults it and falls through to the slot
    // discipline (gh #445/#468/#469 faces unchanged).
    OBJECT_SETATTR_BYPASS.with(|b| {
        b.set(b.get() + 1);
    });
    let r = attr_set_protocol(interp, obj, name, v);
    OBJECT_SETATTR_BYPASS.with(|b| {
        b.set(b.get() - 1);
    });
    r
}

/// >0 while an object.__setattr__ marker delegation is on the stack: the
/// UserInstance __setattr__-override arm must NOT dispatch (the marker IS
/// the default slot body — CPython object.c's slot_tp_setattr is only
/// reached through the instance-call route, never through
/// object.__setattr__ itself).
thread_local! {
    static OBJECT_SETATTR_BYPASS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// gh #445/#468/#469 marker delegate: is the object.__setattr__ slot bypass
/// active on this thread?
pub fn object_setattr_bypass_active() -> bool {
    OBJECT_SETATTR_BYPASS.with(|b| b.get() > 0)
}

fn non_dict_type_error(v: &Value) -> Flow {
    raise(
        "TypeError",
        format!(
            "__dict__ must be set to a dictionary, not a '{}'",
            type_name_of(v)
        ),
    )
}

/// A handle to the instance's LIVE attribute dict (vars(x) mutations must
/// be visible through x — the c008 `c.__dict__["x"] = 99` probe relies on
/// this). v0: PyDict clones share the RefCell state, so a clone IS live.
fn instance_dict_handle(o: &Gc<ap_obj::PyObject>) -> Gc<PyDict> {
    // attrs is the live Gc<PyDict> handle: clones share the state.
    o.attrs.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// c018: public handle for builtin_vars — the LIVE instance dict (vars(o)
/// IS o.__dict__ in CPython).
pub fn instance_dict_handle_pub(o: &Gc<ap_obj::PyObject>) -> Gc<PyDict> {
    instance_dict_handle(o)
}

/// gh #445: public rebind entry for the interp's object.__setattr__
/// marker arm (same slot-write semantics as `inst.__dict__ = d`).
pub fn instance_dict_rebind_pub(o: &Gc<ap_obj::PyObject>, v: Value) -> Result<(), Flow> {
    instance_dict_rebind(o, v)
}

/// The binding TypeErrors from __new__/__init__ carry the QUALIFIED name
/// (S-03-07 observed: `A7.__new__() takes ...`); the executor's generic
/// binder only knows the bare fn name — rewrite on the way out.
fn qualify_newinit_error(r: Result<Value, Flow>, which: &str, cls: &str) -> Result<Value, Flow> {
    match r {
        Err(Flow::Raise(mut e)) if e.class == "TypeError" => {
            if let Some(Value::Str(s)) = e.args.first() {
                let text = s.as_str();
                if text.starts_with(which) {
                    let qualified = format!("{cls}.{text}");
                    e.args = vec![Value::Str(PyString::new(qualified))];
                }
            }
            Err(Flow::Raise(e))
        }
        other => other,
    }
}

/// Is this instance of an exception class?
pub fn is_exception_value(v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => o
            .type_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade())
            .is_some_and(|t| t.flags.is_exception),
        _ => false,
    }
}

/// (helper) class payload of a value via the back-pointers.
pub fn class_of_value_here(v: &Value) -> Option<Arc<TypeRef>> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => o
            .type_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(|w| w.upgrade()),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Exception => o
            .class_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone(),
        _ => None,
    }
}

/// gh #458: does this exception class's MRO include NameError (i.e. the
/// type carries CPython's `name` getset: NameError itself + UnboundLocalError
/// + user subclasses). Used by the ctor/instance_attr faces.
pub(crate) fn exc_mro_has_nameerror(t: &std::sync::Arc<ap_obj::classes::TypeRef>) -> bool {
    t.mro
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|m| m.name == "NameError")
}

/// gh #469(b): does this exception class's MRO include AttributeError (the
/// type carries CPython 3.14's `name`/`obj` getsets: AttributeError itself +
/// user subclasses).
pub(crate) fn exc_mro_has_attributeerror(t: &std::sync::Arc<ap_obj::classes::TypeRef>) -> bool {
    t.mro
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|m| m.name == "AttributeError")
}

/// The interned exception class payload by name (must exist).
pub fn exception_payload(interp: &Interpreter, name: &str) -> std::sync::Arc<TypeRef> {
    exc_class(interp, name).expect("builtin exception class")
}

// ===========================================================================
// Interp-free classifier shims for the bytecode IC's fill classifier (leaf
// fp-inlinecache). Same shape as descriptor_kind / is_data_descriptor above;
// any change there must land in BOTH bodies.
// ===========================================================================

/// Interp-free descriptor-kind read (the Descriptor arm doesn't consult an
/// interpreter; the UserInstance arm reads the class payload directly).
pub fn descriptor_kind_pub(v: &Value) -> Option<DescrKind> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => {
            match o
                .descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_deref()
            {
                Some("property") => Some(DescrKind::Property),
                Some("classmethod") => Some(DescrKind::ClassMethod),
                Some("staticmethod") => Some(DescrKind::StaticMethod),
                Some("member") => Some(DescrKind::Property),
                // gh #469(a): _tuplegetter mirrors the property data-descriptor
                // shape (write side rejects with its own texts).
                Some("tuplegetter") => Some(DescrKind::Property),
                _ => None,
            }
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            t.and_then(|t| {
                if t.lookup("__get__").is_some() {
                    Some(DescrKind::UserDescr)
                } else {
                    None
                }
            })
        }
        _ => None,
    }
}

/// Interp-free data-descriptor check. Same Descriptor/member + cached_property
/// arms as is_data_descriptor; the UserInstance __set__/__delete__ arm
/// consults the class payload directly (identity path).
pub fn is_data_descriptor_scratch(v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Descriptor => matches!(
            o.descr_kind
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_deref(),
            Some("property") | Some("member") | Some("tuplegetter")
        ),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserInstance => {
            let t = o
                .type_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .and_then(|w| w.upgrade());
            let Some(t) = t else {
                return false;
            };
            t.lookup("__set__").is_some() || t.lookup("__delete__").is_some()
        }
        // T1-d fix (attr/_make.py cached_property slots path): a FUNCTION
        // marked as cached_property is a data descriptor.
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Function
                && o.attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("__ap_cached_property__")))
                    .is_some_and(|x| x.is_truthy()) =>
        {
            true
        }
        _ => false,
    }
}
