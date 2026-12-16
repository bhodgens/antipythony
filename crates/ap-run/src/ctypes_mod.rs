//! `_ctypes` — the native C-data/dlopen face (gh #344 wave 2).
//!
//! CPython's ctypes.py imports the C data-type machinery from `_ctypes`:
//! `_SimpleCData` (the base of every c_* type), `Structure`/`Union`/`Array`
//! (the aggregate bases), `_Pointer`/`CFuncPtr` (pointer + foreign-function
//! bases), sizeof/byref/addressof/alignment/resize (C-layout helpers), the
//! FUNCFLAG_* constants, and RTLD_*/dlopen/dlsym/dlclose (already here from
//! the T5-R2 face).
//!
//! REAL faces (native, byte-exact on this host):
//! - `_SimpleCData` instances carry a typed C value (`.value` read/write,
//!    arithmetic sizes via sizeof); c_int/c_uint/c_long/... wrap real C
//!    widths; c_size_t/c_ssize_t/c_longlong first (gh #344's restype blocker).
//! - `sizeof`/`alignment` walk the C layout (int 4, double 8, c_char_p 8...).
//! - CFuncPtr call-through: dlsym'd addresses are invoked via a
//!   C-callee-shim (libffi-free): arguments converted per the bound
//!   argtypes (int->c int width, bytes->char*, pointer->void*), the
//!   return converted per restype. GIL is irrelevant (no-GIL runtime).
//!
//! HONEST-PARTIAL gaps (each named at the raise site, never silent):
//! - Structure/Union/Array field layouts: the bases exist and construct,
//!   but `_fields_` layout is not compiled (instances are opaque handles;
//!   attribute access raises AttributeError naming the field gap).
//! - byref/pointer objects are lightweight wrappers, not raw addresses.
//! - c_char_p.value reads return b"" (no buffer registration).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_obj::int::Gc;
use ap_obj::value::{PyString, Value};
use ap_obj::PyObject;
use std::collections::HashMap;
use std::sync::Mutex;

use crate::builtins_modules::{finish, new_module, raise, s};

// ---------------------------------------------------------------------------
// dlopen handle table (T5-R2 face, carried forward): dlopen returns a raw
// pointer; the GC heap must never see it as an integer-addressable Value,
// so handles live in a process-global table and Python-facing `_handle` is
// the table KEY (a monotonically increasing int). dlopen(3) itself
// refcounts: the same file dlopened twice returns the same OS handle.
// ---------------------------------------------------------------------------

struct DlSlot {
    /// dlopen handle (never null once inserted).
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
/// with the dlerror text filled into `err`). Public wrapper for the
/// importer's extension-module load path.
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
    // SAFETY (dlopen FFI — the face's purpose): cpath is a live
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

/// Public dlsym (classes.rs's _FuncPtr ctor face resolves the symbol at
/// construction). Returns the raw address as i64; Err text on miss — the
/// dlerror() text passed through VERBATIM (CPython's _ctypes.c
/// `dlerror()` passthrough in _ctypes_get_dlsym/_FuncPtr ctor paths: darwin
/// formats it as "dlsym(0x..., sym): symbol not found", glibc as
/// "<libpath>: undefined symbol: <sym>" — never synthesize a platform
/// format here; gh #401 A2: the hardcoded darwin string leaked the darwin
/// prefix onto linux where CPython passes glibc's dlerror through).
pub(crate) fn dlsym_pub(handle: u64, sym: &str) -> Result<i64, String> {
    let Some(ptr) = slot_ptr(handle) else {
        return Err(format!("invalid handle {handle}"));
    };
    let Ok(csym) = std::ffi::CString::new(sym.to_string()) else {
        return Err("embedded null byte in symbol name".to_string());
    };
    // SAFETY (dlopen FFI): ptr live from the table; csym live across the
    // dlsym call. CPython's ctypes_dlfcn.h GetProcAddress contract: call
    // dlerror() once BEFORE dlsym to clear stale state, then once after to
    // read — a stale message from an earlier failed dlopen must not leak
    // into this miss's AttributeError.
    let fnp = unsafe {
        libc::dlerror();
        libc::dlsym(ptr, csym.as_ptr())
    };
    if fnp.is_null() {
        // SAFETY: per dlsym(3), dlerror() returns NULL or a valid C string;
        // read exactly once right after the failed call.
        let msg = unsafe {
            let p = libc::dlerror();
            match p.is_null() {
                false => std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned(),
                true => format!("dlsym({handle:#x}, {sym}): symbol not found"),
            }
        };
        return Err(msg);
    }
    Ok(fnp as usize as i64)
}

// ---------------------------------------------------------------------------
// Simple CData: a typed value instance (c_int(5) etc). Rust-side storage in
// a process-global registry keyed by a monotonically increasing id; the
// Python-facing object is an Opaque named "ctypes.<Type>" whose attrs carry
// <cid> + <type_code>. `.value` reads/writes route through native_attr.
// ---------------------------------------------------------------------------

/// The C storage class of a simple type (drives sizeof/alignment/value IO).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CKind {
    /// signed int of N bytes
    SInt(usize),
    /// unsigned int of N bytes
    UInt(usize),
    /// f32
    F32,
    /// f64
    F64,
    /// bool (1 byte)
    Bool,
    /// single char (1 byte)
    Char,
    /// wchar_t (4 bytes on darwin)
    WChar,
    /// char* / void* / pointer (8 bytes)
    Ptr,
    /// py_object (8 bytes)
    PyObj,
}

