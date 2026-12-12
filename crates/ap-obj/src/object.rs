//! The generic heap-object escape hatch (`Value::Obj`) for the v0 executor.
//!
//! The plain `Value` arms cover immutable builtin data. Everything the
//! tier-0 executor allocates that has *identity* (functions, bound methods,
//! type objects, modules, ranges, slices, iterators, generators, exception
//! instances) lives behind `PyObject`: a type tag + interior-mutable state.
//!
//! Semantics by design:
//! - **eq / hash are IDENTITY-based** (CPython's default object protocol):
//!   two distinct function objects are never equal, a function is hashable,
//!   an exception instance is hashable (default `object.__hash__`).
//! - **truthy by default** (`object.__bool__` absent → True).
//! - attributes resolve through the executor's attr surface (`attrs` map for
//!   instance-shaped objects; method dispatch on the type tag happens in
//!   ap-run, which owns the method tables).
//!
//! 02.03 (classes/protocols) replaces the tag dispatch with real type
//! objects + MRO + descriptors; the payload kinds stay.
//!
//! NOT here: GC. `Gc<T>` is the `Arc` placeholder (02.04); reference cycles
//! through closures/generators leak until then — documented v0 divergence.

use crate::int::Gc;
use crate::value::Value;
use std::sync::{Arc, Mutex, RwLock, Weak};

/// What kind of object this is. The executor matches on this to dispatch
/// calls/methods; the tag also names the type (`type(v).__name__`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjKind {
    /// A user-defined (or builtin-named) function object: holds its IR body
    /// indirectly through the executor's function table, keyed by `FnId`.
    Function,
    /// A bound method: function + receiver value.
    BoundMethod,
    /// A builtin function implemented in Rust (print, len, ...).
    BuiltinFn,
    /// A type object (`int`, `str`, a user class stub). Holds just a name;
    /// the executor resolves constructor behavior from the name.
    Type,
    /// A module object (the `sys` stub in v0).
    Module,
    /// `range` object: start/stop/step ints; iterable, hashable, reversible.
    Range,
    /// A materialized `slice` object (`slice(1, 10, 2)` / as subscript arg).
    SliceObj,
    /// An iterator handle; state keyed in the executor's iterator table.
    Iterator,
    /// A generator: suspended frame + resumable state machine.
    Generator,
    /// An exception INSTANCE (`ValueError("x")`): class name + args tuple +
    /// traceback slot (filled as it propagates).
    Exception,
    /// `sys.flags`-style inert namespace bags (v0 sys stub internals).
    Namespace,
    /// `sys.version_info`-style named tuple (indexable + named access).
    NamedTuple,
    /// A class defined by a v0 program (02.03 replaces with real types).
    /// 02.02 only needs it to exist so `class` statements can fail with the
    /// right diagnostic after binding, and `__len__`/`__bool__`/`__str__`/
    /// `__repr__` dunder protocols (V048/V050/V066/V012 f-string conv) work.
    UserClass,
    /// An instance of a UserClass.
    UserInstance,
    /// A classmethod/staticmethod/property descriptor wrapper (v0 minimal).
    Descriptor,
    /// Any other singleton the executor needs an identity for.
    Opaque,
}

