//! `_ctypes` (T5 chain R2): the native dlopen face the torch chain needs.
//!
//! CPython's ctypes.py imports `RTLD_LOCAL/RTLD_GLOBAL`, `dlopen`-backed
//! CDLL machinery, and `ArgumentError` from the C `_ctypes` extension. Our
//! vendored ctypes shim (v0, scrapy-era) was inert: no RTLD constants, and a
//! CDLL whose attribute calls returned 0 — torch/__init__.py:380's
//! `ctypes.CDLL(global_deps_lib_path, mode=ctypes.RTLD_GLOBAL)` died at the
//! constant lookup.
//!
//! THIS module is the native face (real dlopen/dlsym via libc):
//! - RTLD_GLOBAL/RTLD_LOCAL constants (the platform's real values — mach-o
//!   RTLD_GLOBAL=8, RTLD_LOCAL=4, matching CPython-arm).
//! - `dlopen(name, mode)` -> opaque handle int (NULL -> OSError with dlerror
//!   text, CPython-exact "dlopen(<name>, 0x<mode-hex>): ..." prefix).
//! - `CDLL` as a constructor callable: CDLL(path, mode=RTLD_LOCAL) dlopens,
//!   caches the handle per dylib identity (dlopen refcounts — the same file
//!   loaded twice yields the SAME handle, CPython contract), and getattr
//!   resolves symbols via dlsym (missing -> AttributeError "dlsym(...)").
//!
//! Shape decision (recorded per the leaf contract): a native `_ctypes` face
//! plus the EXISTING vendored ctypes shim extended to import from it — the
//! smaller correct shape. Routing the whole `ctypes` module surface through
//! Rust (Option A) would re-implement ~150 lines of shim surface (Structure/
//! POINTER/CFUNCTYPE/c_* types) for no chain gain; CPython itself splits this
//! way (thin ctypes.py over the C _ctypes), so the vendored shim keeps serving
//! its existing consumers (scrapy/webbrowser/platform chains) unchanged.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_obj::value::{PyString, Value};
use ap_obj::PyObject;
use std::collections::HashMap;
use std::sync::Mutex;

use crate::builtins_modules::{finish, new_module, raise, s};

// ---------------------------------------------------------------------------
// Handle table: dlopen returns a raw pointer; the GC heap must never see it
// as an integer-addressable Value, so handles live in a process-global table
// and Python-facing `_handle` is the table KEY (a monotonically increasing
// int). dlopen(3) itself refcounts: the same file dlopened twice returns the
// same OS handle, so keying on (path->slot) preserves the CPython
// `a._handle == b._handle` identity pin while keeping the pointer Rust-side.
// ---------------------------------------------------------------------------

struct DlSlot {
    /// dlopen handle (never null once inserted).
    #[allow(dead_code)]
    ptr: usize,
    /// The path string as passed (CPython stores it for _name/repr).
    #[allow(dead_code)]
    name: String,
}

static DL_TABLE: std::sync::LazyLock<Mutex<HashMap<u64, DlSlot>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
static DL_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn table() -> std::sync::MutexGuard<'static, HashMap<u64, DlSlot>> {
    DL_TABLE.lock().unwrap_or_else(|p| p.into_inner())
}

/// dlopen `name` with `mode`; returns the table KEY for Python (0 on failure
/// with the dlerror text filled into `err`).
/// Public wrapper for the importer's extension-module load path.
pub(crate) fn dlopen_slot_pub(name: Option<&str>, mode: i64) -> Result<u64, String> {
    dlopen_slot(name, mode)
}