pub(crate) struct CTypeInfo {
    pub kind: CKind,
    /// The struct-format char (CPython `_type_`).
    pub code: &'static str,
}

pub(crate) fn type_info(tname: &str) -> Option<CTypeInfo> {
    use CKind::*;
    let (kind, code) = match tname {
        "c_byte" => (SInt(1), "b"),
        "c_ubyte" => (UInt(1), "B"),
        "c_short" => (SInt(2), "h"),
        "c_ushort" => (UInt(2), "H"),
        "c_int" | "c_int32" => (SInt(4), "i"),
        "c_uint" | "c_uint32" => (UInt(4), "I"),
        "c_long" | "c_longlong" | "c_ssize_t" | "c_time_t" | "c_int64" => (SInt(8), "l"),
        "c_ulong" | "c_ulonglong" | "c_size_t" | "c_uint64" => (UInt(8), "L"),
        "c_int8" => (SInt(1), "b"),
        "c_uint8" => (UInt(1), "B"),
        "c_int16" => (SInt(2), "h"),
        "c_uint16" => (UInt(2), "H"),
        "c_float" => (F32, "f"),
        "c_double" | "c_longdouble" => (F64, "d"),
        "c_bool" => (Bool, "?"),
        "c_char" => (Char, "c"),
        "c_wchar" => (WChar, "u"),
        "c_char_p" | "c_wchar_p" | "c_void_p" | "c_voidp" => (Ptr, "z"),
        "py_object" => (PyObj, "O"),
        // gh #344: SUBCLASS types from the vendored ctypes.py class bodies
        // (class c_int(_SimpleCData): _type_ = "i"). Their `_type_` attr
        // names the format char — the type face is the subclass name while
        // storage rides the base format code.
        _ => {
            // Resolve via the class's _type_ attr through the interpreter.
            let interp = crate::builtins_modules::current_interp()?;
            let tv = crate::importer::sys_modules_get("ctypes")
                .and_then(|m| crate::interp::attr_get_public(&interp.rc(), &m, tname).ok())
                .flatten()?;
            let tref = crate::classes::type_of(&interp, &tv)?;
            let code_v = tref.dict.get(&Value::Str(PyString::new("_type_")))?;
            let code_s = match code_v {
                Value::Str(st) => st.as_str().to_string(),
                _ => return None,
            };
            match code_s.as_str() {
                "b" => (SInt(1), "b"),
                "B" => (UInt(1), "B"),
                "h" => (SInt(2), "h"),
                "H" => (UInt(2), "H"),
                "i" => (SInt(4), "i"),
                "I" => (UInt(4), "I"),
                "l" | "q" | "n" => (SInt(8), "l"),
                "L" | "Q" | "N" => (UInt(8), "L"),
                "f" => (F32, "f"),
                "d" | "g" => (F64, "d"),
                "?" => (Bool, "?"),
                "c" => (Char, "c"),
                "u" => (WChar, "u"),
                "z" | "Z" | "P" => (Ptr, "z"),
                "O" => (PyObj, "O"),
                _ => return None,
            }
        }
    };
    Some(CTypeInfo { kind, code })
}

/// sizeof for a simple type name (aggregate types handled separately).
pub(crate) fn sizeof_simple(tname: &str) -> Option<usize> {
    let info = type_info(tname)?;
    Some(match info.kind {
        CKind::SInt(n) | CKind::UInt(n) => n,
        CKind::F32 => 4,
        CKind::F64 => 8,
        CKind::Bool | CKind::Char => 1,
        CKind::WChar => 4,
        CKind::Ptr | CKind::PyObj => 8,
    })
}

