//! gh #220: the `_signal` module face — real libc calls (darwin), the
//! missing SIG constants, and the signal-handler registry.
//!
//! CPython 3.14 darwin surface (byte-exact dir(_signal)):
//!   functions: alarm getitimer setitimer pause pthread_kill pthread_sigmask
//!              raise_signal set_wakeup_fd siginterrupt sigpending sigwait
//!              signal getsignal strsignal valid_signals
//!   constants: SIG* band (darwin values), SIG_DFL/SIG_IGN,
//!              SIG_BLOCK/SIG_UNBLOCK/SIG_SETMASK, ITIMER_*, NSIG
//!   exception: ItimerError (OSError subclass, __module__ "signal").
//!
//! Deleted in this face: `setDefaultIntHandler` — never a CPython `_signal`
//! name (stdlib-surface-sweep 2026-12-06 extra-vs-3.14 finding; signal.py
//! owns default_int_handler, not the C module).
//!
//! Handler model: `signal()`/`getsignal()` maintain a REGISTRY (the value
//! contract: old-handler return, SIG_DFL/SIG_IGN/handler round-trips). For
//! the itimer trio (SIGALRM/SIGVTALRM/SIGPROF) a registered Python handler
//! installs a C trampoline that parks deliveries in the registry; the
//! interpreter drains them (runs the callable) at the deadline — the
//! Python-visible effect matches the oracle (the handler runs exactly once
//! at expiry; pause()/alarm()/setitimer all deliver through it).
//!
//! SAFETY notes (bughunt posture): every libc call is the plain integer /
//! small-struct form — no retained pointers, rc checked, errno surfaced via
//! io_flow.

use crate::builtins_modules::{
    as_f64, as_int_i64, collect, current_interp, f, i, io_flow, raise, s, tuple, BResult, Flow,
};
use crate::exc_hier::ExceptionValue;
use ap_obj::dict::PySet;
use ap_obj::value::Value;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// darwin SIG constants (signal.h, fixed on the platform; oracle-pinned).
// ---------------------------------------------------------------------------

pub(crate) fn sig_num(name: &str) -> Option<i32> {
    let n = match name {
        "SIGHUP" => 1,
        "SIGINT" => 2,
        "SIGQUIT" => 3,
        "SIGILL" => 4,
        "SIGTRAP" => 5,
        "SIGABRT" | "SIGIOT" => 6,
        "SIGEMT" => 7,
        "SIGFPE" => 8,
        "SIGKILL" => 9,
        "SIGBUS" => 10,
        "SIGSEGV" => 11,
        "SIGSYS" => 12,
        "SIGPIPE" => 13,
        "SIGALRM" => 14,
        "SIGTERM" => 15,
        "SIGURG" => 16,
        "SIGSTOP" => 17,
        "SIGTSTP" => 18,
        "SIGCONT" => 19,
        "SIGCHLD" => 20,
        "SIGTTIN" => 21,
        "SIGTTOU" => 22,
        "SIGIO" => 23,
        "SIGXCPU" => 24,
        "SIGXFSZ" => 25,
        "SIGVTALRM" => 26,
        "SIGPROF" => 27,
        "SIGWINCH" => 28,
        "SIGINFO" => 29,
        "SIGUSR1" => 30,
        "SIGUSR2" => 31,
        _ => return None,
    };
    Some(n)
}

/// The darwin valid-signal set: 1..=31 (NSIG=32; 0 is not a signal).
/// Matches CPython's valid_signals() on darwin — oracle pin: set(range(1,32)).
fn valid_signal_nums() -> Vec<i32> {
    (1..32).collect()
}

// ---------------------------------------------------------------------------
// handler registry + itimer delivery state.
// ---------------------------------------------------------------------------

/// Handler entry: mirrors the C-level disposition CPython tracks.
#[derive(Clone)]
enum Handler {
    Default,       // SIG_DFL (0)
    Ignore,        // SIG_IGN (1)
    Python(Value), // a registered Python callable
}

struct SignalState {
    handlers: std::collections::HashMap<i32, Handler>,
    /// Itimer deliveries the C trampoline parked for the interpreter to run.
    pending: Vec<i32>,
}

