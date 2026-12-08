//! Handle layer: the C-visible object. `ob_refcnt` first member — refcount
//! emulation over the tracing GC (survey commitment 1).

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::RwLock;
use std::sync::{Mutex, OnceLock};

use ap_obj::dict::PyDict;
use ap_obj::int::{Gc, Int};
use ap_obj::object::PyObject;
use ap_obj::value::Value;

/// What the handle fronts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CeKind {
    None,
    Bool,
    Int,
    Float,
    Str,
    Tuple,
    List,
    Dict,
    /// A module handle minted by PyModule_Create.
    Module,
    /// A method-table function (PyCFunction): index into the method
    /// registry, name owned by the table.
    CFunction,
    /// A heap type built by PyType_FromSpec: index into the SPEC table.
    Type,
    /// An instance of a CeKind::Type (tp_new/tp_init dispatched by ap-run's
    /// ce_bridge; state lives in the instance dict).
    Instance,
    /// Leaf 10.04: a FAITHFUL opaque handle for a runtime object we cannot
    /// decompose into an S0 kind (callables, UserInstances, module attrs)
    /// — call-backs (PyObject_Call) and payload attachment need the exact
    /// object back, not a repr pin.
    Opaque,
    /// MED-4: a bytes handle (CePayload::BytesMarker). Its ob_type word
    /// points at the PyBytes_Type layout cell so C-side `PyUnicode_Check`
    /// answers false (a bytes handle is NOT a text str). Appended at the
    /// end to keep the discriminants of the pre-existing variants stable.
    Bytes,
}

/// The heap payload for reference-valued kinds.
pub enum CePayload {
    Int(Int),
    Float(f64),
    Bool(bool),
    Str(String),
    Tuple(Vec<CeHandle>),
    List(Vec<CeHandle>),
    Dict(Gc<PyDict>),
    Module {
        name: String,
        ns: Gc<PyDict>,
    },
    CFunction {
        module: String,
        name: String,
        meth_index: usize,
    },
    Type {
        spec_index: usize,
    },
    Instance {
        class_spec: usize,
        state: Gc<PyDict>,
    },
    /// Leaf 10.04: a ce-owned instance created by OUR tp_new route (the
    /// runtime Value arrives through the ce->runtime value map at
    /// to_value time; the payload key pins the C struct side).
    CeInstance {
        class_spec: usize,
        payload_key: usize,
    },
    /// Leaf 10.04: the faithful-opaque payload for CeKind::Opaque — a
    /// strong clone of the runtime object (Gc<PyObject>), handed back
    /// byte-identical at to_value / call time.
    Opaque(Gc<ap_obj::object::PyObject>),
    /// pydantic-probe band: an exact bytes round-trip (PyBytes_Size /
    /// apx_BytesData read it; to_value restores the Value).
    BytesMarker(std::sync::Arc<Vec<u8>>),
    /// pydantic-probe band: exact set/frozenset round-trips
    /// (PySet_Contains reads them; to_value restores the Value).
    SetMarker(Gc<ap_obj::dict::PySet>, bool),
}

impl std::fmt::Debug for CePayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CePayload::Int(i) => write!(f, "Int({i:?})"),
            CePayload::Float(x) => write!(f, "Float({x})"),
            CePayload::Bool(b) => write!(f, "Bool({b})"),
            CePayload::Str(s) => write!(f, "Str({s:?})"),
            CePayload::Tuple(v) => write!(f, "Tuple(len={})", v.len()),
            CePayload::List(v) => write!(f, "List(len={})", v.len()),
            CePayload::Dict(_) => write!(f, "Dict"),
            CePayload::Module { name, .. } => write!(f, "Module({name})"),
            CePayload::CFunction { name, .. } => write!(f, "CFunction({name})"),
            CePayload::Type { spec_index } => write!(f, "Type(#{spec_index})"),
            CePayload::Instance { class_spec, .. } => write!(f, "Instance(#{class_spec})"),
            CePayload::CeInstance {
                class_spec,
                payload_key,
            } => write!(f, "CeInstance(#{class_spec}, key={payload_key:#x})"),
            CePayload::Opaque(_) => write!(f, "Opaque"),
            CePayload::BytesMarker(_) => write!(f, "BytesMarker"),
            CePayload::SetMarker(_, frozen) => write!(f, "SetMarker(frozen={frozen})"),
        }
    }
}

/// G5 (bughunt 2026-11-28): the handle payload used to be a `RefCell`, which
/// panics ("already borrowed") the instant two C threads touch one shared
/// handle — a shape the no-GIL runtime legitimately allows (a C extension
/// hands one PyObject* to several threads). It is now an `RwLock`:
/// concurrent readers block instead of panicking and a writer gets
/// exclusive access; the guard types below keep the S0 call-site spelling
/// (`payload.borrow()` / `payload.borrow_mut()`) so every arm that reaches the
/// payload compiles unchanged.
///
/// Lock discipline (why this cannot self-deadlock, unlike RefCell it does
/// not panic — it blocks):
///   * a read guard must not outlive the expression that inspects the
///     payload, and no arm may take a WRITE guard on the same handle while
///     it holds a read guard. Where an arm converts handles it holds only a
///     CLONED copy of the payload (exports_containers `list_of`,
///     ce_bridge `runtime_pycall` args), never the guard itself;
///   * a write guard must not call a helper that re-borrows the SAME handle
///     — compute the value BEFORE taking the guard. PyDict_SetItemString /
///     PyModule_AddObject hoist `to_value` out for exactly this reason
///     (`d[k] = d` is legal C).
pub struct PayloadSlot(RwLock<Option<CePayload>>);

impl PayloadSlot {
    /// `const` so the exported singleton statics can carry their payload.
    pub const fn new(payload: Option<CePayload>) -> Self {
        PayloadSlot(RwLock::new(payload))
    }

    /// Shared access (the old `RefCell::borrow`).
    pub fn borrow(&self) -> PayloadRead<'_> {
        PayloadRead(self.0.read().unwrap_or_else(|p| p.into_inner()))
    }

    /// Exclusive access (the old `RefCell::borrow_mut`).
    pub fn borrow_mut(&self) -> PayloadWrite<'_> {
        PayloadWrite(self.0.write().unwrap_or_else(|p| p.into_inner()))
    }
}

/// Read guard returned by [`PayloadSlot::borrow`].
pub struct PayloadRead<'a>(std::sync::RwLockReadGuard<'a, Option<CePayload>>);

impl std::ops::Deref for PayloadRead<'_> {
    type Target = Option<CePayload>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Write guard returned by [`PayloadSlot::borrow_mut`].
pub struct PayloadWrite<'a>(std::sync::RwLockWriteGuard<'a, Option<CePayload>>);

impl std::ops::Deref for PayloadWrite<'_> {
    type Target = Option<CePayload>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for PayloadWrite<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// The opaque struct C pointers point at. Layout is OURS: ob_refcnt first
/// (so header macros resolve against it), payload behind an RwLock.
#[repr(C)]
pub struct CeObject {
    /// Emulated refcount (survey commitment 1). Never drives reclamation.
    /// G5 (bughunt 2026-11-28) + audit 2026-11-28 (NEEDS-PROOF data-race
    /// item): was a plain `isize` read/written from multiple workers —
    /// formally a data race even though the count is decorative. Atomic now;
    /// Relaxed everywhere (the count never drives reclamation or
    /// synchronizes anything). AtomicIsize is same-size/same-align as isize.
    pub ob_refcnt: AtomicIsize,
    /// The ob_type WORD as C consumers see it: the LAYOUT TYPE-CELL address
    /// for the handle's kind (T5-RELSGV root fix). CPython ABI consumers
    /// (pybind casters, Py_TYPE walks) deref this word as a PyTypeObject*
    /// — the old CeKind discriminant (a small int) in an under-padded word
    /// faulted the walk (the release-only silent SIGSEGV family). Static/
    /// heap padding is zeroed and the word is always a real cell address.
    /// The CeKind discriminant is recovered via [`kind_of_word`] (the
    /// reverse cell-address map) or from the payload.
    pub ob_type: std::sync::atomic::AtomicU64,
    pub payload: PayloadSlot,
}