fn dlopen_slot(name: Option<&str>, mode: i64) -> Result<u64, String> {
    // CPython _ctypes semantics (pinned live): every dlopen ORs RTLD_NOW
    // (mode=1 -> 0x0003, RTLD_GLOBAL -> 0x000A in the dlerror text).
    let cmode = (mode | libc::RTLD_NOW as i64) as std::ffi::c_int;
    let cpath = match name {
        Some(n) => match std::ffi::CString::new(n) {
            Ok(c) => Some(c),
            Err(_) => return Err("dlopen() failed".to_string()),
        },
        None => None, // dlopen(NULL) = the main program handle (CPython allows it)
    };
    // SAFETY (dlopen FFI — the leaf's purpose): cpath is a live
    // NUL-terminated CString across the call (or NULL for the main-program
    // dlopen); dlerror() is read immediately after the call per the C API;
    // the returned handle stays registered in DL_TABLE until dlclose_slot.
    let handle = unsafe {
        match &cpath {
            Some(c) => libc::dlopen(c.as_ptr(), cmode),
            None => libc::dlopen(std::ptr::null(), cmode),
        }
    };
    if handle.is_null() {
        // SAFETY: per dlopen(3), dlerror() returns NULL or a valid C string;
        // read exactly once right after the failed call.
        let msg = unsafe {
            let p = libc::dlerror();
            match p.is_null() {
                false => std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned(),
                true => format!("dlopen({:?}, {:#06x}) failed", name.unwrap_or("None"), mode),
            }
        };
        return Err(msg);
    }
    // CPython handle-caching contract: dlopen refcounts, so loading the SAME
    // library twice yields the SAME handle (`a._handle == b._handle`). Reuse
    // the existing slot key for an already-loaded name (NULL-name dlopens —
    // the main program — share one slot too).
    let slot_name = name.unwrap_or("").to_string();
    {
        let t = table();
        if let Some((k, _)) = t.iter().find(|(_, s)| s.name == slot_name) {
            return Ok(*k);
        }
    }
    let key = DL_NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // Clear any stale error state from prior probing.
    // SAFETY: dlerror() clear-read per the C API.
    unsafe {
        let _ = libc::dlerror();
    }
    table().insert(
        key,
        DlSlot {
            ptr: handle as usize,
            name: slot_name,
        },
    );
    Ok(key)
}

#[allow(dead_code)]
fn dlclose_slot(key: u64) -> Result<i64, String> {
    let slot = table().remove(&key);
    match slot {
        Some(s) => {
            // SAFETY (dlopen FFI): s.ptr came from a successful dlopen and is
            // only removed from the table here (single close per slot).
            let r = unsafe { libc::dlclose(s.ptr as *mut std::ffi::c_void) };
            Ok(r as i64)
        }
        None => Err(format!("invalid handle {key}")),
    }
}

fn slot_ptr(key: u64) -> Option<*mut std::ffi::c_void> {
    table().get(&key).map(|s| s.ptr as *mut std::ffi::c_void)
}

#[allow(dead_code)]
fn slot_name(key: u64) -> Option<String> {
    table().get(&key).map(|s| s.name.clone())
}

// ---------------------------------------------------------------------------
// Python surface
// ---------------------------------------------------------------------------

/// The `_ctypes` module Value (registry builder).
pub(crate) fn build_ctypes(_interp: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("_ctypes");
    let _ = ns.set(s("RTLD_LOCAL"), i(rtld_local()));
    let _ = ns.set(s("RTLD_GLOBAL"), i(rtld_global()));
    let _ = ns.set(s("dlopen"), marker("_ctypes.dlopen"));
    let _ = ns.set(s("dlsym"), marker("_ctypes.dlsym"));
    let _ = ns.set(s("dlclose"), marker("_ctypes.dlclose"));
    let _ = ns.set(s("CDLL"), marker("_ctypes.CDLL"));
    let _ = ns.set(s("ArgumentError"), interned_pub("ArgumentError"));
    let _ = ns.set(s("__version__"), s("1.1.0"));
    // ctypes.py does `from _ctypes import Union, Structure, Array, _Pointer,
    // CFuncPtr` — the vendored shim provides its own Python classes for
    // those; expose the SHIM's names here is impossible (circular), so
    // `_ctypes` carries placeholder markers and the vendored shim does NOT
    // import these five from _ctypes (deviation, documented in the shim).
    for n in ["Union", "Structure", "Array", "_Pointer", "CFuncPtr"] {
        let _ = ns.set(s(n), marker(&format!("_ctypes.{n}")));
    }
    finish(m, ns)
}

fn rtld_global() -> i64 {
    libc::RTLD_GLOBAL as i64
}

fn rtld_local() -> i64 {
    libc::RTLD_LOCAL as i64
}

fn i(n: i64) -> Value {
    Value::Int(ap_obj::Int::from_i64(n))
}

fn marker(name: &str) -> Value {
    let o = PyObject::new(ap_obj::ObjKind::BuiltinFn, name);
    Value::Obj(o)
}

fn interned_pub(name: &str) -> Value {
    // ArgumentError: an Exception subclass. Mint a Type named for it over the
    // Exception base (class-derivable shape) — matches how other private
    // exception types (struct.error) surface. The name renders in
    // raise-site messages via ExceptionValue::msg("ArgumentError", ...).
    let _ = name;
    crate::builtins_modules::interned_type_pub("Exception")
}

