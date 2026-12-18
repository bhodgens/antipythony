//! Issue #97: the `_abc` C accelerator face (CPython 3.14 registry semantics).
//!
//! CPython's `abc.py` prefers the `_abc` C module (`from _abc import ...`).
//! Its state lives in a per-class `_abc_impl` payload (`_abc._abc_data`) —
//! a plain class attribute REGISTRY consumers can never hand-poke. The old
//! tree had no `_abc`, so `import abc` fell back to the vendored `_py_abc`
//! whose registry is a plain `_abc_registry` class attribute: poking
//! `R._abc_registry.add(S)` made issubclass return True where CPython
//! returns False (gh #97, polarity verified live vs 3.14.7).
//!
//! This module restores the accelerator branch of vendored abc.py: the
//! registries live in Rust state keyed by (interp, class Value ptr) and
//! are reachable ONLY through register()/__subclasscheck__/get_cache_token
//! — exactly CPython's hand-poke-immune surface. `_abc_init` mints the
//! `_abc_impl` payload; `get_cache_token()` returns the invalidation
//! counter WITHOUT a class argument (so `hasattr(R, "_abc_impl")` stays
//! False in antipythony, matching this build's name-surface resolution,
//! while `R._abc_impl` in CPython only exists because CPython's interned
//! type attr-getter reaches the payload — a documented identity note, not
//! a divergence in check semantics).
//!
//! Dispatch: `_abc.*` markers route through
//! `builtins_modules::call_native("abc", ...)`? No — module `_abc`, so
//! `call_native_marker("_abc.init", ...)` lands in
//! `builtins_modules::call_native("_abc", ...) -> call_abc`.
//!
//! Semantics mirror CPython 3.14 `_abc.c` (+ _py_abc's algorithm for the
//! walk order): subclasshook first (NotImplemented falls through), then
//! direct MRO hit, then recursive registered-class walk, then recursive
//! `__subclasses__()` walk; negative cache keyed by class Value ptr and
//! invalidated by the global counter bump in register().
use crate::builtins_modules::{current_interp, marker, new_module, s};
use crate::frame::Interpreter;
use ap_obj::dict::PySet;
use ap_obj::{PyObject, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// CPython-exact register() error text.
const ERR_REGISTER: &str = "Can only register classes";
/// CPython-exact issubclass() arg-1 error text.
const ERR_ARG1: &str = "issubclass() arg 1 must be a class";

/// Per-class ABC state (CPython `_abc._abc_data` fields).
#[derive(Default)]
struct AbcData {
    /// Virtual-subclass registry (real `register()` writes only).
    registry: Vec<Value>,
    /// Positive cache (subclasshook-true / proven subclasses).
    cache: Vec<Value>,
    /// Negative cache + the invalidation counter epoch it was filled in.
    negative_cache: Vec<Value>,
    negative_cache_version: u64,
}

fn obj_ptr(v: &Value) -> usize {
    match v {
        Value::Obj(o) => std::sync::Arc::as_ptr(o).addr(),
        _ => 0,
    }
}

thread_local! {
    static INTERP_KEY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn active_key() -> usize {
    if INTERP_KEY.with(|k| k.get()) != 0 {
        return INTERP_KEY.with(|k| k.get());
    }
    crate::runtime_state::active_interp_opt()
        .map(|(k, _)| k)
        .unwrap_or(0)
}

fn state() -> &'static Mutex<HashMap<usize, AbcState>> {
    static S: OnceLock<Mutex<HashMap<usize, AbcState>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Default)]
struct AbcState {
    /// class Value ptr -> ABC state.
    classes: HashMap<usize, AbcData>,
    /// Global invalidation counter (CPython `Py_ABC_INVAL_COUNTER`).
    counter: u64,
}

fn with_state<R>(f: impl FnOnce(&mut AbcState) -> R) -> R {
    let key = active_key();
    let mut guard = state().lock().unwrap_or_else(|p| p.into_inner());
    f(guard.entry(key).or_default())
}