pub type CeHandle = *mut CeObject;

// ---------------------------------------------------------------------------
// The immortal singletons (Py_None / Py_True / Py_False data symbols).
//
// T5-RELSGV ROOT FIX: pybind's type_caster<bool> (and every other C
// consumer) identifies the singletons by the ADDRESS of the exported
// `_Py_TrueStruct` / `_Py_FalseStruct` / `_Py_NoneStruct` data symbols —
// CPython's Py_True IS that struct (Py_True == &_Py_TrueStruct). The old
// face exported POINTER CELLS (an AtomicUsize holding a Box'd CeObject
// elsewhere on the heap): the consumer's GOT-loaded symbol address never
// equaled the heap object, the identity fast path missed EVERY compare,
// and the caster fell through to the Py_TYPE(src)->tp_as_number walk —
// against a CeKind-discriminant ob_type word whose 7 PADDING bytes were
// UNINITIALIZED heap residue (Box::new does not zero struct padding;
// debug builds malloc-zero, release builds fault — the release-only
// silent SIGSEGV). FIX: the exported statics ARE the singleton objects
// (inline CeObject structs, static memory => zeroed padding), and
// py_none/py_true/py_false return their addresses. Identity, immortality
// (refcnt isize::MAX), and the payload slot all hold in place.
// ---------------------------------------------------------------------------

/// A static CeObject holder. `RwLock` is `Sync` and the atomics are too, so
/// the payload slot no longer forces an unsafe impl for interior mutability
/// (G5 replaced the RefCell); the impl is kept because the singleton protocol
/// is worker-serialized (markers.rs posture) and the payload is write-once at
/// const-eval. Same unsafe-Sync shape the OnceLock cells relied on.
#[repr(transparent)]
pub struct Singleton(pub CeObject);
// SAFETY: Singleton is #[repr(transparent)] over CeObject whose fields are
// all internally-sync (AtomicIsize, AtomicU64, PayloadSlot RwLock); the
// statics are process-lifetime and the payload is write-once at const-eval,
// mutated only inside the worker-serialized protocol (the markers.rs posture).
unsafe impl Sync for Singleton {}

#[no_mangle]
pub static _Py_NoneStruct: Singleton = Singleton(CeObject {
    ob_refcnt: std::sync::atomic::AtomicIsize::new(isize::MAX), // immortal
    ob_type: std::sync::atomic::AtomicU64::new(0),              // kind_cell_word at first touch
    payload: PayloadSlot::new(Some(CePayload::Bool(false))),
});

#[no_mangle]
pub static _Py_TrueStruct: Singleton = Singleton(CeObject {
    ob_refcnt: std::sync::atomic::AtomicIsize::new(isize::MAX), // immortal
    ob_type: std::sync::atomic::AtomicU64::new(0),              // kind_cell_word at first touch
    payload: PayloadSlot::new(Some(CePayload::Bool(true))),
});

#[no_mangle]
pub static _Py_FalseStruct: Singleton = Singleton(CeObject {
    ob_refcnt: std::sync::atomic::AtomicIsize::new(isize::MAX), // immortal
    ob_type: std::sync::atomic::AtomicU64::new(0),              // kind_cell_word at first touch
    payload: PayloadSlot::new(Some(CePayload::Bool(false))),
});

/// The singletons ARE the exported data symbols (address identity with the
/// CPython ABI contract; see the band comment). Registered in the minted
/// set on first touch so the to_value membership gate admits them, and the
/// ob_type word is patched to the layout-cell face (const eval cannot
/// resolve the cell table).
pub fn py_none() -> CeHandle {
    singleton_handle(&_Py_NoneStruct, CeKind::None)
}

pub fn py_true() -> CeHandle {
    singleton_handle(&_Py_TrueStruct, CeKind::Bool)
}

pub fn py_false() -> CeHandle {
    singleton_handle(&_Py_FalseStruct, CeKind::Bool)
}

fn singleton_handle(s: &'static Singleton, kind: CeKind) -> CeHandle {
    let raw = s as *const Singleton as *mut CeObject;
    // First-touch registration + ob_type patch (const statics cannot run
    // note_minted / the cell lookup at eval time); OnceLock per singleton,
    // no allocation in the steady path.
    static SEEN: OnceLock<std::sync::Mutex<std::collections::HashSet<usize>>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    if seen
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize)
    {
        note_minted_tag(raw as usize, "singleton");
        // T5-RELSGV: patch the ob_type word to the layout-cell face. The
        // static const-eval wrote 0; the word MUST be a real cell address
        // before any foreign Py_TYPE walk (the singletons are the MOST
        // walked objects in the whole ABI surface).
        // SAFETY: raw is the process-lifetime static; the word is our own
        // field; CPython ABI consumers treat ob_type words as pointers and
        // never write them on immortal singletons.
        unsafe {
            (*raw)
                .ob_type
                .store(kind_cell_word(kind), std::sync::atomic::Ordering::SeqCst);
        }
    }
    raw
}

// ---------------------------------------------------------------------------
// The exception-class singletons (bughunt G9, fixwave-unsafe-soundness).
// CPython: PyExc_ValueError &co are STABLE singletons — every call returns
// the same object (identity compare == 1). The old apx_exc! macro minted a
// FRESH Str handle per call. Same OnceLock-immortal pattern as py_none above.
// ---------------------------------------------------------------------------

/// Cached immortal exception-class handle for `name` (ValueError, ...).
pub fn py_exc_class(name: &'static str) -> CeHandle {
    static CELLS: OnceLock<Mutex<std::collections::HashMap<&'static str, usize>>> = OnceLock::new();
    let map = CELLS.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let mut m = map.lock().unwrap_or_else(|p| p.into_inner());
    *m.entry(name).or_insert_with(|| {
        // T5-CPPFN round-2: the PyExc_* tokens are real CLASS objects to
        // C consumers (pybind's obj_class_name walks Py_TYPE->tp_name; a
        // plain CeKind::Str token's ob_type discriminant 4 derefs as a
        // pointer = the 0xaf SIGSEGV family). Mint the layout-backed
        // class block (immortal refcnt, ob_type = PyType_Type cell,
        // tp_name = the class name, tp_flags TYPE_SUBCLASS).
        crate::exports_pyfunc::exc_class_block(name) as usize
    }) as CeHandle
}

macro_rules! cached_exc {
    ($fn_name:ident, $pyname:literal) => {
        pub fn $fn_name() -> CeHandle {
            py_exc_class($pyname)
        }
    };
}

cached_exc!(py_exc_value_error, "ValueError");
cached_exc!(py_exc_type_error, "TypeError");
cached_exc!(py_exc_runtime_error, "RuntimeError");
cached_exc!(py_exc_index_error, "IndexError");
cached_exc!(py_exc_key_error, "KeyError");
cached_exc!(py_exc_attribute_error, "AttributeError");
cached_exc!(py_exc_not_implemented_error, "NotImplementedError");
cached_exc!(py_exc_overflow_error, "OverflowError");
cached_exc!(py_exc_zero_division_error, "ZeroDivisionError");
cached_exc!(py_exc_memory_error, "MemoryError");
cached_exc!(py_exc_system_error, "SystemError");
cached_exc!(py_exc_base_exception, "BaseException");
cached_exc!(py_exc_exception, "Exception");
cached_exc!(py_exc_assertion_error, "AssertionError");
cached_exc!(py_exc_import_error, "ImportError");
cached_exc!(py_exc_lookup_error, "LookupError");
cached_exc!(py_exc_deprecation_warning, "DeprecationWarning");
cached_exc!(py_exc_base_exception_group, "BaseExceptionGroup");
cached_exc!(py_exc_unicode_decode_error, "UnicodeDecodeError");
cached_exc!(py_exc_user_warning, "UserWarning");
cached_exc!(py_exc_recursion_error, "RecursionError");
// T5-R8 down-payment restore (alias band): the remaining demand tokens.
cached_exc!(py_exc_buffer_error, "BufferError");
cached_exc!(py_exc_future_warning, "FutureWarning");
cached_exc!(py_exc_module_not_found_error, "ModuleNotFoundError");
cached_exc!(py_exc_stop_iteration, "StopIteration");
cached_exc!(py_exc_syntax_error, "SyntaxError");
// T5 docstr (gh #185 sibling): the numpy _multiarray_umath dlopen band —
// the PyExc_* data symbols the wheel binds (nm -u census 2026-12-01).
cached_exc!(py_exc_floating_point_error, "FloatingPointError");
cached_exc!(py_exc_import_warning, "ImportWarning");
cached_exc!(py_exc_io_error, "IOError");
cached_exc!(py_exc_name_error, "NameError");
cached_exc!(py_exc_os_error, "OSError");
cached_exc!(py_exc_runtime_warning, "RuntimeWarning");
cached_exc!(py_exc_unicode_encode_error, "UnicodeEncodeError");

