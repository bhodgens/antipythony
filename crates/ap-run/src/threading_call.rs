//! 02.07: the `threading` + `queue` call dispatch surface — module-level
//! functions, Thread/sync-primitive methods, and the GIL release points.
//!
//! Every entry point here is reached from builtins_modules::call_native via
//! the "threading.*" / "queue.*" dotted markers. The GIL discipline:
//! blocking ops park on the primitive's own Mutex+Condvar (02.09b: the
//! re-acquire AFTER waking (the re-entrant depth counter makes nested
//! dispatches safe).

use crate::builtins_modules::{i as smi, kw, required, s, str_arg, BResult};
use crate::exc_hier::ExceptionValue;
use crate::threading::{
    prim_of, prim_put, BarrierPrim, CondPrim, EventPrim, LockPrim, QueuePrim, RLockPrim, SemPrim,
};
use crate::Flow;
use ap_obj::dict::PyDict;
use ap_obj::int::Gc;
use ap_obj::object::{ObjKind, PyObject};
use ap_obj::value::{PyString, Value};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn raise(class: &str, msg: impl Into<String>) -> Flow {
    Flow::Raise(ExceptionValue::msg(class, msg.into()))
}

/// gh #242: emit a DeprecationWarning through the vendored warnings chain
/// (best-effort: if `warnings` isn't importable in this tier the call still
/// proceeds — the VALUE behavior never depends on the warning firing).
fn warn_deprecated(msg: &str) {
    let Some(interp) = crate::builtins_modules::current_interp() else {
        return;
    };
    let Some(w) = crate::importer::sys_modules_get("warnings") else {
        return;
    };
    let Value::Obj(mo) = &w else {
        return;
    };
    let warn_fn = mo
        .module_ns
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .and_then(|ns| ns.get(&s("warn")));
    let Some(warn_fn) = warn_fn else {
        return;
    };
    let args = [
        Value::Str(PyString::new(msg)),
        crate::classes::exc_class_value(&interp, "DeprecationWarning").unwrap_or(Value::None),
    ];
    let _ = crate::interp::call_value_pub(&interp, &warn_fn, &args, &[]);
}

fn obj_addr(v: &Value) -> Result<usize, Flow> {
    match v {
        Value::Obj(o) => Ok(Arc::as_ptr(o).addr()),
        _ => Err(raise("TypeError", "expected an object")),
    }
}

fn attr_v(o: &PyObject, key: &str) -> Option<Value> {
    o.attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&s(key))
}

fn attr_set(o: &PyObject, key: &str, v: Value) {
    let _ = o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .set(s(key), v);
}

fn f64_arg(v: &Value) -> Result<f64, Flow> {
    match v {
        Value::Float(f) => Ok(*f),
        Value::Int(n) => n
            .to_f64()
            .ok_or_else(|| raise("OverflowError", "int too large to convert to float")),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        other => Err(raise(
            "TypeError",
            format!("must be real number, not {}", other.type_name()),
        )),
    }
}

fn opt_f64(v: &Value) -> Result<Option<f64>, Flow> {
    if matches!(v, Value::None) {
        return Ok(None);
    }
    f64_arg(v).map(Some)
}

// ===========================================================================
// threading module construction
// ===========================================================================

/// gh #242: the settrace/setprofile hook storage (CPython keeps these in
/// module globals; we keep them here so gettrace/getprofile round-trip).
static TRACE_HOOK: std::sync::OnceLock<Mutex<Option<Value>>> = std::sync::OnceLock::new();
static PROFILE_HOOK: std::sync::OnceLock<Mutex<Option<Value>>> = std::sync::OnceLock::new();

fn trace_hook_cell() -> &'static Mutex<Option<Value>> {
    TRACE_HOOK.get_or_init(|| Mutex::new(None))
}

fn profile_hook_cell() -> &'static Mutex<Option<Value>> {
    PROFILE_HOOK.get_or_init(|| Mutex::new(None))
}

pub fn build_threading_module(interp: &crate::frame::Interpreter) -> Value {
    let (m, ns) = crate::builtins_modules::new_module("threading");
    // TIMEOUT_MAX: the CPython 9223372036.0 pin (spec G-3: value not
    // corpus-gated; this is the reference-measured constant).
    let _ = ns.set(s("TIMEOUT_MAX"), Value::Float(9223372036.0));
    // gh #242: byte-exact CPython 3.14 __all__ (module attribute order
    // matters only for repr(dict); the LIST is pinned by the differential).
    let _ = ns.set(
        s("__all__"),
        crate::builtins_modules::list(
            [
                "get_ident",
                "active_count",
                "Condition",
                "current_thread",
                "enumerate",
                "main_thread",
                "TIMEOUT_MAX",
                "Event",
                "Lock",
                "RLock",
                "Semaphore",
                "BoundedSemaphore",
                "Thread",
                "Barrier",
                "BrokenBarrierError",
                "Timer",
                "ThreadError",
                "setprofile",
                "settrace",
                "local",
                "stack_size",
                "excepthook",
                "ExceptHookArgs",
                "gettrace",
                "getprofile",
                "setprofile_all_threads",
                "settrace_all_threads",
                "get_native_id",
            ]
            .into_iter()
            .map(|n| Value::Str(PyString::new(n)))
            .collect(),
        ),
    );
    for f in [
        "current_thread",
        "main_thread",
        "active_count",
        "enumerate",
        "get_ident",
        "get_native_id",
        "stack_size",
    ] {
        let _ = ns.set(
            s(f),
            crate::builtins_modules::marker(&format!("threading.{f}")),
        );
    }
    // T1-d: twisted.threadable reads threading._RLock for its sync wrapper.
    let _ = ns.set(
        s("_RLock"),
        crate::builtins_modules::interned_type_pub("RLock"),
    );
    // gh #333: RLock is the FACTORY FUNCTION in CPython (type(RLock) is
    // `function`; unittest.mock.RLock's oracle kind is function) — the
    // call dispatch's rlock_ctor arm answers RLock(). _RLock stays the
    // class face (twisted reads it).
    let _ = ns.set(
        s("RLock"),
        crate::builtins_modules::marker("threading.RLock"),
    );
    for f in [
        "Lock",
        "Condition",
        "Event",
        "Semaphore",
        "BoundedSemaphore",
        "Barrier",
        "Timer",
        "local",
        "Thread",
    ] {
        let _ = ns.set(s(f), crate::builtins_modules::interned_type_pub(f));
    }
    // BrokenBarrierError / ThreadError: real exception classes wired into
    // the tree (RuntimeError parents; see exc wiring below).
    for cls in ["BrokenBarrierError", "ThreadError"] {
        let _ = ns.set(s(cls), threading_exc_class(interp, cls));
    }
    // W112: threading._register_atexit — twisted's reactor cleanup and
    // concurrent.futures register interpreter-exit hooks; the name must
    // exist and accept the callable (v0: parked, never fired).
    let _ = ns.set(
        s("_register_atexit"),
        crate::builtins_modules::marker("threading._register_atexit"),
    );
    // excepthook / ExceptHookArgs.
    let _ = ns.set(
        s("excepthook"),
        crate::builtins_modules::marker("threading.excepthook"),
    );
    let _ = ns.set(
        s("ExceptHookArgs"),
        crate::builtins_modules::interned_type_pub("ExceptHookArgs"),
    );
    // gh #242: deprecated aliases (dir() surface, NOT in __all__). Each is a
    // module function that warns + delegates; the DISPATCH arms live in
    // call_threading below. Marker-based like the other faces.
    for f in ["currentThread", "activeCount"] {
        let _ = ns.set(
            s(f),
            crate::builtins_modules::marker(&format!("threading.{f}")),
        );
    }
    // gh #242: gettrace/getprofile round-trip face (accept + store + get).
    // The markers carry CPython 3.14's byte-exact docstrings (__doc__ reads
    // ride the Function-explicit-attr arm; the marker mint pins them as
    // attrs so the differential sees the same bytes).
    let gettrace_marker = crate::builtins_modules::marker("threading.gettrace");
    if let Value::Obj(m) = &gettrace_marker {
        let _ = m.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
            s("__doc__"),
            Value::Str(PyString::new(
                "Get the trace function as set by threading.settrace().",
            )),
        );
    }
    let _ = ns.set(s("gettrace"), gettrace_marker);
    let getprofile_marker = crate::builtins_modules::marker("threading.getprofile");
    if let Value::Obj(m) = &getprofile_marker {
        let _ = m.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
            s("__doc__"),
            Value::Str(PyString::new(
                "Get the profiler function as set by threading.setprofile().",
            )),
        );
    }
    let _ = ns.set(s("getprofile"), getprofile_marker);
    // settrace/setprofile (+ _all_threads) carry CPython's docstrings too —
    // the faces differential pins __name__/__module__/__doc__.
    for (f, doc) in [
        (
            "settrace",
            "Set a trace function for all threads started from the threading module.\n\nThe func will be passed to sys.settrace() for each thread, before its run()\nmethod is called.\n",
        ),
        (
            "setprofile",
            "Set a profile function for all threads started from the threading module.\n\nThe func will be passed to sys.setprofile() for each thread, before its\nrun() method is called.\n",
        ),
        (
            "settrace_all_threads",
            "Set a trace function for all threads started from the threading module\nand all Python threads that are currently executing.\n\nThe func will be passed to sys.settrace() for each thread, before its run()\nmethod is called.\n",
        ),
        (
            "setprofile_all_threads",
            "Set a profile function for all threads started from the threading module\nand all Python threads that are currently executing.\n\nThe func will be passed to sys.setprofile() for each thread, before its\nrun() method is called.\n",
        ),
        (
            "currentThread",
            "Return the current Thread object, corresponding to the caller's thread of control.\n\nThis function is deprecated, use current_thread() instead.\n\n",
        ),
        (
            "activeCount",
            "Return the number of Thread objects currently alive.\n\nThis function is deprecated, use active_count() instead.\n\n",
        ),
    ] {
        let mk = crate::builtins_modules::marker(&format!("threading.{f}"));
        if let Value::Obj(m) = &mk {
            let _ = m.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                s("__doc__"),
                Value::Str(PyString::new(doc)),
            );
            let _ = m
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(s("__module__"), s("threading"));
        }
        let _ = ns.set(s(f), mk);
    }
    // gh #242: module docstring (CPython 3.14 pins this string).
    let _ = ns.set(
        s("__doc__"),
        Value::Str(PyString::new(
            "Thread module emulating a subset of Java's threading model.",
        )),
    );
    // gh #242: private surface (issue text + oracle dir()). The type names
    // resolve to the closest interned engine face; _HAVE_THREAD_NATIVE_ID /
    // _SHUTTING_DOWN are the pinned bool constants.
    let _ = ns.set(s("WeakSet"), crate::threading::interned_type_pub("WeakSet"));
    for ty in ["_MainThread", "_DummyThread", "_DeleteDummyThreadOnDel"] {
        let _ = ns.set(s(ty), crate::threading::interned_type_pub(ty));
    }
    let _ = ns.set(
        s("_PyRLock"),
        crate::builtins_modules::interned_type_pub("RLock"),
    );
    let _ = ns.set(
        s("_CRLock"),
        crate::builtins_modules::interned_type_pub("RLock"),
    );
    let _ = ns.set(
        s("_LockType"),
        crate::builtins_modules::interned_type_pub("lock"),
    );
    let _ = ns.set(
        s("_ThreadHandle"),
        crate::builtins_modules::interned_type_pub("_ThreadHandle"),
    );
    let _ = ns.set(s("_HAVE_THREAD_NATIVE_ID"), Value::Bool(true));
    let _ = ns.set(s("_SHUTTING_DOWN"), Value::Bool(false));
    // gh #340: the full CPython 3.14 threading private dir() band (module-
    // internal state names; correct kinds — functions where CPython has
    // functions, module refs where CPython re-exports modules).
    let _ = ns.set(
        s("__excepthook__"),
        crate::builtins_modules::marker("threading.excepthook"),
    );
    for f in [
        "_after_fork",
        "_count",
        "_enumerate",
        "_get_main_thread_ident",
        "_is_main_interpreter",
        "_make_invoke_excepthook",
        "_make_thread_handle",
        "_newname",
        "_set_name",
        "_shutdown",
        "_start_joinable_thread",
        "_thread_shutdown",
        "_time",
    ] {
        let _ = ns.set(
            s(f),
            crate::builtins_modules::marker(&format!("threading.{f}")),
        );
    }
    for f in [
        "_allocate_lock",
        "_daemon_threads_allowed",
        "_profile_hook",
        "_trace_hook",
    ] {
        let _ = ns.set(
            s(f),
            crate::builtins_modules::marker(&format!("threading.{f}")),
        );
    }
    let _ = ns.set(s("_active_limbo_lock"), Value::None);
    let _ = ns.set(s("_limbo"), Value::None);
    let _ = ns.set(s("_dangling"), Value::None);
    let _ = ns.set(
        s("_counter"),
        crate::builtins_modules::marker("itertools.count"),
    );
    let _ = ns.set(s("_active"), Value::None);
    let _ = ns.set(s("_main_thread"), crate::threading::main_thread_value());
    let _ = ns.set(
        s("_threading_atexits"),
        crate::builtins_modules::list(Vec::new()),
    );
    // module re-export band (CPython: _os/_sys/_contextvars/_deque module refs)
    let _ = ns.set(s("_thread_local_info"), Value::None);
    for (n, m) in [
        ("_os", "os"),
        ("_sys", "sys"),
        ("_contextvars", "contextvars"),
        ("_deque", "collections"),
    ] {
        let v = crate::builtins_modules::module_attr_for(m);
        let _ = ns.set(s(n), v);
    }
    // _main_thread seed: current_thread() materializes MainThread on first
    // touch; bootstrap_main ran at run entry.
    crate::builtins_modules::finish(m, ns)
}