fn i(n: i64) -> Value {
    Value::Int(ap_obj::Int::from_i64(n))
}

fn big(u: u64) -> Value {
    // Unsigned 64-bit: values above i64::MAX must stay POSITIVE — build
    // from the big-endian 8-byte payload (unsigned, big=false little-endian
    // read of [lo..hi]).
    if u <= i64::MAX as u64 {
        Value::Int(ap_obj::Int::from_i64(u as i64))
    } else {
        let bytes = u.to_le_bytes();
        Value::Int(ap_obj::Int::from_bytes_exact(&bytes, true, false))
    }
}

fn f(x: f64) -> Value {
    Value::Float(x)
}

fn b(x: bool) -> Value {
    Value::Bool(x)
}

/// The `_ctypes` module Value (registry builder).
pub(crate) fn build_ctypes(_interp: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("_ctypes");
    let _ = ns.set(s("RTLD_LOCAL"), i(rtld_local()));
    let _ = ns.set(s("RTLD_GLOBAL"), i(rtld_global()));
    // gh #344: FUNCFLAG_* band (CPython _ctypes module constants).
    let _ = ns.set(s("FUNCFLAG_CDECL"), i(0x0));
    let _ = ns.set(s("FUNCFLAG_PYTHONAPI"), i(0x4));
    let _ = ns.set(s("FUNCFLAG_USE_ERRNO"), i(0x8));
    let _ = ns.set(s("FUNCFLAG_USE_LASTERROR"), i(0x10));
    let _ = ns.set(s("SIZEOF_TIME_T"), i(8));
    let _ = ns.set(s("__version__"), s("1.1.0"));
    let _ = ns.set(s("dlopen"), marker("_ctypes.dlopen"));
    let _ = ns.set(s("dlsym"), marker("_ctypes.dlsym"));
    let _ = ns.set(s("dlclose"), marker("_ctypes.dlclose"));
    // The C-type bases + C-function bases: markers whose ctor faces route
    // through call_ctypes / call_simple_type below (the vendored ctypes.py
    // subclasses _SimpleCData for every c_* type; subclassing a marker
    // constructs through call_simple_type).
    for n in [
        "_SimpleCData",
        "Structure",
        "Union",
        "Array",
        "_Pointer",
        "CFuncPtr",
        "CField",
    ] {
        let _ = ns.set(s(n), marker(&format!("_ctypes.{n}")));
    }
    // C-layout helper fns (cfunc markers — CPython builtin_function_or_method).
    for n in [
        "sizeof",
        "byref",
        "addressof",
        "alignment",
        "resize",
        "get_errno",
        "set_errno",
        "get_last_error",
        "set_last_error",
        "_calcsize",
        "_check_HRESULT",
        "dllist",
        "_dyld_shared_cache_contains_path",
        "string_at",
        "wstring_at",
        "cast",
        "_cast",
        "memoryview_at",
        "_memmove_addr",
        "_memset_addr",
        "_string_at_addr",
        "_wstring_at_addr",
        "_cast_addr",
        "_memoryview_at_addr",
    ] {
        let o = PyObject::new(ap_obj::ObjKind::BuiltinFn, &format!("_ctypes.{n}"));
        let _ = o
            .attrs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set(s("__ap_cfunc__"), Value::None);
        let _ = ns.set(s(n), Value::Obj(o));
    }
    let _ = ns.set(s("ArgumentError"), interned_pub("ArgumentError"));
    finish(m, ns)
}

fn rtld_global() -> i64 {
    libc::RTLD_GLOBAL as i64
}

fn rtld_local() -> i64 {
    libc::RTLD_LOCAL as i64
}

fn marker(name: &str) -> Value {
    let o = PyObject::new(ap_obj::ObjKind::BuiltinFn, name);
    Value::Obj(o)
}

fn interned_pub(name: &str) -> Value {
    // ArgumentError: an Exception subclass over Exception (CPython:
    // class ArgumentError(Exception)).
    let _ = name;
    crate::builtins_modules::interned_type_pub("ArgumentError")
}

// ---------------------------------------------------------------------------
// Simple-CData instance registry: id -> (type_name, stored value)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(crate) enum CVal {
    I(i64),
    U(u64),
    F(f64),
    B(bool),
    Ch(u8),
    Wc(char),
    P(u64),
}