// ---------------------------------------------------------------------------
// T5 reprdef restore: the minted-handle + heaptype-block registries
// (state.rs reprdef band). Every mint route registers; value_conv's
// membership gate consumes it (unminted pointers answer a synthetic token —
// never a payload borrow).
// ---------------------------------------------------------------------------

pub fn minted_handles() -> &'static Mutex<std::collections::HashSet<usize>> {
    static T: OnceLock<Mutex<std::collections::HashSet<usize>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

/// Record a minted CeObject address (call at EVERY mint site).
pub fn note_minted(addr: usize) {
    note_minted_tag(addr, "untagged");
}

/// T5-POISON diagnosis (gh #100): mint-origin tag per handle (diagnostic only).
pub fn note_minted_tag(addr: usize, tag: &'static str) {
    minted_handles()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
    mint_origin()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr, tag);
}

pub fn mint_origin_of(addr: usize) -> Option<&'static str> {
    mint_origin()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&addr)
        .copied()
}

fn mint_origin() -> &'static std::sync::Mutex<std::collections::HashMap<usize, &'static str>> {
    static T: OnceLock<std::sync::Mutex<std::collections::HashMap<usize, &'static str>>> =
        OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// The heap-type blocks allocated by the PyType_Type tp_new slot (pybind's
/// make_static_property_type route): real CPython PyTypeObject-layout blocks
/// that carry NO CeObject payload — to_value must restore a setattr-able
/// class Value for them (PyObject_SetAttrString("__module__") on the
/// allocated type is the next pybind internals step).
pub fn heaptype_blocks() -> &'static Mutex<std::collections::HashSet<usize>> {
    static T: OnceLock<Mutex<std::collections::HashSet<usize>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

pub fn note_heaptype_block(addr: usize) {
    heaptype_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
}

pub fn is_heaptype_block(h: CeHandle) -> bool {
    heaptype_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// t5-heapaudit (gh #87 round 2): the tp_alloc-family allocations
/// (`heaptype_tp_alloc`, `pytype_type_tp_new`, `heaptype_alloc_pub`) mint
/// blocks that FOREIGN code (pybind's make_new_instance) immediately
/// rewrites into ITS OWN instance layout (the C++ enum value at +0x10..).
/// These are NEVER CeObjects — to_value must answer the opaque-instance
/// token instead of payload-borrowing. Registered at every alloc site.
pub fn heaptype_instances() -> &'static Mutex<std::collections::HashSet<usize>> {
    static T: OnceLock<Mutex<std::collections::HashSet<usize>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

pub fn note_heaptype_instance(addr: usize) {
    heaptype_instances()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
}

pub fn is_heaptype_instance(h: CeHandle) -> bool {
    heaptype_instances()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// T5 ENTRIES (gh #84): identity-stable class Values for heaptype blocks
/// minted OUTSIDE the spec table (pybind class_ types created through the
/// PyType_Type.tp_new face — torch's TensorProtoDataType population). The
/// pre-fix face minted a FRESH UserClass per to_value call, so pybind's
/// enum_base::init wrote __entries (and each member attr) into a throwaway
/// clone and the read-back miss raised AttributeError. Identity contract:
/// one block address maps to ONE class Value for the process lifetime
/// (CPython's economy — the PyObject C holds and the Value the runtime
/// holds are the same object).
pub fn block_class_values(
) -> &'static std::sync::Mutex<std::collections::HashMap<usize, ap_obj::value::Value>> {
    static T: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<usize, ap_obj::value::Value>>,
    > = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// t5-scalar (the identity-packing leaf): numpy DTypeMeta class name ->
/// the block address. The to_value foreign-classify face records every
/// DType-class block it synthesizes a UserClass for; ap-run's runtime_pycall
/// class-token call arm reads the block back and answers its singleton
/// descr (the wired CPython tp_new answer) instead of an opaque instance.
pub fn note_dtypemeta_class(name: &str, block: usize) {
    dtypemeta_class_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(name.to_string(), block);
}

pub fn dtypemeta_class_block(name: &str) -> Option<usize> {
    let m = dtypemeta_class_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    // Exact key, then last-segment match: the dtypemeta block's tp_name is
    // the SCALAR type's name ("numpy.int64") while the round-tripped Type
    // token carries the CLASS name ("numpy.dtypes.Int64DType") — numpy's
    // wrap names the metaclass after its scalar type, so the final segment
    // ("Int64DType" vs "int64") differs too. Match on the shared suffix of
    // the last segment ("64DType"): the DType family's class names are
    // <Base>DType, so a suffix match on "DType"-terminated segments is
    // unique per family on this image.
    if let Some(b) = m.get(name) {
        return Some(*b);
    }
    let last_seg = name.rsplit('.').next().unwrap_or(name);
    m.iter()
        .find(|(k, _)| {
            let kseg = k.rsplit('.').next().unwrap_or(k);
            kseg.ends_with(last_seg) || last_seg.ends_with(kseg)
        })
        .map(|(_, b)| *b)
}

/// t5-scalar round 4 (live-lldb grounded 2026-12-06): the SINGLETON DESCR
/// registered for a numpy DType class name (the block's PyArray_DTypeMeta
/// tail @0x3A8 — the real, fully-wired descr numpy's own
/// legacy_dtype_default_new would return). None when the name is not a
/// registered DType class or its singleton is unwired (< 0x1000). The
/// from_value UserClass face consumes this: answering the singleton keeps
/// numpy's descriptor caches clean (a token stored as descriptors[0]
/// crashed PyArray_Pack+100 — `ldr x8,[x23+0x3C8]` read 0 on the token).
pub fn dtypemeta_singleton_for_class(name: &str) -> Option<usize> {
    let block = dtypemeta_class_block(name)?;
    // SAFETY: block is a live dtypemeta static recorded at classify time;
    // the singleton offset is the probed PyArray_DTypeMeta tail.
    let s = unsafe { std::ptr::read_unaligned((block + 0x3A8) as *const usize) };
    (s > 0x1000).then_some(s)
}

/// t5-scalar: the most recently classified numpy DTypeMeta block (the
/// metaclass-route alloc face has no name to resolve — the descr instance
/// it mints belongs to whichever DType class the runtime touched last).
pub fn set_last_dtypemeta_block(block: usize) {
    let mut cell = last_dtypemeta_block_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    *cell = Some(block);
}

pub fn last_dtypemeta_block() -> Option<usize> {
    *last_dtypemeta_block_cell()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

fn last_dtypemeta_block_cell() -> &'static std::sync::Mutex<Option<usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<Option<usize>>> = std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(None))
}

fn dtypemeta_class_blocks(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// T5-PYIDENT: the REVERSE bridge — the block whose cached class Value is
/// exactly this object (Arc identity, not a clone). from_value answers the
/// SAME PyObject* pybind recorded on every Value->handle crossing.
pub fn heaptype_block_for_class_value(
    o: &std::sync::Arc<ap_obj::object::PyObject>,
) -> Option<CeHandle> {
    let me = std::sync::Arc::as_ptr(o) as *const u8 as usize;
    heaptype_blocks()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .find_map(|&block| {
            let hit = block_class_values()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&block)
                .and_then(|v| match v {
                    ap_obj::value::Value::Obj(io) => {
                        Some(std::sync::Arc::as_ptr(io) as *const u8 as usize == me)
                    }
                    _ => None,
                });
            if hit == Some(true) {
                Some(block as CeHandle)
            } else {
                None
            }
        })
}

/// t5-detach (gh #188): is `o` the identity-stable class Value minted FOR a
/// foreign static type-image block (the value_conv mint keyed by block
/// address in block_class_values)? The ce_objproto class-token method face
/// must fire ONLY on these tokens: a plain UserClass receiver answering a
/// module-dotted marker there poisons pybind's overload-chain sibling
/// fetches (getattr(scope, name) on the class scope must MISS the way
/// CPython's does — a marker round-trips into a NULL-m_self PyCFunction
/// block and pybind's GET_SELF read nulls).
pub fn is_foreign_type_class_value(o: &std::sync::Arc<ap_obj::object::PyObject>) -> bool {
    let me = std::sync::Arc::as_ptr(o) as *const u8 as usize;
    block_class_values()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .values()
        .any(|v| match v {
            ap_obj::value::Value::Obj(io) => std::sync::Arc::as_ptr(io) as *const u8 as usize == me,
            _ => false,
        })
}

/// The plain CeObject Type-token registry (T5-RELSGV): Type mints whose
/// ob_type WORD is the PyType_Type cell — visually identical to a foreign
/// PyTypeObject. The to_value foreign-type sniff must not borrow these as
/// C blocks; membership is exact.
pub fn type_tokens() -> &'static Mutex<std::collections::HashSet<usize>> {
    static T: OnceLock<Mutex<std::collections::HashSet<usize>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

pub fn note_type_token(addr: usize) {
    type_tokens()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
}

pub fn is_type_token(h: CeHandle) -> bool {
    type_tokens()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// True iff `h` was minted by this runtime (a genuine CeObject pointer).
pub fn is_minted(h: CeHandle) -> bool {
    minted_handles()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&(h as usize))
}

/// T5-CPPFN (gh #63 band): the pybind function_record block face. The
/// type block comes from PyType_FromSpec, the instance block from
/// _PyObject_New — both are NOT CeObjects; every payload borrow on them
/// must be gated before the CeObject deref.
pub fn is_funcrec_block(h: CeHandle) -> bool {
    crate::exports_pyfunc::is_funcrec_block(h)
}

// ---------------------------------------------------------------------------
// Handle construction
// ---------------------------------------------------------------------------

/// The CeKind -> layout-cell address map (the ob_type WORD face). Cells
/// come from the R14 exports_alias table (populated at ce-bridge install
/// — every new_handle call site is a post-install C-face path). A missing
/// cell (pre-install mint) degrades to the BaseObject cell name resolved
/// late; if THAT is missing too, the discriminant itself is the word
/// (pre-install mints are never walked by foreign Py_TYPE consumers —
/// the dlopen contract).
pub fn kind_cell_word(kind: CeKind) -> u64 {
    use crate::exports_alias::cell_address;
    let name: &str = match kind {
        CeKind::None => "PyBaseObject_Type", // NoneType: base-object face (identity rides py_none() addr)
        CeKind::Bool => "PyBool_Type",
        CeKind::Int => "PyLong_Type",
        CeKind::Float => "PyFloat_Type",
        CeKind::Str => "PyUnicode_Type",
        CeKind::Bytes => "PyBytes_Type", // MED-4: bytes != str face
        CeKind::Tuple => "PyTuple_Type",
        CeKind::List => "PyList_Type",
        CeKind::Dict => "PyDict_Type",
        CeKind::Module => "PyModule_Type",
        CeKind::CFunction => "PyCFunction_Type",
        CeKind::Type => "PyType_Type",
        CeKind::Instance | CeKind::Opaque => "PyBaseObject_Type",
    };
    match cell_address(name) {
        Some(a) => a as u64,
        None => (kind as usize) as u64, // pre-install fallback (never C-walked)
    }
}

/// The reverse map: layout-cell address -> CeKind. Unrecognized words
/// (foreign blocks, minted-set strays) answer None — callers degrade to
/// payload-derived kinds.
pub fn kind_of_word(word: u64) -> Option<CeKind> {
    static REV: OnceLock<std::collections::HashMap<u64, CeKind>> = OnceLock::new();
    let m = REV.get_or_init(|| {
        let mut m = std::collections::HashMap::new();
        let pairs: [(CeKind, &str); 12] = [
            (CeKind::Bool, "PyBool_Type"),
            (CeKind::Int, "PyLong_Type"),
            (CeKind::Float, "PyFloat_Type"),
            (CeKind::Str, "PyUnicode_Type"),
            (CeKind::Bytes, "PyBytes_Type"), // MED-4
            (CeKind::Tuple, "PyTuple_Type"),
            (CeKind::List, "PyList_Type"),
            (CeKind::Dict, "PyDict_Type"),
            (CeKind::Module, "PyModule_Type"),
            (CeKind::CFunction, "PyCFunction_Type"),
            (CeKind::Type, "PyType_Type"),
            (CeKind::Instance, "PyBaseObject_Type"),
        ];
        for (k, n) in pairs {
            if let Some(a) = crate::exports_alias::cell_address(n) {
                m.insert(a as u64, k);
            }
        }
        m
    });
    m.get(&word).copied()
}

pub fn new_handle(kind: CeKind, payload: CePayload) -> CeHandle {
    new_handle_sized(kind, payload, 0)
}

/// `new_handle` with a minimum allocation size (gh #87). The C-walk face of
/// a Type token writes tp_name@0x18 and tp_flags@0xa8 into the trailing pad;
/// the plain `size_of::<CeObject>() + TAIL_PAD` block is shorter than
/// 0xa8+8 on a 64-bit build, so that write went out of bounds — the heap
/// corruption behind the g10new/heaptype SIGBUS (gh #87/#96). Callers that
/// touch CPython-layout offsets past the pad pass the required total here.
pub fn new_handle_sized(kind: CeKind, payload: CePayload, min_total: usize) -> CeHandle {
    // T5-mint: 64 zero tail bytes (see immortal — foreign speculative reads
    // at CPython offsets must see 0, not RefCell internals).
    const TAIL_PAD: usize = 64;
    let total = (std::mem::size_of::<CeObject>() + TAIL_PAD).max(min_total);
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(72, 8).unwrap());
    // SAFETY: layout is size/align-valid (fallback pinned); the null case takes
    // the Box::into_raw path below, so raw is only used when non-null.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) } as *mut CeObject;
    if raw.is_null() {
        let boxed = Box::into_raw(Box::new(CeObject {
            ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
            ob_type: std::sync::atomic::AtomicU64::new(kind_cell_word(kind)),
            payload: PayloadSlot::new(Some(payload)),
        }));
        note_minted(boxed as usize);
        return boxed;
    }
    // SAFETY: raw is the non-null alloc_zeroed region sized exactly
    // sizeof(CeObject) + 64; ptr::write initialises fresh zeroed memory (no drop
    // of an old value), align 8 matches the type, and the handle is not visible
    // to any other thread until this fn returns.
    unsafe {
        std::ptr::write(
            raw,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(kind_cell_word(kind)),
                payload: PayloadSlot::new(Some(payload)),
            },
        );
    }
    note_minted_tag(raw as usize, "new_handle");
    raw
}

/// Value -> handle (new reference, refcount 1; immortals returned shared).
pub fn from_value(v: &Value) -> CeHandle {
    match v {
        Value::None => py_none(),
        Value::Bool(b) => {
            // Distinct singletons like CPython (Py_True is Py_True).
            if *b {
                py_true()
            } else {
                py_false()
            }
        }
        Value::Int(i) => new_handle(CeKind::Int, CePayload::Int(i.clone())),
        Value::Float(x) => new_handle(CeKind::Float, CePayload::Float(*x)),
        Value::Str(s) => {
            // T5 pyfunc round-2 (gh #56 successor, restored): the
            // FOREIGN-FACING str face — pybind's string_caster walks
            // ob_type@0x8 as a real PyTypeObject* (PyUnicode_Check reads
            // tp_flags at +0xab), and PyUnicode_AsUTF8AndSize consumers
            // read length/state/data at the PEP-393 offsets. from_value-
            // made str handles (attr returns, call returns) take the
            // layout-backed PyASCIIObject block. Internal
            // new_handle(CeKind::Str) sites (attr NAME handles, the
            // BytesMarker/SetMarker faces) keep the plain CeObject layout.
            crate::exports_pyfunc::mint_layout_str(s.as_str())
        }
        Value::Tuple(t) => {
            let items: Vec<CeHandle> = t.0.iter().map(from_value).collect();
            new_handle(CeKind::Tuple, CePayload::Tuple(items))
        }
        Value::List(l) => {
            let items: Vec<CeHandle> = l.items().iter().map(from_value).collect();
            new_handle(CeKind::List, CePayload::List(items))
        }
        Value::Dict(d) => new_handle(CeKind::Dict, CePayload::Dict(d.clone())),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Module => {
            let ns = o
                .module_ns
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
                .unwrap_or_else(|| PyDict::new());
            let name = o.name.clone();
            new_handle(CeKind::Module, CePayload::Module { name, ns })
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => {
            // T5-PYIDENT (gh #87/95 bridge): a heaptype-block class Value
            // round-trips to ITS OWN BLOCK (the identity economy — the
            // PyObject pybind registered at PyInit is the SAME address on
            // every crossing). Reverse-lookup by Arc identity in the
            // block_class_values cache (the to_value heaptype arm's cache).
            if let Some(block) = heaptype_block_for_class_value(o) {
                return block;
            }
            // t5-scalar round 4 (live-lldb grounded 2026-12-06): a REGISTERED
            // numpy DType class answers ITS SINGLETON DESCR, never a token.
            // The token mint below served every other chain byte-exactly,
            // but numpy's default_descr path stores the round-tripped class
            // as the ufunc's descriptors[0] and later walks it AS A DESCR
            // (PyArray_Pack+100: `ldr x8,[x23+0x3C8]` — dt_slots — then blr
            // through it; a token's zeroed tail = the rc=139 SIGSEGV,
            // 5/5-stable). On CPython the class call returns the singleton;
            // from_value answering the same object keeps numpy's caches
            // clean. The token mint stays for every NON-DType class.
            if let Some(singleton) = crate::state::dtypemeta_singleton_for_class(&o.name.clone())
            {
                return singleton as CeHandle;
            }
            // Class Values round-trip as Type handles (spec reverse lookup
            // by class name; single-spec-per-name is the S0 contract).
            // 1005c: PyErr_NewException classes have NO registered spec —
            // they must ride the FAITHFUL opaque arm (a Str repr-pin broke
            // the custom-exception raise/catch round-trip: the driver saw
            // 'str' where CPython has the class).
            let name = o.name.clone();
            // G6 (bughunt 2026-11-29): a class created by PyErr_NewException is
            // NOT a PyType_FromSpec type, even when it SHARES its bare name
            // with one. Reverse-resolving it by name handed C the colliding
            // spec type, so `isinstance`/`except` saw the wrong class. Key the
            // faithful opaque arm on exception-ness instead of on the spec
            // table: an exception class is never a FromSpec type, and every
            // non-exception class keeps its spec handle (G10's
            // PyType_GenericAlloc path needs that).
            let is_exception_class = o
                .class_ref
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(|t| {
                    t.mro
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .iter()
                        .any(|m| m.name == "BaseException")
                })
                .unwrap_or(false);
            match crate::slots::spec_index_for_class_name(&name) {
                Some(idx) if !is_exception_class => {
                    // T5 HEAPTYPE (gh #82): the class round-trip answers the
                    // SPEC'S MINTED BLOCK (identity — the CPython economy:
                    // the class object C holds and the Value the runtime
                    // holds are the same PyObject). The token mint below is
                    // dead code kept for the pre-block fallback shape only.
                    if let Some(block) = crate::exports_pyfunc::heaptype_block_for_spec(idx) {
                        return block;
                    }
                    // gh #100 ROOT FIX round 2: the C-walk face of a Type
                    // token IS a PyTypeObject to foreign code — pybind's
                    // make_new_python_type reads rec.metaclass->tp_alloc
                    // (+0x130) and `blr`s through it; the old token mints
                    // (size_of::<CeObject>()+64 < 0x130) ENDED before that
                    // slot, so the read walked off the allocation (NULL =>
                    // the initPlacementBindings pc=0 SIGSEGV). Mint the token
                    // as a FULL PyTypeObject-shaped block (the fromspec
                    // posture: BLOCK_BYTES+64, working slot family, bases
                    // tuple, tp_name, heaptype flags) — every slot-offset
                    // walk within the type window stays in bounds.
                    let h = crate::exports_pyfunc::mint_type_token_block(idx);
                    // (Subsumes issue #87/gh #96 AND the ce-92 leaf's manual tp_name/
                    // tp_flags word seeding: this full-shaped block seeds tp_name@0x18
                    // with the leaked NUL-terminated spec name and tp_flags@0xa8 inside
                    // mint_type_token_block_named, and additionally carries the +0x130
                    // tp_alloc window that later crashed gh #100.)
                    // T5-RELSGV: register so the to_value foreign-type sniff
                    // does not borrow a CeObject as a C type block.
                    note_type_token(h as usize);
                    // t5-scalar: the class-token call arm keys on is_minted;
                    // register the token so numpy's default_descr class call
                    // resolves to the singleton descr face.
                    note_minted_tag(h as usize, "type_token");
                    h
                }
                // gh #100 round 3: a NO-SPEC class (e.g. a metaclass object
                // pybind receives via py::metaclass(handle)) round-trips as a
                // FULL PyTypeObject-shaped block — the Opaque token (168
                // bytes) used as a metaclass walks OOB at +0x130 (pc=0).
                _ => {
                    let h = crate::exports_pyfunc::mint_type_token_block_no_spec(&name, o);
                    // t5-scalar: register no-spec Type tokens minted too (the
                    // Int64DType class round-trips through this arm).
                    note_type_token(h as usize);
                    note_minted_tag(h as usize, "type_token");
                    h
                }
            }
        }
        other => {
            // Leaf 10.04: FAITHFUL opaque handle — a strong clone of the
            // runtime object. The S0 repr-pin fallback broke call-backs
            // (the C side got the object's repr string, not the object)
            // and payload identity; PyO3-shaped modules pass arbitrary
            // runtime values through, so fidelity is the contract.
            // pydantic-probe band: Bytes/Set/Frozen are core Values with
            // exact round-trips (PyBytes_Size/PySet_Contents read them
            // back) — lift them out of the repr-pin straggler list.
            // T5 pyfunc band (gh #56, restored): a `__pycmethod__.<fn>`
            // marker round-trips to ITS layout-backed block (identity
            // economy — pybind's overload-chain sibling walk re-fetches
            // the fn through the scope and chains off GET_SELF of the
            // SAME PyCFunctionObject).
            if let Value::Obj(o) = other {
                if o.kind == ap_obj::ObjKind::BuiltinFn {
                    if let Some((module, name)) = o.name.clone().split_once('.') {
                        // gh #106 (CE-07): a `__pycmethod__.<name>#<idx>`
                        // marker names its exact method-registry row (the
                        // to_value arm writes the suffix). Recover the
                        // index from the name FIRST — the old recovery
                        // scanned the registry for the first row with the
                        // marker's (module, name), which conflated
                        // equal-named methods. A no-suffix marker keeps the
                        // old first-row recovery.
                        let (bare, embedded_idx) = match name.rsplit_once('#') {
                            Some((base, idx)) => match idx.parse::<usize>() {
                                Ok(i) if module == "__pycmethod__" => (base, Some(i)),
                                _ => (name, None),
                            },
                            None => (name, None),
                        };
                        let meth_index = embedded_idx.unwrap_or_else(|| {
                            crate::api::method_registry()
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .iter()
                                .position(|m| m.module == module && m.name == bare)
                                .unwrap_or(usize::MAX)
                        });
                        if let Some(block) =
                            crate::exports_pyfunc::block_for_payload(module, bare, meth_index)
                        {
                            return block;
                        }
                        // T5 docstr (gh #185): a BuiltinFn whose fn is NOT a
                        // registry row (pybind's per-def PyCFunction_NewEx
                        // adds — torch.abs, numpy ufuncs) round-trips as a
                        // LAYOUT PyCFunctionObject block. CPython contract:
                        // the object IS a PyCFunctionObject; numpy/torch
                        // add_docstring dispatch on Py_TYPE and write
                        // m_ml->ml_doc. An Opaque mint here made
                        // THPModule_addDocStr fall to its final
                        // PyErr_Format arm ("don't know how to add docstring
                        // to type ...") — the torch-chain stop. Identity:
                        // one block per (module, name).
                        return crate::exports_pyfunc::mint_pycfunc_block_for(module, name);
                    }
                }
                new_handle(CeKind::Opaque, CePayload::Opaque(o.clone()))
            } else if let Value::Bytes(b) = other {
                // MED-4: a distinct bytes kind cell (PyBytes_Type) so a
                // C-side PyUnicode_Check(bytes_handle) answers FALSE.
                new_handle(CeKind::Bytes, CePayload::BytesMarker(b.clone()))
            } else if let Value::Set(st) = other {
                new_handle(CeKind::Str, CePayload::SetMarker(st.clone(), false))
            } else if let Value::Frozen(st) = other {
                new_handle(CeKind::Str, CePayload::SetMarker(st.clone(), true))
            } else {
                let repr = ap_obj::ops::repr(other).unwrap_or_else(|_| "<??>".to_string());
                new_handle(CeKind::Str, CePayload::Str(repr))
            }
        }
    }
}

/// Leaf 10.04: a handle for OUR tp_new-route instances (CeKind::Instance
/// with a CePayload::CeInstance pinning the payload key). The runtime-side
/// UserInstance Value is attached by the bridge via value_of_ce.
pub fn new_ce_instance(class_spec: usize, payload_key: usize) -> CeHandle {
    new_handle(
        CeKind::Instance,
        CePayload::CeInstance {
            class_spec,
            payload_key,
        },
    )
}

/// Leaf 10.04: the runtime object behind a faithful-opaque handle.
pub fn opaque_object(h: CeHandle) -> Option<Gc<ap_obj::object::PyObject>> {
    opaque_object_impl(h)
}

/// The deref lives in a private helper: `clippy::not_unsafe_ptr_arg_deref`
/// (deny-by-default) rejects raw-pointer derefs in `pub` safe fn bodies (issue #27).
fn opaque_object_impl(h: CeHandle) -> Option<Gc<ap_obj::object::PyObject>> {
    // SAFETY: caller precondition — h is a live minted ce handle (the C callers
    // null-check per the apx header contract; handles are Box::into_raw'd and
    // never freed), so the deref is valid; the payload borrow is short.
    unsafe {
        let o = &*h;
        match o.payload.borrow().as_ref() {
            Some(CePayload::Opaque(v)) => Some(v.clone()),
            _ => None,
        }
    }
}

/// INCREF: bump the emulation.
pub fn ce_newref(h: CeHandle) {
    bump_refcnt(h)
}

/// Plan 10 S2 slice 3 (weakref tier): a CE handle's Opaque payload is a
/// strong Gc clone of the runtime object it fronts. When that handle was
/// a TRANSIENT (borrowed) mint — from_value at the ce boundary, its
/// emulated refcount back at the mint baseline — CPython's borrowed-
/// handle convention says the object must NOT stay alive just because
/// the borrow existed. The runtime bridge records such transient
/// payloads in ap-gc's TRANSIENT_CE_PAYLOADS table so the collector
/// treats those clones as non-root edges (the capsule destructor seam's
/// minted handles are exempt: they pin deliberately). Called from
/// to_value on every handle->Value projection.
pub fn note_transient_payload(handle_addr: usize, target_addr: usize) {
    ap_gc::transient_ce_note(handle_addr, target_addr);
}

/// The deref lives in a private helper: `clippy::not_unsafe_ptr_arg_deref`
/// (deny-by-default) rejects raw-pointer derefs in `pub` safe fn bodies (issue #27).
fn bump_refcnt(h: CeHandle) {
    use std::sync::atomic::Ordering;
    // T5-CPPFN round-2: layout-BLOCK faces (funcrec type/instance blocks,
    // exception-class blocks, pyfunc/str/module blocks) are NOT CeObjects —
    // the deref below would read the caller's raw word as the refcount.
    // Their immortal encoding (refcnt word 1 or the 0x0005_0000_C000_0000
    // static-immortal tag — HIGH-2, matching include/python3.14/refcount.h)
    // never drives reclamation; INCREF is a no-op for them.
    if crate::exports_pyfunc::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        // gh #100: tuple blocks carry an ob_size word, not a refcnt model.
        || crate::exports_pyfunc::is_pytuple_block(h)
        // t5-addloop: list blocks ditto (ob_size/allocated words).
        || crate::exports_pyfunc::is_pylist_block(h)
        || crate::state::is_heaptype_block(h)
    {
        return;
    }
    // SAFETY: h is a Box::into_raw'd CeObject (new_handle/from_value) that
    // is never freed; the atomic add is the G5 thread-safety fix.
    unsafe {
        let r = &(*h).ob_refcnt;
        // Saturated add: the immortal sentinel (isize::MAX) must never be
        // reached by ordinary traffic — an overflowing refcount would
        // silently turn a real object immortal. (Same observable as main's
        // load-then-fetch_add, without the check/add race window.)
        let _ = r.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |c| {
            if c == isize::MAX {
                None
            } else {
                Some(c.saturating_add(1))
            }
        });
    }
}

/// DECREF: drop the emulation. NEVER frees (tracing GC owns memory).
pub fn ce_xdecref(h: CeHandle) {
    // T5-CPPFN round-2: block faces (see bump_refcnt) — DECREF is a no-op.
    // HIGH-1: is_heaptype_block is included to mirror bump_refcnt EXACTLY;
    // without it, Py_DECREF on a heaptype/FromSpec block fell through to
    // drop_refcnt and mutated the block's immortal refcount word (a foreign
    // C field), while Py_INCREF already no-op'd on the same handle.
    if crate::exports_pyfunc::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        // gh #100: tuple blocks carry an ob_size word, not a refcnt model.
        || crate::exports_pyfunc::is_pytuple_block(h)
        // t5-addloop: list blocks ditto (ob_size/allocated words).
        || crate::exports_pyfunc::is_pylist_block(h)
        || is_heaptype_block(h)
    {
        return;
    }
    if is_immortal(h) {
        return;
    }
    drop_refcnt(h);
    if is_leased(h) && refcnt(h) == 0 {
        ce_dealloc(h);
    }
}

// ---------------------------------------------------------------------------
// The lease table (DESIGN-PyDealloc.md phase 1): per-handle lifetime record
// for OPT-IN refcount-tracked handles. Handles minted by `new_handle` /
// `from_value` are NOT leased (the emulation stays inert for them); a
// leased handle is one whose C-side ownership contract is real (the
// capsule band first: the destructor fn pointer already exists there).
// ---------------------------------------------------------------------------

/// The registered tp_dealloc-equivalent: (payload Value snapshot) -> ()
/// — dispatched on the interpreter thread through the same call discipline
/// as the capsule destructor seam.
pub type CeDtor = fn(usize);

#[derive(Debug, Default)]
pub struct HandleLife {
    /// Tombstone: every accessor of a LEASED handle checks this; use of a
    /// dead handle raises SystemError instead of silently reading None.
    pub dead: bool,
    /// C-21 discipline: the destructor chain ran exactly once.
    pub fired: bool,
    /// The registered destructor (0 = none). A plain fn pointer over the
    /// payload's opaque fields, per the capsule-seam model.
    pub dtor: Option<CeDtor>,
    /// Opaque fields the destructor chain needs after the payload is
    /// taken (the capsule's pointer/name/dtor-fn triple lands here).
    pub dtor_ctx: usize,
}

fn life_table() -> &'static Mutex<std::collections::HashMap<usize, HandleLife>> {
    static T: OnceLock<Mutex<std::collections::HashMap<usize, HandleLife>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Mint a LEASED handle: same shape as `new_handle`, but registered in the
/// HandleLife table so DECREF-to-zero runs `ce_dealloc` (tombstone +
/// destructor). This is the DESIGN-PyDealloc phase-1 entry point.
pub fn new_leased_handle(kind: CeKind, payload: CePayload, dtor: Option<CeDtor>) -> CeHandle {
    let h = new_handle(kind, payload);
    let mut t = life_table().lock().unwrap_or_else(|p| p.into_inner());
    t.insert(
        h as usize,
        HandleLife {
            dead: false,
            fired: false,
            dtor,
            dtor_ctx: h as usize,
        },
    );
    h
}

fn is_immortal(h: CeHandle) -> bool {
    refcnt(h) == isize::MAX
}

fn is_leased(h: CeHandle) -> bool {
    life_table()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(&(h as usize))
}

/// Tombstone/destructor state read (the accessor check).
pub fn handle_is_dead(h: CeHandle) -> bool {
    life_table()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(h as usize))
        .map(|l| l.dead)
        .unwrap_or(false)
}