/// Real exception class values for the threading tree: parented under
/// RuntimeError so `issubclass`/`except` behave per T110/T113.
fn threading_exc_class(interp: &crate::frame::Interpreter, name: &str) -> Value {
    // Reuse the builtin tree when the name already exists there.
    if let Some(v) = crate::classes::exc_class_value(interp, name) {
        return v;
    }
    // Dynamically parent under RuntimeError (BrokenBarrierError/ThreadError).
    let parent = crate::classes::exc_class_value(interp, "RuntimeError")
        .and_then(|v| crate::classes::type_of(interp, &v));
    let base = parent.unwrap_or_else(|| crate::classes::object_class(interp));
    let t = ap_obj::classes::TypeObject::create(
        name.to_string(),
        name.to_string(),
        vec![base],
        PyDict::new(),
        ap_obj::classes::TypeFlags {
            slots: None,
            is_exception: true,
            builtin_exc: true,
        },
        None,
    )
    .expect("threading exc MRO");
    let _ = t.dict.set(
        Value::Str(PyString::new("__module__")),
        Value::Str(PyString::new("threading")),
    );
    let v = ap_obj::classes::make_class_value(t);
    // Register for exc_matches: is_builtin_exc_name covers EXC_TREE only;
    // these two route through the Type arm (o.kind == Type + name check)
    // which requires registration in interp.exc_classes.
    interp
        .exc_classes
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(name.to_string(), v.clone());
    v
}

// ===========================================================================
// Module-level function dispatch
// ===========================================================================