/// Interior state of a generic object. Which fields are meaningful depends
/// on [`ObjKind`]; unused fields stay default.
pub struct PyObject {
    pub kind: ObjKind,
    /// Class-1 (gh #327): post-mint taxonomy override — 0 = none (report
    /// `kind`), 1 = report builtin_function_or_method. Exists because Gc is
    /// Arc (kind itself is immutable post-mint) and C-accel module faces are
    /// re-kinded AFTER the vendored def executes (importer.rs
    /// C_ACCEL_FACES). The call path is unaffected; only type_name reads it.
    pub kind_override: std::sync::atomic::AtomicU8,
    /// Type/name string (function name, class name, module name, `<lambda>`).
    pub name: String,
    /// For Function: index into the executor's function table.
    pub fn_id: Option<u32>,
    /// For BoundMethod: the receiver.
    pub self_value: Mutex<Option<Value>>,
    /// For BoundMethod/BuiltinFn: the underlying callable.
    pub func: Mutex<Option<Value>>,
    /// For Range: (start, stop, step) ints. For NamedTuple: field names.
    pub ints: Mutex<Vec<i64>>,
    /// For SliceObj: (lower, upper, step) as Values.
    pub slice_parts: Mutex<Vec<Value>>,
    /// Attribute namespace (UserInstance, Module, Namespace, UserClass
    /// method tables). Identity map by string key; last write wins.
    pub attrs: Mutex<Gc<crate::dict::PyDict>>,
    /// For Exception: the args tuple (str(exc) renders per S-06-7).
    pub args: Mutex<Vec<Value>>,
    /// For Exception: `__cause__` / `__context__` handles (chaining).
    pub cause: Mutex<Option<Value>>,
    pub context: Mutex<Option<Value>>,
    /// For UserClass: which dunders are defined (name -> fn Value).
    pub dunders: Mutex<crate::dict::PyDict>,
    /// For Generator: executor-resumable state (opaque handle id).
    pub gen_id: Mutex<Option<u64>>,
    /// For Namespace (sys.float_info etc.): printable repr override.
    pub repr_text: Mutex<Option<String>>,
    /// For Module: exported names dict (lazy attribute reads).
    pub module_ns: Mutex<Option<std::sync::Arc<crate::dict::PyDict>>>,
    /// For Function: executor-side closure state slot (defining-frame id
    /// in the interpreter's frame table; the executor owns the typing).
    pub closure_slot: Mutex<Option<u64>>,
    /// For Function: default argument values, evaluated at DEF time.
    pub defaults: Mutex<Vec<Value>>,
    /// For UserClass: the class payload (TypeObject: MRO, dict, flags).
    /// Strong handle — the TypeObject never points back at the PyObject.
    pub class_ref: RwLock<Option<Arc<crate::classes::TypeObject>>>,
    /// For UserInstance: a WEAK back-pointer to the instance's class
    /// payload (the strong handle lives on the class PyObject; instances
    /// must not keep their class's payload alive solo — no cycles).
    pub type_ref: RwLock<Option<Weak<crate::classes::TypeObject>>>,
    /// For Descriptor: which descriptor kind ("property"/"classmethod"/
    /// "staticmethod"/"member").
    pub descr_kind: Mutex<Option<String>>,
    /// For BoundMethod: the class whose dict the function was found in
    /// (zero-arg super() start-class, S-03-17/18).
    pub method_owner: Mutex<Option<std::sync::Weak<crate::classes::TypeObject>>>,
    /// gh #365 F2 (W5): typed native payload slot for builtin objects that
    /// carry opaque Rust state (the hashlib live-hasher cores). Lives and
    /// dies with the object — no side tables, no address-keyed maps, no
    /// reference cycles (the payload must NOT hold a strong Gc back to this
    /// object; Weak handles are the contract). None on every other object.
    pub native_state: Mutex<Option<Box<dyn std::any::Any + Send + Sync>>>,
}

impl Drop for PyObject {
    /// G12 (bughunt 2026-11-28): announce the object's death to the C-API layer
    /// so its side tables (a FromSpec instance's C payload block and parked
    /// runtime Value, both keyed by this address) are released. Without this
    /// every extension instance leaked tp_basicsize bytes plus one parked Value
    /// forever. `self as *const _` IS the address Gc::as_ptr reports (the Arc
    /// payload), i.e. exactly the key the side tables use. With no hook
    /// installed (pure value-layer tests) this is one atomic load.
    fn drop(&mut self) {
        crate::gc_gate::notify_free(self as *const PyObject as usize);
    }
}

impl PyObject {
    pub fn new(kind: ObjKind, name: impl Into<String>) -> Gc<PyObject> {
        let o = Gc::new(PyObject {
            kind,
            kind_override: std::sync::atomic::AtomicU8::new(0),
            name: name.into(),
            fn_id: None,
            self_value: Mutex::new(None),
            func: Mutex::new(None),
            ints: Mutex::new(Vec::new()),
            slice_parts: Mutex::new(Vec::new()),
            attrs: Mutex::new(Gc::new(crate::dict::PyDict::new_unregistered())),
            args: Mutex::new(Vec::new()),
            cause: Mutex::new(None),
            context: Mutex::new(None),
            dunders: Mutex::new(crate::dict::PyDict::new_unregistered()),
            gen_id: Mutex::new(None),
            repr_text: Mutex::new(None),
            module_ns: Mutex::new(None),
            closure_slot: Mutex::new(None),
            defaults: Mutex::new(Vec::new()),
            class_ref: RwLock::new(None),
            type_ref: RwLock::new(None),
            descr_kind: Mutex::new(None),
            method_owner: Mutex::new(None),
            native_state: Mutex::new(None),
        });
        crate::gc_gate::gc_register_pub(&Value::Obj(o.clone()));
        o
    }