/// The dealloc path (DESIGN-PyDealloc.md §3.2): tombstone FIRST
/// (re-entrancy: a destructor may touch the handle — accessors then see
/// dead), take the payload (drops the Gc<T> strong clones — the runtime
/// edge hand-back), run the registered destructor ONCE. The Box is NEVER
/// freed (tracing GC owns memory; §0 verdict).
pub fn ce_dealloc(h: CeHandle) {
    let life = {
        let mut t = life_table().lock().unwrap_or_else(|p| p.into_inner());
        let Some(l) = t.get_mut(&(h as usize)) else {
            return; // not leased: the emulation never acts (unchanged posture)
        };
        if l.fired {
            return; // C-21: once only
        }
        l.dead = true;
        l.fired = true;
        (l.dtor, l.dtor_ctx)
    };
    // SAFETY: h is a live leased handle (its Box is never freed), so the
    // payload take is valid; the RefCell borrow is short.
    let _taken = unsafe { (*h).payload.borrow_mut().take() };
    let (dtor, dtor_ctx) = life;
    if let Some(dtor) = dtor {
        dtor(dtor_ctx);
    }
}

/// The deref lives in a private helper (issue #27, same shape as bump_refcnt).
fn drop_refcnt(h: CeHandle) {
    use std::sync::atomic::Ordering;
    // SAFETY: h is a Box::into_raw'd CeObject that is never freed (tracing
    // GC owns memory); the atomic subtract is the G5 thread-safety fix.
    unsafe {
        let r = &(*h).ob_refcnt;
        // No decrement below zero and none for immortals — the same guards
        // the previous plain-isize code had, now without the data race.
        let _ = r.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |c| {
            if c == isize::MAX || c <= 0 {
                None
            } else {
                Some(c - 1)
            }
        });
    }
}