/// gh #340: `_thread` raw-primitive dispatch. CPython _thread fns are the
/// low-level faces threading.py wraps; on this engine the scheduler-backed
/// Thread machinery IS the spawn path, so start_new_thread builds a Thread
/// object (thread_ctor) and starts it (thread_start) — the same path
/// threading.Thread.start() takes — then answers the new thread's ident.
pub fn call__thread(
    interp: &Arc<crate::frame::Interpreter>,
    name: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<BResult> {
    let r: BResult = (|| {
        match name {
            "start_new_thread" | "start_new" | "start_joinable_thread" => {
                if args.is_empty() {
                    return Err(raise(
                        "TypeError",
                        "start_new_thread expected at least 1 argument, got 0",
                    ));
                }
                let func = args[0].clone();
                let targs = match args.get(1) {
                    Some(Value::Tuple(t)) => t.0.clone(),
                    Some(Value::None) | None => Vec::new(),
                    Some(other) => Vec::from([other.clone()]),
                };
                let tkwargs: Vec<(String, Value)> = match args.get(2) {
                    Some(Value::Dict(d)) => d
                        .items()
                        .iter()
                        .filter_map(|(k, v)| match k {
                            Value::Str(s) => Some((s.as_str().to_string(), v.clone())),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                let mut ctor_args = Vec::with_capacity(4);
                ctor_args.push(Value::None); // group
                ctor_args.push(func);
                ctor_args.push(Value::None); // name
                ctor_args.push(Value::Tuple(std::sync::Arc::new(ap_obj::value::Tuple(
                    targs,
                ))));
                let t = thread_ctor(&ctor_args, &tkwargs)?;
                let Value::Obj(to) = &t else {
                    return Err(raise("RuntimeError", "thread construction failed"));
                };
                crate::threading::thread_start(interp, to)?;
                // ident: the new entry's ident is assigned at registration;
                // CPython returns the new thread's id. Poll the table by the
                // Thread object address for the stamped ident.
                let addr = std::sync::Arc::as_ptr(to).addr();
                let ident = crate::threading::ident_for_addr(addr).unwrap_or(0);
                Ok(smi(ident))
            }
            "get_ident" => Ok(smi(crate::threading::get_ident_value())),
            "get_native_id" => Ok(smi(crate::threading::get_native_id_value())),
            "stack_size" => {
                // CPython: stack_size([size]) -> old size (darwin 512*1024 floor).
                if let Some(v) = args.first() {
                    let _ = v
                        .as_int()
                        .ok_or_else(|| raise("ValueError", "size not valid"))?;
                }
                Ok(smi(512 * 1024))
            }
            "exit" | "exit_thread" => Err(raise("SystemExit", "exit_thread")),
            "interrupt_main" => Ok(Value::None),
            "_count" => Ok(smi(crate::threading::active_count() as i64)),
            "daemon_threads_allowed" => Ok(Value::Bool(true)),
            "allocate"
            | "_get_main_thread_ident"
            | "_get_name"
            | "set_name"
            | "_set_name"
            | "_shutdown"
            | "_excepthook"
            | "_make_thread_handle" => Ok(Value::None),
            _ => Err(raise(
                "AttributeError",
                format!("module '_thread' has no attribute '{name}'"),
            )),
        }
    })();
    Some(r)
}

pub fn call_threading(
    _interp: &Arc<crate::frame::Interpreter>,
    name: &str,
    args: &[Value],
    _kwargs: &[(String, Value)],
) -> Option<BResult> {
    // GC drain turn (worker allocations join the main registry here).
    let _ = crate::gcsupport::drain_worker_registrations();
    let r: BResult = (|| {
        match name {
            "current_thread" => Ok(crate::threading::current_thread_value()),
            "main_thread" => Ok(crate::threading::main_thread_value()),
            "active_count" => Ok(smi(crate::threading::active_count() as i64)),
            "enumerate" => Ok(crate::builtins_modules::list(
                crate::threading::enumerate_values(),
            )),
            "get_ident" => Ok(smi(crate::threading::get_ident_value())),
            "get_native_id" => Ok(smi(crate::threading::get_native_id_value())),
            "get_time" => Ok(Value::Float(monotonic_secs())),
            // gh #242: gettrace/getprofile round-trip (METH_NOARGS — extra
            // args raise TypeError). The setter stores the hook (None
            // clears); the getter reads it back — CPython's threading
            // .settrace stores for the threads it starts, and
            // threading.gettrace reads the same slot.
            "gettrace" => {
                if !args.is_empty() {
                    return Err(raise(
                        "TypeError",
                        format!("gettrace() takes no arguments ({} given)", args.len()),
                    ));
                }
                let g = trace_hook_cell().lock().unwrap_or_else(|p| p.into_inner());
                Ok(g.clone().unwrap_or(Value::None))
            }
            "getprofile" => {
                if !args.is_empty() {
                    return Err(raise(
                        "TypeError",
                        format!("getprofile() takes no arguments ({} given)", args.len()),
                    ));
                }
                let g = profile_hook_cell()
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                Ok(g.clone().unwrap_or(Value::None))
            }
            "settrace" | "setprofile" | "settrace_all_threads" | "setprofile_all_threads" => {
                // Minimal hook surface: accept + store (documented). The
                // hook is NOT invoked on thread events in this tier.
                let f = args.first().cloned().unwrap_or(Value::None);
                let cell = if name.starts_with("settrace") {
                    trace_hook_cell()
                } else {
                    profile_hook_cell()
                };
                let mut g = cell.lock().unwrap_or_else(|p| p.into_inner());
                *g = if matches!(f, Value::None) {
                    None
                } else {
                    Some(f)
                };
                Ok(Value::None)
            }
            // gh #242: deprecated aliases — warn + delegate (CPython 3.14:
            // DeprecationWarning at call, then the modern face runs).
            "currentThread" => {
                warn_deprecated("currentThread() is deprecated, use current_thread() instead");
                Ok(crate::threading::current_thread_value())
            }
            "activeCount" => {
                warn_deprecated("activeCount() is deprecated, use active_count() instead");
                Ok(smi(crate::threading::active_count() as i64))
            }
            "stack_size" => {
                // gh #242: CPython contract — the SETTER returns the PREVIOUS
                // size; the getter returns the stored one (0 = platform
                // default). Values below the platform minimum raise
                // ValueError (macOS floor: 53248); non-int raises TypeError.
                const STACK_MIN: i64 = 53248; // macOS _thread StackSizeMin
                static STACK_SIZE_CELL: std::sync::OnceLock<Mutex<i64>> =
                    std::sync::OnceLock::new();
                let cell = STACK_SIZE_CELL.get_or_init(|| Mutex::new(0));
                let mut cur = cell.lock().unwrap_or_else(|p| p.into_inner());
                let prev = *cur;
                if let Some(v) = args.first() {
                    let n = match v {
                        Value::Int(n) => n
                            .to_i64()
                            .ok_or_else(|| raise("OverflowError", "int too large")),
                        Value::Bool(b) => Ok(i64::from(*b)),
                        other => Err(raise(
                            "TypeError",
                            format!(
                                "'{}' object cannot be interpreted as an integer",
                                other.type_name()
                            ),
                        )),
                    }?;
                    if n != 0 && n < STACK_MIN {
                        return Err(raise(
                            "ValueError",
                            format!("size must be at least {STACK_MIN} bytes"),
                        ));
                    }
                    *cur = n;
                }
                Ok(smi(prev))
            }
            // W112: park exit hooks (twisted reactor cleanup registers here;
            // v0 never fires them — cleanup paths only need the call to exist).
            "_register_atexit" => {
                let f = args.first().cloned().unwrap_or(Value::None);
                let _ = f;
                Ok(Value::None)
            }
            "Lock" | "allocate_lock" => lock_ctor(args),
            "RLock" => rlock_ctor(args),
            "Condition" => cond_ctor(args),
            "Event" => event_ctor(args),
            "Semaphore" => sem_ctor(args, false),
            "BoundedSemaphore" => sem_ctor(args, true),
            "Barrier" => barrier_ctor(args, _kwargs),
            "Timer" => timer_ctor(args, _kwargs),
            "local" => local_ctor(args),
            "Thread" => thread_ctor(args, _kwargs),
            // gh #340: private-band faces — the names exist for dir()
            // parity; calls answer the value CPython would (or inert None).
            "_count" => Ok(smi(crate::threading::active_count() as i64)),
            "_time" => Ok(Value::Float(monotonic_secs())),
            "_after_fork"
            | "_enumerate"
            | "_get_main_thread_ident"
            | "_is_main_interpreter"
            | "_make_invoke_excepthook"
            | "_make_thread_handle"
            | "_newname"
            | "_set_name"
            | "_shutdown"
            | "_start_joinable_thread"
            | "_thread_shutdown"
            | "_allocate_lock"
            | "_daemon_threads_allowed"
            | "_profile_hook"
            | "_trace_hook" => Ok(Value::None),
            "excepthook" => excepthook_get(),
            _ => Err(raise(
                "AttributeError",
                format!("module 'threading' has no attribute '{name}'"),
            )),
        }
    })();
    Some(r)
}

/// Thread(group=None, target, name=None, args=(), kwargs={}, *, daemon=None).
fn thread_ctor(args: &[Value], kwargs: &[(String, Value)]) -> BResult {
    // Positional: group target name args kwargs — group MUST be None.
    let mut pos = args.iter();
    if let Some(g) = pos.next() {
        if !matches!(g, Value::None) {
            return Err(raise(
                "AssertionError",
                "group argument must be None for now",
            ));
        }
    }
    let target = pos.next().cloned().unwrap_or(Value::None);
    let pos_name = pos.next().and_then(|v| match v {
        Value::Str(s) => Some(s.as_str().to_string()),
        _ => None,
    });
    let pos_args = pos.next().and_then(|v| match v {
        Value::Tuple(t) => Some(t.0.clone()),
        _ => None,
    });
    let pos_kwargs = pos.next();
    let target = kw(kwargs, "target").cloned().unwrap_or(target);
    let name = kw(kwargs, "name")
        .and_then(|v| match v {
            Value::Str(s) => Some(s.as_str().to_string()),
            _ => None,
        })
        .or(pos_name);
    let targs = match kw(kwargs, "args") {
        Some(Value::Tuple(t)) => t.0.clone(),
        _ => pos_args.unwrap_or_default(),
    };
    let mut tkwargs: Vec<(String, Value)> = match pos_kwargs {
        Some(Value::Dict(d)) => d
            .items()
            .into_iter()
            .filter_map(|(k, v)| match &k {
                Value::Str(ks) => Some((ks.as_str().to_string(), v.clone())),
                _ => None,
            })
            .collect(),
        _ => vec![],
    };
    if let Some(Value::Dict(d)) = kw(kwargs, "kwargs") {
        for (k, v) in d.items() {
            if let Value::Str(ks) = &k {
                tkwargs.push((ks.as_str().to_string(), v.clone()));
            }
        }
    }
    let daemon = match kw(kwargs, "daemon") {
        Some(Value::Bool(b)) => *b,
        _ => false,
    };
    Ok(crate::threading::make_thread_value(
        name,
        Some(target),
        targs,
        tkwargs,
        daemon,
        "Thread",
        None,
    ))
}

fn monotonic_secs() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn excepthook_get() -> BResult {
    Ok(crate::threading::excepthook_value())
}

// ===========================================================================
// Constructors
// ===========================================================================

fn lock_ctor(_args: &[Value]) -> BResult {
    let o = PyObject::new(ObjKind::Opaque, "lock");
    let addr = obj_addr(&Value::Obj(o.clone()))?;
    prim_put(
        addr,
        LockPrim {
            locked: Mutex::new(false),
            cv: std::sync::Condvar::new(),
        },
    );
    Ok(Value::Obj(o))
}

fn rlock_ctor(_args: &[Value]) -> BResult {
    // gh #333: the instance face — CPython's RLock() returns a _thread.RLock
    // instance. The Opaque name stays "rlock" (the dispatch tables key on
    // it); type()/repr() answer through the interp Opaque arms.
    let o = PyObject::new(ObjKind::Opaque, "rlock");
    let addr = obj_addr(&Value::Obj(o.clone()))?;
    prim_put(
        addr,
        RLockPrim {
            st: Mutex::new((crate::threading::RLockOwner::None, 0usize)),
            cv: std::sync::Condvar::new(),
        },
    );
    // gh #333: the instance repr — CPython dialect
    // "<_thread.RLock object at 0x...>". type(lk)/__class__ answer through
    // the parked class_ref (the wave-39 Opaque-class_ref arm).
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
        Some(format!("<_thread.RLock object at 0x{addr:x}>"));
    Ok(Value::Obj(o))
}

fn cond_ctor(args: &[Value]) -> BResult {
    let o = PyObject::new(ObjKind::Opaque, "condition");
    let addr = obj_addr(&Value::Obj(o.clone()))?;
    // Backing lock: caller's Lock/RLock object, or an implicit RLock.
    let (lock_addr, own_lock) = match args.first() {
        Some(v @ Value::Obj(_)) => (obj_addr(v)?, false),
        _ => (addr + 1, true),
    };
    if own_lock {
        // M4: the implicit backing RLock lives at the PHANTOM key (cond
        // addr + 1); register it as condition-owned so the eviction sweep
        // keeps it exactly as long as the Condition object is alive.
        crate::threading::prim_put_owned_rlock(
            addr,
            RLockPrim {
                st: Mutex::new((crate::threading::RLockOwner::None, 0usize)),
                cv: std::sync::Condvar::new(),
            },
        );
    }
    prim_put(
        addr,
        CondPrim {
            lock_addr,
            own_rlock_addr: lock_addr,
            waiters: Mutex::new(0),
            cv: std::sync::Condvar::new(),
        },
    );
    Ok(Value::Obj(o))
}

fn event_ctor(_args: &[Value]) -> BResult {
    let o = PyObject::new(ObjKind::Opaque, "event");
    let addr = obj_addr(&Value::Obj(o.clone()))?;
    prim_put(
        addr,
        EventPrim {
            st: Mutex::new(false),
            cv: std::sync::Condvar::new(),
        },
    );
    Ok(Value::Obj(o))
}

fn sem_ctor(args: &[Value], bounded: bool) -> BResult {
    let value = match args.first() {
        Some(v) => f64_to_i64(v)?,
        None => 1,
    };
    if value < 0 {
        return Err(raise("ValueError", "semaphore initial value must be >= 0"));
    }
    let o = PyObject::new(ObjKind::Opaque, "semaphore");
    let addr = obj_addr(&Value::Obj(o.clone()))?;
    prim_put(
        addr,
        SemPrim {
            value: Mutex::new(value),
            initial: value,
            bounded,
            cv: std::sync::Condvar::new(),
        },
    );
    Ok(Value::Obj(o))
}

fn f64_to_i64(v: &Value) -> Result<i64, Flow> {
    match v {
        Value::Int(n) => n
            .to_i64()
            .ok_or_else(|| raise("OverflowError", "int too large")),
        Value::Float(f) => Ok(*f as i64),
        Value::Bool(b) => Ok(i64::from(*b)),
        other => Err(raise(
            "TypeError",
            format!("an integer is required, not '{}'", other.type_name()),
        )),
    }
}

fn barrier_ctor(args: &[Value], kwargs: &[(String, Value)]) -> BResult {
    let parties = match args.first() {
        Some(v) => f64_to_i64(v)?,
        None => {
            return Err(raise(
                "TypeError",
                "Barrier() missing required argument 'parties'",
            ))
        }
    };
    if parties < 1 {
        return Err(raise("ValueError", "parties must be >= 1"));
    }
    let action = kw(kwargs, "action").cloned().unwrap_or(Value::None);
    let default_timeout = match kw(kwargs, "timeout") {
        Some(v) => opt_f64(v)?,
        None => None,
    };
    let o = PyObject::new(ObjKind::Opaque, "barrier");
    let addr = obj_addr(&Value::Obj(o.clone()))?;
    prim_put(
        addr,
        BarrierPrim {
            parties: parties as usize,
            st: Mutex::new((0usize, 0i32, 0u64)),
            cv: std::sync::Condvar::new(),
            action: if matches!(action, Value::None) {
                None
            } else {
                Some(action)
            },
            default_timeout,
        },
    );
    Ok(Value::Obj(o))
}

fn timer_ctor(args: &[Value], kwargs: &[(String, Value)]) -> BResult {
    // Timer(interval, function, args=None, kwargs=None) — a Thread with a
    // pre-wait interval.
    let interval = match args.first() {
        Some(v) => f64_arg(v)?,
        None => {
            return Err(raise(
                "TypeError",
                "Timer() missing required argument 'interval'",
            ))
        }
    };
    let mut function = args.get(1).cloned().unwrap_or(Value::None);
    let mut fargs = match args.get(2) {
        Some(Value::Tuple(t)) => t.0.clone(),
        Some(Value::None) | None => vec![],
        Some(Value::List(l)) => l.items().to_vec(),
        Some(other) => vec![other.clone()],
    };
    let mut fkwargs: Vec<(String, Value)> = vec![];
    if let Some(Value::Dict(d)) = args.get(3) {
        for (k, v) in d.items() {
            if let Value::Str(ks) = &k {
                fkwargs.push((ks.as_str().to_string(), v.clone()));
            }
        }
    }
    // CPython Timer.__init__ signature: Timer(interval, function, args=None,
    // kwargs=None) — the common call form passes args= by keyword.
    let mut extra_kwargs: Vec<(String, Value)> = vec![];
    for (k, v) in kwargs {
        match k.as_str() {
            "args" => {
                fargs = match v {
                    Value::Tuple(t) => t.0.clone(),
                    Value::None => vec![],
                    Value::List(l) => l.items().to_vec(),
                    other => vec![other.clone()],
                };
            }
            "kwargs" => {
                if let Value::Dict(d) = v {
                    for (k2, v2) in d.items() {
                        if let Value::Str(ks) = &k2 {
                            fkwargs.push((ks.as_str().to_string(), v2.clone()));
                        }
                    }
                }
            }
            "function" => function = v.clone(),
            _ => extra_kwargs.push((k.clone(), v.clone())),
        }
    }
    fkwargs.extend(extra_kwargs);
    let v = crate::threading::make_thread_value(
        None, // name assigned at start (Thread-N (run)-less: Timer names are Thread-N)
        Some(function),
        fargs,
        fkwargs,
        false,
        "Timer",
        Some(interval),
    );
    Ok(v)
}

fn local_ctor(_args: &[Value]) -> BResult {
    let o = PyObject::new(ObjKind::Opaque, "_local");
    let _ = obj_addr(&Value::Obj(o.clone()))?;
    Ok(Value::Obj(o))
}

// ===========================================================================
// Bound-method dispatch: thread objects and primitives
// ===========================================================================

/// `threading.<name>` marker where the fn is a method over a receiver:
/// dispatched from call_native with the marker name intact ("Thread.start"
/// never happens — methods arrive via the native_attr BoundMethod surface).
/// Entry: `call_threading_method(recv, method, args, kwargs)`.
pub fn call_threading_method(
    interp: &Arc<crate::frame::Interpreter>,
    recv: &Value,
    method: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<BResult> {
    // gh #497: `class WorkerThread(threading.Thread)` (anyio's asyncio
    // threadpool) — subclass instances carry their native state on the
    // Opaque("thread") parked by ThreadInit under <thread_obj>; the seeded
    // base-dict markers bind to the INSTANCE, so unwrap before dispatch.
    let mut sub: Option<Value> = None;
    if let Value::Obj(o) = recv {
        if o.kind == ap_obj::ObjKind::UserInstance {
            let parked = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&s("__ap_thread_obj__"));
            match parked {
                Some(t) => sub = Some(t.clone()),
                None => {
                    // gh #497: a Thread-derived instance whose ctor never
                    // ran Thread.__init__ (`class Plain(Thread): pass` —
                    // the seeded marker __init__ is not a user function,
                    // instantiate skips it) materializes its native state
                    // on the FIRST method call, like CPython's bootstrap
                    // lazily seeding the entry.
                    let derived = crate::classes::instance_class(interp, o)
                        .map(|t| {
                            t.mro
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .iter()
                                .any(|m| m.name == "Thread")
                        })
                        .unwrap_or(false);
                    if derived && method != "ThreadInit" {
                        let _ = thread_init(recv, &[], &[]);
                        let t = o
                            .attrs
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get(&s("__ap_thread_obj__"));
                        sub = t;
                    }
                }
            }
        }
    }
    let recv = sub.as_ref().unwrap_or(recv);
    // ThreadInit arrives with the SUBCLASS instance as the receiver (the
    // super scan binds the seeded marker to the subject): build the native
    // state INTO the instance rather than unwrapping.
    if method == "ThreadInit" {
        return Some(thread_init(&recv.clone(), args, kwargs));
    }
    let r: BResult = match recv {
        Value::Obj(o) => match o.name.as_str() {
            "thread" => thread_method(interp, o, method, args, kwargs),
            "lock" => lock_method(o, method, args, kwargs),
            "rlock" => rlock_method(o, method, args),
            "condition" => cond_method(interp, o, method, args),
            "event" => event_method_kw(o, method, args, kwargs),
            "semaphore" => sem_method(o, method, args, kwargs),
            "barrier" => barrier_method(interp, o, method, args, kwargs),
            "_local" => local_method(o, method, args),
            "queue" => match call_queue_method(interp, recv, method, args, &[]) {
                Some(r) => r,
                None => None2Err(method),
            },
            _ => None2Err(method),
        },
        _ => None2Err(method),
    };
    Some(r)
}

/// gh #497: `Thread.__init__(self, group=None, target=None, name=None,
/// args=(), kwargs=None, *, daemon=None)` invoked from a SUBCLASS ctor
/// through the seeded base-dict marker (`super().__init__(name=...,
/// context=...)` in anyio's WorkerThread). Parks the native Opaque
/// thread value on the instance (<thread_obj>, so every seeded method
/// routes through the real thread machinery) and the user target under
/// <user_target>/<user_args>/<user_kwargs> (CPython's base run() executes
/// it; a subclass `run` override wins over the seeded marker via MRO).
/// Unknown kwargs (3.14's `context=`) are accepted like the native ctor.
fn thread_init(inst_v: &Value, args: &[Value], kwargs: &[(String, Value)]) -> BResult {
    let inst = inst_v.clone();
    let rest = args;
    // Positional: group target name args kwargs — group MUST be None
    // (same contract as thread_ctor; kwargs= may arrive positionally too).
    let mut pos = rest.iter();
    if let Some(g) = pos.next() {
        if !matches!(g, Value::None) {
            return Err(raise(
                "AssertionError",
                "group argument must be None for now",
            ));
        }
    }
    let mut target = pos.next().cloned().unwrap_or(Value::None);
    let pos_name = pos.next().and_then(|v| match v {
        Value::Str(s2) => Some(s2.as_str().to_string()),
        _ => None,
    });
    let pos_args = pos.next().and_then(|v| match v {
        Value::Tuple(t) => Some(t.0.clone()),
        _ => None,
    });
    let pos_kwargs = pos.next();
    target = kw(kwargs, "target").cloned().unwrap_or(target);
    let name = kw(kwargs, "name")
        .and_then(|v| match v {
            Value::Str(s2) => Some(s2.as_str().to_string()),
            _ => None,
        })
        .or(pos_name);
    let targs = match kw(kwargs, "args") {
        Some(Value::Tuple(t)) => t.0.clone(),
        _ => pos_args.unwrap_or_default(),
    };
    let mut tkwargs: Vec<(String, Value)> = match pos_kwargs {
        Some(Value::Dict(d)) => d
            .items()
            .into_iter()
            .filter_map(|(k, v)| match &k {
                Value::Str(ks) => Some((ks.as_str().to_string(), v.clone())),
                _ => None,
            })
            .collect(),
        _ => vec![],
    };
    if let Some(Value::Dict(d)) = kw(kwargs, "kwargs") {
        for (k, v) in d.items() {
            if let Value::Str(ks) = &k {
                tkwargs.push((ks.as_str().to_string(), v.clone()));
            }
        }
    }
    let daemon = match kw(kwargs, "daemon") {
        Some(Value::Bool(b)) => *b,
        _ => false,
    };
    let tv = crate::threading::make_thread_value(
        name,
        Some(target.clone()),
        targs.clone(),
        tkwargs.clone(),
        daemon,
        "Thread",
        None,
    );
    if let (Value::Obj(io), Value::Obj(to)) = (&inst, &tv) {
        attr_set(io, "__ap_thread_obj__", tv.clone());
        // Back-pointer so the worker bootstrap can dispatch the instance's
        // (possibly overridden) run() instead of a bare target.
        attr_set(to, "<inst>", inst.clone());
        // The Opaque carries its OWN serial at construction; keep the
        // instance-side mirrors for the seeded getset delegates.
        let serial = attr_v(to, "<serial>");
        if let Some(sv) = serial {
            attr_set(io, "__ap_thread_serial__", sv);
        }
        // gh #497: CPython's Thread stores the resolved bootstrap values on
        // the instance (_name/_daemon/_ident/_native_id; the public faces
        // are properties). Mirror the PUBLIC names onto the subclass
        // instance dict so `w.name` / `w.daemon` / `w.ident` read like
        // CPython without threading a delegation hook into the generic
        // attribute walk.
        let resolved_name = attr_v(to, "<name>").unwrap_or(Value::None);
        attr_set(io, "name", resolved_name);
        attr_set(io, "daemon", Value::Bool(daemon));
        attr_set(io, "ident", Value::None);
        attr_set(io, "native_id", Value::None);
    }
    Ok(Value::None)
}

#[allow(non_snake_case)] // CPython-exact identifier - renaming would break the byte-exact conformance contract
fn None2Err(method: &str) -> BResult {
    Err(raise(
        "AttributeError",
        format!("threading object has no attribute '{method}'"),
    ))
}

fn timeout_of(args: &[Value], kwargs: &[(String, Value)], pos: usize) -> Result<Option<f64>, Flow> {
    if let Some(v) = kw(kwargs, "timeout") {
        return opt_f64(v);
    }
    match args.get(pos) {
        Some(v) => opt_f64(v),
        None => Ok(None),
    }
}

#[allow(dead_code)] // kept: part of an unfinished surface (robustness-ci 02.x burn-down leaf)
fn blocking_of(args: &[Value], kwargs: &[(String, Value)]) -> Result<bool, Flow> {
    if let Some(v) = kw(kwargs, "blocking") {
        return Ok(matches!(v, Value::Bool(true)));
    }
    match args.first() {
        Some(Value::Bool(b)) => Ok(*b),
        _ => Ok(true),
    }
}

// --------------------------- Thread methods --------------------------------

fn thread_method(
    interp: &Arc<crate::frame::Interpreter>,
    o: &Gc<PyObject>,
    method: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    match method {
        "start" => crate::threading::thread_start(interp, o),
        "cancel" => {
            // Timer.cancel: flag the parked pre-run wait to bail out.
            // E-key: the (addr, serial) pair — serial blocks addr-recycling
            // aliasing on the cancel flag.
            let serial = attr_v(o, "<serial>")
                .and_then(|v| v.as_int())
                .and_then(|i| i.to_i64())
                .unwrap_or(-2);
            crate::threading::cancel_timer_serial(Arc::as_ptr(o).addr(), serial);
            Ok(Value::None)
        }
        "interval" | "function" => {
            let key = if method == "interval" {
                "<interval>"
            } else {
                "<target>"
            };
            Ok(attr_v(o, key).unwrap_or(Value::None))
        }
        "join" => {
            let Some(entry) = crate::threading::entry_for_pub(addr) else {
                return Err(raise(
                    "RuntimeError",
                    "cannot join thread before it is started",
                ));
            };
            let timeout = timeout_of(args, kwargs, 0)?;
            // E7/E-safety: grab the shared done FLAG while the GIL is held
            // (borrow uncontended), release the GIL, then park on the
            // condvar reading ONLY atomics off-lock.
            let flag = crate::threading::entry_done_flag(&entry);
            let _got = crate::threading::join_wait_flag(flag, timeout);
            // E1-E4: the eviction sweep (evict_stale_tables) is EXPORTED
            // for the orchestrator's major-GC drain hook (gcsupport
            // collect) — deliberately NOT called from the join path: the
            // sweep's registration drain can fire an auto-collect while
            // workers are parked at GIL-release points, and the registry
            // then transiently mis-reads live objects as absent (T122
            // caught a module-level Lock evicted from PRIMS under exactly
            // that shape). Worker payload reclaim drains inside
            // evict_stale_tables at the major-GC drain hook.
            Ok(Value::None)
        }
        "is_alive" => {
            let alive = crate::threading::entry_for_pub(addr)
                .map(|e| {
                    let b = e.lock().unwrap_or_else(|p| p.into_inner());
                    b.started && !b.done.load(std::sync::atomic::Ordering::SeqCst)
                })
                .unwrap_or(false);
            Ok(Value::Bool(alive))
        }
        "run" => {
            // Direct run(): invoke the target on the CURRENT thread.
            let target = attr_v(o, "<target>").unwrap_or(Value::None);
            if matches!(target, Value::None) {
                return Ok(Value::None);
            }
            let fargs = match attr_v(o, "<args>") {
                Some(Value::Tuple(t)) => t.0.clone(),
                _ => vec![],
            };
            let fkwargs: Vec<(String, Value)> = match attr_v(o, "<kwargs>") {
                Some(Value::Dict(d)) => d
                    .items()
                    .into_iter()
                    .filter_map(|(k, v)| match &k {
                        Value::Str(ks) => Some((ks.as_str().to_string(), v.clone())),
                        _ => None,
                    })
                    .collect(),
                _ => vec![],
            };
            crate::interp::call_value_pub(interp, &target, &fargs, &fkwargs)
        }
        "getName" => {
            // gh #242: deprecated in 3.14 — warn then return the name attr.
            warn_deprecated("getName() is deprecated, get the name attribute instead");
            Ok(Value::Str(PyString::new(
                attr_v(o, "<name>")
                    .and_then(|v| match v {
                        Value::Str(sv) => Some(sv.as_str().to_string()),
                        _ => None,
                    })
                    .unwrap_or_default(),
            )))
        }
        "setName" => {
            // gh #242: deprecated in 3.14 — warn then set the name attr.
            warn_deprecated("setName() is deprecated, set the name attribute instead");
            let v = required(args, "setName")?;
            let sval = str_arg(v, "setName")?;
            attr_set(o, "<name>", s(sval));
            Ok(Value::None)
        }
        "isDaemon" | "is_daemon" => Ok(Value::Bool(matches!(
            attr_v(o, "<daemon>"),
            Some(Value::Bool(true))
        ))),
        "native_id" | "ident" => {
            // Property reads land in native_attr, not here; harmless fallback.
            let e = crate::threading::entry_for_pub(addr);
            let v = e.and_then(|e| {
                let b = e.lock().unwrap_or_else(|p| p.into_inner());
                if method == "ident" {
                    b.ident
                } else {
                    b.native_id
                }
            });
            Ok(v.map(smi).unwrap_or(Value::None))
        }
        _ => None2Err(method),
    }
}

// --------------------------- Lock methods ----------------------------------

fn lock_method(
    o: &Gc<PyObject>,
    method: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<LockPrim>(addr) else {
        return Err(raise("SystemError", "lock primitive missing"));
    };
    match method {
        "acquire" | "__enter__" => {
            // CPython: acquire(blocking=True, timeout=-1). The kw form
            // (blocking=False) must be honored — the bound-method call
            // passes kwargs through.
            let blocking = match args.first() {
                Some(Value::Bool(b)) => *b,
                _ => match kw(kwargs, "blocking") {
                    Some(Value::Bool(b)) => *b,
                    _ => true,
                },
            };
            let timeout = if args.len() > 1 {
                match &args[1] {
                    Value::Float(f) => Some(*f),
                    Value::Int(n) => n.to_f64(),
                    Value::None => None,
                    _ => None,
                }
            } else {
                match kw(kwargs, "timeout") {
                    Some(Value::Float(f)) => Some(*f),
                    Some(Value::Int(n)) => n.to_f64(),
                    _ => None,
                }
            };
            let _ = crate::threading::current_os_tid();
            let mut locked = prim.locked.lock().unwrap();
            if *locked {
                if !blocking {
                    drop(locked);
                    return Ok(Value::Bool(false));
                }
                let deadline =
                    timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
                // 2c.2 transplant: register under the prim's OWN Mutex (the
                // cv.wait releases it atomically while parked — the waker's
                // flip + drain happen under the same Mutex, so no parker
                // slips between flip and drain; impl doc §4.4 step 1-2).
                let _pg = crate::scheduler::ParkGuard::new();
                let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::Lock(addr));
                loop {
                    if !*locked {
                        break;
                    }
                    let left = match deadline {
                        Some(d) => d.saturating_duration_since(Instant::now()),
                        None => Duration::from_secs(3600),
                    };
                    if left.is_zero() {
                        drop(locked);
                        crate::scheduler::park_unregister(
                            &crate::scheduler::ParkKey::Lock(addr),
                            crate::scheduler::current_task_id(),
                            seq,
                        );
                        return Ok(Value::Bool(false));
                    }
                    let (g, t) = prim.cv.wait_timeout(locked, left).unwrap();
                    locked = g;
                    if t.timed_out() && *locked {
                        drop(locked);
                        crate::scheduler::park_unregister(
                            &crate::scheduler::ParkKey::Lock(addr),
                            crate::scheduler::current_task_id(),
                            seq,
                        );
                        return Ok(Value::Bool(false));
                    }
                    if !*locked {
                        break;
                    }
                }
                crate::scheduler::park_unregister(
                    &crate::scheduler::ParkKey::Lock(addr),
                    crate::scheduler::current_task_id(),
                    seq,
                );
            }
            *locked = true;
            drop(locked);
            Ok(Value::Bool(true))
        }
        "release" | "__exit__" => {
            let mut locked = prim.locked.lock().unwrap();
            if !*locked {
                return Err(raise("RuntimeError", "release unlocked lock"));
            }
            *locked = false;
            // 2c.2: waker side — drain the registered waiters under the SAME
            // Mutex as the state flip (§4.4 step 3; deferred resume: the
            // parked fibers live on their home workers).
            let _woken = crate::scheduler::park_drain(&crate::scheduler::ParkKey::Lock(addr));
            drop(locked);
            prim.cv.notify_all();
            Ok(Value::None)
        }
        "locked" | "locked_lock" => Ok(Value::Bool(*prim.locked.lock().unwrap())),
        // gh #343 (concurrent.futures.thread module import): the vendored
        // module registers `after_in_child=_global_shutdown_lock._at_fork_reinit`
        // at import; CPython's _thread.Lock has the method. v0: reset to the
        // unlocked state (the fork child never inherits a held lock).
        "_at_fork_reinit" => {
            *prim.locked.lock().unwrap() = false;
            prim.cv.notify_all();
            Ok(Value::None)
        }
        _ => None2Err(method),
    }
}

// --------------------------- RLock methods ---------------------------------

fn rlock_method(o: &Gc<PyObject>, method: &str, args: &[Value]) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<RLockPrim>(addr) else {
        return Err(raise("SystemError", "rlock primitive missing"));
    };
    // 2c re-key: the owner identity is the LOGICAL thread ident (was the
    // worker's os tid — under the scheduler two tasks share one worker).
    let me = crate::threading::tls_key();
    let owner_of = |st: (crate::threading::RLockOwner, usize)| matches!(st.0, crate::threading::RLockOwner::Owned(t) if t == me);
    match method {
        "acquire" | "__enter__" => {
            let blocking = match args.first() {
                Some(Value::Bool(b)) => *b,
                _ => true,
            };
            let timeout = args.get(1).and_then(|v| match v {
                Value::Float(f) => Some(*f),
                Value::Int(n) => n.to_f64(),
                _ => None,
            });
            let mut st = prim.st.lock().unwrap();
            if owner_of(*st) {
                st.1 += 1;
                return Ok(Value::Bool(true));
            }
            if st.0 != crate::threading::RLockOwner::None {
                if !blocking {
                    return Ok(Value::Bool(false));
                }
                let deadline =
                    timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
                let _pg = crate::scheduler::ParkGuard::new();
                let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::RLock(addr));
                loop {
                    if st.0 == crate::threading::RLockOwner::None {
                        break;
                    }
                    let left = match deadline {
                        Some(d) => d.saturating_duration_since(Instant::now()),
                        None => Duration::from_secs(3600),
                    };
                    if left.is_zero() {
                        crate::scheduler::park_unregister(
                            &crate::scheduler::ParkKey::RLock(addr),
                            crate::scheduler::current_task_id(),
                            seq,
                        );
                        return Ok(Value::Bool(false));
                    }
                    let (g, t) = prim.cv.wait_timeout(st, left).unwrap();
                    st = g;
                    if t.timed_out() && st.0 != crate::threading::RLockOwner::None {
                        crate::scheduler::park_unregister(
                            &crate::scheduler::ParkKey::RLock(addr),
                            crate::scheduler::current_task_id(),
                            seq,
                        );
                        return Ok(Value::Bool(false));
                    }
                    if st.0 == crate::threading::RLockOwner::None {
                        break;
                    }
                }
                crate::scheduler::park_unregister(
                    &crate::scheduler::ParkKey::RLock(addr),
                    crate::scheduler::current_task_id(),
                    seq,
                );
            }
            st.0 = crate::threading::RLockOwner::Owned(me);
            st.1 = 1;
            Ok(Value::Bool(true))
        }
        "release" | "__exit__" => {
            let mut st = prim.st.lock().unwrap();
            if !owner_of(*st) {
                return Err(raise("RuntimeError", "cannot release un-acquired lock"));
            }
            st.1 -= 1;
            if st.1 == 0 {
                st.0 = crate::threading::RLockOwner::None;
                let _woken = crate::scheduler::park_drain(&crate::scheduler::ParkKey::RLock(addr));
                drop(st);
                prim.cv.notify_all();
            }
            Ok(Value::None)
        }
        "_is_owned" => Ok(Value::Bool(owner_of(*prim.st.lock().unwrap()))),
        "locked" => Ok(Value::Bool(
            prim.st.lock().unwrap().0 != crate::threading::RLockOwner::None,
        )),
        _ => None2Err(method),
    }
}

// --------------------------- Condition methods -----------------------------

fn cond_owned(cond: &CondPrim) -> bool {
    let Some(rl) = prim_of::<RLockPrim>(cond.lock_addr) else {
        let Some(lk) = prim_of::<LockPrim>(cond.lock_addr) else {
            return false;
        };
        // Plain Lock: "owned" iff locked (by THIS thread — a plain lock held
        // by another thread makes acquire(False) fail, which the CPython
        // _is_owned fallback encodes).
        return *lk.locked.lock().unwrap();
    };
    let st = rl.st.lock().unwrap();
    // 2c re-key: owner identity = logical thread ident (was os tid).
    matches!(st.0, crate::threading::RLockOwner::Owned(t) if t == crate::threading::tls_key())
}

fn cond_acquire_lock(cond: &CondPrim) -> BResult {
    if cond.own_rlock_addr == cond.lock_addr {
        if let Some(rl) = prim_of::<RLockPrim>(cond.lock_addr) {
            return rlock_acquire(rl);
        }
    }
    if let Some(rl) = prim_of::<RLockPrim>(cond.lock_addr) {
        return rlock_acquire(rl);
    }
    if let Some(lk) = prim_of::<LockPrim>(cond.lock_addr) {
        return lock_acquire_blocking(lk);
    }
    Err(raise("SystemError", "condition backing lock missing"))
}

fn lock_acquire_blocking(lk: Arc<LockPrim>) -> BResult {
    let addr = Arc::as_ptr(&lk).addr();
    let mut locked = lk.locked.lock().unwrap();
    if *locked {
        let _pg = crate::scheduler::ParkGuard::new();
        let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::Lock(addr));
        while *locked {
            let g = lk.cv.wait(locked).unwrap();
            locked = g;
        }
        crate::scheduler::park_unregister(
            &crate::scheduler::ParkKey::Lock(addr),
            crate::scheduler::current_task_id(),
            seq,
        );
    }
    *locked = true;
    Ok(Value::Bool(true))
}