/// getattr on a CDLL instance: dlsym, CPython error texts. Public alias for
/// the builtins_modules native_attr dispatch arm.
pub(crate) fn cdll_attr_pub(obj: &Value, name: &str) -> Option<Value> {
    if let Value::Obj(o) = obj {
        // CPython's CDLL.__getattr__ raises AttributeError(name) for dunder
        // access (`if name.startswith('__') and name.endswith('__'): raise
        // AttributeError(name)`) — dunders the type object itself answers
        // (__class__/__dict__/__doc__) never reach __getattr__, so exclude
        // them: the object layer must answer, not dlsym.
        if cdll_attr_is_dunder(o, name) {
            let mo = PyObject::new(ap_obj::ObjKind::BuiltinFn, "__ap_attr_err__");
            {
                let attrs = mo.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = attrs.set(s("<msg>"), s(name));
            }
            return Some(Value::Obj(mo));
        }
        return cdll_attr(o, name);
    }
    None
}

/// Dispatch the `_ctypes.*` marker calls.
pub(crate) fn call_ctypes(fname: &str, args: &[Value]) -> Option<crate::builtins_modules::BResult> {
    match fname {
        "dlopen" => Some(dlopen_py(args)),
        "dlclose" => Some(dlclose_py(args)),
        "dlsym" => Some(dlsym_py(args)),
        "CDLL" => Some(cdll_ctor(args)),
        _ => None,
    }
}

fn dlopen_py(args: &[Value]) -> crate::builtins_modules::BResult {
    let name = match args.first() {
        Some(Value::Str(st)) => Some(st.as_str().to_string()),
        Some(Value::None) | None => None,
        Some(other) => {
            return Err(raise(
                "TypeError",
                format!(
                    "dlopen() argument 1 must be str or None, not {}",
                    other.type_name()
                ),
            ));
        }
    };
    let mode = match args.get(1) {
        Some(Value::Int(n)) => n.to_i64().unwrap_or(0),
        Some(Value::None) | None => libc::RTLD_LOCAL as i64,
        Some(other) => {
            return Err(raise(
                "TypeError",
                format!("dlopen() argument 2 must be int, not {}", other.type_name()),
            ));
        }
    };
    match dlopen_slot(name.as_deref(), mode) {
        Ok(key) => Ok(i(key as i64)),
        Err(msg) => Err(raise("OSError", msg)),
    }
}

fn dlclose_py(args: &[Value]) -> crate::builtins_modules::BResult {
    let key = match args.first() {
        Some(Value::Int(n)) => n.to_i64().unwrap_or(0) as u64,
        _ => {
            return Err(raise(
                "TypeError",
                "dlclose() argument must be an int handle",
            ));
        }
    };
    match dlclose_slot(key) {
        Ok(r) => Ok(i(r)),
        Err(msg) => Err(raise("OSError", msg)),
    }
}

fn dlsym_py(args: &[Value]) -> crate::builtins_modules::BResult {
    let key = match args.first() {
        Some(Value::Int(n)) => n.to_i64().unwrap_or(0) as u64,
        _ => return Err(raise("TypeError", "dlsym() handle must be an int")),
    };
    let sym = match args.get(1) {
        Some(Value::Str(st)) => st.as_str().to_string(),
        _ => return Err(raise("TypeError", "dlsym() name must be str")),
    };
    let Some(ptr) = slot_ptr(key) else {
        return Err(raise("OSError", format!("invalid handle {key}")));
    };
    let Ok(csym) = std::ffi::CString::new(sym.clone()) else {
        return Err(raise("ValueError", "embedded null byte in symbol name"));
    };
    // SAFETY (dlopen FFI): ptr is a live dlopen handle from the table; csym
    // is a live NUL-terminated CString across the dlsym call; dlerror() is
    // read once immediately after.
    let fnp = unsafe { libc::dlsym(ptr, csym.as_ptr()) };
    if fnp.is_null() {
        // SAFETY: dlerror() is the libc thread-local error string, valid to
        // read immediately after the failing dlsym above; CString copy is
        // taken before any other libc call could clear it.
        let msg = unsafe {
            let p = libc::dlerror();
            match p.is_null() {
                false => std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned(),
                true => format!("dlsym({key:#x}, {sym}): symbol not found"),
            }
        };
        return Err(raise("OSError", msg));
    }
    // The function POINTER as an int (CPython exposes _FuncPtr objects; the
    // int address is the honest v0 face — calling through it is NOT
    // supported, documented gap).
    Ok(i(fnp as usize as i64))
}