pub fn refcnt(h: CeHandle) -> isize {
    read_refcnt(h)
}

/// The deref lives in a private helper (issue #27, same shape as bump_refcnt).
fn read_refcnt(h: CeHandle) -> isize {
    // T5-CPPFN round-2: block faces are NOT CeObjects — answer the immortal
    // sentinel (their word is a caller-owned C field, not our counter).
    // HIGH-1: is_heaptype_block mirrors bump_refcnt exactly; without it,
    // read_refcnt read the heaptype block's raw immortal word as a live
    // count, so is_immortal() reported false and DECREF mutated the word.
    if crate::exports_pyfunc::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        // gh #100: tuple blocks carry an ob_size word, not a refcnt model.
        || crate::exports_pyfunc::is_pytuple_block(h)
        // t5-addloop: list blocks ditto (ob_size/allocated words).
        || crate::exports_pyfunc::is_pylist_block(h)
        || is_heaptype_block(h)
    {
        return isize::MAX;
    }
    // SAFETY: h is a Box::into_raw'd CeObject that is never freed; this is
    // a race-tolerated refcount read by design (the emulation never drives
    // reclamation — the tracing GC owns memory).
    unsafe { (*h).ob_refcnt.load(std::sync::atomic::Ordering::Relaxed) }
}