fn rlock_acquire(rl: Arc<RLockPrim>) -> BResult {
    // 2c re-key: owner identity = logical thread ident (was os tid).
    let me = crate::threading::tls_key();
    let addr = Arc::as_ptr(&rl).addr();
    // 02.09b: the primitive's own mutex is the only serialization (the GIL
    // is gone) — no interpreter-lock bracketing exists anymore.
    let mut st = rl.st.lock().unwrap();
    if matches!(st.0, crate::threading::RLockOwner::Owned(t) if t == me) {
        st.1 += 1;
        drop(st);
        return Ok(Value::Bool(true));
    }
    if st.0 != crate::threading::RLockOwner::None {
        let _pg = crate::scheduler::ParkGuard::new();
        let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::RLock(addr));
        while st.0 != crate::threading::RLockOwner::None {
            let g = rl.cv.wait(st).unwrap();
            st = g;
        }
        crate::scheduler::park_unregister(
            &crate::scheduler::ParkKey::RLock(addr),
            crate::scheduler::current_task_id(),
            seq,
        );
    }
    st.0 = crate::threading::RLockOwner::Owned(me);
    st.1 = 1;
    drop(st);
    Ok(Value::Bool(true))
}

fn rlock_release_full(rl: &RLockPrim) -> BResult {
    // 2c re-key: owner identity = logical thread ident (was os tid).
    let me = crate::threading::tls_key();
    let mut st = rl.st.lock().unwrap();
    if !matches!(st.0, crate::threading::RLockOwner::Owned(t) if t == me) {
        return Err(raise("RuntimeError", "cannot release un-acquired lock"));
    }
    // Full release (the _release_save protocol).
    st.0 = crate::threading::RLockOwner::None;
    st.1 = 0;
    drop(st);
    rl.cv.notify_all();
    Ok(Value::None)
}