    /// Constructor with the receiver preset (bound methods).
    pub fn with_self(kind: ObjKind, name: impl Into<String>, self_value: Value) -> Gc<PyObject> {
        let o = PyObject::new(kind, name);
        *o.self_value.lock().unwrap_or_else(|p| p.into_inner()) = Some(self_value);
        o
    }

    /// Constructor with a fn id preset (function objects).
    pub fn with_fn_id(kind: ObjKind, name: impl Into<String>, fn_id: u32) -> Gc<PyObject> {
        let o = Gc::new(PyObject {
            kind,
            kind_override: std::sync::atomic::AtomicU8::new(0),
            name: name.into(),
            fn_id: Some(fn_id),
            self_value: Mutex::new(None),
            func: Mutex::new(None),
            ints: Mutex::new(Vec::new()),
            slice_parts: Mutex::new(Vec::new()),
            attrs: Mutex::new(Gc::new(crate::dict::PyDict::new_unregistered())),
            args: Mutex::new(Vec::new()),
            cause: Mutex::new(None),
            context: Mutex::new(None),
            dunders: Mutex::new(crate::dict::PyDict::new_unregistered()),
            gen_id: Mutex::new(None),
            repr_text: Mutex::new(None),
            module_ns: Mutex::new(None),
            closure_slot: Mutex::new(None),
            defaults: Mutex::new(Vec::new()),
            class_ref: RwLock::new(None),
            type_ref: RwLock::new(None),
            descr_kind: Mutex::new(None),
            method_owner: Mutex::new(None),
            native_state: Mutex::new(None),
        });
        crate::gc_gate::gc_register_pub(&Value::Obj(o.clone()));
        o
    }