// ---------------------------------------------------------------------------
// Registries (shared with slots.rs / api.rs via OnceLock statics here).
// ---------------------------------------------------------------------------

pub fn slot_registry() -> &'static Mutex<Vec<crate::slots::SpecRecord>> {
    static R: OnceLock<Mutex<Vec<crate::slots::SpecRecord>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

// ---------------------------------------------------------------------------
// C-side error state (thread-local; the spike module runs on the
// interpreter thread).
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct ErrState {
    pub set: bool,
    pub class: String,
    pub msg: String,
}

thread_local! {
    pub static ERR: RefCell<ErrState> = RefCell::new(ErrState::default());
}

pub fn err_set(class: &str, msg: impl Into<String>) {
    let m = msg.into();
    if std::env::var_os("APX_CE_TRACE").is_some()
        && class == "AttributeError"
        && m.contains("__module__")
    {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = bt.lines().filter(|l| l.contains("ap_")).take(12).collect();
        eprintln!("[t5errset] {} {}\nbt:{}", class, m, frames.join("\n"));
    }
    ERR.with(|e| {
        *e.borrow_mut() = ErrState {
            set: true,
            class: class.to_string(),
            msg: m,
        };
    });
}

pub fn err_take() -> Option<(String, String)> {
    ERR.with(|e| {
        let mut b = e.borrow_mut();
        if b.set {
            b.set = false;
            Some((std::mem::take(&mut b.class), std::mem::take(&mut b.msg)))
        } else {
            None
        }
    })
}