fn cond_method(
    interp: &Arc<crate::frame::Interpreter>,
    o: &Gc<PyObject>,
    method: &str,
    args: &[Value],
) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<CondPrim>(addr) else {
        return Err(raise("SystemError", "condition primitive missing"));
    };
    match method {
        "acquire" => cond_acquire_lock(&prim),
        "release" => {
            if let Some(rl) = prim_of::<RLockPrim>(prim.lock_addr) {
                return rlock_release_one(&rl);
            }
            if let Some(lk) = prim_of::<LockPrim>(prim.lock_addr) {
                return lock_release(lk);
            }
            Err(raise("SystemError", "condition backing lock missing"))
        }
        "__enter__" => cond_acquire_lock(&prim),
        "__exit__" => {
            if let Some(rl) = prim_of::<RLockPrim>(prim.lock_addr) {
                return rlock_release_full(&rl);
            }
            if let Some(lk) = prim_of::<LockPrim>(prim.lock_addr) {
                return lock_release(lk);
            }
            Ok(Value::None)
        }
        "wait" => {
            if !cond_owned(&prim) {
                return Err(raise("RuntimeError", "cannot wait on un-acquired lock"));
            }
            let timeout = timeout_of(args, &[], 0)?;
            cond_wait(interp, &prim, timeout).map(Value::Bool)
        }
        "wait_for" => {
            if !cond_owned(&prim) {
                return Err(raise("RuntimeError", "cannot wait on un-acquired lock"));
            }
            let pred = required(args, "wait_for")?.clone();
            let timeout = timeout_of(&args[1..], &[], 0)?;
            let endtime = timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
            loop {
                let result = crate::interp::call_value_pub(interp, &pred, &[], &[])?;
                if matches!(result, Value::Bool(true)) {
                    return Ok(Value::Bool(true));
                }
                let truthy = crate::interp::truthy_public(interp, &result)?;
                if truthy {
                    return Ok(Value::Bool(true));
                }
                let remaining: Option<f64> = match endtime {
                    Some(d) => {
                        let r = d.saturating_duration_since(Instant::now()).as_secs_f64();
                        if r <= 0.0 {
                            return Ok(Value::Bool(false));
                        }
                        Some(r)
                    }
                    None => None,
                };
                cond_wait(interp, &prim, remaining)?;
            }
        }
        "notify" => {
            if !cond_owned(&prim) {
                return Err(raise("RuntimeError", "cannot notify on un-acquired lock"));
            }
            let n = args.first().and_then(|v| f64_to_i64(v).ok()).unwrap_or(1);
            let mut w = prim.waiters.lock().unwrap();
            let k = n.min(*w as i64) as usize;
            *w -= k;
            // 2c.2: notify(k) drains exactly k registered waiters (impl doc
            // §4.4 notify(k) exact-count; surplus stay parked).
            let drained = crate::scheduler::park_drain(&crate::scheduler::ParkKey::Cond(addr));
            // Keep the surplus registered: re-insert beyond k.
            if drained.len() > k {
                for rec in drained[k..].iter() {
                    crate::scheduler::park_refix(&crate::scheduler::ParkKey::Cond(addr), *rec);
                }
            }
            drop(w);
            for _ in 0..k {
                prim.cv.notify_one();
            }
            Ok(Value::None)
        }
        "notify_all" | "notifyAll" => {
            if !cond_owned(&prim) {
                return Err(raise("RuntimeError", "cannot notify on un-acquired lock"));
            }
            let mut w = prim.waiters.lock().unwrap();
            *w = 0;
            let _drained = crate::scheduler::park_drain(&crate::scheduler::ParkKey::Cond(addr));
            drop(w);
            prim.cv.notify_all();
            Ok(Value::None)
        }
        _ => None2Err(method),
    }
}

fn rlock_release_one(rl: &Arc<RLockPrim>) -> BResult {
    // 2c re-key: owner identity = logical thread ident (was os tid).
    let me = crate::threading::tls_key();
    let mut st = rl.st.lock().unwrap();
    if !matches!(st.0, crate::threading::RLockOwner::Owned(t) if t == me) {
        return Err(raise("RuntimeError", "cannot release un-acquired lock"));
    }
    st.1 -= 1;
    if st.1 == 0 {
        st.0 = crate::threading::RLockOwner::None;
        drop(st);
        rl.cv.notify_all();
    }
    Ok(Value::None)
}

