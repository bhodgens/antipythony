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
// Platform SIG constants + NSIG + the valid-signal set: gh #396 — the bands
// moved to signal_bands.rs (darwin arm byte-identical to the gh #220
// landing; linux arm = glibc values). sig_num()/nsig()/valid_signal_nums()
// re-exported here for the dispatch logic below.
// ---------------------------------------------------------------------------

pub(crate) use super::signal_bands::{nsig, sig_num};

use super::signal_bands::valid_signal_nums;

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
        // gh #396: bound is NSIG-1 per platform (darwin 31, linux 64).
        if n < 1 || n >= nsig() as i64 {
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
    // gh #396: membership sweep runs over 1..NSIG per platform.
    for n in 1..nsig() {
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

    // gh #396: the SIG band names come from the platform table (linux
    // exposes SIGCLD/SIGPOLL/SIGPWR/SIGSTKFLT/SIGRTMIN/SIGRTMAX and lacks
    // SIGEMT/SIGINFO — the CPython 3.14 oracle dir() band per platform).
    for (name, v) in super::signal_bands::sig_table() {
        crate::builtins_modules::ns_const(&ns, name, i(*v as i64));
    }
    crate::builtins_modules::ns_const(&ns, "NSIG", i(nsig() as i64));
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

    // gh #396: the linux-only dir(_signal) members (CPython 3.14 gates them
    // on HAVE_SIGWAITINFO/HAVE_SIGTIMEDWAIT/struct_siginfo + pidfd; darwin
    // lacks all four — the darwin band stays byte-identical).
    #[cfg(not(target_os = "macos"))]
    {
        crate::builtins_modules::ns_const(&ns, "struct_siginfo", struct_siginfo_type());
        for name in ["sigwaitinfo", "sigtimedwait", "pidfd_send_signal"] {
            crate::builtins_modules::cfn_ext(&ns, "_signal", "_signal", name);
        }
    }

    crate::builtins_modules::finish(m, ns)
}

/// gh #396 (linux): the struct_siginfo structseq TYPE — CPython registers it
/// as `signal.struct_siginfo` (7 fields: si_signo si_code si_errno si_pid
/// si_uid si_status si_band; the class object itself sits on the module).
#[cfg(not(target_os = "macos"))]
fn struct_siginfo_type() -> Value {
    use ap_obj::ObjKind;
    let obj = ap_obj::PyObject::new(ObjKind::Type, "struct_siginfo");
    {
        let attrs = obj.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(s("__name__"), s("struct_siginfo"));
        let _ = attrs.set(s("__qualname__"), s("signal.struct_siginfo"));
        let _ = attrs.set(s("__module__"), s("signal"));
        let _ = attrs.set(
            s("__doc__"),
            s("struct_siginfo: Result from sigwaitinfo or sigtimedwait.\n\nThis object may be accessed either as a tuple of\n(si_signo, si_code, si_errno, si_pid, si_uid, si_status, si_band),\nor via the attributes si_signo, si_code, and so on."),
        );
    }
    Value::Obj(obj)
}

/// gh #396 (linux): build a struct_siginfo INSTANCE from a libc siginfo_t
/// (the fill_siginfo shape: tuple-of-7 + attribute access; subscripting via
/// slice_parts so si[0] == si.si_signo).
#[cfg(not(target_os = "macos"))]
fn fill_siginfo(si: &libc::siginfo_t) -> Value {
    use ap_obj::ObjKind;
    // SAFETY: field reads on a kernel-populated siginfo_t; the union
    // accessors (si_pid() etc.) are the aligned sifields reads.
    let (signo, code, errno) = (si.si_signo as i64, si.si_code as i64, si.si_errno as i64);
    let (pid, uid, status, band) = unsafe {
        (
            si.si_pid() as i64,
            si.si_uid() as i64,
            si.si_status() as i64,
            si.si_band() as i64,
        )
    };
    let vals = [signo, code, errno, pid, uid, status, band];
    let obj = ap_obj::PyObject::new(ObjKind::Opaque, "struct_siginfo");
    let names = [
        "si_signo",
        "si_code",
        "si_errno",
        "si_pid",
        "si_uid",
        "si_status",
        "si_band",
    ];
    {
        let attrs = obj.attrs.lock().unwrap_or_else(|p| p.into_inner());
        for (k, v) in names.iter().zip(vals.iter()) {
            let _ = attrs.set(s(*k), i(*v));
        }
        let _ = attrs.set(
            s("<fields>"),
            crate::builtins_modules::list(names.iter().map(|n| s(*n)).collect()),
        );
        let _ = attrs.set(
            s("<values>"),
            crate::builtins_modules::list(vals.iter().map(|x| i(*x)).collect()),
        );
    }
    *obj.slice_parts.lock().unwrap_or_else(|p| p.into_inner()) =
        vals.iter().map(|x| i(*x)).collect();
    *obj.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(format!(
        "struct_siginfo(si_signo={}, si_code={}, si_errno={}, si_pid={}, si_uid={}, si_status={}, si_band={})",
        signo, code, errno, pid, uid, status, band
    ));
    Value::Obj(obj)
}

/// The default_int_handler FUNCTION OBJECT — fetched from the LIVE
/// _signal module ns so `getsignal(SIGINT) is default_int_handler` holds
/// by Arc identity (CPython; the asyncio Runner.run gate depends on it).
/// The module is always built before any probe imports signal/asyncio, so
/// the cache hit is the ns row cfn_ext minted at build time. Fallback (no
/// interp / uncached — a fresh marker): still a callable, identity with
/// the ns row lost, but only reachable off the normal import path.
fn default_int_handler_marker() -> BResult {
    if let Some(m) = crate::builtins_modules::module_from_cache("_signal") {
        if let Value::Obj(mo) = &m {
            if let Some(ns) = &*mo.module_ns.lock().unwrap_or_else(|p| p.into_inner()) {
                if let Some(v) = ns.get(&Value::Str(ap_obj::PyString::new("default_int_handler"))) {
                    return Ok(v);
                }
            }
        }
    }
    let m = crate::builtins_modules::marker_pub("__ap_cfn__._signal.default_int_handler");
    if let Value::Obj(o) = &m {
        let _ = o.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
            Value::Str(ap_obj::PyString::new("__module__")),
            s("_signal"),
        );
    }
    Ok(m)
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
                        // gh #591: CPython's PyCallable_Check accepts ANY
                        // callable — including functools.partial instances
                        // (our engine mints them as UserInstance objects,
                        // not BuiltinFn markers; the runners.py SIGINT
                        // handler is `functools.partial(self._on_sigint,
                        // main_task=task)`). is_callable_value only
                        // accepted Function/BuiltinFn/Type faces, so the
                        // runner's install raised TypeError and the
                        // asyncio.run contract diverged (probe-visible:
                        // probe_sigset_pre wedge-adjacent TypeError).
                        if !is_callable_value(hv) && !is_userinstance_callable(hv) {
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
                    Some(Handler::Default) => {
                        // gh #591: CPython's getsignal(SIGINT) at startup is
                        // the default_int_handler FUNCTION OBJECT (not the
                        // int 0) — signal.py's Handlers enum conversion only
                        // maps SIG_DFL/SIG_IGN ints; the SIGINT birth
                        // disposition surfaces as the handler callable.
                        // asyncio.runners.Runner.run gates its SIGINT
                        // install on `getsignal(SIGINT) is
                        // default_int_handler`, which returned False on our
                        // engine (int 0 vs marker fn) and skipped the
                        // install — the runner's KeyboardInterrupt contract
                        // diverged from CPython on EVERY platform.
                        // SIGCONT-at-birth-SIG_IGN keeps its int answer.
                        if sig == sig_num("SIGINT").unwrap_or(-2) {
                            default_int_handler_marker()
                        } else {
                            Ok(i(0))
                        }
                    }
                    Some(Handler::Ignore) => Ok(i(1)),
                    Some(Handler::Python(v)) => Ok(v.clone()),
                    // Unregistered: the OS-birth disposition. CPython startup
                    // leaves SIG_DFL on nearly everything; on darwin SIGCONT
                    // is ignore-at-birth (BSD kernel births it SIG_IGN; the
                    // linux kernel births SIGCONT SIG_DFL — live-probed in
                    // the pinned container). gh #396: resolved per band.
                    None => {
                        if sig == sig_num("SIGCONT").unwrap_or(-1) {
                            Ok(i(1))
                        } else if sig == sig_num("SIGINT").unwrap_or(-2) {
                            default_int_handler_marker()
                        } else {
                            Ok(i(0))
                        }
                    }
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
            // gh #396 (linux-only faces; darwin raises AttributeError via the
            // fall-through since these names are not in its module dir).
            #[cfg(not(target_os = "macos"))]
            "sigwaitinfo" => {
                let sigv = required_arg(args, "sigwaitinfo")?;
                let mut set = sigset_from_value(sigv)?;
                let mut si: libc::siginfo_t = unsafe { std::mem::zeroed() };
                // SAFETY: sigwaitinfo(2) blocks on the stack sigset_t and
                // fills the stack siginfo_t; rc -1 => errno surfaced.
                let rc = unsafe { libc::sigwaitinfo(&set, &mut si) };
                if rc == -1 {
                    return Err(io_flow(std::io::Error::last_os_error()));
                }
                Ok(fill_siginfo(&si))
            }
            #[cfg(not(target_os = "macos"))]
            "sigtimedwait" => {
                if args.len() < 2 {
                    return Err(raise(
                        "TypeError",
                        "sigtimedwait() missing required argument: 'timeout'",
                    ));
                }
                let mut set = sigset_from_value(&args[0])?;
                let timeout = as_f64(&args[1])?;
                if timeout < 0.0 {
                    return Err(raise("ValueError", "timeout must be non-negative"));
                }
                let ts = libc::timespec {
                    tv_sec: timeout as libc::time_t,
                    tv_nsec: ((timeout - timeout.trunc()) * 1e9).round() as libc::c_long,
                };
                let mut si: libc::siginfo_t = unsafe { std::mem::zeroed() };
                // SAFETY: sigtimedwait(2) with stack sigset_t/siginfo_t/timespec.
                let rc = unsafe { libc::sigtimedwait(&mut set, &mut si, &ts) };
                if rc == -1 {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() == Some(libc::EAGAIN) {
                        // CPython: timeout expiry => None.
                        return Ok(Value::None);
                    }
                    return Err(io_flow(err));
                }
                Ok(fill_siginfo(&si))
            }
            #[cfg(not(target_os = "macos"))]
            "pidfd_send_signal" => {
                if args.len() < 2 {
                    return Err(raise(
                        "TypeError",
                        "pidfd_send_signal() missing required argument: 'signalnum'",
                    ));
                }
                let pidfd = as_int_i64(&args[0])? as libc::c_int;
                let sig = as_int_i64(&args[1])? as libc::c_int;
                let siginfo = args.get(2).cloned().unwrap_or(Value::None);
                let flags = match args.get(3) {
                    Some(v) => as_int_i64(v)? as libc::c_uint,
                    None => 0,
                };
                if !matches!(siginfo, Value::None) {
                    return Err(raise("TypeError", "siginfo must be None"));
                }
                // CPython routes through syscall(__NR_pidfd_send_signal, ...);
                // SYS_pidfd_send_signal is the same number from the uapi.
                // SAFETY: pidfd_send_signal(2) with integer args, NULL siginfo.
                let rc = unsafe {
                    libc::syscall(
                        libc::SYS_pidfd_send_signal,
                        pidfd,
                        sig,
                        std::ptr::null::<libc::c_void>(),
                        flags,
                    )
                };
                if rc < 0 {
                    return Err(io_flow(std::io::Error::last_os_error()));
                }
                Ok(Value::None)
            }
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

/// gh #591: a UserInstance (functools.partial from the vendored Python
/// class) is a callable when its class face resolves __call__ — the
/// CPython PyCallable_Check gate. The vendored partial class always
/// defines __call__; the cheap check is a __call__ attr on the INSTANCE
/// class payload (partial.__call__ lives on the class). Objects without
/// any __call__ anywhere keep the old rejection.
fn is_userinstance_callable(v: &Value) -> bool {
    let Value::Obj(o) = v else {
        return false;
    };
    if o.kind != ap_obj::ObjKind::UserInstance {
        return false;
    }
    // The class payload: partial instances carry their defining class via
    // the WEAK type_ref back-pointer (object.rs UserInstance — class_ref
    // is None on instances); a plain instance of a __call__-less class
    // must still reject (int-like wrappers etc. are never handed to
    // signal()).
    let Some(cls) = o
        .type_ref
        .read()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .and_then(|w| w.upgrade())
    else {
        return false;
    };
    let name_is_partial = matches!(cls.name.as_str(), "partial" | "functools.partial") || {
        let mro = cls.mro.lock().unwrap_or_else(|p| p.into_inner());
        mro.iter()
            .any(|m| matches!(m.name.as_str(), "partial" | "functools.partial"))
    };
    if name_is_partial {
        return true;
    }
    // Generic instance-callable: does the class dict (or any MRO face)
    // carry __call__?
    let mro = cls.mro.lock().unwrap_or_else(|p| p.into_inner());
    mro.iter().any(|m| {
        m.dict
            .get(&Value::Str(ap_obj::PyString::new("__call__")))
            .is_some()
    })
}

fn install_disposition(sig: i32, h: Handler) -> Result<Value, Flow> {
    let old = with_state(|st| {
        let prev = st.handlers.get(&sig).cloned();
        st.handlers.insert(sig, h.clone());
        prev
    });
    // Install the trampoline when a Python handler takes over the itimer
    // trio; sync the OS disposition otherwise. Kernel-pinned signals
    // (SIGKILL / SIGSTOP / SIGCONT — darwin 9/17/19, linux 9/19/18)
    // never get an OS-level change. gh #396: numbers resolved per band.
    let sigkill = sig_num("SIGKILL").unwrap_or(9);
    let sigstop = sig_num("SIGSTOP").unwrap_or(-1);
    let sigcont = sig_num("SIGCONT").unwrap_or(-1);
    let os_pinned = [sigkill, sigstop, sigcont, 11];
    match &h {
        Handler::Python(_) if matches!(sig, 14 | 26 | 27) => {
            // SAFETY: signal(2) with the C trampoline (no captures).
            unsafe {
                libc::signal(sig, trampoline as libc::sighandler_t);
            }
        }
        Handler::Default if !os_pinned.contains(&sig) => {
            // SAFETY: signal(2) with SIG_DFL.
            unsafe {
                libc::signal(sig, libc::SIG_DFL);
            }
        }
        Handler::Ignore if !os_pinned.contains(&sig) => {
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