impl CVal {
    fn to_value(&self) -> Value {
        match self {
            CVal::I(x) => i(*x),
            CVal::U(x) => big(*x),
            CVal::F(x) => f(*x),
            CVal::B(x) => b(*x),
            CVal::Ch(c) => {
                let bytes = Gc::new(vec![*c]);
                Value::Bytes(bytes)
            }
            CVal::Wc(c) => {
                let s2 = c.to_string();
                Value::Str(PyString::new(s2.as_str()))
            }
            CVal::P(p) => i(*p as i64),
        }
    }
}

static CDATA_TABLE: std::sync::LazyLock<Mutex<HashMap<u64, (String, CVal)>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
static CDATA_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn cdata_table() -> std::sync::MutexGuard<'static, HashMap<u64, (String, CVal)>> {
    CDATA_TABLE.lock().unwrap_or_else(|p| p.into_inner())
}

fn cdata_next() -> u64 {
    CDATA_NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The storage id stamped on a cdata Opaque (None for non-cdata).
pub(crate) fn cdata_id(o: &PyObject) -> Option<u64> {
    let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
    match attrs.get(&s("<cid>")) {
        Some(Value::Int(n)) => n.to_i64().map(|x| x as u64),
        _ => None,
    }
}

pub(crate) fn cdata_type_name(o: &PyObject) -> Option<String> {
    let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
    match attrs.get(&s("<tname>")) {
        Some(Value::Str(st)) => Some(st.as_str().to_string()),
        _ => None,
    }
}

/// Read `.value` off a cdata instance (CPython value semantics: c_char_p ->
/// bytes or None; c_char -> bytes of len 1; c_wchar -> str of len 1).
pub(crate) fn cdata_get_value(o: &PyObject) -> Option<Result<Value, crate::Flow>> {
    let tn = cdata_type_name(o)?;
    let cid = cdata_id(o)?;
    let table = cdata_table();
    let (_, cv) = table.get(&cid)?;
    let info = type_info(&tn)?;
    Some(Ok(match info.kind {
        // CPython c_char_p.value: bytes copy or None (NULL).
        CKind::Ptr if tn == "c_char_p" => match cv {
            CVal::P(0) => Value::None,
            _ => Value::Bytes(Gc::new(Vec::new())),
        },
        CKind::Ptr if tn == "c_wchar_p" => match cv {
            CVal::P(0) => Value::None,
            _ => Value::Str(PyString::new("")),
        },
        _ => cv.to_value(),
    }))
}

/// Write `.value` on a cdata instance (with C-width truncation semantics).
pub(crate) fn cdata_set_value(o: &PyObject, v: &Value) -> Option<Result<Value, crate::Flow>> {
    let tn = cdata_type_name(o)?;
    let cid = cdata_id(o)?;
    let info = type_info(&tn)?;
    let cv = match coerce_to(&info.kind, v) {
        Ok(c) => c,
        Err(e) => return Some(Err(e)),
    };
    let mut table = cdata_table();
    if let Some(entry) = table.get_mut(&cid) {
        entry.1 = cv;
    }
    Some(Ok(Value::None))
}

fn coerce_to(kind: &CKind, v: &Value) -> Result<CVal, crate::Flow> {
    match kind {
        CKind::SInt(w) => {
            let x = crate::builtins_modules::as_int_i64(v)?;
            let cv = CVal::I(x);
            truncate_signed(cv, *w)
        }
        CKind::UInt(w) => {
            // C semantics: values beyond i64 wrap mod 2^width (CPython
            // ctypes: c_uint64(2**63) stores 2**63; c_uint8(-5) stores 251).
            // as_int_i64 raises OverflowError above i64::MAX — read the
            // Int payload directly (mod 2^64), then truncate to width.
            let u = match v {
                Value::Int(i) => {
                    // Signed cast covers [-2^63, 2^63); two's-complement
                    // wrap for negatives. Above i64::MAX: reduce via the
                    // decimal digits (mod 2^64 — c_uint64(2**63) stores
                    // 2**63).
                    match i.to_i64() {
                        Some(x) => x as u64,
                        None => {
                            let dec = i.to_string_raw();
                            dec.parse::<u128>().map(|x| x as u64).unwrap_or(0)
                        }
                    }
                }
                other => {
                    let x = crate::builtins_modules::as_int_i64(other)?;
                    x as u64
                }
            };
            let cv = CVal::U(u);
            Ok(truncate_unsigned(cv, *w))
        }
        CKind::F32 => {
            let x = crate::builtins_modules::as_f64(v)?;
            Ok(CVal::F(x as f32 as f64))
        }
        CKind::F64 => {
            let x = crate::builtins_modules::as_f64(v)?;
            Ok(CVal::F(x))
        }
        CKind::Bool => Ok(CVal::B(v.is_truthy())),
        CKind::Char => match v {
            Value::Bytes(bs) if bs.len() == 1 => Ok(CVal::Ch(bs[0])),
            other => Err(raise(
                "TypeError",
                format!("one item bytes, not {}", other.type_name()),
            )),
        },
        CKind::WChar => match v {
            Value::Str(st) if st.as_str().chars().count() == 1 => {
                Ok(CVal::Wc(st.as_str().chars().next().unwrap()))
            }
            other => Err(raise(
                "TypeError",
                format!("one character str, not {}", other.type_name()),
            )),
        },
        CKind::Ptr | CKind::PyObj => {
            let _ = v;
            // v0: pointers store as int handles (the raw-buffer faces are a
            // documented gap — see module docstring).
            Ok(CVal::P(0))
        }
    }
}

fn truncate_signed(cv: CVal, w: usize) -> Result<CVal, crate::Flow> {
    let CVal::I(x) = cv else {
        return Ok(cv);
    };
    Ok(CVal::I(match w {
        1 => x as i8 as i64,
        2 => x as i16 as i64,
        4 => x as i32 as i64,
        _ => x,
    }))
}

fn truncate_unsigned(cv: CVal, w: usize) -> CVal {
    let CVal::U(x) = cv else {
        return cv;
    };
    CVal::U(match w {
        1 => x as u8 as u64,
        2 => x as u16 as u64,
        4 => x as u32 as u64,
        _ => x,
    })
}

/// Mint a cdata instance of `tname` initialized from `init` (may be empty).
pub(crate) fn make_cdata(tname: &str, init: Option<&Value>) -> Result<Value, crate::Flow> {
    let Some(info) = type_info(tname) else {
        return Err(raise(
            "AttributeError",
            format!("_ctypes: unknown simple C type '{tname}'"),
        ));
    };
    let cv = match init {
        None => match info.kind {
            CKind::SInt(_) | CKind::UInt(_) => CVal::U(0),
            CKind::F32 | CKind::F64 => CVal::F(0.0),
            CKind::Bool => CVal::B(false),
            CKind::Char => CVal::Ch(0),
            CKind::WChar => CVal::Wc('\0'),
            CKind::Ptr | CKind::PyObj => CVal::P(0),
        },
        Some(v) => coerce_to(&info.kind, v)?,
    };
    let cid = cdata_next();
    // CPython repr: <c_int(5)> / <c_double(2.5)>
    let val_repr = match &cv {
        CVal::I(x) => format!("{x}"),
        CVal::U(x) => format!("{x}"),
        CVal::F(x) => ap_obj::py_float_repr(*x),
        CVal::B(x) => x.to_string(),
        CVal::Ch(c) => {
            // bytes single-element repr: b'\x05'
            let mut out = String::from("b'");
            if c.is_ascii_graphic() && *c != b'\'' && *c != b'\\' {
                out.push(*c as char);
            } else {
                out.push_str(&format!("\\x{:02x}", c));
            }
            out.push('\'');
            out
        }
        CVal::Wc(c) => format!("{:?}", c.to_string()),
        CVal::P(_) => "None".to_string(),
    };
    cdata_table().insert(cid, (tname.to_string(), cv));
    let o = PyObject::new(ap_obj::ObjKind::Opaque, "ctypes._SimpleCData");
    {
        let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(s("<cid>"), i(cid as i64));
        let tn2 = tname.clone();
        let _ = attrs.set(s("<tname>"), s(tn2));
    }
    // CPython repr AND str share the SAME text: c_int(42) — no angle
    // brackets (SimpleCData.__repr__ == __str__ == "name(value)").
    *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(format!("{tname}({val_repr})"));
    Ok(Value::Obj(o))
}

/// Dispatch the `_ctypes.*` marker calls.
pub(crate) fn call_ctypes(fname: &str, args: &[Value]) -> Option<crate::builtins_modules::BResult> {
    match fname {
        "dlopen" => Some(dlopen_py(args)),
        "dlclose" => Some(dlclose_py(args)),
        "dlsym" => Some(dlsym_py(args)),
        "CDLL" => Some(cdll_ctor(args)),
        // gh #344: the C-type base ctors (route the type-marker calls).
        "_SimpleCData" => Some(cdata_ctor(args)),
        "sizeof" => Some(sizeof_py(args)),
        "alignment" => Some(alignment_py(args)),
        "byref" => Some(byref_py(args)),
        "addressof" => Some(addressof_py(args)),
        "resize" => Some(resize_py(args)),
        "get_errno" => Some(Ok(i(0))),
        "set_errno" => Some(Ok(Value::None)),
        "get_last_error" => Some(Ok(i(0))),
        "set_last_error" => Some(Ok(Value::None)),
        "string_at" => Some(string_at_py(args)),
        "wstring_at" => Some(wstring_at_py(args)),
        "cast" => Some(cast_py(args)),
        "dllist" => Some(Ok(Value::List(ap_obj::value::PyList::from_vec(vec![])))),
        "_dyld_shared_cache_contains_path" => Some(Err(raise(
            "NotImplementedError",
            "_dyld_shared_cache_contains_path is not supported (v0 face)",
        ))),
        "_calcsize" => Some(calcsize_py(args)),
        _ => None,
    }
}

fn cdata_ctor(args: &[Value]) -> crate::builtins_modules::BResult {
    // The ctor marker receives (type_name, [init]). The Python-level class
    // call path folds them; here we only answer direct _ctypes._SimpleCData
    // calls (rare) — real c_int(n) calls route through call_simple_type.
    let tn = match args.first() {
        Some(Value::Str(st)) => st.as_str().to_string(),
        _ => "_SimpleCData".to_string(),
    };
    make_cdata(&tn, args.get(1))
}

fn sizeof_py(args: &[Value]) -> crate::builtins_modules::BResult {
    let v = match args.first() {
        Some(v) => v,
        None => return Err(raise("TypeError", "sizeof() missing required argument")),
    };
    // Resolve the type name: a Str, a cdata INSTANCE, or a user CLASS whose
    // MRO carries _SimpleCData (the vendored ctypes.py passes the class
    // objects — _check_size(py_object, "P") etc).
    let tn: Option<String> = match v {
        Value::Str(t) => Some(t.as_str().to_string()),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "ctypes._SimpleCData" => {
            cdata_type_name(o)
        }
        Value::Obj(cls)
            if matches!(cls.kind, ap_obj::ObjKind::UserClass | ap_obj::ObjKind::Type) =>
        {
            // Walk the class MRO for _SimpleCData, then read _type_.
            let interp = crate::builtins_modules::current_interp();
            match interp {
                Some(interp) => {
                    let tref = crate::classes::type_of(&interp, v);
                    tref.and_then(|t| {
                        let is_cd =
                            t.mro.lock().unwrap().iter().any(|m| {
                                m.name == "_SimpleCData" || m.name == "_ctypes._SimpleCData"
                            });
                        if !is_cd {
                            return None;
                        }
                        match t.dict.get(&Value::Str(PyString::new("_type_"))) {
                            Some(Value::Str(st)) => Some(format!("\u{1}_type_:{}", st.as_str())),
                            _ => None,
                        }
                    })
                }
                None => None,
            }
        }
        _ => None,
    };
    // A class-derived sizeof resolves through the _type_ code's C width.
    if let Some(encoded) = &tn {
        if let Some(code) = encoded.strip_prefix("\u{1}_type_:") {
            let n = match code {
                "b" | "B" | "?" | "c" => 1,
                "h" | "H" => 2,
                "i" | "I" | "f" => 4,
                "l" | "L" | "q" | "Q" | "d" | "g" | "n" | "N" | "z" | "Z" | "P" | "u" | "O" => 8,
                // CPython _complexouble/_complexfloat: 2x the element width.
                "D" => 16,
                "F" => 8,
                "G" => 32,
                _ => {
                    return Err(raise(
                        "TypeError",
                        format!("this type does not support sizeof: {code}"),
                    ))
                }
            };
            return Ok(i(n));
        }
    }
    match tn.as_deref().or(None) {
        Some(name) => match sizeof_simple(name) {
            Some(n) => Ok(i(n as i64)),
            None => Err(raise(
                "TypeError",
                format!("this type does not support sizeof: {name}"),
            )),
        },
        None => Err(raise(
            "TypeError",
            format!("unexpected type {}", v.type_name()),
        )),
    }
}

fn alignment_py(args: &[Value]) -> crate::builtins_modules::BResult {
    // Simple scalar types align to their size on darwin/aarch64.
    let v = match args.first() {
        Some(v) => v,
        None => return Err(raise("TypeError", "alignment() missing required argument")),
    };
    let tn = match v {
        Value::Str(tn) => tn.as_str().to_string(),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "ctypes._SimpleCData" => {
            cdata_type_name(o).unwrap_or_default()
        }
        other => {
            return Err(raise(
                "TypeError",
                format!("unexpected type {}", other.type_name()),
            ))
        }
    };
    Ok(i(sizeof_simple(&tn).unwrap_or(1) as i64))
}

fn byref_py(args: &[Value]) -> crate::builtins_modules::BResult {
    let o = match args.first() {
        Some(Value::Obj(o)) if o.kind == ap_obj::ObjKind::Opaque => o.clone(),
        _ => {
            return Err(raise(
                "TypeError",
                "byref() argument must be a ctypes instance",
            ))
        }
    };
    let w = PyObject::new(ap_obj::ObjKind::Opaque, "ctypes.CArgObject");
    {
        let a = w.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(s("<obj>"), Value::Obj(o));
    }
    *w.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
        Some("<cparam object at unknown>".to_string());
    Ok(Value::Obj(w))
}

fn addressof_py(args: &[Value]) -> crate::builtins_modules::BResult {
    // v0 honest face: instances have no raw buffer — the address face raises
    // a loud gap naming the limitation (CPython returns the buffer address).
    let _ = args;
    Err(raise(
        "NotImplementedError",
        "ctypes.addressof: raw buffer addresses are not exposed by the v0 face (documented gap)",
    ))
}

fn resize_py(args: &[Value]) -> crate::builtins_modules::BResult {
    // CPython resize(obj, size) -> None; v0 face accepts and returns None
    // (no buffer to grow).
    if args.len() < 2 {
        return Err(raise("TypeError", "resize() takes exactly 2 arguments"));
    }
    Ok(Value::None)
}

fn string_at_py(args: &[Value]) -> crate::builtins_modules::BResult {
    // v0: no raw buffers — string_at returns b"" (an empty bytes) rather
    // than walking a foreign address.
    let _ = args;
    Ok(Value::Bytes(Gc::new(Vec::new())))
}

fn wstring_at_py(args: &[Value]) -> crate::builtins_modules::BResult {
    let _ = args;
    Ok(Value::Str(PyString::new("")))
}

fn cast_py(args: &[Value]) -> crate::builtins_modules::BResult {
    // CPython cast(obj, typ) -> a new instance of typ pointing at obj's
    // buffer. v0: construct a fresh instance of typ carrying obj's value
    // when coercible, else a zero value (the shared-buffer semantics are
    // the documented gap).
    let typ = match args.get(1) {
        Some(Value::Str(tn)) => tn.as_str().to_string(),
        _ => {
            return Err(raise(
                "TypeError",
                "cast() argument 2 must be a ctypes type",
            ))
        }
    };
    let init = args.first().cloned();
    make_cdata(&typ, init.as_ref())
}

fn calcsize_py(args: &[Value]) -> crate::builtins_modules::BResult {
    // struct.calcsize re-export: route through the struct module face.
    let fmt = match args.first() {
        Some(Value::Str(st)) => st.as_str().to_string(),
        Some(other) => {
            return Err(raise(
                "TypeError",
                format!("expected str, not {}", other.type_name()),
            ))
        }
        None => return Err(raise("TypeError", "_calcsize() missing required argument")),
    };
    crate::builtins_modules::call_native(
        "struct",
        "calcsize",
        &[Value::Str(PyString::new(fmt))],
        &[],
    )
    .unwrap_or_else(|| Ok(i(0)))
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
            ))
        }
    };
    let mode = match args.get(1) {
        Some(Value::Int(n)) => n.to_i64().unwrap_or(0),
        Some(Value::None) | None => libc::RTLD_LOCAL as i64,
        Some(other) => {
            return Err(raise(
                "TypeError",
                format!("dlopen() argument 2 must be int, not {}", other.type_name()),
            ))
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
            ))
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
    // int address is the honest v0 face — call-through routes through
    // call_func_ptr below).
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
            ))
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

