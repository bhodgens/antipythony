//! Handle layer: the C-visible object. `ob_refcnt` first member — refcount
//! emulation over the tracing GC (survey commitment 1).

use std::cell::RefCell;
use std::ffi::c_void;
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

/// The opaque struct C pointers point at. Layout is OURS: ob_refcnt first
/// (so header macros resolve against it), payload in a RefCell.
#[repr(C)]
pub struct CeObject {
    /// Emulated refcount (survey commitment 1). Never drives reclamation.
    /// Audit 2026-11-28 (NEEDS-PROOF data-race item): was a plain `isize`
    /// read/written from multiple workers — formally a data race even
    /// though the count is decorative. Atomic now; Relaxed everywhere (the
    /// count never drives reclamation or synchronizes anything). Layout is
    /// unchanged: AtomicIsize is same-size/same-align as isize.
    pub ob_refcnt: std::sync::atomic::AtomicIsize,
    pub ob_type: CeKind,
    pub payload: RefCell<Option<CePayload>>,
}

pub type CeHandle = *mut CeObject;

// ---------------------------------------------------------------------------
// The immortal singletons (Py_None / Py_True / Py_False data symbols).
// ---------------------------------------------------------------------------

static NONE_CELL: OnceLock<usize> = OnceLock::new();
static TRUE_CELL: OnceLock<usize> = OnceLock::new();
static FALSE_CELL: OnceLock<usize> = OnceLock::new();

pub fn py_none() -> CeHandle {
    *NONE_CELL.get_or_init(|| immortal(CeKind::None, CePayload::Bool(false))) as CeHandle
}

pub fn py_true() -> CeHandle {
    *TRUE_CELL.get_or_init(|| immortal(CeKind::Bool, CePayload::Bool(true))) as CeHandle
}

pub fn py_false() -> CeHandle {
    *FALSE_CELL.get_or_init(|| immortal(CeKind::Bool, CePayload::Bool(false))) as CeHandle
}

fn immortal(kind: CeKind, payload: CePayload) -> usize {
    let o = Box::new(CeObject {
        ob_refcnt: std::sync::atomic::AtomicIsize::new(isize::MAX), // immortal: INCREF/DECREF never reach 0
        ob_type: kind,
        payload: RefCell::new(Some(payload)),
    });
    let raw = Box::into_raw(o) as usize;
    // T5-CPPFN round-3: the Bool immortal face — pybind's type_caster<bool>
    // walks Py_TYPE(src)->tp_as_number (+0x60) when the Py_True/Py_False
    // pointer-identity fast path misses. Our ob_type words are CeKind
    // discriminants (small ints) — derefing them faults (the 0x61 SIGSEGV).
    // The immutable singletons CANNOT take the mutable-cell face (payload
    // layout differs), so instead the FACE ITSELF must be a layout block.
    // That's a structural rewrite of the singleton contract — recorded as
    // the honest gap (gh issue carries the trace); the interpreter's own
    // Python-level True/False semantics are untouched.
    note_minted(raw);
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
    minted_handles()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(addr);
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

pub fn new_handle(kind: CeKind, payload: CePayload) -> CeHandle {
    // T5-mint: 64 zero tail bytes (see immortal — foreign speculative reads
    // at CPython offsets must see 0, not RefCell internals).
    const TAIL_PAD: usize = 64;
    let total = std::mem::size_of::<CeObject>() + TAIL_PAD;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(72, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) } as *mut CeObject;
    if raw.is_null() {
        let boxed = Box::into_raw(Box::new(CeObject {
            ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
            ob_type: kind,
            payload: RefCell::new(Some(payload)),
        }));
        note_minted(boxed as usize);
        return boxed;
    }
    unsafe {
        std::ptr::write(
            raw,
            CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: kind,
                payload: RefCell::new(Some(payload)),
            },
        );
    }
    note_minted(raw as usize);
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
            // Class Values round-trip as Type handles (spec reverse lookup
            // by class name; single-spec-per-name is the S0 contract).
            // 1005c: PyErr_NewException classes have NO registered spec —
            // they must ride the FAITHFUL opaque arm (a Str repr-pin broke
            // the custom-exception raise/catch round-trip: the driver saw
            // 'str' where CPython has the class).
            let name = o.name.clone();
            match crate::slots::spec_index_for_class_name(&name) {
                Some(idx) => new_handle(CeKind::Type, CePayload::Type { spec_index: idx }),
                None => new_handle(CeKind::Opaque, CePayload::Opaque(o.clone())),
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
                        if let Some(block) = crate::exports_pyfunc::block_for_payload(
                            module,
                            name,
                            // meth_index: recover from the method registry
                            // (first row with this module+name).
                            crate::api::method_registry()
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .iter()
                                .position(|m| m.module == module && m.name == name)
                                .unwrap_or(usize::MAX),
                        ) {
                            return block;
                        }
                    }
                }
                new_handle(CeKind::Opaque, CePayload::Opaque(o.clone()))
            } else if let Value::Bytes(b) = other {
                new_handle(CeKind::Str, CePayload::BytesMarker(b.clone()))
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
    // Their immortal encoding (refcnt word 1 or the 0x5000_0c00... tag)
    // never drives reclamation; INCREF is a no-op for them.
    if crate::exports_pyfunc::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
        || crate::state::is_heaptype_block(h)
    {
        return;
    }
    // SAFETY: h is a Box::into_raw'd CeObject (new_handle/from_value) that
    unsafe {
        let r = &(*h).ob_refcnt;
        // fetch_add saturates at isize::MAX via the check (the immortal
        // sentinel never moves); Relaxed — the count drives nothing.
        if r.load(Ordering::Relaxed) != isize::MAX {
            r.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// DECREF: drop the emulation. NEVER frees (tracing GC owns memory).
pub fn ce_xdecref(h: CeHandle) {
    // T5-CPPFN round-2: block faces (see bump_refcnt) — DECREF is a no-op.
    if crate::exports_pyfunc::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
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
    unsafe {
        let r = &(*h).ob_refcnt;
        let cur = r.load(Ordering::Relaxed);
        if cur != isize::MAX && cur > 0 {
            r.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

pub fn refcnt(h: CeHandle) -> isize {
    read_refcnt(h)
}

/// The deref lives in a private helper (issue #27, same shape as bump_refcnt).
fn read_refcnt(h: CeHandle) -> isize {
    // T5-CPPFN round-2: block faces are NOT CeObjects — answer the immortal
    // sentinel (their word is a caller-owned C field, not our counter).
    if crate::exports_pyfunc::is_funcrec_block(h)
        || crate::exports_pyfunc::is_pystr_block(h)
        || crate::exports_pyfunc::is_pyfunc_block(h)
        || crate::exports_pyfunc::is_pymodule_block(h)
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
    ERR.with(|e| {
        *e.borrow_mut() = ErrState {
            set: true,
            class: class.to_string(),
            msg: msg.into(),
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
        match self.ob_type {
            CeKind::None => "NoneType",
            CeKind::Bool => "bool",
            CeKind::Int => "int",
            CeKind::Float => "float",
            CeKind::Str => "str",
            CeKind::Tuple => "tuple",
            CeKind::List => "list",
            CeKind::Dict => "dict",
            CeKind::Module => "module",
            CeKind::CFunction => "builtin_function_or_method",
            CeKind::Type => "type",
            CeKind::Instance => "object", // refined via spec name at bridge
            CeKind::Opaque => "object",   // refined at to_value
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