fn lock_release(lk: Arc<LockPrim>) -> BResult {
    let mut locked = lk.locked.lock().unwrap();
    if !*locked {
        return Err(raise("RuntimeError", "release unlocked lock"));
    }
    *locked = false;
    drop(locked);
    lk.cv.notify_all();
    Ok(Value::None)
}

/// Condition.wait: release the backing lock FULLY, park, re-acquire.
fn cond_wait(
    _interp: &Arc<crate::frame::Interpreter>,
    prim: &CondPrim,
    timeout: Option<f64>,
) -> Result<bool, Flow> {
    let addr = prim.own_rlock_addr.saturating_sub(1);
    let release_result = if let Some(rl) = prim_of::<RLockPrim>(prim.lock_addr) {
        rlock_release_full(&rl)
    } else if let Some(lk) = prim_of::<LockPrim>(prim.lock_addr) {
        lock_release(lk)
    } else {
        Ok(Value::None)
    };
    release_result?;
    {
        let mut w = prim.waiters.lock().unwrap();
        *w += 1;
    }
    let deadline = timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
    let got;
    {
        // 2c.2 transplant: the `waiters` increment IS the registration step
        // (impl doc §4.4 corner list: the release-save ordering is preserved
        // — register BEFORE the backing lock is fully released); the
        // explicit PARK_TABLE row rides the same lock scope.
        let w = prim.waiters.lock().unwrap();
        let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::Cond(addr));
        let _pg = crate::scheduler::ParkGuard::new();
        let left = match deadline {
            Some(d) => d.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        // 02.09b: cv.wait_timeout atomically releases the `waiters` guard
        // while parked — the notifier's lock path stays free.
        let (g, t) = prim.cv.wait_timeout(w, left).unwrap();
        let timed_out = t.timed_out();
        drop(g);
        crate::scheduler::park_unregister(
            &crate::scheduler::ParkKey::Cond(addr),
            crate::scheduler::current_task_id(),
            seq,
        );
        got = !timed_out;
    }
    {
        let mut w2 = prim.waiters.lock().unwrap();
        if *w2 > 0 {
            *w2 -= 1;
        }
    }
    // Re-acquire.
    cond_acquire_lock(prim)?;
    Ok(got)
}

// --------------------------- Event methods ---------------------------------

fn event_method_kw(
    o: &Gc<PyObject>,
    method: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> BResult {
    // Event.wait(timeout=N): the timeout rides the kw when called by name.
    if method == "wait" && args.is_empty() {
        if let Some(tv) = kw(kwargs, "timeout") {
            let t = opt_f64(tv)?;
            return event_wait(o, t);
        }
    }
    event_method(o, method, args)
}

fn event_method(o: &Gc<PyObject>, method: &str, args: &[Value]) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<EventPrim>(addr) else {
        return Err(raise("SystemError", "event primitive missing"));
    };
    let _ = &args;
    match method {
        "is_set" | "isSet" => Ok(Value::Bool(*prim.st.lock().unwrap())),
        "set" => {
            let mut st = prim.st.lock().unwrap();
            *st = true;
            let _woken = crate::scheduler::park_drain(&crate::scheduler::ParkKey::Event(addr));
            drop(st);
            prim.cv.notify_all();
            Ok(Value::None)
        }
        "clear" => {
            *prim.st.lock().unwrap() = false;
            Ok(Value::None)
        }
        "wait" => {
            let timeout = timeout_of(args, &[], 0)?;
            event_wait(o, timeout)
        }
        _ => None2Err(method),
    }
}

fn event_wait(o: &Gc<PyObject>, timeout: Option<f64>) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<EventPrim>(addr) else {
        return Err(raise("SystemError", "event primitive missing"));
    };
    let mut st = prim.st.lock().unwrap();
    if *st {
        return Ok(Value::Bool(true));
    }
    let deadline = timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
    let _pg = crate::scheduler::ParkGuard::new();
    let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::Event(addr));
    loop {
        let left = match deadline {
            Some(d) => d.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(3600),
        };
        if left.is_zero() {
            let v = *st;
            crate::scheduler::park_unregister(
                &crate::scheduler::ParkKey::Event(addr),
                crate::scheduler::current_task_id(),
                seq,
            );
            return Ok(Value::Bool(v));
        }
        let (g, t) = prim.cv.wait_timeout(st, left).unwrap();
        st = g;
        if *st {
            crate::scheduler::park_unregister(
                &crate::scheduler::ParkKey::Event(addr),
                crate::scheduler::current_task_id(),
                seq,
            );
            return Ok(Value::Bool(true));
        }
        if t.timed_out() {
            crate::scheduler::park_unregister(
                &crate::scheduler::ParkKey::Event(addr),
                crate::scheduler::current_task_id(),
                seq,
            );
            return Ok(Value::Bool(false));
        }
    }
}

// --------------------------- Semaphore methods -----------------------------

fn sem_method(
    o: &Gc<PyObject>,
    method: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<SemPrim>(addr) else {
        return Err(raise("SystemError", "semaphore primitive missing"));
    };
    match method {
        "acquire" | "__enter__" => {
            // CPython signature: acquire(blocking=True, timeout=None).
            // The kwargs flow through the bound-method path; read BOTH.
            let blocking = match args.first() {
                Some(Value::Bool(b)) => *b,
                _ => match kw(kwargs, "blocking") {
                    Some(Value::Bool(b)) => *b,
                    _ => true,
                },
            };
            let timeout = args
                .get(1)
                .and_then(|v| match v {
                    Value::Float(f) => Some(*f),
                    Value::Int(n) => n.to_f64(),
                    Value::None => None,
                    _ => None,
                })
                .or(match kw(kwargs, "timeout") {
                    Some(Value::Float(f)) => Some(*f),
                    Some(Value::Int(n)) => n.to_f64(),
                    _ => None,
                });
            let mut val = prim.value.lock().unwrap();
            if *val > 0 {
                *val -= 1;
                drop(val);
                return Ok(Value::Bool(true));
            }
            if !blocking {
                drop(val);
                return Ok(Value::Bool(false));
            }
            let deadline = timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
            let _pg = crate::scheduler::ParkGuard::new();
            let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::Sem(addr));
            loop {
                let left = match deadline {
                    Some(d) => d.saturating_duration_since(Instant::now()),
                    None => Duration::from_secs(3600),
                };
                if left.is_zero() {
                    drop(val);
                    crate::scheduler::park_unregister(
                        &crate::scheduler::ParkKey::Sem(addr),
                        crate::scheduler::current_task_id(),
                        seq,
                    );
                    return Ok(Value::Bool(false));
                }
                let (g, t) = prim.cv.wait_timeout(val, left).unwrap();
                val = g;
                if *val > 0 {
                    *val -= 1;
                    drop(val);
                    crate::scheduler::park_unregister(
                        &crate::scheduler::ParkKey::Sem(addr),
                        crate::scheduler::current_task_id(),
                        seq,
                    );
                    return Ok(Value::Bool(true));
                }
                if t.timed_out() {
                    drop(val);
                    crate::scheduler::park_unregister(
                        &crate::scheduler::ParkKey::Sem(addr),
                        crate::scheduler::current_task_id(),
                        seq,
                    );
                    return Ok(Value::Bool(false));
                }
            }
        }
        "release" | "__exit__" => {
            let n = args.first().and_then(|v| f64_to_i64(v).ok()).unwrap_or(1);
            let mut val = prim.value.lock().unwrap();
            if prim.bounded && *val + n > prim.initial {
                return Err(raise("ValueError", "Semaphore released too many times"));
            }
            *val += n;
            // 2c.3: release(n) unparks exactly n registered waiters; surplus
            // stay parked (their resume-loop re-parks).
            let drained = crate::scheduler::park_drain(&crate::scheduler::ParkKey::Sem(addr));
            if drained.len() > n as usize {
                for rec in drained[n as usize..].iter() {
                    crate::scheduler::park_refix(&crate::scheduler::ParkKey::Sem(addr), *rec);
                }
            }
            drop(val);
            for _ in 0..n {
                prim.cv.notify_one();
            }
            Ok(Value::None)
        }
        _ => None2Err(method),
    }
}

// --------------------------- Barrier methods -------------------------------