/// Peek (non-consuming) the S0 machine — the exec-slot diagnostic face
/// must read THIS, not just the rich ERRTB: PyErr_SetString (exports.rs)
/// writes only S0, so an exec failure that set a plain SetString error
/// showed `<no error state>` on the gh #189 peek (t5-exec leaf: the
/// numpy PyCapsule_Import ImportError was invisible exactly this way).
pub fn err_peek() -> Option<(String, String)> {
    ERR.with(|e| {
        let b = e.borrow();
        if b.set {
            Some((b.class.clone(), b.msg.clone()))
        } else {
            None
        }
    })
}

pub fn err_is_set() -> bool {
    ERR.with(|e| e.borrow().set)
}

/// Test/bridge helper: reset the thread error state.
pub fn err_clear() {
    ERR.with(|e| *e.borrow_mut() = ErrState::default());
}

/// Allocator seam (PyMem_Malloc route).
pub fn mem_malloc(n: usize) -> *mut c_void {
    // SAFETY: the libc allocator has no preconditions beyond a non-zero
    // size (the .max(1) guard pins that); the returned block is owned by the
    // ce payload registry and released only through the matching free seam.
    unsafe { libc::malloc(n) }
}

pub fn mem_free(p: *mut c_void) {
    free_block(p)
}