/// The CDLL constructor: `CDLL(path, mode=RTLD_LOCAL)` — dlopens for real,
/// returns the Opaque CDLL object with `_name`/`_handle` attrs.
fn cdll_ctor(args: &[Value]) -> crate::builtins_modules::BResult {
    let name = match args.first() {
        Some(Value::Str(st)) => Some(st.as_str().to_string()),
        Some(Value::None) | None => None,
        Some(other) => {
            return Err(raise(
                "TypeError",
                format!(
                    "expected str, bytes or os.PathLike object, not {}",
                    other.type_name()
                ),
            ));
        }
    };
    // CPython ctor: (name, mode=DEFAULT_MODE, handle=None, use_errno=False,
    // use_last_error=False, winmode=None) — torch passes mode= by kwarg,
    // which the caller folds into args positionally; accept int-or-absent.
    let mode = match args.get(1) {
        Some(Value::Int(n)) => n.to_i64().unwrap_or(libc::RTLD_LOCAL as i64),
        _ => libc::RTLD_LOCAL as i64,
    };
    match dlopen_slot(name.as_deref(), mode) {
        Ok(key) => {
            let o = PyObject::new(ap_obj::ObjKind::Opaque, "ctypes.CDLL");
            {
                let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                let _ = attrs.set(
                    s("_name"),
                    match &name {
                        Some(n) => Value::Str(PyString::new(n.as_str())),
                        None => Value::None,
                    },
                );
                let _ = attrs.set(s("_handle"), i(key as i64));
            }
            // CPython repr: <CDLL '<name>', handle <hex> at 0x<id-hex>>
            let disp = name.unwrap_or_else(|| "None".to_string());
            let key_hex = format!("{key:x}");
            {
                let mut rt = o.repr_text.lock().unwrap_or_else(|p| p.into_inner());
                *rt = Some(format!(
                    "<CDLL '{disp}', handle {key_hex} at 0x{:x}>",
                    std::sync::Arc::as_ptr(&o) as usize
                ));
            }
            Ok(Value::Obj(o))
        }
        Err(msg) => {
            // CPython raises OSError(dlopen text) directly.
            Err(raise("OSError", msg))
        }
    }
}

/// getattr on a CDLL instance: dlsym, CPython error texts.
pub(crate) fn cdll_attr(o: &PyObject, name: &str) -> Option<Value> {
    if o.kind != ap_obj::ObjKind::Opaque || o.name != "ctypes.CDLL" {
        return None;
    }
    let key = o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&s("_handle"))
        .and_then(|v| match v {
            Value::Int(n) => n.to_i64().map(|x| x as u64),
            _ => None,
        })?;
    let Some(ptr) = slot_ptr(key) else {
        return None;
    };
    let Ok(csym) = std::ffi::CString::new(name.to_string()) else {
        return None;
    };
    // SAFETY (dlopen FFI): ptr live from the table; csym live across dlsym;
    // dlerror() read once immediately after.
    let fnp = unsafe { libc::dlsym(ptr, csym.as_ptr()) };
    if fnp.is_null() {
        // SAFETY: dlerror() is the libc thread-local error string, valid to
        // read immediately after the failing dlsym above; CString copy is
        // taken before any other libc call could clear it.
        let msg = unsafe {
            let p = libc::dlerror();
            match p.is_null() {
                false => std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned(),
                true => format!("dlsym({key:#x}, {name}): symbol not found"),
            }
        };
        // Surface the dlsym failure as an AttributeError MARKER whose call
        // name carries the message — native_attr consumers raise
        // AttributeError with this text on access.
        let mo = PyObject::new(ap_obj::ObjKind::BuiltinFn, "__ap_attr_err__");
        {
            let attrs = mo.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let _ = attrs.set(s("<msg>"), s(msg));
        }
        return Some(Value::Obj(mo));
    }
    // Present symbol: a _FuncPtr-shaped BuiltinFn marker (callable() holds —
    // CPython's func-ptr IS callable; CALLING through the raw address is the
    // documented v0 gap: the call raises a loud NotImplementedError naming
    // the symbol, never silently returns 0 like the old shim).
    let mo = PyObject::new(
        ap_obj::ObjKind::BuiltinFn,
        &format!("ctypes._FuncPtr.call.{:x}", fnp as usize),
    );
    {
        let attrs = mo.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(s("<sym>"), s(name));
        let _ = attrs.set(s("<addr>"), i(fnp as usize as i64));
        let mut rt = mo.repr_text.lock().unwrap_or_else(|p| p.into_inner());
        *rt = Some(format!("<_FuncPtr object at 0x{:x}>", fnp as usize));
    }
    Some(Value::Obj(mo))
}

/// TRUE when the attr access on a CDLL should raise AttributeError(name)
/// (dunder guard, CPython __getattr__ semantics). The object-layer dunders
/// (__class__/__dict__/__doc__/__init__) are excluded — those never reach
/// CPython's __getattr__.
pub(crate) fn cdll_attr_is_dunder(o: &PyObject, name: &str) -> bool {
    o.kind == ap_obj::ObjKind::Opaque
        && o.name == "ctypes.CDLL"
        && name.starts_with("__")
        && name.ends_with("__")
        && !matches!(
            name,
            "__class__" | "__dict__" | "__doc__" | "__init__" | "__new__"
        )
}