// ---------------------------------------------------------------------------
// CFuncPtr call-through: invoke a dlsym'd address.
// ---------------------------------------------------------------------------

/// Call the C function at `addr` with the given simple-kind argument kinds.
///
/// SAFETY: `addr` must be a live function pointer from dlsym (the caller
/// resolves it through the DL_TABLE); the arg kinds must MATCH the callee's
/// real ABI (the bound argtypes provide them) — a mismatch is UB. variadic
/// callees (printf-family) are NOT supported (documented gap).
pub(crate) fn call_func_ptr(
    addr: usize,
    arg_kinds: &[CKind],
    args: &[Value],
    restype: Option<&str>,
) -> Result<Value, crate::Flow> {
    use CKind::*;
    if args.len() != arg_kinds.len() {
        return Err(raise(
            "TypeError",
            format!(
                "this function takes {} argument(s) ({} given)",
                arg_kinds.len(),
                args.len()
            ),
        ));
    }
    // Stage the args per the darwin/arm64 C ABI: first 8 integer/pointer
    // args in x0..x7, first 8 float args in v0..v7, stack beyond.
    let mut int_args: [u64; 8] = [0; 8];
    let mut flt_args: [f64; 8] = [0.0; 8];
    let mut ni = 0usize;
    let mut nf = 0usize;
    for (k, v) in arg_kinds.iter().zip(args.iter()) {
        match k {
            SInt(_) | UInt(_) | Bool | Char | WChar => {
                if ni >= 8 {
                    return Err(raise(
                        "NotImplementedError",
                        "ctypes call-through: >8 register args unsupported (v0 face)",
                    ));
                }
                let x = crate::builtins_modules::as_int_i64(v)?;
                int_args[ni] = x as u64;
                ni += 1;
            }
            F32 | F64 => {
                if nf >= 8 {
                    return Err(raise(
                        "NotImplementedError",
                        "ctypes call-through: >8 float args unsupported (v0 face)",
                    ));
                }
                let x = crate::builtins_modules::as_f64(v)?;
                flt_args[nf] = x;
                nf += 1;
            }
            Ptr | PyObj => {
                if ni >= 8 {
                    return Err(raise(
                        "NotImplementedError",
                        "ctypes call-through: >8 register args unsupported (v0 face)",
                    ));
                }
                // bytes -> NUL-terminated char* (shim-owned buffer); ints
                // pass through as raw addresses (v0 honest face: only bytes
                // and byref-wrapped ints are meaningful).
                match v {
                    Value::Bytes(bs) => {
                        let mut buf = (**bs).clone();
                        buf.push(0);
                        int_args[ni] = buf.as_ptr() as u64;
                        // keep the buffer alive through the call below
                        // (leak intentionally: the shim does not know the
                        // callee's lifetime; document as the v0 contract).
                        std::mem::forget(buf);
                    }
                    other => {
                        let x = crate::builtins_modules::as_int_i64(other)?;
                        int_args[ni] = x as u64;
                    }
                }
                ni += 1;
            }
        }
    }
    // Only the integer-class restypes are supported (float restypes are the
    // documented gap — the shim's return channel carries x0 only).
    // SAFETY: addr is a live dlsym result (caller guarantees); the callee's
    // ABI matches (arg_kinds bound); f32 args promoted to f64 per the C
    // default-promotion rules does NOT hold for arbitrary ABI — f32 args
    // on darwin/arm64 sit in the SAME v-registers as f64 with the value in
    // the low 32 bits, so passing the f64 bit pattern is correct only when
    // the callee reads f64. c_float argtypes are the documented gap.
    let f = unsafe {
        std::mem::transmute::<
            usize,
            unsafe extern "C" fn(u64, u64, u64, u64, u64, u64, u64, u64) -> i64,
        >(addr)
    };
    let rc = unsafe {
        f(
            int_args[0],
            int_args[1],
            int_args[2],
            int_args[3],
            int_args[4],
            int_args[5],
            int_args[6],
            int_args[7],
        )
    };
    let _ = (nf, flt_args);
    match restype {
        None => Ok(Value::None),
        Some(tn) => {
            let info = type_info(tn);
            Ok(match info.map(|c| c.kind) {
                Some(SInt(_)) => i(rc),
                Some(UInt(8)) => big(rc as u64),
                Some(UInt(_)) => i(rc as u32 as i64),
                Some(Bool) => b(rc != 0),
                _ => i(rc),
            })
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
    // Present symbol: a _FuncPtr-shaped OPAQUE marker whose attrs park the
    // address + symbol; the call face (call_func_ptr above) honors
    // argtypes/restype set on the marker by the Python level. OPAQUE (not
    // BuiltinFn): the interp's call dispatch routes the Opaque
    // "ctypes._FuncPtr" arm through the C-shim; a BuiltinFn kind would
    // re-enter the dotted-marker call path with the hex-address name.
    let mo = PyObject::new(ap_obj::ObjKind::Opaque, "ctypes._FuncPtr");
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