/// Entries of an ABC's per-interpreter row are retired at run teardown
/// (state rows are keyed by the interp address, which RECYCLES).
pub fn retire_abc_state(interp: &Arc<Interpreter>) {
    let key = crate::runtime_state::interp_state_key(interp);
    let _ = state()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&key);
    INTERP_KEY.with(|k| k.set(0));
}

/// Bind the current interpreter key (called from build_abc before any
/// state op so thread-local fallback reads never mis-key).
fn bind_interp(_i: &Interpreter) {
    let key = crate::runtime_state::interp_state_key(
        &current_interp().expect("_abc built outside a run"),
    );
    INTERP_KEY.with(|k| k.set(key));
}

/// The class-ref payload for a class Value (CPython-exact shape per arm).
fn class_ref(interp: &Interpreter, v: &Value) -> Option<Arc<ap_obj::classes::TypeObject>> {
    crate::classes::base_type_ref(interp, v).ok().flatten()
}

/// `issubclass(a, b)` structural check — the recursive walk base case.
/// Strips the metaclass `__subclasscheck__` consultation so the ABC walk
/// does not re-enter ABCMeta.__subclasscheck__'s Rust dispatcher: the
/// direct structural answer is exactly what CPython's C recursion
/// (`_abc_subclasscheck` calling `PyObject_IsSubclass`) computes.
fn direct_issubclass(interp: &Interpreter, a: &Value, b: &Value) -> Result<bool, crate::Flow> {
    let (ac, bc) = match (class_ref(interp, a), class_ref(interp, b)) {
        (Some(ac), Some(bc)) => (ac, bc),
        _ => return Ok(false),
    };
    if ac.is_subclass(&bc) {
        return Ok(true);
    }
    // A user class is never a subclass of an unrelated LEGACY type.
    if matches!(b, Value::Obj(o) if o.kind == ap_obj::ObjKind::Type)
        && matches!(a, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass)
    {
        return Ok(false);
    }
    Ok(false)
}

/// Call the target class's `__subclasshook__` (classmethod) with
/// (cls, subclass); returns None when absent, Some(false) when it
/// answered NotImplemented (the sentinel is a fresh Opaque per call).
fn call_subclasshook(
    interp: &Interpreter,
    cls_v: &Value,
    subclass: &Value,
) -> Result<Option<bool>, crate::Flow> {
    use crate::interp::attr_get_public;
    let hook = match attr_get_public(&interp.rc(), cls_v, "__subclasshook__") {
        Ok(Some(h)) => h,
        Ok(None) => return Ok(None),
        Err(f) => return Err(f),
    };
    // W112 shapes: bound method (cls pre-bound) / classmethod descriptor /
    // plain function (unbound: pass cls explicitly).
    let (fn_v, args): (Value, Vec<Value>) = match &hook {
        Value::Obj(f) if f.kind == ap_obj::ObjKind::BoundMethod => {
            (hook.clone(), vec![subclass.clone()])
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
                    .unwrap_or_else(|| hook.clone()),
                vec![cls_v.clone(), subclass.clone()],
            )
        }
        _ => (hook.clone(), vec![cls_v.clone(), subclass.clone()]),
    };
    let r = crate::interp::call_value_pub(&interp.rc(), &fn_v, &args, &[])?;
    // NotImplemented: fresh Opaque per mint; CPython compares identity to
    // the singleton, we compare the name (the 02.03b-fix posture).
    if matches!(&r, Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "NotImplemented")
    {
        return Ok(None);
    }
    Ok(Some(r.is_truthy()))
}