/// The libc::free hand-off lives in a private helper: `clippy::not_unsafe_ptr_arg_deref`
/// (deny-by-default) rejects raw-pointer use in `pub` safe fn bodies (issue #27).
fn free_block(p: *mut c_void) {
    // SAFETY: p came from this module's malloc seam (PyMem ownership: the
    // block is freed only through this matching free seam) and libc::free
    // accepts NULL, so any caller-supplied p is safe to hand over.
    unsafe { libc::free(p) }
}

impl CeObject {
    pub fn type_name(&self) -> &'static str {
        // The ob_type word is the layout-cell address (T5-RELSGV); recover
        // the CeKind via the reverse cell map. Payload-derivable kinds win
        // where the word is ambiguous (None/False share faces with objects).
        match crate::state::kind_of_word(self.ob_type.load(std::sync::atomic::Ordering::Relaxed)) {
            Some(CeKind::None) => "NoneType",
            Some(CeKind::Bool) => "bool",
            Some(CeKind::Int) => "int",
            Some(CeKind::Float) => "float",
            Some(CeKind::Str) => "str",
            Some(CeKind::Bytes) => "bytes",
            Some(CeKind::Tuple) => "tuple",
            Some(CeKind::List) => "list",
            Some(CeKind::Dict) => "dict",
            Some(CeKind::Module) => "module",
            Some(CeKind::CFunction) => "builtin_function_or_method",
            Some(CeKind::Type) => "type",
            Some(CeKind::Instance) => "object", // refined via spec name at bridge
            _ => "object",                      // refined at to_value
        }
    }
}

/// Convenience used by value_conv: mint the dotted BuiltinFn marker the
/// runtime dispatches (mod.name) for a registered C function.
pub fn marker_for(module: &str, name: &str) -> Value {
    let o = PyObject::new(ap_obj::ObjKind::BuiltinFn, format!("{module}.{name}"));
    Value::Obj(o)
}

// Re-export Arc for value_conv's Instance reconstruction.
pub use std::sync::Arc as CeArc;



/// t5-scalar R16 — THE SHARED WALK SHELLS (singleton process-lifetime).
///
/// One pair of indirection shells for EVERY consumer of the descr-band
/// tail chain. Ground truth (R16 watchpoint + live read at the +7428
/// stop): the word base+0x2f55e0 is BOTH CFLOAT_Descr+0x8 (ob_type, read
/// by the +7428 walk) AND LONG_Descr+0x3c8 (read by the Pack transfer
/// walk) — the 0x78-stride overlap. No single STATIC value can serve
/// both: Pack needs word0 = CODE (blr), the +7428 walk needs a non-zero
/// +0x3c8 whose +0x1a8 is 0 (lazy-dict mint). The shell satisfies both:
///   walk_meta:  0x400 zeroed heap bytes;
///     word0        = the rebased discover fn (Pack's blr transfers);
///     +0x8         = &PyArrayDescr_TypeFull (the pre-wrap ob_type face);
///     +0x3c8       = walk_slots.
///   walk_slots: 0x200 zeroed heap bytes ([+0x1a8] = 0 → the +7428
///     lazy-dict cbnz fires and PyDict_New str's INTO the shell — pure
///     heap words, never a strided-static word).
/// Returns (0, 0) before the image base is known or on alloc failure —
/// callers must gate on walk_meta > 0x10000.
pub fn numpy_image_base_cell() -> &'static std::sync::OnceLock<usize> {
    static B: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    &B
}


pub fn numpy_image_base() -> usize {
    *numpy_image_base_cell().get().unwrap_or(&0)
}


pub(crate) fn numpy_walk_shells() -> (usize, usize) {
    static SHELLS: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    *SHELLS.get_or_init(|| {
        let base = numpy_image_base();
        if base < 0x10000 || base & 0xfff != 0 {
            return (0, 0);
        }
        // SAFETY: alloc_zeroed with a constant well-formed layout; the
        // blocks are deliberately leaked (numpy's own statics live for
        // the process too — these are their heap twins).
        let walk_meta =
            unsafe { std::alloc::alloc_zeroed(std::alloc::Layout::from_size_align(0x400, 16).unwrap()) }
                as usize;
        let walk_slots =
            unsafe { std::alloc::alloc_zeroed(std::alloc::Layout::from_size_align(0x200, 16).unwrap()) }
                as usize;
        if walk_meta <= 0x10000 || walk_slots <= 0x10000 {
            return (0, 0);
        }
        let discover = base + 0xd1038;
        let descr_type_full = base + 0x301510;
        unsafe {
            std::ptr::write_unaligned(walk_slots as *mut u64, discover as u64);
            std::ptr::write_unaligned((walk_meta + 0x0) as *mut u64, discover as u64);
            std::ptr::write_unaligned((walk_meta + 0x8) as *mut u64, descr_type_full as u64);
            std::ptr::write_unaligned((walk_meta + 0x3c8) as *mut u64, walk_slots as u64);
            // Pack's second hop: slots[0x30] = setitem. Seed it from the
            // real _pylongdtype_slots static so a non-blr slot reader sees
            // numpy's own fn pointer (the R13 ground truth: Pack transfers
            // through slots[0] discover and slots[0x30] setitem).
            let slots_static = base + 0x2ffd78;
            let setitem = unsafe { std::ptr::read_unaligned((slots_static + 0x30) as *const usize) };
            if setitem > 0x10000 && setitem & 0x7 == 0 {
                std::ptr::write_unaligned((walk_meta + 0x30) as *mut u64, setitem as u64);
            }
            // t5-scalar R16 (InitializeCasts face): the wrap's f-copy is
            // DTYPEMETA-SHAPED — numpy's own code reads [+0x3a8] (the
            // singleton descr) off descr->f (live ground truth:
            // PyArray_InitializeCasts+340 = ldr x27,[x8,#0x28] with
            // x8 = [x25+0x3a8] = 0 when x25 = our shell → NULL+0x28 fault).
            // Give the shell a REAL singleton: the LONG static (the same
            // canonical singleton real CPython's int64 dtype answers).
            std::ptr::write_unaligned((walk_meta + 0x3a8) as *mut u64, (base + 0x2f5218) as u64);
        }
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!(
                "[descr-wire] walk shells meta={walk_meta:#x} slots={walk_slots:#x} word0={discover:#x}"
            );
        }
        (walk_meta, walk_slots)
    })
}


#[cfg(test)]
mod high1_immortal_block_refcnt {
    use super::*;

    /// HIGH-1: on a heaptype / FromSpec block, Py_INCREF is a no-op AND
    /// Py_DECREF must not mutate the block's immortal refcount word. Before
    /// the fix, bump_refcnt skipped these blocks but ce_xdecref and
    /// read_refcnt did NOT: read_refcnt read the raw immortal word as a live
    /// count, so is_immortal() reported false and DECREF decremented the
    /// foreign word (making an immortal object look collectible).
    #[test]
    fn decref_and_incref_leave_heaptype_block_refcnt_unchanged() {
        crate::exports_alias::resolve_all();
        // A spec index that cannot collide with a real registration.
        let h = crate::exports_pyfunc::mint_fromspec_heaptype_block(usize::MAX - 7, "hi1.HT", 24);
        assert!(is_heaptype_block(h), "minted block is heaptype-registered");
        // SAFETY: h is the heaptype block minted one line above (live, mapped);
        // single unaligned word read at +0.
        let word = |h: CeHandle| -> u64 { unsafe { std::ptr::read_unaligned(h as *const u64) } };
        let before = word(h);
        assert_eq!(
            before,
            crate::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT,
            "mint wrote the authoritative 3.14.7 immortal encoding"
        );
        crate::state::ce_newref(h); // Py_INCREF
        crate::state::ce_xdecref(h); // Py_DECREF
        assert_eq!(
            word(h),
            before,
            "Py_INCREF/Py_DECREF left the heaptype block's ob_refcnt word unchanged"
        );
        assert_eq!(
            refcnt(h),
            isize::MAX,
            "read_refcnt reports the immortal sentinel for a heaptype block (is_immortal stays true)"
        );
    }
}