    /// The Python type name this object reports (`type(v).__name__`).
    pub fn type_name(&self) -> String {
        // gh #318/#319/#292/#304/#325 fleet: C-level module functions
        // (cfunc1 markers AND Python functions stamped `__ap_cfunc__` by
        // vendored stdlib face-fixups) type as builtin_function_or_method
        // everywhere the generic name is consulted. Functions stamped
        // `__ap_mwrapper__` (inspect slot-wrapper getset face) answer
        // method-wrapper. PYTHON functions without a stamp keep "function".
        if matches!(self.kind, ObjKind::Function | ObjKind::BuiltinFn) {
            let attrs = self.attrs.lock().unwrap_or_else(|p| p.into_inner());
            if attrs.get_str("__ap_cfunc__").is_some() {
                return "builtin_function_or_method".to_string();
            }
            if attrs.get_str("__ap_mwrapper__").is_some() {
                return "method-wrapper".to_string();
            }
        }
        // Class-1 (gh #327): a post-mint taxonomy override wins — the
        // C-accel face flip (importer.rs C_ACCEL_FACES) re-kinds vendored
        // def callables to builtin_function_or_method without touching
        // the (immutable-through-Arc) kind field.
        if self
            .kind_override
            .load(std::sync::atomic::Ordering::Relaxed)
            == 1
        {
            return "builtin_function_or_method".to_string();
        }
        if self
            .kind_override
            .load(std::sync::atomic::Ordering::Relaxed)
            == 2
        {
            // Class-1 (gh #327): a C-backed marker re-exported where CPython
            // exposes a pure-Python def (collections.namedtuple is `def
            // namedtuple(...)` in 3.14; functools/sched re-export it) must
            // report `function` although the callable face is a marker.
            return "function".to_string();
        }
        match self.kind {
            // Class-1 kind taxonomy split (gh #327): CPython reports
            // builtin_function_or_method for C callables (`type(math.sqrt)
            // is types.BuiltinFunctionType`) while Python-level defs stay
            // `function`. BoundMethod follows the underlying callable:
            // bound of a builtin (func slot None or a BuiltinFn marker)
            // reports builtin_function_or_method (`type(''.join)`), bound
            // of a user def stays `method`.
            ObjKind::BuiltinFn => {
                // gh #348 deep band: the PEP 649 __annotate__ markers are
                // real functions (CPython synthesizes a def) — the generic
                // BuiltinFn name answers builtin_function_or_method.
                if self.name == "__ap_fn_annotate__" || self.name == "__ap_mod_annotate__" {
                    return "function".to_string();
                }
                "builtin_function_or_method".to_string()
            }
            ObjKind::BoundMethod => {
                // gh #286: re.Pattern methods are CPython method_descriptors
                // — their BOUND face reports `builtin_method` (unlike plain
                // builtin methods like ''.join, which report
                // builtin_function_or_method). The runtime's Pattern bound
                // markers are name-keyed "re.Pattern.<m>".
                if self.name.starts_with("re.Pattern.") {
                    return "builtin_method".to_string();
                }
                let builtin_bound =
                    match self.func.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
                        Some(crate::value::Value::Obj(f)) => f.kind == ObjKind::BuiltinFn,
                        // Receiver-less native placeholder (method-surface mint
                        // with no func slot): CPython's bound C method shape.
                        // A bound of a non-Obj value can't be a user def.
                        None => true,
                        _ => false,
                    };
                if builtin_bound {
                    "builtin_function_or_method".to_string()
                } else {
                    "method".to_string()
                }
            }
            ObjKind::Function => "function".to_string(),
            ObjKind::Type | ObjKind::UserClass => "type".to_string(),
            ObjKind::Module => "module".to_string(),
            ObjKind::Range => "range".to_string(),
            ObjKind::SliceObj => "slice".to_string(),
            ObjKind::Iterator => "iterator".to_string(),
            ObjKind::Generator => "generator".to_string(),
            ObjKind::Exception => self.name.clone(),
            ObjKind::Namespace => self.name.clone(),
            ObjKind::NamedTuple => self.name.clone(),
            ObjKind::UserInstance => self.name.clone(),
            ObjKind::Descriptor => self.name.clone(),
            ObjKind::Opaque if self.name == "JSONDecoder" || self.name == "JSONEncoder" => {
                // gh #382 residual 1 (gh #327 class 3 prior art 4d1285ef):
                // _default_decoder/_default_encoder are INSTANCES of the C
                // classes — type(x).__name__ is the class name, not `object`
                // (the generic Opaque fallback).
                self.name.clone()
            }
            ObjKind::Opaque => "object".to_string(),
        }
    }

    /// The CPython `__qualname__` of a callable object when one is known:
    /// class-body defs carry `<Class>.<name>` in `attrs["__qualname__"]`
    /// (stamped by the class-creation paths in ap-run — issue #55 wants the
    /// qualifier derived from existing state, no new field), otherwise the
    /// bare `name`. A nested def has no qualname attr yet — the remaining
    /// code-object-qualname gap tracked on #55.
    fn repr_qualname(&self) -> String {
        self.attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&crate::value::Value::Str(crate::PyString::new(
                "__qualname__",
            )))
            .and_then(|v| match v {
                crate::value::Value::Str(s) => Some(s.as_str().to_string()),
                _ => None,
            })
            .unwrap_or_else(|| self.name.clone())
    }

    /// Default-object-protocol repr: `<module.Class object at 0x…>` for
    /// instances, `<function 'f'>`-style for callables. Addresses are
    /// UNSPECIFIED (C-24) — corpus masks them (V066 splits at ' at 0x').
    pub fn default_repr(&self, ptr: usize) -> String {
        // Explicit repr_text (native markers, T2 union surfaces) wins at
        // EVERY layer so container/print reprs agree with builtin repr().
        if let Some(t) = &*self.repr_text.lock().unwrap_or_else(|p| p.into_inner()) {
            return t.clone();
        }
        // collections.deque: render from live state at REPR time (D-fix
        // 2026-11-06). The old eager path re-rendered the full repr after
        // every mutation — O(n) per append/popleft, O(n²) for drain loops
        // (ast.walk's deque.popleft-heavy BFS at 6401 nodes/walk spent
        // seconds in repr rendering alone). Lazy keeps repr() semantics
        // identical while mutations become O(1)-ish.
        if self.kind == ObjKind::Opaque && self.name == "deque" {
            let items = self
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&crate::value::Value::Str(crate::PyString::new("<items>")))
                .unwrap_or(Value::None);
            let maxlen = self
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&crate::value::Value::Str(crate::PyString::new("<maxlen>")))
                .unwrap_or(Value::None);
            let mut out = String::from("deque([");
            let mut active = std::collections::HashSet::new();
            if let crate::value::Value::List(l) = &items {
                for (i, item) in l.items().iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    item.fmt_repr(&mut out, &mut active);
                }
            }
            out.push(']');
            if let crate::value::Value::Int(n) = &maxlen {
                out.push_str(&format!(", maxlen={}", n.to_i64().unwrap_or(0)));
            }
            out.push(')');
            return out;
        }
        // gh #223: select.kevent renders from LIVE attrs at repr time (the
        // ctor keeps repr_text in sync too; a Python-level `ev.ident = 2`
        // lands in attrs, so the lazy read here stays correct after any
        // mutation). Matches CPython kevent_repr byte-exactly: ident/filter
        // decimal, flags/fflags/data/udata unsigned hex.
        if self.kind == ObjKind::Opaque && self.name == "select.kevent" {
            let get = |k: &str| -> i64 {
                self.attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&crate::value::Value::Str(crate::PyString::new(k)))
                    .and_then(|v| match v {
                        crate::value::Value::Int(n) => n.to_i64(),
                        crate::value::Value::Bool(b) => Some(b as i64),
                        _ => None,
                    })
                    .unwrap_or(0)
            };
            let ident = get("ident");
            let filter = get("filter");
            let flags = get("flags") as u16 as u64;
            let fflags = get("fflags") as u32 as u64;
            let data = get("data") as u64;
            let udata = get("udata") as u64;
            return format!(
                "<select.kevent ident={ident} filter={filter} flags=0x{flags:x} fflags=0x{fflags:x} data=0x{data:x} udata=0x{udata:x}>"
            );
        }
        // L05 (memperf wave M2): dict views (dict_keys/dict_values/
        // dict_items) render LAZILY at repr time from their live state —
        // the factory no longer eagerly reprs every element at construction.
        // Output matches the old eager form exactly: kind([e1, e2, ...]).
        if self.kind == ObjKind::Opaque
            && matches!(
                self.name.as_str(),
                "dict_keys" | "dict_values" | "dict_items"
            )
        {
            let mut out = String::from(self.name.as_str());
            out.push_str("([");
            let mut active = std::collections::HashSet::new();
            let mut first = true;
            // Live <dict> back-pointer wins over a creation <payload>.
            // OBJ-M5 (bughunt 2026-12-01): the first `self.attrs` guard used
            // to live to the end of the full `let items = ... .unwrap_or_else(
            // || self.attrs.lock() ...)` statement, so the payload FALLBACK
            // re-locked the SAME non-reentrant Mutex while it was held —
            // a self-deadlock (latent: the only <payload>-only creator is
            // dead code today). Split into two statements so the first guard
            // DROPS before the fallback lock is taken. Mirrors the fix in
            // hash.rs.
            let dict_pairs = {
                let attrs = self.attrs.lock().unwrap_or_else(|p| p.into_inner());
                attrs
                    .get(&crate::value::Value::Str(crate::PyString::new("<dict>")))
                    .and_then(|v| match v {
                        crate::value::Value::Dict(d) => Some(d.items()),
                        _ => None,
                    })
            };
            let items = dict_pairs
                .map(|pairs| -> Vec<crate::value::Value> {
                    match self.name.as_str() {
                        "dict_keys" => pairs.into_iter().map(|(k, _)| k).collect(),
                        "dict_values" => pairs.into_iter().map(|(_, v)| v).collect(),
                        _ => pairs
                            .into_iter()
                            .map(|(k, v)| {
                                crate::value::Value::Tuple(std::sync::Arc::new(
                                    crate::value::Tuple(vec![k, v]),
                                ))
                            })
                            .collect(),
                    }
                })
                .unwrap_or_else(|| {
                    self.attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&crate::value::Value::Str(crate::PyString::new("<payload>")))
                        .and_then(|v| match v {
                            crate::value::Value::List(l) => Some(l.items().to_vec()),
                            _ => None,
                        })
                        .unwrap_or_default()
                });
            for item in &items {
                if !first {
                    out.push_str(", ");
                }
                first = false;
                item.fmt_repr(&mut out, &mut active);
            }
            out.push_str("])");
            return out;
        }
        // Plan 10 S2 slice 2: PyCapsule renders from live state at REPR
        // time (`<capsule object "n" at 0x...>` / NULL name → `NULL`
        // unquoted, probed CPython 3.14.7). Address-bearing on both
        // runtimes — differential drivers pin the prefix and strip
        // addresses (the memoryview <memory at 0x> posture).
        if self.kind == ObjKind::Opaque && self.name == "PyCapsule" {
            let name = self
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&crate::value::Value::Str(crate::PyString::new("<name>")))
                .map(|v| match v {
                    crate::value::Value::Str(n) => Some(n.as_str().to_string()),
                    _ => None,
                })
                .unwrap_or(None);
            return match name {
                Some(n) => format!("<capsule object \"{}\" at 0x{:x}>", n, ptr),
                None => format!("<capsule object NULL at 0x{:x}>", ptr),
            };
        }
        match self.kind {
            // gh #275: compile() products render CPython's code-object repr
            // `<code object {co_name} at 0x.., file "{co_filename}", line
            // {co_firstlineno}>` (attrs carried by the <code> marker mint).
            ObjKind::Namespace if self.name == "<code>" => {
                let a = self.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let get_str = |k: &str| -> String {
                    match a.get(&crate::value::Value::Str(crate::PyString::new(k))) {
                        Some(crate::value::Value::Str(v)) => v.as_str().to_string(),
                        _ => String::new(),
                    }
                };
                let line = match a.get(&crate::value::Value::Str(crate::PyString::new(
                    "co_firstlineno",
                ))) {
                    Some(crate::value::Value::Int(n)) => n.to_i64().unwrap_or(1),
                    _ => 1,
                };
                format!(
                    "<code object {} at 0x{:x}, file \"{}\", line {}>",
                    get_str("co_name"),
                    ptr,
                    get_str("co_filename"),
                    line
                )
            }
            ObjKind::UserInstance => {
                format!(
                    "<{}.{} object at 0x{:x}>",
                    crate::MODULE_NAME,
                    self.name,
                    ptr
                )
            }
            // Class objects: <class 'name'> (S-03-04; c001 __bases__ repr).
            ObjKind::UserClass => format!("<class '{}'>", self.name),
            // Builtin type objects repr like classes too (CPython repr(int)
            // is <class 'int'>; T2 gate finding 3: union __args__ render).
            ObjKind::Type => format!("<class '{}'>", self.name),
            // CPython module_repr (issue #49): `<module 'NAME' from 'FILE'>`
            // for a file-backed module (the dotted name, so a package
            // submodule shows its own name and file), `(built-in)` when the
            // live namespace carries no usable `__file__` (native modules
            // seed it as None — new_module), and the CPython
            // `(namespace) from [...]` shape for a namespace package (no
            // file, `__path__` present). Read LIVE from the module ns: the
            // importer shares it with the execution frame, so it is the
            // source of truth (a module object never carries a stale copy).
            ObjKind::Module => {
                let ns = self
                    .module_ns
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .cloned();
                let file = ns
                    .as_ref()
                    .and_then(|d| d.get_str("__file__"))
                    .and_then(|v| match v {
                        crate::value::Value::Str(s) => Some(s.as_str().to_string()),
                        _ => None,
                    });
                match file {
                    Some(f) => format!("<module '{}' from '{}'>", self.name, f),
                    None => {
                        let path = ns.as_ref().and_then(|d| d.get_str("__path__"));
                        match path {
                            Some(p) => {
                                let mut out = String::new();
                                let mut active = std::collections::HashSet::new();
                                p.fmt_repr(&mut out, &mut active);
                                format!("<module '{}' (namespace) from {}>", self.name, out)
                            }
                            // CPython: `<module 'sys' (built-in)>`.
                            None => format!("<module '{}' (built-in)>", self.name),
                        }
                    }
                }
            }
            // Class-1 (gh #327): C callables repr CPython's
            // `<built-in function NAME>` (bare last path component —
            // repr(math.sqrt) is `<built-in function sqrt>`); the old
            // default fell through to the obj-at-0x form. Marker reprs
            // parked in repr_text (operator faces, class factories) still
            // win at the top of this fn.
            ObjKind::BuiltinFn => {
                // gh #348 deep band: the PEP 649 __annotate__ markers repr
                // as real functions (<function __annotate__ at 0x...>) —
                // CPython synthesizes a def.
                if self.name == "__ap_fn_annotate__" || self.name == "__ap_mod_annotate__" {
                    return format!("<function __annotate__ at 0x{:x}>", ptr);
                }
                let bare = self.name.rsplit('.').next().unwrap_or(&self.name);
                format!("<built-in function {bare}>")
            }
            // CPython: `<function QUALNAME at 0x...>` — class-qualified for a
            // method (`A.m`, issue #55 residual 3). The qualname comes from
            // the existing `attrs["__qualname__"]` the class-creation paths
            // stamp on every undotted function in the class namespace
            // (classes.rs exec_class_def), so no new field is needed; a
            // nested def (no qualname attr) keeps the bare name — the
            // remaining code-object-qualname gap reported on #55.
            ObjKind::Function => {
                format!("<function {} at 0x{:x}>", self.repr_qualname(), ptr)
            }
            // CPython: a bound of a USER def is `<bound method QUALNAME of
            // RECEIVER-REPR>` (issue #55 residual 2); a bound of a BUILTIN
            // (func slot None or a BuiltinFn marker) is
            // `<built-in method NAME of RECEIVER-REPR>`. The qualname rides
            // the underlying Function (the `func` slot bind_function copies
            // — same Gc, same attrs); the receiver renders through its own
            // repr, recursively. Both the method address (in the receiver
            // repr) and the receiver address are live pointers, so pins mask
            // `0x...` and two live receivers still print differently.
            ObjKind::BoundMethod => {
                let func_builtin =
                    match self.func.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
                        Some(crate::value::Value::Obj(f)) => f.kind == ObjKind::BuiltinFn,
                        None => true,
                        // Bound of a non-Obj value: not a user def either.
                        _ => true,
                    };
                let qual = match self.func.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
                    Some(crate::value::Value::Obj(f)) => f.repr_qualname(),
                    _ => self.name.clone(),
                };
                if func_builtin {
                    let bare = self.name.rsplit('.').next().unwrap_or(&self.name);
                    let recv = self
                        .self_value
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clone();
                    return match recv {
                        Some(crate::value::Value::Obj(r)) => format!(
                            "<built-in method {bare} of {}>",
                            r.default_repr(crate::value::addr_of(&r))
                        ),
                        Some(other) => {
                            let mut out = String::new();
                            let mut active = std::collections::HashSet::new();
                            other.fmt_repr(&mut out, &mut active);
                            format!("<built-in method {bare} of {out}>")
                        }
                        None => format!("<built-in method {bare}>"),
                    };
                }
                // Snapshot the receiver OUT of the lock before recursing:
                // the receiver's repr may reach back into this object.
                let recv = self
                    .self_value
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                match recv {
                    Some(crate::value::Value::Obj(r)) => {
                        format!(
                            "<bound method {} of {}>",
                            qual,
                            r.default_repr(crate::value::addr_of(&r))
                        )
                    }
                    Some(other) => {
                        let mut out = String::new();
                        let mut active = std::collections::HashSet::new();
                        other.fmt_repr(&mut out, &mut active);
                        format!("<bound method {} of {}>", qual, out)
                    }
                    // Receiver-less (native placeholder with no binding):
                    // keep the generic shape rather than fabricate one.
                    None => format!("<{} object at 0x{:x}>", self.name, ptr),
                }
            }
            // gh #316 face: C-function face markers render CPython's
            // `<built-in function NAME>`; the struct.Struct class-face
            // marker renders the qualified class repr.
            ObjKind::BuiltinFn if self.name.starts_with("__ap_cfn__.") => {
                let bare = self
                    .name
                    .rsplit_once('.')
                    .map(|(_, b)| b)
                    .unwrap_or(&self.name);
                format!("<built-in function {bare}>")
            }
            ObjKind::BuiltinFn if self.name == "struct.Struct" => {
                "<class '_struct.Struct'>".to_string()
            }
            _ => format!("<{} object at 0x{:x}>", self.name, ptr),
        }
    }
}

impl std::fmt::Debug for PyObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PyObject({:?}, {})", self.kind, self.name)
    }
}