/// Does `cls`'s recursive `__subclasses__()` contain `subclass`?
fn subclass_walk(
    interp: &Interpreter,
    subclass: &Value,
    sub_fn: &Value,
    depth: usize,
) -> Result<bool, crate::Flow> {
    if depth == 0 {
        return Ok(false);
    }
    let kids = crate::interp::call_value_pub(&interp.rc(), sub_fn, &[], &[])?;
    let items: Vec<Value> = match &kids {
        Value::List(l) => l.items().iter().cloned().collect(),
        _ => Vec::new(),
    };
    for k in items {
        // A child that is itself an ABC (numbers.Real -> Rational ->
        // Integral) consults the child's FULL registry check — CPython's
        // issubclass(subclass, scls) recurses through ABCMeta there.
        if abc_issubclass_recursive(interp, &k, subclass)? {
            return Ok(true);
        }
        if direct_issubclass(interp, subclass, &k)? {
            return Ok(true);
        }
        // Recurse: the child class's own __subclasses__ (registered
        // children of children count in CPython's walk too).
        if let Some(k_sub) = subclasses_fn(interp, &k) {
            if subclass_walk(interp, subclass, &k_sub, depth - 1)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Name-based builtin-type relation edges (mirrors the runtime's
/// issubclass_check name table: same-name, bool->int, Timer->Thread, the
/// exception hierarchy). The synthesized builtin payloads carry no real
/// MRO edges, so the structural walk misses them; the runtime's own
/// issubclass answers these via names — the ABC walks must agree.
fn name_relation(sub: &Value, sup: &Value) -> bool {
    let (Some(have), Some(want)) = (value_class_name(sub), value_class_name(sup)) else {
        return false;
    };
    have == want
        || want == "object"
        || (have == "bool" && want == "int")
        || (have == "Timer" && want == "Thread")
        || crate::exc_hier::is_subclass(&have, &want)
}

/// The class NAME of a class value (its __name__ face).
fn value_class_name(v: &Value) -> Option<String> {
    match v {
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Type || o.kind == ap_obj::ObjKind::UserClass =>
        {
            Some(o.name.clone())
        }
        _ => None,
    }
}

/// __subclasses__ surface for the walk (bound to the class Value).
fn subclasses_fn(interp: &Interpreter, cls_v: &Value) -> Option<Value> {
    crate::interp::attr_get_public(&interp.rc(), cls_v, "__subclasses__")
        .ok()
        .flatten()
}

/// The core algorithm — CPython 3.14 `_abc_subclasscheck` (walk order per
/// _py_abc.py: hook -> MRO -> registry -> subclasses).
fn subclasscheck(
    interp: &Interpreter,
    cls_v: &Value,
    subclass: &Value,
) -> Result<Value, crate::Flow> {
    // arg-1 must be a class (CPython raises before anything else).
    if class_ref(interp, subclass).is_none() {
        return Err(crate::builtins_modules::raise("TypeError", ERR_ARG1));
    }
    let cls_tref = class_ref(interp, cls_v);
    let cls_ptr = obj_ptr(cls_v);
    // Cache probes + invalidation under one lock.
    let (cache_hit, neg_hit, counter) = with_state(|st| {
        let Some(d) = st.classes.get(&cls_ptr) else {
            return (false, false, st.counter);
        };
        let c = st.counter;
        if d.cache.iter().any(|v| obj_ptr(v) == obj_ptr(subclass)) {
            return (true, false, c);
        }
        if d.negative_cache_version == c
            && d.negative_cache
                .iter()
                .any(|v| obj_ptr(v) == obj_ptr(subclass))
        {
            return (false, true, c);
        }
        (false, false, c)
    });
    if cache_hit {
        return Ok(Value::Bool(true));
    }
    if neg_hit {
        return Ok(Value::Bool(false));
    }
    let neg_add = |v: &Value| {
        with_state(|st| {
            if let Some(d) = st.classes.get_mut(&cls_ptr) {
                d.negative_cache.push(v.clone());
            }
        });
    };
    let pos_add = |v: &Value| {
        with_state(|st| {
            if let Some(d) = st.classes.get_mut(&cls_ptr) {
                d.cache.push(v.clone());
            }
        });
    };
    // 1. __subclasshook__ precedence (a False hook beats the MRO walk).
    if let Some(ok) = call_subclasshook(interp, cls_v, subclass)? {
        if ok {
            pos_add(subclass);
            return Ok(Value::Bool(true));
        }
        neg_add(subclass);
        return Ok(Value::Bool(false));
    }
    // 2. Direct subclass (MRO hit) + name-based builtin relations.
    // The synthesized builtin payloads carry no real base edges (bool is
    // not structurally int), so mirror the runtime's name-based relation
    // set (builtins::issubclass_check semantics) in the walk.
    if let (Some(ac), Some(bc)) = (class_ref(interp, subclass), cls_tref.clone()) {
        if ac.is_subclass(&bc) || name_relation(subclass, cls_v) {
            pos_add(subclass);
            return Ok(Value::Bool(true));
        }
    }
    // 3. Recursive registry walk.
    let registry: Vec<Value> = with_state(|st| {
        st.classes
            .get(&cls_ptr)
            .map(|d| d.registry.clone())
            .unwrap_or_default()
    });
    for r in &registry {
        if direct_issubclass(interp, subclass, r)? || name_relation(subclass, r) {
            pos_add(subclass);
            return Ok(Value::Bool(true));
        }
        // Recursive issubclass(subclass, r): run the FULL check against
        // r (hook may answer; r's own registry state consulted).
        if abc_issubclass_recursive(interp, r, subclass)? {
            pos_add(subclass);
            return Ok(Value::Bool(true));
        }
    }
    // 4. Recursive __subclasses__ walk.
    if let Some(sub_fn) = subclasses_fn(interp, cls_v) {
        if subclass_walk(interp, subclass, &sub_fn, 6)? {
            pos_add(subclass);
            return Ok(Value::Bool(true));
        }
    }
    neg_add(subclass);
    Ok(Value::Bool(false))
}

/// Full recursive issubclass against a REGISTERED class (CPython calls
/// back into issubclass; a nested ABCMeta check is legal there).
fn abc_issubclass_recursive(
    interp: &Interpreter,
    r: &Value,
    subclass: &Value,
) -> Result<bool, crate::Flow> {
    // Direct MRO answer first (the common case: registered plain classes).
    if direct_issubclass(interp, subclass, r)? {
        return Ok(true);
    }
    // The registered class may itself be an ABC with its own registry.
    let r_ptr = obj_ptr(r);
    let has_state = with_state(|st| st.classes.contains_key(&r_ptr));
    if !has_state {
        return Ok(false);
    }
    match subclasscheck(interp, r, subclass)? {
        Value::Bool(b) => Ok(b),
        _ => Ok(false),
    }
}

/// `_abc_register(cls, subclass)`.
fn abc_register(
    interp: &Interpreter,
    cls_v: &Value,
    subclass: &Value,
) -> Result<Value, crate::Flow> {
    // CPython checks `PyType_Check(subclass)` BEFORE anything else.
    if class_ref(interp, subclass).is_none() {
        return Err(crate::builtins_modules::raise("TypeError", ERR_REGISTER));
    }
    if abc_issubclass_recursive(interp, cls_v, subclass)? {
        return Ok(subclass.clone()); // already a subclass
    }
    if direct_issubclass(interp, cls_v, subclass)? {
        return Err(crate::builtins_modules::raise(
            "RuntimeError",
            "Refusing to create an inheritance cycle",
        ));
    }
    let cls_ptr = obj_ptr(cls_v);
    with_state(|st| {
        let d = st.classes.entry(cls_ptr).or_default();
        d.registry.push(subclass.clone());
        d.cache.clear();
        d.negative_cache.clear();
        d.negative_cache_version = 0;
        st.counter += 1;
    });
    Ok(subclass.clone())
}

/// `_abc_init(cls)` — CPython's C `_abc_init`: seeds the registry state row
/// AND computes `__abstractmethods__` (the C-branch ABCMeta.__new__ no
/// longer does it in Python; forgetting this silently disabled abstract
/// instantiation enforcement for every ABC).
fn abc_init(interp: &Interpreter, cls: &Value) -> Result<Value, crate::Flow> {
    let cls_ptr = obj_ptr(cls);
    with_state(|st| {
        st.classes.entry(cls_ptr).or_default();
    });
    // abstracts = {names in the namespace with __isabstractmethod__} ∪
    // {inherited abstract names still abstract on cls}.
    let rc = interp.rc();
    let mut abstracts: Vec<String> = Vec::new();
    // Own namespace: CPython walks the namespace mapping passed to __new__,
    // which by _abc_init time IS the class dict.
    if let Ok(Some(cd)) = crate::interp::attr_get_public(&rc, cls, "__dict__") {
        if let Value::Dict(d) = cd {
            for (k, v) in d.items() {
                if let Value::Str(name) = &k {
                    if attr_is_abstract_method(&rc, &v)? {
                        abstracts.push(name.as_str().to_string());
                    }
                }
            }
        }
    }
    // Inherited: every base's __abstractmethods__ name whose resolution on
    // cls is still abstract.
    if let Ok(Some(bases_v)) = crate::interp::attr_get_public(&rc, cls, "__bases__") {
        let bases: Vec<Value> = match &bases_v {
            Value::Tuple(t) => t.0.to_vec(),
            Value::List(l) => l.items().iter().cloned().collect(),
            _ => Vec::new(),
        };
        for b in bases {
            let abs = match crate::interp::attr_get_public(&rc, &b, "__abstractmethods__") {
                Ok(Some(Value::Tuple(t))) => t.0.to_vec(),
                Ok(Some(v)) => match iterable_items(&v) {
                    Some(items) => items,
                    None => Vec::new(),
                },
                _ => Vec::new(),
            };
            for a in abs {
                if let Value::Str(name) = &a {
                    if abstracts.iter().any(|x| x == name.as_str()) {
                        continue;
                    }
                    let cur = crate::interp::attr_get_public(&rc, cls, name.as_str())?;
                    let still = match cur {
                        Some(v) => attr_is_abstract_method(&rc, &v)?,
                        None => false,
                    };
                    if still {
                        abstracts.push(name.as_str().to_string());
                    }
                }
            }
        }
    }
    // Dedup + sort for a deterministic frozenset repr.
    abstracts.sort();
    abstracts.dedup();
    let items: Vec<Value> = abstracts.into_iter().map(|n| s(n)).collect();
    let fs = ap_obj::dict::PySet::new();
    for it in &items {
        let _ = fs.add(it.clone());
    }
    // type.__setattr__ shape: the class-value attr set path (CPython stores
    // a frozenset; the Frozen value IS the frozenset face).
    crate::classes::attr_set_protocol(&rc, cls, "__abstractmethods__", Value::Frozen(fs))?;
    Ok(Value::None)
}

/// getattr(value, "__isabstractmethod__", False) equivalent over the attr
/// surface (functions/methods carry it in attrs; markers answer None).
fn attr_is_abstract_method(
    rc: &Arc<crate::frame::Interpreter>,
    v: &Value,
) -> Result<bool, crate::Flow> {
    match crate::interp::attr_get_public(rc, v, "__isabstractmethod__") {
        Ok(Some(x)) => Ok(x.is_truthy()),
        Ok(None) => Ok(false),
        Err(_) => Ok(false),
    }
}

/// Items of a set/frozenset/list/tuple value (inherited-abstracts reads).
fn iterable_items(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::List(l) => Some(l.items().iter().cloned().collect()),
        Value::Tuple(t) => Some(t.0.to_vec()),
        Value::Set(st) => Some(st.iter().collect()),
        _ => None,
    }
}

/// `_abc_instancecheck(cls, instance)`.
fn abc_instancecheck(
    interp: &Interpreter,
    cls_v: &Value,
    instance: &Value,
) -> Result<Value, crate::Flow> {
    // CPython: subclass = instance.__class__. Primitive subjects (3, "x",
    // 1.0) have no Obj payload — derive the class from the runtime type
    // name and resolve its interned class value.
    //
    // gh #496: the fallback must read PyObject::type_name() (the NAME-aware
    // face) for Obj subjects, not Value::type_name() (the static kind
    // table). Namespace-kind coroutine/async_generator objects answer
    // "coroutine"/"async_generator" through the name-aware face but flatten
    // to "object" in the static arm (obj_static_type_name: Namespace =>
    // "object"), so the ABC instance walk derived the object class for
    // every one of them: isinstance(coro, collections.abc.Coroutine)
    // answered False while issubclass(type(coro), Coroutine) was already
    // True (the registry/name walk sees the registered class face by name).
    let inst_cls = crate::classes::class_of_value(interp, instance).or_else(|| {
        let tn = match instance {
            Value::Obj(o) => o.type_name(),
            other => other.type_name().to_string(),
        };
        // CPython primitive __class__ names (bool IS int's subclass face —
        // the MRO walk answers the bool->int edge via the registry walk's
        // name-based fallback below).
        let name = match tn.as_str() {
            "bool" => "bool",
            other => other,
        };
        let tv = crate::builtins::interned_type(interp, name);
        crate::classes::base_type_ref(interp, &tv).ok().flatten()
    });
    match inst_cls {
        Some(ic) => {
            let icv = crate::classes::class_value_for_public(&ic);
            subclasscheck(interp, cls_v, &icv)
        }
        None => Ok(Value::Bool(false)),
    }
}

/// `get_cache_token()` — no class argument (module-level fn).
fn get_cache_token() -> Value {
    let c = with_state(|st| st.counter);
    // Counter is u64 in CPython (wraps at 2^64); practical runs stay tiny —
    // route through the smi path like the rest of the runtime.
    crate::builtins_modules::i(c as i64)
}

// ---------------------------------------------------------------------------
// Module surface + marker dispatch
// ---------------------------------------------------------------------------

/// Marker names this module dispatches.
pub fn is_abc_marker(name: &str) -> bool {
    name.starts_with("_abc.")
}

/// Dispatch `_abc.<op>` markers. Args arrive as the flat Python call args
/// (for `_abc.register` the vendored abc.py calls `_abc_register(cls, sub)`
/// UNBOUND from the class dict, so cls rides args[0]).
pub fn call_abc(op: &str, args: &[Value]) -> Option<crate::builtins_modules::BResult> {
    let interp = current_interp()?;
    Some(match op {
        "init" => {
            let cls = args.first().cloned().unwrap_or(Value::None);
            abc_init(&interp, &cls)
        }
        "register" => {
            let (cls, sub) = match (args.first(), args.get(1)) {
                (Some(c), Some(s2)) => (c.clone(), s2.clone()),
                _ => {
                    return Some(Err(crate::builtins_modules::raise(
                        "TypeError",
                        "_abc_register() missing required argument",
                    )))
                }
            };
            abc_register(&interp, &cls, &sub)
        }
        "instancecheck" => {
            let (cls, inst) = match (args.first(), args.get(1)) {
                (Some(c), Some(i)) => (c.clone(), i.clone()),
                _ => {
                    return Some(Err(crate::builtins_modules::raise(
                        "TypeError",
                        "_abc_instancecheck() missing required argument",
                    )))
                }
            };
            abc_instancecheck(&interp, &cls, &inst)
        }
        "subclasscheck" => {
            let (cls, sub) = match (args.first(), args.get(1)) {
                (Some(c), Some(s2)) => (c.clone(), s2.clone()),
                _ => {
                    return Some(Err(crate::builtins_modules::raise(
                        "TypeError",
                        "_abc_subclasscheck() missing required argument",
                    )))
                }
            };
            subclasscheck(&interp, &cls, &sub)
        }
        "get_cache_token" => Ok(get_cache_token()),
        _ => return None,
    })
}

/// Build the `_abc` module (registry entry).
#[allow(non_snake_case)] // CPython-exact module name
pub fn build_abc(interp: &Interpreter) -> Value {
    bind_interp(interp);
    let (m, ns) = new_module("_abc");
    // Marker op names: strip the CPython fn-name underscore prefix only
    // ("_abc_init" -> "init"; a blanket trim_start_matches would leave
    // "abc_init" and miss the dispatcher).
    for (name, op) in [
        ("_abc_init", "init"),
        ("_abc_register", "register"),
        ("_abc_instancecheck", "instancecheck"),
        ("_abc_subclasscheck", "subclasscheck"),
        ("_get_dump", "get_dump"),
        ("_reset_registry", "reset_registry"),
        ("_reset_caches", "reset_caches"),
    ] {
        let _ = ns.set(s(name), marker(&format!("_abc.{op}")));
    }
    // get_cache_token: CPython's _abc module exposes it as a module-level
    // function taking NO class argument.
    let _ = ns.set(s("get_cache_token"), marker("_abc.get_cache_token"));
    let _ = ns.set(s("__doc__"), s("C accelerator for abc."));
    crate::builtins_modules::finish(m, ns)
}