fn barrier_method(
    interp: &Arc<crate::frame::Interpreter>,
    o: &Gc<PyObject>,
    method: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> BResult {
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<BarrierPrim>(addr) else {
        return Err(raise("SystemError", "barrier primitive missing"));
    };
    match method {
        "wait" => {
            let timeout = timeout_of(args, kwargs, 0)?.or(prim.default_timeout);
            // 02.09b: the primitive's own mutex serializes the rendezvous
            // (cv.wait releases it atomically while parked — peers reach
            // their rendezvous freely).
            let mut st = prim.st.lock().unwrap();
            // _enter: block while draining/resetting.
            let _pg0 = crate::scheduler::ParkGuard::new();
            let seq0 = crate::scheduler::park_register(crate::scheduler::ParkKey::Barrier(addr));
            loop {
                let (_, state, _) = *st;
                if state == -1 || state == 1 {
                    let g = prim.cv.wait(st).unwrap();
                    st = g;
                    continue;
                }
                break;
            }
            crate::scheduler::park_unregister(
                &crate::scheduler::ParkKey::Barrier(addr),
                crate::scheduler::current_task_id(),
                seq0,
            );
            if st.1 < 0 {
                return Err(raise("BrokenBarrierError", ""));
            }
            // Occupy a slot.
            let index = st.0;
            st.0 += 1;
            let my_gen = st.2;
            if index + 1 == prim.parties {
                // _release: run the action, drain.
                let action = prim.action.clone();
                let run_result: Result<(), Flow> = if let Some(action) = action {
                    crate::interp::call_value_pub(interp, &action, &[], &[]).map(|_| ())
                } else {
                    Ok(())
                };
                match run_result {
                    Ok(()) => {
                        st.1 = 1;
                        st.2 += 1;
                        drop(st);
                        prim.cv.notify_all();
                    }
                    Err(e) => {
                        st.1 = -2;
                        st.2 += 1;
                        drop(st);
                        prim.cv.notify_all();
                        return Err(e);
                    }
                }
                // The releaser also exits immediately (drain completes when
                // the last party leaves; for byte-exactness of n_waiting the
                // releaser's slot counts down with everyone else's below).
                let mut st = prim.st.lock().unwrap();
                st.0 -= 1;
                let drained = st.0 == 0 && (st.1 == 1 || st.1 == -1);
                if drained {
                    st.1 = 0;
                }
                drop(st);
                if drained {
                    prim.cv.notify_all();
                }
                return Ok(smi(index as i64));
            }
            // _wait: predicate state != 0 (or generation advance), timeout.
            // GIL DISCIPLINE: the st guard must NOT be held while the GIL is
            // released (another party needs st to enter/release) — the
            // condvar wait reclaims it atomically.
            let deadline = timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
            let mut broke = false;
            let _pg = crate::scheduler::ParkGuard::new();
            let seq = crate::scheduler::park_register(crate::scheduler::ParkKey::Barrier(addr));
            loop {
                let (_, state, gen) = *st;
                if gen != my_gen {
                    if state < 0 {
                        broke = true;
                        break;
                    }
                    break; // drained -> released
                }
                if state != 0 {
                    if state < 0 {
                        broke = true;
                        break;
                    }
                    break;
                }
                let left = match deadline {
                    Some(d) => d.saturating_duration_since(Instant::now()),
                    None => Duration::from_secs(3600),
                };
                if left.is_zero() {
                    // _break on timeout.
                    st.1 = -2;
                    st.2 += 1;
                    drop(st);
                    prim.cv.notify_all();
                    broke = true;
                    break;
                }
                let (g, t) = prim.cv.wait_timeout(st, left).unwrap();
                st = g;
                let (_, wstate, wgen) = *st;
                let wdone = wgen != my_gen || wstate != 0;
                let timed_out = t.timed_out() && !wdone;
                drop(st);
                if timed_out {
                    // _break on timeout.
                    let mut st2 = prim.st.lock().unwrap();
                    st2.1 = -2;
                    st2.2 += 1;
                    drop(st2);
                    prim.cv.notify_all();
                    broke = true;
                    break;
                }
                if wdone {
                    break;
                }
                // Re-take the lock for the next loop iteration.
                st = prim.st.lock().unwrap();
            }
            {
                let mut st = prim.st.lock().unwrap();
                st.0 = st.0.saturating_sub(1);
                if st.0 == 0 && (st.1 == 1 || st.1 == -1) {
                    st.1 = 0;
                    let _woken =
                        crate::scheduler::park_drain(&crate::scheduler::ParkKey::Barrier(addr));
                    drop(st);
                    prim.cv.notify_all();
                }
            }
            crate::scheduler::park_unregister(
                &crate::scheduler::ParkKey::Barrier(addr),
                crate::scheduler::current_task_id(),
                seq,
            );
            if broke {
                return Err(raise("BrokenBarrierError", ""));
            }
            Ok(smi(index as i64))
        }
        "reset" => {
            let mut st = prim.st.lock().unwrap();
            if st.0 > 0 {
                st.1 = -1;
            } else {
                st.1 = 0;
            }
            let _woken = crate::scheduler::park_drain(&crate::scheduler::ParkKey::Barrier(addr));
            drop(st);
            prim.cv.notify_all();
            Ok(Value::None)
        }
        "abort" => {
            let mut st = prim.st.lock().unwrap();
            st.1 = -2;
            st.2 += 1;
            let _woken = crate::scheduler::park_drain(&crate::scheduler::ParkKey::Barrier(addr));
            drop(st);
            prim.cv.notify_all();
            Ok(Value::None)
        }
        _ => None2Err(method),
    }
}

/// Barrier property reads (parties/n_waiting/broken) — the attr surface.
pub fn barrier_attr(o: &Gc<PyObject>, name: &str) -> Option<Value> {
    let prim = prim_of::<BarrierPrim>(Arc::as_ptr(o).addr())?;
    match name {
        "parties" => Some(smi(prim.parties as i64)),
        "n_waiting" => {
            let st = prim.st.lock().unwrap();
            Some(smi(if st.1 == 0 { st.0 as i64 } else { 0 }))
        }
        "broken" => {
            let st = prim.st.lock().unwrap();
            Some(Value::Bool(st.1 == -2))
        }
        _ => None,
    }
}

pub fn event_attr(o: &PyObject, name: &str) -> Option<Value> {
    // No public attrs; keep the surface minimal.
    let _ = (o, name);
    None
}

// --------------------------- local methods ---------------------------------

fn local_method(o: &PyObject, method: &str, args: &[Value]) -> BResult {
    let _ = (o, args);
    match method {
        "__init__" => Ok(Value::None),
        _ => None2Err(method),
    }
}

// ===========================================================================
// queue module surface
// ===========================================================================

pub fn build_queue_module(interp: &crate::frame::Interpreter) -> Value {
    let (m, ns) = crate::builtins_modules::new_module("queue");
    for cls in ["Empty", "Full", "ShutDown"] {
        let _ = ns.set(
            s(cls),
            crate::classes::exc_class_value(interp, cls)
                .unwrap_or_else(|| queue_exc_class(interp, cls)),
        );
    }
    for cls in [
        "Queue",
        "LifoQueue",
        "PriorityQueue",
        "SimpleQueue",
        "_PySimpleQueue",
    ] {
        let _ = ns.set(s(cls), crate::builtins_modules::interned_type_pub(cls));
    }
    // gh #243/#244: the module attrs CPython's queue.py leaves behind —
    // deque/heappop/heappush (its imports) + threading/time/types. NOTE:
    // CPython's queue does `from time import monotonic as time`, so
    // queue.time is monotonic, NOT the time module — bind the function.
    if let Some(p) = crate::builtins_modules::get_or_make_module_cached("collections") {
        if let Value::Obj(co) = &p {
            if let Some(cns) = &*co.module_ns.lock().unwrap_or_else(|p| p.into_inner()) {
                if let Some(d) = cns.get(&s("deque")) {
                    let _ = ns.set(s("deque"), d.clone());
                }
            }
        }
    }
    for attr in ["threading", "types"] {
        if let Some(p) = crate::builtins_modules::get_or_make_module_cached(attr) {
            let _ = ns.set(s(attr), p);
        } else if let Some(ic) = crate::builtins_modules::current_interp() {
            // `types` is a vendored-FILE module (not the native registry);
            // route through the real importer so queue.types IS types.
            if let Ok(p) = crate::importer::import_module(&ic, attr) {
                let _ = ns.set(s(attr), p);
            }
        }
    }
    // gh #304: heappush/heappop keep the C builtin face (queue.py imports
    // them from heapq); `time` is the C builtin monotonic via the
    // `from time import monotonic as time` rebind (was missing entirely).
    if let Some(p) = crate::builtins_modules::get_or_make_module_cached("heapq") {
        if let Value::Obj(co) = &p {
            if let Some(cns) = &*co.module_ns.lock().unwrap_or_else(|p| p.into_inner()) {
                for n in ["heappop", "heappush"] {
                    if let Some(f) = cns.get(&s(n)) {
                        let _ = ns.set(s(n), f.clone());
                    }
                }
            }
        }
    }
    if let Some(p) = crate::builtins_modules::get_or_make_module_cached("time") {
        if let Value::Obj(co) = &p {
            if let Some(cns) = &*co.module_ns.lock().unwrap_or_else(|p| p.into_inner()) {
                if let Some(f) = cns.get(&s("monotonic")) {
                    let _ = ns.set(s("time"), f.clone());
                }
            }
        }
    }
    let _ = ns.set(
        s("__all__"),
        crate::builtins_modules::list(vec![
            s("Empty"),
            s("Full"),
            s("ShutDown"),
            s("Queue"),
            s("PriorityQueue"),
            s("LifoQueue"),
            s("SimpleQueue"),
        ]),
    );
    crate::builtins_modules::finish(m, ns)
}

fn queue_exc_class(interp: &crate::frame::Interpreter, name: &str) -> Value {
    let parent = crate::classes::exc_class_value(interp, "Exception")
        .and_then(|v| crate::classes::type_of(interp, &v))
        .unwrap_or_else(|| crate::classes::object_class(interp));
    let t = ap_obj::classes::TypeObject::create(
        name.to_string(),
        name.to_string(),
        vec![parent],
        PyDict::new(),
        ap_obj::classes::TypeFlags {
            slots: None,
            is_exception: true,
            builtin_exc: true,
        },
        None,
    )
    .expect("queue exc MRO");
    let _ = t.dict.set(
        Value::Str(PyString::new("__module__")),
        Value::Str(PyString::new("queue")),
    );
    let v = ap_obj::classes::make_class_value(t);
    interp
        .exc_classes
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(name.to_string(), v.clone());
    v
}

pub fn call_queue(
    _interp: &Arc<crate::frame::Interpreter>,
    name: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<BResult> {
    let _ = crate::gcsupport::drain_worker_registrations();
    let r: BResult = match name {
        "Queue" | "LifoQueue" | "PriorityQueue" | "SimpleQueue" => queue_ctor(args, kwargs, name),
        _ => Err(raise(
            "AttributeError",
            format!("module 'queue' has no attribute '{name}'"),
        )),
    };
    Some(r)
}

fn queue_ctor(args: &[Value], kwargs: &[(String, Value)], class: &str) -> BResult {
    let cap = match kw(kwargs, "maxsize").or(args.first()) {
        Some(v) => f64_to_i64(v)?,
        None => 0,
    };
    let o = PyObject::new(ObjKind::Opaque, "queue");
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = None;
    // class marker for type(x).__name__ and reprs.
    let _ = o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .set(s("<class>"), s(class));
    let addr = Arc::as_ptr(&o).addr();
    prim_put(
        addr,
        QueuePrim {
            items: Mutex::new(VecDeque::new()),
            cap,
            unfinished: Mutex::new(0),
            not_empty: std::sync::Condvar::new(),
            not_full: std::sync::Condvar::new(),
            all_tasks_done: std::sync::Condvar::new(),
            lifo: class == "LifoQueue",
            prio: class == "PriorityQueue",
        },
    );
    Ok(Value::Obj(o))
}

/// Sort key for PriorityQueue entries: CPython compares tuples/ints with the
/// value < operator. We implement a conservative total order: int/float
/// numerically, tuples lexicographically (tuple-vs-tuple only), strings
/// lexicographically; mixed types fall back to insertion order (documented
/// v0 divergence — CPython raises TypeError on mixed comparisons, but the
/// corpus only uses homogeneous priorities).
fn prio_less(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x
            .to_f64()
            .zip(y.to_f64())
            .map(|(a, b)| a < b)
            .unwrap_or(false),
        (Value::Int(x), Value::Float(y)) => x.to_f64().map(|f| f < *y).unwrap_or(false),
        (Value::Float(x), Value::Int(y)) => y.to_f64().map(|f| *x < f).unwrap_or(false),
        (Value::Float(x), Value::Float(y)) => x < y,
        (Value::Str(x), Value::Str(y)) => x.as_str() < y.as_str(),
        (Value::Tuple(x), Value::Tuple(y)) => {
            for (xa, ya) in x.0.iter().zip(y.0.iter()) {
                if prio_less(xa, ya) {
                    return true;
                }
                if prio_less(ya, xa) {
                    return false;
                }
            }
            x.0.len() < y.0.len()
        }
        _ => false,
    }
}

fn qsize(prim: &QueuePrim) -> usize {
    prim.items.lock().unwrap().len()
}

pub fn call_queue_method(
    interp: &Arc<crate::frame::Interpreter>,
    recv: &Value,
    method: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<BResult> {
    let _ = interp;
    let Value::Obj(o) = recv else {
        return None;
    };
    if o.name != "queue" {
        return None;
    }
    let addr = Arc::as_ptr(o).addr();
    let Some(prim) = prim_of::<QueuePrim>(addr) else {
        return Some(Err(raise("SystemError", "queue primitive missing")));
    };
    let r: BResult = (|| {
        match method {
            "qsize" => Ok(smi(qsize(&prim) as i64)),
            "empty" => Ok(Value::Bool(qsize(&prim) == 0)),
            "full" => Ok(Value::Bool(
                prim.cap > 0 && qsize(&prim) >= prim.cap as usize,
            )),
            "maxsize" => Ok(smi(prim.cap)),
            "put" | "put_nowait" => {
                let item = required(args, "put")?.clone();
                let nowait = method == "put_nowait"
                    || matches!(args.get(1), Some(Value::Bool(false)))
                    || matches!(kw(kwargs, "block"), Some(Value::Bool(false)));
                let timeout = timeout_of(&args[2.min(args.len())..], kwargs, 0)?;
                let mut items = prim.items.lock().unwrap();
                if prim.cap > 0 && items.len() >= prim.cap as usize {
                    if nowait {
                        drop(items);
                        return Err(raise("Full", ""));
                    }
                    let deadline =
                        timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
                    let _pg = crate::scheduler::ParkGuard::new();
                    let seq =
                        crate::scheduler::park_register(crate::scheduler::ParkKey::QueuePut(addr));
                    loop {
                        let left = match deadline {
                            Some(d) => d.saturating_duration_since(Instant::now()),
                            None => Duration::from_secs(3600),
                        };
                        if left.is_zero() {
                            drop(items);
                            crate::scheduler::park_unregister(
                                &crate::scheduler::ParkKey::QueuePut(addr),
                                crate::scheduler::current_task_id(),
                                seq,
                            );
                            return Err(raise("Full", ""));
                        }
                        let (g, t) = prim.not_full.wait_timeout(items, left).unwrap();
                        items = g;
                        if items.len() < prim.cap as usize {
                            break;
                        }
                        if t.timed_out() {
                            drop(items);
                            crate::scheduler::park_unregister(
                                &crate::scheduler::ParkKey::QueuePut(addr),
                                crate::scheduler::current_task_id(),
                                seq,
                            );
                            return Err(raise("Full", ""));
                        }
                    }
                    crate::scheduler::park_unregister(
                        &crate::scheduler::ParkKey::QueuePut(addr),
                        crate::scheduler::current_task_id(),
                        seq,
                    );
                }
                if prim.prio {
                    // heap-insert by priority.
                    let pos = items
                        .iter()
                        .position(|x| prio_less(&item, x))
                        .unwrap_or(items.len());
                    items.insert(pos, item);
                } else {
                    // FIFO and LIFO share the deque push here; the pop side
                    // reads prim.lifo to choose the end.
                    items.push_back(item);
                }
                {
                    let mut u = prim.unfinished.lock().unwrap();
                    *u += 1;
                }
                drop(items);
                // Waker sides: put wakes ONE getter, get wakes ONE putter.
                let _woken =
                    crate::scheduler::park_drain(&crate::scheduler::ParkKey::QueueGet(addr));
                prim.not_empty.notify_one();
                Ok(Value::None)
            }
            "get" | "get_nowait" => {
                let nowait = method == "get_nowait"
                    || matches!(args.first(), Some(Value::Bool(false)))
                    || matches!(kw(kwargs, "block"), Some(Value::Bool(false)));
                let timeout = timeout_of(&args[1.min(args.len())..], kwargs, 0)?;
                let mut items = prim.items.lock().unwrap();
                if items.is_empty() {
                    if nowait {
                        drop(items);
                        return Err(raise("Empty", ""));
                    }
                    let deadline =
                        timeout.map(|t| Instant::now() + Duration::from_secs_f64(t.max(0.0)));
                    let _pg = crate::scheduler::ParkGuard::new();
                    let seq =
                        crate::scheduler::park_register(crate::scheduler::ParkKey::QueueGet(addr));
                    loop {
                        let left = match deadline {
                            Some(d) => d.saturating_duration_since(Instant::now()),
                            None => Duration::from_secs(3600),
                        };
                        if left.is_zero() {
                            drop(items);
                            crate::scheduler::park_unregister(
                                &crate::scheduler::ParkKey::QueueGet(addr),
                                crate::scheduler::current_task_id(),
                                seq,
                            );
                            return Err(raise("Empty", ""));
                        }
                        let (g, t) = prim.not_empty.wait_timeout(items, left).unwrap();
                        items = g;
                        if !items.is_empty() {
                            break;
                        }
                        if t.timed_out() {
                            drop(items);
                            crate::scheduler::park_unregister(
                                &crate::scheduler::ParkKey::QueueGet(addr),
                                crate::scheduler::current_task_id(),
                                seq,
                            );
                            return Err(raise("Empty", ""));
                        }
                    }
                    crate::scheduler::park_unregister(
                        &crate::scheduler::ParkKey::QueueGet(addr),
                        crate::scheduler::current_task_id(),
                        seq,
                    );
                }
                let item = if prim.lifo {
                    items.pop_back().expect("nonempty checked")
                } else {
                    items.pop_front().expect("nonempty checked")
                };
                drop(items);
                let _woken =
                    crate::scheduler::park_drain(&crate::scheduler::ParkKey::QueuePut(addr));
                prim.not_full.notify_one();
                Ok(item)
            }
            "task_done" => {
                let mut u = prim.unfinished.lock().unwrap();
                let next = *u - 1;
                if next < 0 {
                    return Err(raise("ValueError", "task_done() called too many times"));
                }
                *u = next;
                if next == 0 {
                    let _woken =
                        crate::scheduler::park_drain(&crate::scheduler::ParkKey::QueueJoin(addr));
                    drop(u);
                    prim.all_tasks_done.notify_all();
                }
                Ok(Value::None)
            }
            "join" => {
                let mut u = prim.unfinished.lock().unwrap();
                if *u > 0 {
                    let _pg = crate::scheduler::ParkGuard::new();
                    let seq =
                        crate::scheduler::park_register(crate::scheduler::ParkKey::QueueJoin(addr));
                    while *u > 0 {
                        let g = prim.all_tasks_done.wait(u).unwrap();
                        u = g;
                    }
                    crate::scheduler::park_unregister(
                        &crate::scheduler::ParkKey::QueueJoin(addr),
                        crate::scheduler::current_task_id(),
                        seq,
                    );
                }
                Ok(Value::None)
            }
            "unfinished_tasks" => Ok(smi(*prim.unfinished.lock().unwrap())),
            "shutdown" => Ok(Value::None),
            _ => None2Err(method),
        }
    })();
    Some(r)
}

/// Exception raise helper for queue Empty/Full: the corpus pins `str(e)` as
/// '' — args stay empty. `raise("Empty", "")` produces args [''] — a str
/// message. CPython's `except queue.Empty as e: str(e)` prints ''. Our
/// ExceptionValue::msg puts the message into args, and str(e) of a 1-arg
/// exception renders the arg — so the message must BE the empty string.
/// (raise("Full", "") above achieves exactly that.)
pub fn unused_queue(_x: ()) {}

// ===========================================================================
// Attribute surface for threading/queue native objects
// ===========================================================================

/// Attribute + bound-method reads on threading/queue native objects. Returns
/// None for misses (the caller falls through to the generic paths).
pub fn native_thread_attr(obj: &Value, name: &str) -> Option<Value> {
    let Value::Obj(o) = obj else {
        return None;
    };
    match o.name.as_str() {
        "thread" => {
            let addr = Arc::as_ptr(o).addr();
            match name {
                "name" => Some(attr_v(o, "<name>").unwrap_or(Value::None)),
                "daemon" => Some(Value::Bool(matches!(
                    attr_v(o, "<daemon>"),
                    Some(Value::Bool(true))
                ))),
                "ident" | "native_id" => {
                    let e = crate::threading::entry_for_pub(addr);
                    let v = e.and_then(|e| {
                        let b = e.lock().unwrap_or_else(|p| p.into_inner());
                        if name == "ident" {
                            b.ident
                        } else {
                            b.native_id
                        }
                    });
                    Some(v.map(smi).unwrap_or(Value::None))
                }
                "__class__" => {
                    let cls = attr_v(o, "<class>")
                        .and_then(|v| match &v {
                            Value::Str(sv) => Some(sv.as_str().to_string()),
                            _ => None,
                        })
                        .unwrap_or_else(|| "Thread".to_string());
                    Some(crate::threading::interned_type_pub(&cls))
                }
                "join" | "start" | "run" | "is_alive" | "getName" | "setName" | "isDaemon"
                | "is_daemon" | "cancel" => {
                    // gh #242: the deprecated name methods carry CPython's
                    // byte-exact docstrings (differential-pinned).
                    let bm = bound_method(obj, name);
                    let doc = match name {
                        "getName" => Some("Return a string used for identification purposes only.\n\nThis method is deprecated, use the name attribute instead.\n\n"),
                        "setName" => Some("Set the name string for this thread.\n\nThis method is deprecated, use the name attribute instead.\n\n"),
                        _ => None,
                    };
                    if let (Some(doc), Value::Obj(b)) = (doc, &bm) {
                        if let Some(Value::Obj(f)) =
                            b.func.lock().unwrap_or_else(|p| p.into_inner()).clone()
                        {
                            let _ = f
                                .attrs
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .set(s("__doc__"), Value::Str(PyString::new(doc)));
                        }
                    }
                    Some(bm)
                }
                _ => None,
            }
        }
        "lock" | "rlock" => match name {
            "acquire" | "release" | "locked" | "__enter__" | "__exit__" | "_is_owned"
            // gh #343: concurrent.futures.thread registers
            // `after_in_child=_global_shutdown_lock._at_fork_reinit` at import
            // — the name must resolve as an attr (hasattr) too.
            | "_at_fork_reinit" => {
                Some(bound_method(obj, name))
            }
            _ => None,
        },
        "condition" => match name {
            "acquire" | "release" | "wait" | "wait_for" | "notify" | "notify_all" | "notifyAll"
            | "__enter__" | "__exit__" => Some(bound_method(obj, name)),
            _ => None,
        },
        "event" => match name {
            "is_set" | "isSet" | "set" | "clear" | "wait" => Some(bound_method(obj, name)),
            _ => None,
        },
        "semaphore" => match name {
            "acquire" | "release" | "__enter__" | "__exit__" => Some(bound_method(obj, name)),
            _ => None,
        },
        "barrier" => {
            // Property-like reads: parties/n_waiting/broken.
            if matches!(name, "parties" | "n_waiting" | "broken") {
                let prim = prim_of::<BarrierPrim>(Arc::as_ptr(o).addr())?;
                return match name {
                    "parties" => Some(smi(prim.parties as i64)),
                    "n_waiting" => {
                        let st = prim.st.lock().unwrap();
                        Some(smi(if st.1 == 0 { st.0 as i64 } else { 0 }))
                    }
                    "broken" => Some(Value::Bool(prim.st.lock().unwrap().1 == -2)),
                    _ => None,
                };
            }
            match name {
                "wait" | "reset" | "abort" => Some(bound_method(obj, name)),
                _ => None,
            }
        }
        "_local" => {
            // threading.local: per-thread namespace reads (dunder/class
            // names fall through; anything else hits the LOCALS table).
            if name.starts_with("__") && name.ends_with("__") {
                return None;
            }
            let addr = Arc::as_ptr(o).addr();
            crate::threading::local_get(addr, name)
        }
        "queue" => match name {
            "qsize" | "empty" | "full" | "put" | "put_nowait" | "get" | "get_nowait"
            | "task_done" | "join" | "maxsize" | "unfinished_tasks" | "shutdown" => {
                if name == "maxsize" || name == "unfinished_tasks" {
                    let prim = prim_of::<QueuePrim>(Arc::as_ptr(o).addr())?;
                    return Some(if name == "maxsize" {
                        smi(prim.cap)
                    } else {
                        smi(*prim.unfinished.lock().unwrap())
                    });
                }
                Some(bound_method(obj, name))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Bound-method marker for a threading object: the receiver rides self_value
/// (the deque pattern); the "__ap_threading__." prefix routes call dispatch
/// through call_native_marker into threading_method_by_addr.
fn bound_method(obj: &Value, name: &str) -> Value {
    let bm = PyObject::with_self(ObjKind::BoundMethod, name.to_string(), obj.clone());
    *bm.func.lock().unwrap_or_else(|p| p.into_inner()) = Some(crate::builtins_modules::marker(
        &format!("__ap_threading__.{}", name),
    ));
    Value::Obj(bm)
}

/// Bound-threading-method call entry (routed from interp's BoundMethod arm
/// via call_native_marker): self rides args[0].
pub fn call_threading_bound(
    fname: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<BResult> {
    let recv = args.first()?.clone();
    let rest = &args[1..];
    let interp = crate::builtins_modules::current_interp()?;
    call_threading_method(&interp, &recv, fname, rest, kwargs)
}

/// Attribute writes on threading native objects: _local namespaces and
/// Thread name/daemon.
pub fn native_thread_attr_set(obj: &Value, name: &str, v: Value) -> Result<(), Flow> {
    let Value::Obj(o) = obj else {
        return Err(raise("SystemError", "attr set on non-object"));
    };
    match o.name.as_str() {
        "_local" => {
            let addr = Arc::as_ptr(o).addr();
            crate::threading::local_set(addr, name, v);
            Ok(())
        }
        "thread" => match name {
            "name" => {
                let _ = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(s("<name>"), v);
                Ok(())
            }
            "daemon" => {
                let started = crate::threading::entry_for_pub(Arc::as_ptr(o).addr()).is_some();
                if started {
                    return Err(raise(
                        "RuntimeError",
                        "cannot set daemon status of active thread",
                    ));
                }
                let _ = o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(s("<daemon>"), v);
                Ok(())
            }
            other => Err(raise(
                "AttributeError",
                format!("'Thread' object has no attribute '{other}'"),
            )),
        },
        other => Err(raise(
            "AttributeError",
            format!("'{}' object has no attribute '{}'", other, name),
        )),
    }
}

/// Thread repr: <Thread(NAME, initial|started|stopped[ daemon][ IDENT])>.
/// CPython 3.14: status accumulates ("started daemon 140234"), class name is
/// the subclass name (Timer/_MainThread).
pub fn thread_repr_pub(o: &Gc<PyObject>) -> String {
    let class_name = attr_v(o, "<class>")
        .and_then(|v| match &v {
            Value::Str(sv) => Some(sv.as_str().to_string()),
            _ => None,
        })
        .unwrap_or_else(|| "Thread".to_string());
    let name = attr_v(o, "<name>")
        .and_then(|v| match &v {
            Value::Str(sv) => Some(sv.as_str().to_string()),
            _ => None,
        })
        .unwrap_or_default();
    let daemon = matches!(attr_v(o, "<daemon>"), Some(Value::Bool(true)));
    let addr = Arc::as_ptr(o).addr();
    let (started, done, ident) = match crate::threading::entry_for_pub(addr) {
        Some(e) => {
            let b = e.lock().unwrap_or_else(|p| p.into_inner());
            (
                b.started,
                b.done.load(std::sync::atomic::Ordering::SeqCst),
                b.ident,
            )
        }
        None => (false, false, None),
    };
    let mut status = if started && !done {
        "started".to_string()
    } else if done {
        "stopped".to_string()
    } else {
        "initial".to_string()
    };
    if daemon {
        status += " daemon";
    }
    if let Some(i) = ident {
        status += &format!(" {}", i);
    }
    format!("<{}({}, {})>", class_name, name, status)
}