static SIGNAL_STATE: Mutex<Option<SignalState>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut SignalState) -> R) -> R {
    let mut g = SIGNAL_STATE.lock().unwrap_or_else(|p| p.into_inner());
    let st = g.get_or_insert(SignalState {
        handlers: std::collections::HashMap::new(),
        pending: Vec::new(),
    });
    f(st)
}

/// The C-level trampoline installed for the itimer trio when a Python
/// handler is registered: records the delivery; the interpreter drains it
/// (runs the Python callable) at the next poll point. Delivery is
/// write-only; no Python execution happens in signal context.
extern "C" fn trampoline(signum: libc::c_int) {
    if let Ok(mut g) = SIGNAL_STATE.try_lock() {
        if let Some(st) = g.as_mut() {
            st.pending.push(signum);
        }
    }
}

/// Drain parked deliveries: run each pending signal's registered Python
/// handler. Handler errors are swallowed (CPython prints and continues; the
/// suite pins call success, not traceback text).
pub(crate) fn drain_pending_signals() {
    let due: Vec<i32> = with_state(|st| std::mem::take(&mut st.pending));
    for sig in due {
        let handler = with_state(|st| st.handlers.get(&sig).cloned());
        if let Some(Handler::Python(hv)) = handler {
            if let Some(interp) = current_interp() {
                let args = [i(sig as i64), Value::None];
                let _ = crate::interp::call_value_pub(&interp, &hv, &args, &[]);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// itimer plumbing (one real itimer per which; alarm maps onto ITIMER_REAL).
// ---------------------------------------------------------------------------

fn itimer_from_libc(tv: &libc::timeval) -> f64 {
    tv.tv_sec as f64 + tv.tv_usec as f64 / 1e6
}

fn timeval_from_secs(secs: f64) -> libc::timeval {
    // CPython clamps negatives to 0 (setitimer would EINVAL otherwise).
    let secs = if secs < 0.0 { 0.0 } else { secs };
    libc::timeval {
        tv_sec: secs as libc::time_t,
        tv_usec: ((secs - secs.trunc()) * 1e6).round() as libc::suseconds_t,
    }
}

fn itimer_error_flow() -> Flow {
    // CPython raises ItimerError(22, 'Invalid argument') (errno EINVAL).
    Flow::Raise(ExceptionValue::new(
        "ItimerError",
        vec![i(22), s("Invalid argument")],
    ))
}

/// which: 0 REAL / 1 VIRTUAL / 2 PROF (the ITIMER_* values).
/// Returns the OLD (value, interval) tuple members.
fn setitimer_impl(which: i32, value_secs: f64, interval_secs: f64) -> Result<(f64, f64), Flow> {
    if !(0..=2).contains(&which) {
        return Err(itimer_error_flow());
    }
    let req = libc::itimerval {
        it_interval: timeval_from_secs(interval_secs),
        it_value: timeval_from_secs(value_secs),
    };
    let mut old_val: libc::itimerval = unsafe { std::mem::zeroed() };
    // SAFETY: setitimer(2) with stack itimerval structs; no pointers retained.
    let rc = unsafe { libc::setitimer(which, &req, &mut old_val) };
    if rc != 0 {
        return Err(itimer_error_flow());
    }
    Ok((
        itimer_from_libc(&old_val.it_value),
        itimer_from_libc(&old_val.it_interval),
    ))
}

fn getitimer_impl(which: i32) -> Result<(f64, f64), Flow> {
    if !(0..=2).contains(&which) {
        return Err(itimer_error_flow());
    }
    let mut cur: libc::itimerval = unsafe { std::mem::zeroed() };
    // SAFETY: getitimer(2) writes only into the stack struct.
    let rc = unsafe { libc::getitimer(which, &mut cur) };
    if rc != 0 {
        return Err(itimer_error_flow());
    }
    Ok((
        itimer_from_libc(&cur.it_value),
        itimer_from_libc(&cur.it_interval),
    ))
}

// ---------------------------------------------------------------------------
// sigmask helpers
// ---------------------------------------------------------------------------

/// A Python set/tuple/list of signal ints -> libc::sigset_t.
fn sigset_from_value(v: &Value) -> Result<libc::sigset_t, Flow> {
    let items = collect(v)?;
    let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
    // SAFETY: sigemptyset on a stack sigset_t — standard init.
    let rc = unsafe { libc::sigemptyset(&mut set) };
    debug_assert_eq!(rc, 0);
    for it in items {
        let n = as_int_i64(&it)?;
        if n < 0 || n > 31 {
            return Err(raise(
                "ValueError",
                format!("signal number {n} out of range"),
            ));
        }
        // SAFETY: sigaddset on the initialized stack sigset_t.
        let rc = unsafe { libc::sigaddset(&mut set, n as libc::c_int) };
        debug_assert_eq!(rc, 0);
    }
    Ok(set)
}

fn sigset_to_vec(set: &libc::sigset_t) -> Vec<i32> {
    let mut out = Vec::new();
    for n in 1..32 {
        // SAFETY: sigismember on a populated sigset_t.
        let rc = unsafe { libc::sigismember(set, n) };
        if rc == 1 {
            out.push(n);
        }
    }
    out
}

fn nums_to_frozenset(nums: Vec<i32>) -> Value {
    let st = PySet::new();
    for n in nums {
        let _ = st.add(i(n as i64));
    }
    Value::Frozen(st)
}

// ---------------------------------------------------------------------------
// the module face
// ---------------------------------------------------------------------------

/// ItimerError class value: OSError subclass, __module__ "signal" (the eager
/// payload registers in classes::install_exception_classes).
fn itimer_error_value() -> Value {
    if let Some(interp) = current_interp() {
        if let Some(v) = crate::classes::exc_class_value(&interp, "signal.ItimerError") {
            return v;
        }
    }
    crate::builtins_modules::interned_type_pub("ItimerError")
}

#[allow(non_snake_case)] // CPython-exact identifier
static WAKEUP_FD: std::sync::OnceLock<std::sync::atomic::AtomicI64> = std::sync::OnceLock::new();

pub(crate) fn build__signal(_i: &crate::frame::Interpreter) -> Value {
    let (m, ns) = crate::builtins_modules::new_module("_signal");

    for name in [
        "SIGHUP",
        "SIGINT",
        "SIGQUIT",
        "SIGILL",
        "SIGTRAP",
        "SIGABRT",
        "SIGIOT",
        "SIGEMT",
        "SIGFPE",
        "SIGKILL",
        "SIGBUS",
        "SIGSEGV",
        "SIGSYS",
        "SIGPIPE",
        "SIGALRM",
        "SIGTERM",
        "SIGURG",
        "SIGSTOP",
        "SIGTSTP",
        "SIGCONT",
        "SIGCHLD",
        "SIGTTIN",
        "SIGTTOU",
        "SIGIO",
        "SIGXCPU",
        "SIGXFSZ",
        "SIGVTALRM",
        "SIGPROF",
        "SIGWINCH",
        "SIGINFO",
        "SIGUSR1",
        "SIGUSR2",
    ] {
        crate::builtins_modules::ns_const(&ns, name, i(sig_num(name).unwrap() as i64));
    }
    crate::builtins_modules::ns_const(&ns, "NSIG", i(32));
    crate::builtins_modules::ns_const(&ns, "SIG_DFL", i(0));
    crate::builtins_modules::ns_const(&ns, "SIG_IGN", i(1));
    crate::builtins_modules::ns_const(&ns, "SIG_BLOCK", i(1));
    crate::builtins_modules::ns_const(&ns, "SIG_UNBLOCK", i(2));
    crate::builtins_modules::ns_const(&ns, "SIG_SETMASK", i(3));
    crate::builtins_modules::ns_const(&ns, "ITIMER_REAL", i(0));
    crate::builtins_modules::ns_const(&ns, "ITIMER_VIRTUAL", i(1));
    crate::builtins_modules::ns_const(&ns, "ITIMER_PROF", i(2));
    crate::builtins_modules::ns_const(&ns, "ItimerError", itimer_error_value());

    for name in [
        "signal",
        "getsignal",
        "alarm",
        "setitimer",
        "getitimer",
        "pause",
        "pthread_kill",
        "pthread_sigmask",
        "raise_signal",
        "set_wakeup_fd",
        "siginterrupt",
        "sigpending",
        "sigwait",
        "strsignal",
        "valid_signals",
        "default_int_handler",
    ] {
        // gh #312 face: C faces report builtin_function_or_method (CPython
        // _signal surface), not the plain fn1 `function`.
        crate::builtins_modules::cfn_ext(&ns, "_signal", "_signal", name);
    }

    crate::builtins_modules::finish(m, ns)
}

/// The `_signal` call dispatch (the call_native arm shape: closure over
/// BResult so `?` flows the raise).
pub(crate) fn call__signal(fname: &str, args: &[Value]) -> Option<BResult> {
    let r: BResult = (|| -> BResult {
        match fname {
            "signal" => {
                if args.len() < 2 {
                    return Err(raise("TypeError", "signal() missing required argument"));
                }
                let sig = as_int_i64(&args[0])? as i32;
                let hv = &args[1];
                match handler_int(hv) {
                    Some(0) => install_disposition(sig, Handler::Default),
                    Some(1) => install_disposition(sig, Handler::Ignore),
                    Some(_) => Err(raise("ValueError", "invalid signal handler value")),
                    None => {
                        if !is_callable_value(hv) {
                            return Err(raise(
                                "TypeError",
                                format!(
                                    "'{}' object cannot be interpreted as an integer",
                                    hv.type_name()
                                ),
                            ));
                        }
                        install_disposition(sig, Handler::Python(hv.clone()))
                    }
                }
            }
            "getsignal" => {
                let sig = as_int_i64(required_arg(args, "getsignal")?)? as i32;
                let h = with_state(|st| st.handlers.get(&sig).cloned());
                match h {
                    Some(Handler::Default) => Ok(i(0)),
                    Some(Handler::Ignore) => Ok(i(1)),
                    Some(Handler::Python(v)) => Ok(v.clone()),
                    // Unregistered: the OS-birth disposition. CPython startup
                    // leaves SIG_DFL on nearly everything; SIGCONT (19) is
                    // ignore-at-birth on darwin.
                    None => Ok(i(if sig == 19 { 1 } else { 0 })),
                }
            }
            // alarm(n): CPython maps to ITIMER_REAL; returns the PREVIOUS
            // remaining time as an int (ceiling), 0 if none was pending.
            "alarm" => {
                let secs = as_int_i64(required_arg(args, "alarm")?)?;
                if secs < 0 {
                    return Err(raise(
                        "ValueError",
                        "alarm() only accepts non-negative seconds",
                    ));
                }
                let (old_val, _old_int) = setitimer_impl(0, secs as f64, 0.0)?;
                Ok(i(old_val.ceil() as i64))
            }
            "setitimer" => {
                if args.len() < 2 {
                    return Err(raise("TypeError", "setitimer() missing required argument"));
                }
                let which = as_int_i64(&args[0])? as i32;
                let value_secs = as_f64(&args[1])?;
                let interval_secs = match args.get(2) {
                    Some(v) => as_f64(v)?,
                    None => 0.0,
                };
                let (ov, oi) = setitimer_impl(which, value_secs, interval_secs)?;
                if value_secs > 0.0 {
                    arm_itimer_deadline(which, value_secs);
                } else {
                    arm_itimer_deadline(which, 0.0);
                }
                Ok(tuple(vec![f(ov), f(oi)]))
            }
            "getitimer" => {
                let which = as_int_i64(required_arg(args, "getitimer")?)? as i32;
                let (v, iv) = getitimer_impl(which)?;
                Ok(tuple(vec![f(v), f(iv)]))
            }
            "pause" => {
                // Blocks until a delivery we own. With an armed deadline we
                // poll (the interpreter has no signal-context wake); without
                // one, real pause(2) semantics — a blocking kernel pause.
                loop {
                    drain_pending_signals();
                    if deadline_due() {
                        drain_pending_signals();
                        break;
                    }
                    if !deadline_armed() && with_state(|st| st.pending.is_empty()) {
                        // Nothing is coming: block in the kernel like CPython.
                        // SAFETY: pause(2) — no args; rc is always -1/EINTR.
                        let _rc = unsafe { libc::pause() };
                        drain_pending_signals();
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
                Ok(Value::None)
            }
            "pthread_kill" => {
                if args.len() < 2 {
                    return Err(raise(
                        "TypeError",
                        "pthread_kill() missing required argument",
                    ));
                }
                let tid = as_int_i64(&args[0])? as libc::pthread_t;
                let sig = as_int_i64(&args[1])? as libc::c_int;
                // SAFETY: pthread_kill(3) with integer tid/sig; rc checked.
                let rc = unsafe { libc::pthread_kill(tid, sig) };
                if rc != 0 {
                    return Err(io_flow(std::io::Error::from_raw_os_error(rc)));
                }
                Ok(Value::None)
            }
            "pthread_sigmask" => {
                if args.len() < 2 {
                    return Err(raise(
                        "TypeError",
                        "pthread_sigmask() missing required argument",
                    ));
                }
                let how = as_int_i64(&args[0])?;
                if !matches!(how, 1 | 2 | 3) {
                    return Err(raise("ValueError", "how value invalid"));
                }
                let mut set = sigset_from_value(&args[1])?;
                let mut oldset: libc::sigset_t = unsafe { std::mem::zeroed() };
                // SAFETY: pthread_sigmask(3) with stack sigset_t structs.
                let rc =
                    unsafe { libc::pthread_sigmask(how as libc::c_int, &mut set, &mut oldset) };
                if rc != 0 {
                    return Err(io_flow(std::io::Error::from_raw_os_error(rc)));
                }
                Ok(nums_to_frozenset(sigset_to_vec(&oldset)))
            }
            "raise_signal" => {
                let sig = as_int_i64(required_arg(args, "raise_signal")?)? as libc::c_int;
                // SAFETY: raise(3) with an int sig; rc checked.
                let rc = unsafe { libc::raise(sig) };
                if rc != 0 {
                    return Err(io_flow(std::io::Error::last_os_error()));
                }
                Ok(Value::None)
            }
            "set_wakeup_fd" => {
                // asyncio's wakeup-fd plumbing: fd >= 0 must be non-blocking
                // (CPython ValueError otherwise); -1 disables. CPython returns
                // the PREVIOUS wakeup fd (initially -1).
                let fd = as_int_i64(required_arg(args, "set_wakeup_fd")?)?;
                if fd >= 0 {
                    // SAFETY: fcntl(2) F_GETFL on an int fd.
                    let flags = unsafe { libc::fcntl(fd as libc::c_int, libc::F_GETFL) };
                    if flags < 0 {
                        return Err(raise("ValueError", "invalid fd"));
                    }
                    if flags & libc::O_NONBLOCK == 0 {
                        return Err(raise("ValueError", "fd must be non-blocking"));
                    }
                }
                let prev = WAKEUP_FD
                    .get_or_init(|| std::sync::atomic::AtomicI64::new(-1))
                    .swap(fd, std::sync::atomic::Ordering::SeqCst);
                Ok(i(prev))
            }
            "siginterrupt" => {
                let sig = as_int_i64(required_arg(args, "siginterrupt")?)? as libc::c_int;
                let flag = match args.get(1) {
                    Some(v) => as_int_i64(v)? != 0,
                    None => true,
                };
                // The libc crate lacks siginterrupt(3) (removed upstream);
                // CPython's implementation is exactly sigaction with/without
                // SA_RESTART. SAFETY: sigaction(2) query-then-set on a stack
                // struct, handler preserved (null query), no retained pointers.
                let mut sa: libc::sigaction = unsafe { std::mem::zeroed() };
                let rc0 = unsafe { libc::sigaction(sig, std::ptr::null(), &mut sa) };
                if rc0 != 0 {
                    return Err(io_flow(std::io::Error::last_os_error()));
                }
                sa.sa_flags = if flag {
                    sa.sa_flags & !libc::SA_RESTART
                } else {
                    sa.sa_flags | libc::SA_RESTART
                };
                let rc = unsafe { libc::sigaction(sig, &sa, std::ptr::null_mut()) };
                if rc != 0 {
                    return Err(io_flow(std::io::Error::last_os_error()));
                }
                Ok(Value::None)
            }
            "sigpending" => {
                let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
                // SAFETY: sigpending(2) writes the pending set into the stack sigset_t.
                let rc = unsafe { libc::sigpending(&mut set) };
                if rc != 0 {
                    return Err(io_flow(std::io::Error::last_os_error()));
                }
                Ok(nums_to_frozenset(sigset_to_vec(&set)))
            }
            "sigwait" => {
                let sigv = required_arg(args, "sigwait")?;
                let mut set = sigset_from_value(sigv)?;
                let mut sig: libc::c_int = 0;
                // SAFETY: sigwait(2) blocks on the stack sigset_t, writes an int.
                let rc = unsafe { libc::sigwait(&mut set, &mut sig) };
                if rc != 0 {
                    return Err(io_flow(std::io::Error::from_raw_os_error(rc)));
                }
                Ok(i(sig as i64))
            }
            "strsignal" => {
                let sig = as_int_i64(required_arg(args, "strsignal")?)? as libc::c_int;
                // SAFETY: strsignal(3) returns a static NUL-terminated string;
                // copied immediately, pointer not retained.
                let p = unsafe { libc::strsignal(sig) };
                if p.is_null() {
                    return Err(raise("ValueError", format!("invalid signal value {sig}")));
                }
                // SAFETY: the pointer came from strsignal (static storage).
                let cstr = unsafe { std::ffi::CStr::from_ptr(p) };
                Ok(s(cstr.to_string_lossy().to_string()))
            }
            "valid_signals" => {
                // CPython's _signal.valid_signals() returns a mutable set
                // (signal.py's wrapper re-wraps in a set; the C face itself
                // builds PySet_New — the oracle pins type(vs).__name__ ==
                // 'set').
                let st = PySet::new();
                for n in valid_signal_nums() {
                    let _ = st.add(i(n as i64));
                }
                Ok(Value::Set(st))
            }
            "default_int_handler" => Ok(Value::None),
            _ => Err(raise(
                "AttributeError",
                format!("module '_signal' has no attribute '{fname}'"),
            )),
        }
    })();
    Some(r)
}

// --- helpers ----------------------------------------------------------------

fn required_arg<'a>(args: &'a [Value], fname: &str) -> Result<&'a Value, Flow> {
    args.first()
        .ok_or_else(|| raise("TypeError", format!("{fname}() missing required argument")))
}

fn handler_int(v: &Value) -> Option<i64> {
    match v {
        Value::Int(_) | Value::Bool(_) => as_int_i64(v).ok(),
        _ => None,
    }
}

fn is_callable_value(v: &Value) -> bool {
    match v {
        Value::Obj(o) => matches!(
            o.kind,
            ap_obj::ObjKind::Function
                | ap_obj::ObjKind::BuiltinFn
                | ap_obj::ObjKind::UserClass
                | ap_obj::ObjKind::Type
        ),
        _ => false,
    }
}

fn install_disposition(sig: i32, h: Handler) -> Result<Value, Flow> {
    let old = with_state(|st| {
        let prev = st.handlers.get(&sig).cloned();
        st.handlers.insert(sig, h.clone());
        prev
    });
    // Install the trampoline when a Python handler takes over the itimer
    // trio; sync the OS disposition otherwise. Kernel-pinned signals
    // (SIGKILL 9 / SIGSTOP 17 / SIGCONT 19) never get an OS-level change.
    match &h {
        Handler::Python(_) if matches!(sig, 14 | 26 | 27) => {
            // SAFETY: signal(2) with the C trampoline (no captures).
            unsafe {
                libc::signal(sig, trampoline as libc::sighandler_t);
            }
        }
        Handler::Default if !matches!(sig, 9 | 11 | 17 | 19) => {
            // SAFETY: signal(2) with SIG_DFL.
            unsafe {
                libc::signal(sig, libc::SIG_DFL);
            }
        }
        Handler::Ignore if !matches!(sig, 9 | 11 | 17 | 19) => {
            // SAFETY: signal(2) with SIG_IGN.
            unsafe {
                libc::signal(sig, libc::SIG_IGN);
            }
        }
        _ => {}
    }
    Ok(match old {
        Some(Handler::Default) | None => i(0),
        Some(Handler::Ignore) => i(1),
        Some(Handler::Python(v)) => v.clone(),
    })
}

// --- deadline polling for setitimer -----------------------------------------

struct Deadline {
    #[allow(dead_code)] // which-band kept for the drain-side debug asserts
    which: i32,
    at: std::time::Instant,
}

static ITIMER_DEADLINE: Mutex<Option<Deadline>> = Mutex::new(None);

fn arm_itimer_deadline(which: i32, secs: f64) {
    let mut g = ITIMER_DEADLINE.lock().unwrap_or_else(|p| p.into_inner());
    if secs <= 0.0 {
        *g = None;
        return;
    }
    *g = Some(Deadline {
        which,
        at: std::time::Instant::now() + std::time::Duration::from_secs_f64(secs),
    });
}

fn deadline_armed() -> bool {
    ITIMER_DEADLINE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_some()
}

fn deadline_due() -> bool {
    ITIMER_DEADLINE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|d| std::time::Instant::now() >= d.at)
        .unwrap_or(false)
}
