//! The R14 round-2 shape: the exported `_Type` data symbols ARE the layout.
//!
//! Round-1 lldb evidence (lldb_watch.txt): libtorch_python's
//! `_GLOBAL__sub_I_Size.cpp` does `ldr x8,[GOT]` (= the SYMBOL ADDRESS) and
//! then reads `tp_as_sequence`/`tp_as_mapping` THROUGH the symbol address
//! (`ldp x9,x10,[x8,#0x68]`). I.e. the dyld bind answers &symbol and the
//! consumer treats the symbol itself as the PyTypeObject — there is no
//! extra pointer hop. Round-1's shape (an 8-byte AtomicUsize cell holding
//! the layout address) only fixes consumers that LOAD the symbol's value
//! first; torch's ctors do not.
//!
//! FIX: the exported `#[no_mangle] static` for the layout-backed names IS
//! a 416-byte `[u64; 52]` block laid out in CPython ABI order, populated
//! in-place by `resolve_all()` (same one-time install write as before).
//! The alias_data! macro for those names now mints `TypeLayoutCell`s.
//!
//! The accessor face (`apx_PyTuple_Type` etc.) still answers the token
//! handle — unchanged identity-stable economy for OUR runtime's callers.
//! External dlopen consumers get the layout at the symbol address, exactly
//! CPython's static-type dialect.

use std::sync::atomic::{AtomicU64, Ordering};

/// sizeof(PyTypeObject) = 416 bytes on arm64 (probed) = 52 words.
const N_WORDS: usize = 52;

/// The layout-backed static block. `#[no_mangle] pub static` of this type
/// puts 416 bytes of zero-initialized `__DATA,__common` at the symbol —
/// the address IS the type object.
#[repr(C, align(8))]
pub struct TypeLayoutCell {
    pub words: [AtomicU64; N_WORDS],
}

impl TypeLayoutCell {
    pub const fn new() -> Self {
        // const-compatible zeroed words (AtomicU64::new is const).
        Self {
            words: [
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
                const { AtomicU64::new(0) },
            ],
        }
    }
}

// Offsets (bytes), probed via offsetof on CPython 3.14 arm64 headers:
pub const OFF_OB_REFCNT: usize = 0;
pub const OFF_OB_TYPE: usize = 8;
pub const OFF_TP_NAME: usize = 24;
pub const OFF_TP_BASICSIZE: usize = 32;
pub const OFF_TP_ITEMSIZE: usize = 40;
pub const OFF_TP_VECTORCALL_OFFSET: usize = 56;
pub const OFF_TP_AS_SEQUENCE: usize = 104; // 0x68
pub const OFF_TP_AS_MAPPING: usize = 112; // 0x70
pub const OFF_TP_FLAGS: usize = 168;
pub const OFF_TP_BASE: usize = 256;
pub const OFF_TP_VERSION_TAG: usize = 384;

const PY_TPFLAGS_DEFAULT: u64 = 1 << 18;

/// The suites: one block per layout-backed type. These are also
/// `#[no_mangle]`-free (internal; only reachable through the layouts).
/// Suite layout per type: number[20] | sequence[10] | mapping[3] |
/// async[4] | buffer[2] (all slots zero — ABI-valid "not implemented").
#[repr(C, align(8))]
pub struct SuiteBlock {
    pub number: [AtomicU64; 20],
    pub sequence: [AtomicU64; 10],
    pub mapping: [AtomicU64; 3],
    pub async_: [AtomicU64; 4],
    pub buffer: [AtomicU64; 2],
    /// T5-CPPFN round-3: the FULL 3.14 PyNumberMethods (36 slots, 288
    /// bytes) zeroed — tp_as_number points here (nb_bool@+72 stays NULL =
    /// "not implemented", the ABI-valid posture; pybind's bool caster
    /// takes its clean cast-failure path instead of derefing NULL).
    pub number_full: [AtomicU64; 36],
}

impl SuiteBlock {
    pub const fn new() -> Self {
        Self {
            number: [const { AtomicU64::new(0) }; 20],
            sequence: [const { AtomicU64::new(0) }; 10],
            mapping: [const { AtomicU64::new(0) }; 3],
            async_: [const { AtomicU64::new(0) }; 4],
            buffer: [const { AtomicU64::new(0) }; 2],
            number_full: [const { AtomicU64::new(0) }; 36],
        }
    }
}

/// The word index (not byte offset) helper.
const fn w(off: usize) -> usize {
    off / 8
}

pub const LAYOUT_NAMES: [&str; 34] = [
    "PyTuple_Type",
    "PyType_Type",
    "PyBaseObject_Type",
    "PyList_Type",
    "PyDict_Type",
    "PyUnicode_Type",
    "PyLong_Type",
    "PyFloat_Type",
    "PyBool_Type",
    "PyBytes_Type",
    "PySet_Type",
    "PyFrozenSet_Type",
    "PyComplex_Type",
    "PyByteArray_Type",
    "PyModule_Type",
    // ---- issue #42 secondary (the 13 remaining torch-demand _Type
    // cells; CPython 3.14.7 arm64 tp_basicsize probed live via ctypes) --
    "PyCFunction_Type",
    "PyCell_Type",
    "PyCode_Type",
    "PyFrame_Type",
    "PyGen_Type",
    "PyProperty_Type",
    "PySlice_Type",
    "PyCapsule_Type",
    // T5-R42: the public capsule bind (the numpy promoter band's literal-pool
    // _PyCapsule_Type). A distinct alias name — "PyCapsule_Type" itself is
    // R8's slot; the macro row ordering must match LAYOUT_NAMES exactly.
    "PyCapsule_Type_Public",
    "PyMethod_Type",
    "PyFunction_Type",
    "PyClassMethod_Type",
    "PyStaticMethod_Type",
    "PyInstanceMethod_Type",
    // ---- T5 docstr (gh #185 sibling): the numpy _multiarray_umath dlopen
    // band — the flat-namespace undefined symbols the wheel needs (probed
    // live: nm -u numpy/_core/_multiarray_umath.so vs our exports). Probed
    // CPython 3.14.7 arm64 tp_basicsize via id(tp)+32 read.
    "PyDictProxy_Type",
    "PyGetSetDescr_Type",
    "PyMemberDescr_Type",
    "PyMethodDescr_Type",
    "PyObject_Type",
];

fn name_index(name: &str) -> Option<usize> {
    LAYOUT_NAMES.iter().position(|n| *n == name)
}

/// Pub face of `name_index` (the alias-cell lookup route).
pub fn name_index_pub(name: &str) -> Option<usize> {
    name_index(name)
}

/// CPython 3.14 arm64 instance sizeof values (allocation math consumers).
fn basicsize(name: &str) -> u64 {
    match name {
        "PyTuple_Type" => 32, // probed live (ctypes, 3.14.7 arm64)
        "PyList_Type" => 40,
        "PyBytes_Type" => 33, // probed live (3.14.7 arm64)
        "PyUnicode_Type" => 80,
        "PyLong_Type" | "PyComplex_Type" => 32,
        "PyFloat_Type" | "PyBool_Type" => 24,
        "PyType_Type" => 416,
        "PyBaseObject_Type" => 16,
        "PyDict_Type" | "PyModule_Type" => 48,
        "PySet_Type" | "PyFrozenSet_Type" | "PyByteArray_Type" => 56,
        // ---- issue #42 secondary additions (probed live 2026-11-29) ----
        "PyCFunction_Type" => 56,
        "PyCell_Type" => 24,
        "PyCode_Type" => 208,
        "PyFrame_Type" => 152,
        "PyGen_Type" => 152,
        "PyProperty_Type" => 64,
        "PySlice_Type" => 40,
        "PyCapsule_Type" => 64,
        "PyCapsule_Type_Public" => 64,
        "PyMethod_Type" => 48,
        "PyFunction_Type" => 152,
        "PyClassMethod_Type" => 32,
        "PyStaticMethod_Type" => 32,
        "PyInstanceMethod_Type" => 24,
        // ---- T5 docstr sibling band (probed live 2026-12-01, id(tp)+32) ----
        "PyDictProxy_Type" => 48,
        "PyGetSetDescr_Type" => 48,
        "PyMemberDescr_Type" => 48,
        "PyMethodDescr_Type" => 56,
        "PyObject_Type" => 16,
        _ => 16,
    }
}

fn python_name(name: &str) -> &'static str {
    // leaked per-call is fine: called only during the one-time install.
    match name {
        "PyType_Type" => "type",
        "PyBaseObject_Type" => "object",
        "PyBool_Type" => "bool",
        "PyByteArray_Type" => "bytearray",
        "PyBytes_Type" => "bytes",
        "PyComplex_Type" => "complex",
        "PyDict_Type" => "dict",
        "PyFloat_Type" => "float",
        "PyFrozenSet_Type" => "frozenset",
        "PyList_Type" => "list",
        "PyLong_Type" => "int",
        "PyModule_Type" => "module",
        "PySet_Type" => "set",
        "PyTuple_Type" => "tuple",
        "PyUnicode_Type" => "str",
        // ---- issue #42 secondary additions (CPython tp_name values) ----
        "PyCFunction_Type" => "builtin_function_or_method",
        "PyCell_Type" => "cell",
        "PyCode_Type" => "code",
        "PyFrame_Type" => "frame",
        "PyGen_Type" => "generator",
        "PyProperty_Type" => "property",
        "PySlice_Type" => "slice",
        "PyCapsule_Type" => "PyCapsule",
        "PyCapsule_Type_Public" => "PyCapsule",
        "PyMethod_Type" => "method",
        "PyFunction_Type" => "function",
        "PyClassMethod_Type" => "classmethod",
        "PyStaticMethod_Type" => "staticmethod",
        "PyInstanceMethod_Type" => "instancemethod",
        // ---- T5 docstr sibling band (CPython tp_name values) ----
        "PyDictProxy_Type" => "mappingproxy",
        "PyGetSetDescr_Type" => "getset_descriptor",
        "PyMemberDescr_Type" => "member_descriptor",
        "PyMethodDescr_Type" => "method_descriptor",
        "PyObject_Type" => "object",
        _ => "object",
    }
}

fn tp_name_cstr(name: &str) -> *const std::ffi::c_char {
    // leaked: process-lifetime (static dialect).
    let s: &'static str = Box::leak(format!("{}\0", python_name(name)).into_boxed_str());
    s.as_ptr() as *const std::ffi::c_char
}

/// The suite blocks (leaked; the layout words hold raw pointers in).
static mut SUITES: Option<Vec<SuiteBlock>> = None;

/// Populate a TypeLayoutCell in place. `suite_base` points at the
/// (already-leaked) suite blocks; `type_cell_ptr` is the address of the
/// PyType_Type cell (for ob_type/tp_base wiring). Called from
/// `populate_all` after all cells are known-addressable.
///
/// # Safety
///
/// Callers (this crate's exports band) pass the pointer args as live
/// minted ce handles (Box::into_raw'd, never freed) or null where guarded;
/// payload borrows stay short (worker-serialization protocol).
pub unsafe fn populate(
    cell: *mut TypeLayoutCell,
    suite_block: *mut SuiteBlock,
    type_cell_ptr: *mut TypeLayoutCell,
    name: &str,
) {
    let words = &mut (*cell).words;
    words[w(OFF_OB_REFCNT)] = AtomicU64::new(u32::MAX as u64); // immortal
    words[w(OFF_TP_NAME)] = AtomicU64::new(tp_name_cstr(name) as u64);
    words[w(OFF_TP_BASICSIZE)] = AtomicU64::new(basicsize(name));
    words[w(OFF_TP_ITEMSIZE)] = AtomicU64::new(if matches!(name, "PyTuple_Type" | "PyList_Type") {
        8
    } else {
        0
    });
    words[w(OFF_TP_VECTORCALL_OFFSET)] = AtomicU64::new((-1isize) as u64);
    // T5 pyfunc round-2: PyUnicode_Check (pybind string_caster) reads
    // PyType_FastSubclass(tp_flags, Py_TPFLAGS_UNICODE_SUBCLASS) off the
    // type cell — the layout-backed str face's ob_type points here, so
    // the str cell must carry the subclass bit (1<<28; probed live:
    // CPython 3.14.7 str tp_flags = 0x10401502).
    // T5 opaque-__name__: MANAGED_DICT (1<<4; CPython 3.14 object.__flags__
    // 0x1502 probed live — the heap-type face is dict-managed) so pybind's
    // static_property type accepts the setattr face its ctor probes.
    // gh #600 R118 — THE TP_FLAGS TYPE-MIRROR: foreign code classifies
    // objects by FLAG BYTES read off ob_type, not just subclass bits. numpy
    // 2.4.3's resolve_implementation_info loop walk reads byte
    // [ob_type+0xab] (tp_flags bits 24-31) bit#1 to pick the LIST inline
    // ob_item walk vs the TUPLE inline +0x20+8i walk (Py_TPFLAGS_SEQUENCE
    // 1<<25). Our cells carried 0 there, so numpy walked OUR OWN LIST BLOCK
    // as a tuple — reading the allocated word as item0 (x25=0x26=cap at the
    // 0x1c2bec fault). Mirror the probed real 3.14.7 tp_flags words for the
    // container types (live ctypes probes on /opt/homebrew/bin/python3.14 —
    // byte@0xab: list 0x02 bit1=1, tuple 0x04 bit1=0):
    words[w(OFF_TP_FLAGS)] = AtomicU64::new(match name {
        // probed live 3.14.7: list tp_flags = 0x2405522 (SEQUENCE 1<<25)
        "PyList_Type" => 0x2405522,
        // probed live 3.14.7: tuple tp_flags = 0x4405522
        "PyTuple_Type" => 0x4405522,
        // probed live 3.14.7: dict tp_flags = 0x20405542 (DICT_SUBCLASS 1<<28)
        "PyDict_Type" => 0x20405542,
        // probed live 3.14.7: str tp_flags = 0x10401502 (UNICODE_SUBCLASS
        // 1<<28 + MANAGED_DICT 1<<4 — the band the old default carried)
        "PyUnicode_Type" => 0x10401502,
        _ => PY_TPFLAGS_DEFAULT | (1u64 << 4),
    });
    let sb = suite_block as usize;
    // number[20] | sequence[10] | mapping[3] | async[4] | buffer[2]
    words[w(OFF_TP_AS_SEQUENCE)] = AtomicU64::new((sb + 20 * 8) as u64);
    words[w(OFF_TP_AS_MAPPING)] = AtomicU64::new((sb + (20 + 10) * 8) as u64);
    // T5-CPPFN round-3: tp_as_number@0x60 — pybind's type_caster<bool>
    // load walks Py_TYPE(src)->tp_as_number->nb_bool for truthiness
    // (offsetof-probed: nb_bool@72 in PyNumberMethods). The SUITE BLOCK
    // header says number[20] — the 3.14 PyNumberMethods is 36 slots (288
    // bytes); the sequence block starts at sb+20*8. Point tp_as_number at
    // a dedicated zeroed 36-slot region at sb+0x400 (carved from the tail
    // pad of the suite allocation — zeroed slots = "not implemented",
    // ABI-valid). nb_bool@+72 stays NULL: pybind's res stays -1 and the
    // bool caster falls through to `return false` (clean cast failure,
    // no crash). The True/False identity fast-path (src.ptr()==Py_True)
    // is the route pybind actually takes — see state.py_true/py_false.
    words[w(0x60)] =
        AtomicU64::new((sb as u64) + std::mem::offset_of!(SuiteBlock, number_full) as u64);
    words[w(OFF_OB_TYPE)] = AtomicU64::new(type_cell_ptr as u64);
    if name != "PyType_Type" {
        words[w(OFF_TP_BASE)] = AtomicU64::new(type_cell_ptr as u64);
    }
    // T5 HEAPTYPE (gh #82): the static cells get a tp_bases/tp_mro face —
    // pybind's all_type_info_populate walks `t->tp_bases` as a TUPLE on ANY
    // type whose instances it allocates (including the metatype itself when
    // a mis-typed allocation walks Py_TYPE(inst) = this cell). NULL faults
    // at +0x8. LOW-12: the ternary arms were previously identical (both
    // minted a (PyType_Type,)-shaped 1-tuple). The intended split: the
    // METATYPE cell (PyType_Type) keeps the metatype relation (a 1-tuple of
    // itself, non-NULL so the pybind walk has a tuple to iterate); every
    // OTHER static cell gets the (object,)-shaped base per CPython
    // (`int.__bases__ == (object,)` etc., probed live 3.14.7). Residual
    // divergence: CPython's `object.__bases__` is the EMPTY tuple `()`,
    // whereas this cell still receives a (object,) 1-tuple — non-NULL is
    // the contract pybind's walk needs, and object's own tp_bases word is
    // not consumed by the allocation path (documented, not byte-exact).
    {
        let base_cell = if name == "PyType_Type" {
            type_cell_ptr as usize
        } else {
            let b = cell_address_pub("PyBaseObject_Type");
            if b != 0 {
                b
            } else {
                type_cell_ptr as usize
            }
        };
        // SAFETY: tuple_of_one mints a process-lifetime leaked 1-tuple holding the
        // PyBaseObject_Type cell address — no caller memory is deref'd.
        let tup = unsafe { tuple_of_one(base_cell) };
        words[w(0x150)] = AtomicU64::new(tup as u64);
        words[w(0x158)] = AtomicU64::new(tup as u64);
    }
    // T5 reprdef round-2: the PyType_Type metatype slot table must carry a
    // WORKING allocator at +0x130 (tp_new in the 3.14 layout; probed live
    // non-null on CPython 3.14.7). pybind's make_static_property_type —
    // the FIRST thing pybind's internals init does — calls it; a zero slot
    // is `blr x8` on NULL (the crash .ips: pc=0 inside
    // make_static_property_type+64, under initialize_generic+992).
    if name == "PyType_Type" {
        // T5-CPPFN round-3 (offsetof-probed against the live 3.14.7
        // headers): tp_alloc@0x130, tp_new@0x138 — pybind's
        // make_default_metaclass calls PyType_Type.tp_alloc (@+0x130) and
        // make_object_base_type calls metaclass->tp_alloc (@+0x130, the
        // inherited slot our PyType_Ready face propagates). Seed BOTH the
        // alloc and new slots with the same working allocator face (the
        // tp_new signature (type, args, kwds) collapses to the alloc
        // (type, nitems) pun at the ABI level: both take the type first
        // and return a zeroed block; the extra ignored args are harmless).
        words[w(0x130)] = AtomicU64::new(pytype_type_tp_new as *const () as u64);
        words[w(0x138)] = AtomicU64::new(pytype_type_tp_new as *const () as u64);
    }
    // gh #100 round 2c: PyBaseObject_Type must donate the family too —
    // torch's STATIC type objects (THPGeneratorClass et al) carry
    // tp_base = &PyBaseObject_Type and rely on PyType_Ready's inheritance
    // for tp_alloc; our exported PyType_Ready donates from tp_base when its
    // own slots are zero. THPGenerator_initDefaultGenerator+40 blr'd NULL
    // because this cell had no +0x130 to donate.
    if name == "PyBaseObject_Type" {
        words[w(0x130)] = AtomicU64::new(pytype_type_tp_new as *const () as u64);
        words[w(0x138)] = AtomicU64::new(pytype_type_tp_new as *const () as u64);
    }
}

/// The heap-type block size pybind's make_static_property_type writes into
/// (its slot pokes reach +0x358; a PyHeapTypeObject tail included => 0x4A8
/// covers every CPython 3.14 arm64 PyTypeObject + heap tail field).
const PYHEAPTYPE_ALLOC_BYTES: usize = 0x4A8;

/// T5 HEAPTYPE (gh #82): seed the WORKING allocation/init/free slot family
/// on a freshly allocated heaptype block. pybind's make_new_python_type
/// allocates the enum/class type objects through `metaclass->tp_alloc` (our
/// PyType_Type +0x130 face) and NEVER sets tp_alloc/tp_new itself — the
/// caster's make_new_instance then calls `type->tp_alloc(type, 0)` through
/// the +0x130 word; a zero slot is `blr` through NULL (the pc=0 SIGSEGV
/// inside type_caster_generic::cast under the torch enum registration).
/// CPython semantics (probed live 3.14.7): EVERY slot in the family is
/// non-null after FromSpec/Ready (inherited from object). The same pointer
/// seeds alloc (+0x130, (type, nitems)) and new (+0x138, (type, args,
/// kwds)) — the signature pun holds at the ABI level; init/free/dealloc get
/// the safe-noop (tp_init's int-0-success pun: NULL == 0 == success).
///
/// # Safety
///
/// Callers (this crate's exports band) pass the pointer args as live
/// minted ce handles (Box::into_raw'd, never freed) or null where guarded;
/// payload borrows stay short (worker-serialization protocol).
/// gh #103 (CE-04) correction: the alloc/new signature pun does NOT hold
/// when a normal 3-arg tp_new call lands on the allocfunc — the args-tuple
/// POINTER arrives in the nitems register and the allocator multiplies
/// basicsize by it (huge-alloc attempt; the layout-error fallback then
/// silently answers a too-small 64-byte block = data corruption, not a
/// failure). tp_alloc (+0x130, (type, nitems)) keeps heaptype_tp_alloc;
/// tp_new (+0x138, (type, args, kwds)) gets the dedicated 3-arg face
/// `heaptype_tp_new_face` below. init/free/dealloc keep the safe-noop
/// (tp_init's int-0-success pun: NULL == 0 == success).
pub unsafe fn seed_heaptype_slot_family(raw: *mut u8) {
    use std::sync::atomic::AtomicU64;
    // t5-heapaudit: the INSTANCE face — allocations through a heaptype
    // block's own slots are pybind make_new_instance calls; they must go
    // through heaptype_tp_alloc/tp_new (the generic-alloc pair, registered
    // as foreign-shaped instances), NOT pytype_type_tp_new (the
    // make_static_property_type TYPE face — mints type blocks that to_value
    // answers with a class Value).
    let alloc_fn = crate::exports_pyfunc::heaptype_tp_alloc as *const () as u64;
    let new_fn = heaptype_tp_new_face as *const () as u64;
    let noop_fn = heaptype_slot_noop as *const () as u64;
    for (off, v) in [
        (0x128usize, noop_fn), // tp_init
        (0x130, alloc_fn),     // tp_alloc — THE gh #82 slot
        (0x138, new_fn),       // tp_new — real (type, args, kwds) face (gh #103)
        (0x140, noop_fn),      // tp_free
        (48, noop_fn),         // tp_dealloc
    ] {
        std::ptr::write_unaligned((raw.add(off)) as *mut AtomicU64, AtomicU64::new(v));
    }
    // tp_bases@0x150 (336) + tp_mro@0x158 (344): pybind's
    // all_type_info_populate walks `t->tp_bases` as a TUPLE when the caster
    // allocates the first instance (allocate_layout -> all_type_info). A
    // NULL word faults at +0x8 (the ob_size read). Seed both with a leaked
    // 1-element CPython-layout tuple of the PyBaseObject_Type cell — the
    // CPython "(object,)" shape probed live 3.14.7 (FromSpec heaptype:
    // tp_bases=(object,), tp_mro=(type, object) 2-tuple).
    if cell_address_pub("PyBaseObject_Type") != 0 {
        let base_cell = cell_address_pub("PyBaseObject_Type");
        let tup = tuple_of_one(base_cell);
        std::ptr::write_unaligned(raw.add(0x150) as *mut AtomicU64, AtomicU64::new(tup as u64));
        std::ptr::write_unaligned(raw.add(0x158) as *mut AtomicU64, AtomicU64::new(tup as u64));
    }
}

/// gh #103 (CE-04): the real tp_new (+0x138) face for seeded heaptype
/// blocks. CPython's contract is `PyObject *(*)(PyTypeObject *type,
/// PyObject *args, PyObject *kwds)`; the previous seed reused the
/// allocfunc `heaptype_tp_alloc` (second parameter `Py_ssize_t nitems`),
/// so a normal 3-arg call read the args-tuple POINTER as the item count:
/// `basicsize * nitems` overflows into a huge alloc, whose layout-error
/// fallback silently answers a 64-byte block (short write = corruption,
/// not failure). exports_pyfunc's correct 3-arg `heaptype_tp_new` is
/// module-private (and exports_pyfunc.rs is a separate fix lane), so this
/// module carries its own thin wrapper: map (type, args, kwds) to the
/// shared allocator with nitems=0 — CPython's PyType_GenericNew is exactly
/// `tp_alloc(type, 0)` for fixed-size heap types, and the args/kwds are
/// legitimately ignored at this face (init does the construction work;
/// our tp_init is the safe-noop per the ce-handle static dialect).
/// # Safety
/// FFI slot — forwards to heaptype_tp_alloc's documented FFI contract.
unsafe extern "C" fn heaptype_tp_new_face(
    type_cell: crate::ffi_types::PyObjPtr,
    _args: crate::ffi_types::PyObjPtr,
    _kwds: crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    crate::exports_pyfunc::heaptype_tp_alloc(type_cell, 0)
}

/// A leaked CPython-layout tuple block: ob_refcnt=immortal, ob_type=&tuple
/// cell, ob_size=1, item0=value. `all_type_info_populate` reads it raw
/// (reinterpret_borrow<tuple>(t->tp_bases) -> PyTuple walk in libtorch's
/// own code), so the layout must be the real CPython ABI.
// SAFETY:
// Callers (this crate's exports band) pass the pointer args as live
// minted ce handles (Box::into_raw'd, never freed) or null where guarded;
// payload borrows stay short (worker-serialization protocol).
unsafe fn tuple_of_one(value: usize) -> *mut u8 {
    use std::sync::atomic::AtomicU64;
    // 56 bytes: head (32, incl. the +0x18 packed-field word) + item0 + pad.
    let layout = std::alloc::Layout::from_size_align(56, 8).unwrap();
    let raw = std::alloc::alloc_zeroed(layout);
    assert!(!raw.is_null(), "bases tuple mint: alloc failed");
    let words = raw as *mut AtomicU64;
    std::ptr::write_unaligned(words.add(0), AtomicU64::new(PY_IMMORTAL_SHARED_REFCNT));
    let cell = cell_address_pub("PyTuple_Type");
    if cell != 0 {
        std::ptr::write_unaligned(words.add(1), AtomicU64::new(cell as u64));
    }
    std::ptr::write_unaligned(words.add(2), AtomicU64::new(1)); // ob_size@0x10
                                                                // 3.14 layout (t5-addloop ground truth): +0x18 is the packed-field
                                                                // header word (all-ones on live tuples), ob_item[0]@+0x20.
    std::ptr::write_unaligned(words.add(3), AtomicU64::new(u64::MAX));
    std::ptr::write_unaligned(
        raw.add(0x20) as *mut AtomicU64,
        AtomicU64::new(value as u64),
    );
    raw
}

/// Pub face (PyType_Ready's NULL-tp_bases backstop mints the same
/// (object,) tuple the seed family uses).
pub fn object_bases_tuple_pub() -> Option<*mut u8> {
    let base = cell_address_pub("PyBaseObject_Type");
    if base == 0 {
        return None;
    }
    // SAFETY: the tuple block is a leaked allocation (static dialect).
    Some(unsafe { tuple_of_one(base) })
}

/// The safe-noop slot face (init/free/dealloc; init's int-0-success pun).
// SAFETY:
// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `heaptype_slot_noop`
// must uphold the CPython contract this symbol implements.
unsafe extern "C" fn heaptype_slot_noop(
    _a: crate::ffi_types::PyObjPtr,
    _b: crate::ffi_types::PyObjPtr,
    _c: crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    std::ptr::null_mut()
}

/// Pub face of the safe-noop slot for cross-module seeders (the
/// foreign-static-type Ready face in exports_t5r4 seeds init/free/dealloc
/// with the same NULL-returning no-op; NULL == tp_init success).
pub fn static_type_noop_pub() -> unsafe extern "C" fn(
    crate::ffi_types::PyObjPtr,
    crate::ffi_types::PyObjPtr,
    crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    heaptype_slot_noop
}

/// CPython 3.12+ static-immortal refcnt encoding, authoritative from the
/// shipped 3.14.7 header (`include/python3.14/refcount.h`):
///   `_Py_STATIC_IMMORTAL_INITIAL_REFCNT = _Py_IMMORTAL_INITIAL_REFCNT
///    | (_Py_STATIC_FLAG_BITS << 48)`, where
///   `_Py_IMMORTAL_INITIAL_REFCNT = (3ULL << 30) = 0xC0000000` and
///   `_Py_STATIC_FLAG_BITS = _Py_STATICALLY_ALLOCATED_FLAG(4)
///    | _Py_IMMORTAL_FLAGS(1) = 5`.
/// => `0xC0000000 | (5 << 48) = 0x0005_0000_C000_0000`.
/// The immortality predicate `_Py_IsImmortal(op)` keys on the LOW 32 bits
/// (`(int32_t)ob_refcnt < 0`): 0xC0000000 reads negative => immortal. (The
/// prior 0x5000_0c00_0000_0000 literal had a zero low word — it was never
/// the header shape.) pybind's own `_Py_IsImmortal`-equivalent check sees
/// the same negative low word and skips INCREF/DECREF pokes.
pub const PY_IMMORTAL_SHARED_REFCNT: u64 = 0x0005_0000_C000_0000;

/// The tp_new/alloc slot pybind calls through PyType_Type (+0x130 in the
/// 3.14 arm64 slot table, probed: live CPython non-null; ours was zero =>
/// `blr x8` on NULL = the initialize_generic-family SIGSEGV at pc=0).
/// Allocates a zeroed PyHeapTypeObject-sized block: ob_refcnt immortal,
/// ob_type = the PyType_Type cell, tp_name = the caller's cell-derived
/// static, tp_basicsize = the full alloc (so consumers sizing it see a
/// real type), tp_flags = DEFAULT|HEAPTYPE.
// SAFETY:
// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `pytype_type_tp_new`
// must uphold the CPython contract this symbol implements.
// Inner forwards re-enter sibling exports whose handles are re-validated
// there (each target null-checks per its own SAFETY pin).
unsafe extern "C" fn pytype_type_tp_new(
    _type_cell: crate::ffi_types::PyObjPtr,
    _args: crate::ffi_types::PyObjPtr,
    _kwds: crate::ffi_types::PyObjPtr,
) -> crate::ffi_types::PyObjPtr {
    use std::sync::atomic::{AtomicU64, Ordering};
    let layout = std::alloc::Layout::from_size_align(PYHEAPTYPE_ALLOC_BYTES, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(1200, 8).unwrap());
    let raw = std::alloc::alloc_zeroed(layout);
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let words = raw as *mut AtomicU64;
    // ob_refcnt@0: immortal-shared (pybind pokes are skipped).
    std::ptr::write_unaligned(words.add(0), AtomicU64::new(PY_IMMORTAL_SHARED_REFCNT));
    // ob_type@8: THE CALLER'S TYPE (the CPython GenericAlloc contract: the
    // allocated object's ob_type is the type passed in). The old face wired
    // the PyType_Type cell unconditionally — when called as tp_alloc(type,0)
    // by pybind's make_new_instance, every instance came out typed `type`,
    // and the caster's Py_TYPE(inst) walk landed on the PyType_Type CELL
    // (whose tp_bases is NULL on our static cells) => the 0x8 SIGSEGV.
    let caller_type = if !_type_cell.is_null() {
        _type_cell as usize
    } else {
        cell_address_pub("PyType_Type")
    };
    std::ptr::write_unaligned(words.add(1), AtomicU64::new(caller_type as u64));
    // tp_name@0x18: a leaked static string (pybind overwrites +0x18 with
    // its own "pybind11_static_property" tp_name right after the alloc).
    std::ptr::write_unaligned(words.add(3), AtomicU64::new(static_type_name() as u64));
    // tp_basicsize@0x20: the full block.
    std::ptr::write_unaligned(words.add(4), AtomicU64::new(PYHEAPTYPE_ALLOC_BYTES as u64));
    // tp_flags@0xa8 (the 3.14 slot table; pybind rewrites it with
    // Py_TPFLAGS_DEFAULT|HEAPTYPE bits right after — seed HEAPTYPE).
    // MED-6: Py_TPFLAGS_HEAPTYPE is 1<<9 == 0x200 (the prior `1<<14` was
    // Py_TPFLAGS_HAVE_GC — illegal here: this block has NULL tp_traverse/
    // tp_clear, so a GC flag would send the cyclic GC into a NULL slot).
    std::ptr::write_unaligned(
        words.add(0xa8 / 8),
        AtomicU64::new(PY_TPFLAGS_DEFAULT | crate::exports_pyfunc::HT_TPFLAGS_HEAPTYPE),
    );
    // T5 HEAPTYPE (gh #82): the WORKING slot family — pybind's caster calls
    // type->tp_alloc on blocks allocated here.
    // SAFETY: raw is the fresh zeroed block allocated in this fn (sized for the
    // slot family); the seeder writes only inside it.
    unsafe { seed_heaptype_slot_family(raw) };
    // t5-heapaudit: NOTE — this is the PyType_Type.tp_new face (pybind's
    // make_static_property_type route): the mint is a TYPE OBJECT and must
    // keep the heaptype-BLOCK class-Value face (to_value's heaptype arm).
    // It is deliberately NOT registered as a heaptype instance.
    if std::env::var_os("APX_CE_TRACE").is_some() {
        let tn = std::ptr::read_unaligned(_type_cell as usize as *const usize);
        let tname = if (0x1000..(1 << 62)).contains(&tn) {
            // best-effort tp_name read at +0x18
            let p = std::ptr::read_unaligned((_type_cell as usize + 0x18) as *const usize);
            if (0x1000..(1 << 62)).contains(&p) {
                let mut bytes = Vec::new();
                let mut q = p as *const u8;
                for _ in 0..64 {
                    // SAFETY: p passed the (0x1000..1<<62) plausibility gate and the scan is
                    // bounded to 64 bytes — a corrupt word cannot run past the window.
                    let b = unsafe { *q };
                    if b == 0 {
                        break;
                    }
                    bytes.push(b);
                    // SAFETY: pointer within the same bounded (64-byte) window as the read above.
                    q = unsafe { q.add(1) };
                }
                String::from_utf8_lossy(&bytes).into_owned()
            } else {
                "?".to_string()
            }
        } else {
            "?".to_string()
        };
        eprintln!(
            "[t5ht] pytype_tp_new mint block={:#x} caller_type_name={tname}",
            raw as usize
        );
    }
    // Register in the minted-handle registry: to_value must answer a
    // setattr-able class-ish Value, NOT synthesize a foreign repr.
    crate::state::note_minted_tag(raw as usize, "typelayout_1");
    crate::state::note_heaptype_block(raw as usize);
    // T5-R71 — THE DEFINING-TYPE PARK (the ndarray method-surface face's
    // identity anchor). The mint's ob_type word IS the caller's type block
    // (numpy's PyArray_Type on the empty()/ones() band — CPython
    // GenericAlloc's ob_type contract). Record (mint_block -> ob_type
    // block) so the to_value instance mint can park the identity in the
    // Python-side token and the method-surface faces can resolve rows
    // block-keyed. Pure table note, no deref beyond the words this face
    // just wrote.
    if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
        if std::env::var_os("APX_CE_R71_TRACE").is_some() {
            eprintln!(
                "[r71] tp_new PARK mint={:#x} caller_type={caller_type:#x}",
                raw as usize
            );
        }
        crate::state::note_arrinstance_defining_block(raw as usize, caller_type);
    }
    // gh #600 R119 — THE CTOR->INSTANCE ROUND (the ndarray instance face,
    // gated APX_CE_R119_INSTANCE, default-OFF). THE CENSUS (live trace,
    // this round): the ndarray ctor mints (pytype_type_tp_new — the
    // PyArray_NewFromDescr_int tp_alloc route; [r71] tp_new PARK
    // mint=0x... caller_type=0x10e59c408) ARE instance-shaped allocations
    // — the R118 round proved numpy's own C code fills nd/dims/strides/
    // data ON THEM ([r116] parked census words) — but this face registers
    // note_heaptype_block ONLY, so to_value's is_heaptype_block arm
    // answers the R71 HEAPTYPE-CLASS bridge ([r71] HEAPTYPE-CLASS mint=0x…
    // defining=0x10e59c408 name=numpy.ndarray -> a UserClass) and the
    // Python-visible ctor return is the CLASS TOKEN (type(x)=='type',
    // x.shape AttributeError). The working _ArrayMethod route differs
    // ONLY in registration: its alloc face notes note_heaptype_instance,
    // so the is_heaptype_instance arm answers the instance-token mint.
    // Face: an ndarray-shaped mint (ob_type = the caller's REAL foreign
    // type block, not the PyType_Type cell) ALSO registers as a heaptype
    // INSTANCE (the same registry the tp_alloc-family instance face uses
    // — OUR OWN minted allocation, never a foreign store; the
    // class-token face for the PyType_Type-cell-shaped mints stays
    // byte-identical). The downstream to_value instance mint (value_conv,
    // the R119 arm) + the UserInstance method-surface face (classes.rs)
    // + the from_value mint-park round-trip (state.rs:7211) then complete
    // the ctor->instance crossing with the EXISTING identity economy.
    if crate::chain_gates::r124_gate_on("APX_CE_R119_INSTANCE") {
        let ob_type_w = std::ptr::read_unaligned((raw as usize + 0x8) as *const usize);
        let ptt = cell_address_pub("PyType_Type");
        if ob_type_w > 0x1000 && ob_type_w != ptt {
            crate::state::note_heaptype_instance(raw as usize);
            if std::env::var_os("APX_CE_R119_TRACE").is_some() {
                eprintln!(
                    "[r119] INSTANCE-REG mint={:#x} defining={ob_type_w:#x}",
                    raw as usize
                );
            }
        }
    }
    raw as crate::ffi_types::PyObjPtr
}

/// Public heaptype-block allocator (the PyType_GenericAlloc heaptype arm;
/// same shape as the tp_new slot face minus the type-cell seeding).
///
/// # Safety
/// FFI allocator — no derefs of caller memory; the zeroed block is owned by
/// the caller (pybind) after return.
pub unsafe fn heaptype_alloc_pub() -> *mut u8 {
    use std::sync::atomic::{AtomicU64, Ordering};
    let layout = std::alloc::Layout::from_size_align(PYHEAPTYPE_ALLOC_BYTES, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(1200, 8).unwrap());
    let raw = std::alloc::alloc_zeroed(layout);
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let words = raw as *mut AtomicU64;
    // ob_refcnt@0: the immortal-shared encoding (pybind skips its pokes).
    std::ptr::write_unaligned(words.add(0), AtomicU64::new(PY_IMMORTAL_SHARED_REFCNT));
    // ob_type@8: the PyType_Type cell.
    let type_cell = cell_address_pub("PyType_Type") as u64;
    std::ptr::write_unaligned(words.add(1), AtomicU64::new(type_cell));
    // T5 HEAPTYPE (gh #82): the WORKING slot family (the caster's
    // make_new_instance calls type->tp_alloc through +0x130).
    // SAFETY: raw is the fresh zeroed allocation in this fn; the seeder writes
    // only the slot-family words inside it.
    unsafe { seed_heaptype_slot_family(raw) };
    // t5-heapaudit: foreign-shaped the moment pybind writes its C++ value —
    // NEVER a CeObject.
    crate::state::note_heaptype_instance(raw as usize);
    // gh #600 R119 — THE CTOR->INSTANCE ROUND (the ndarray instance face,
    // gated APX_CE_R119_INSTANCE, default-OFF). THE CENSUS (live trace,
    // this round): the ndarray ctor mints (pytype_type_tp_new /
    // heaptype_alloc_pub) ARE instance-shaped allocations — the R118
    // round proved numpy's own PyArray_NewFromDescr_int fills nd/dims/
    // strides/data ON THEM (the [r116] parked census words) — but they
    // were registered note_heaptype_block ONLY, so to_value's
    // is_heaptype_block arm answered the R71 HEAPTYPE-CLASS bridge
    // ([r71] HEAPTYPE-CLASS mint=0x... defining=0x10e59c408
    // name=numpy.ndarray -> a UserClass) and the Python-visible ctor
    // return was the CLASS TOKEN. The working _ArrayMethod route
    // differs ONLY in registration: its alloc face notes
    // note_heaptype_instance, so the is_heaptype_instance arm answers
    // the R71 INSTANCE-TOKEN mint (UserInstance + defining block parked).
    // Face: an ndarray-shaped mint (the R71 defining-type park records
    // it — defining is a real foreign type block, not the PyType_Type
    // cell) registers as a heaptype INSTANCE at mint time (the same
    // registry the tp_alloc-family instance face uses — OUR OWN minted
    // allocation, never a foreign store; the class-token face for the
    // PyType_Type-cell-shaped mints stays byte-identical). The
    // downstream to_value instance mint + the UserInstance
    // method-surface face (classes.rs) + the from_value mint-park
    // round-trip (state.rs:7211) then complete the ctor->instance
    // crossing with the EXISTING identity economy.
    if crate::chain_gates::r124_gate_on("APX_CE_R119_INSTANCE") {
        let ob_type_w = std::ptr::read_unaligned((raw as usize + 0x8) as *const usize);
        let ptt = cell_address_pub("PyType_Type");
        if ob_type_w > 0x1000 && ob_type_w != ptt {
            crate::state::note_heaptype_instance(raw as usize);
            if std::env::var_os("APX_CE_R119_TRACE").is_some() {
                eprintln!(
                    "[r119] INSTANCE-REG mint={:#x} defining={ob_type_w:#x}",
                    raw as usize
                );
            }
        }
    }
    crate::state::note_minted_tag(raw as usize, "typelayout_2");
    // T5-R71 — THE DEFINING-TYPE PARK (tp_alloc arm). The tp_alloc slot is
    // invoked as type->tp_alloc(type, n) with the TYPE in the first slot of
    // the block's ob_type word (the mint wrote caller_type at +0x8 only on
    // the tp_new face); record the caller type when it is NOT the
    // PyType_Type cell itself (a real instance allocation names its class).
    if std::env::var_os("APX_CE_R71_ARRMETHODS").is_some() {
        let ob_type_w = std::ptr::read_unaligned((raw as usize + 0x8) as *const usize);
        let ptt = cell_address_pub("PyType_Type");
        if ob_type_w > 0x1000 && ob_type_w != ptt {
            crate::state::note_arrinstance_defining_block(raw as usize, ob_type_w);
        }
    }
    raw
}

fn static_type_name() -> *const std::ffi::c_char {
    static NAME: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();
    NAME.get_or_init(|| std::ffi::CString::new("apx.heaptype").expect("static cstr"))
        .as_ptr()
}

/// Pub shim over the private cell_address lookup (the allocator needs the
/// PyType_Type cell address; exports_alias owns the table).
pub fn layout_cell_address(name: &str) -> usize {
    crate::exports_alias::cell_address(name).unwrap_or(0)
}

fn cell_address_pub(name: &str) -> usize {
    layout_cell_address(name)
}

/// Populate the EXPORTED static TypeLayoutCells IN PLACE. `cells` aliases
/// the exported statics (the caller passes `layout_cell_addrs()`-derived
/// pointers) — the address of `cells[i]` IS the symbol address every
/// consumer (numpy's PyBool_Type bind, PyType_Ready's donor walk) sees.
///
/// gh #329 (the SECOND GuardMalloc-confirmed heap corruption, the
/// setup_scalartypes/PyType_Ready band): the pre-fix shape populated a
/// TEMPORARY heap Vec<TypeLayoutCell> and then copied the words into the
/// exported statics — but populate() seeds ob_type(+0x8) and
/// tp_base(+0x100) with `type_cell_ptr`, the address of the PyType_Type
/// cell INSIDE THE TEMP VEC. The copy transferred the words verbatim, so
/// every exported static carried ob_type == tp_base == the temp Vec
/// address; the Vec (and its Vec<SuiteBlock> sibling) is freed when
/// resolve_all returns. Under plain malloc the freed pages stay mapped
/// (silent dangling reads); under GuardMalloc each allocation is
/// page-isolated and decommitted on free — numpy's setup_scalartypes ->
/// PyType_Ready(_PyBool_Type) then read the donor at the dangling word
/// and faulted in the unmapped gap (EXC_BAD_ACCESS 0x…d28, gap
/// 0x14c000 after MALLOC_TINY; 2/2 decoded .ips). Fix posture: populate
/// the real statics in place so the metaclass/base words are the
/// exported PyType_Type symbol address — process-lifetime image memory.
///
/// # Safety
///
/// `cells` must be the exported statics array (addresses from
/// layout_cell_addrs()); populate writes only through those live,
/// correctly-sized regions. The body is an `unsafe fn`-equivalent: the
/// raw-pointer writes inside are discharged by the bounds argument above.
pub unsafe fn populate_all_in_place(addrs: &[*mut TypeLayoutCell]) {
    let suites: Vec<SuiteBlock> = (0..addrs.len()).map(|_| SuiteBlock::new()).collect();
    let base = suites.as_ptr() as usize;
    let stride = std::mem::size_of::<SuiteBlock>();
    std::mem::forget(suites); // process-lifetime (static dialect)
                              // SAFETY: SUITES is this module's private static; the Vec header was
                              // mem::forget'd into process-lifetime SuiteBlocks, so overwriting the header
                              // leaks (already-leaked) storage instead of double-dropping. Runs once in
                              // populate_all before any consumer reads (the dlopen/resolve contract).
                              // SAFETY: addrs are the exported TypeLayoutCell statics (the
                              // layout_cell_addrs contract — addr_of_mut! of the pub statics);
                              // populate writes only through those live, correctly-sized regions.
    unsafe {
        (*std::ptr::addr_of_mut!(SUITES)) = None; // (leaked; header dropped)
    }
    let type_idx = name_index("PyType_Type").unwrap();
    let type_cell = addrs[type_idx];
    for (i, name) in LAYOUT_NAMES.iter().enumerate() {
        let cell = addrs[i];
        let sb = (base + i * stride) as *mut SuiteBlock;
        // SAFETY: cell/sb/type_cell point at the exported statics and the
        // leaked suites vector (bounded by addrs.len()); populate only writes
        // through those live, correctly-sized regions. The metaclass/base
        // words now carry the REAL exported cell address (process-lifetime
        // image __DATA), never a dropped temp allocation.
        // SAFETY: populate writes only in-bounds words of the live statics
        // and leaked suites (bounds argued above).
        populate(cell, sb, type_cell, name);
    }
}

/// Populate every suite+layout pair into a CALLER-OWNED cells array.
pub unsafe fn populate_all(cells: &mut [TypeLayoutCell]) {
    let suites: Vec<SuiteBlock> = (0..cells.len()).map(|_| SuiteBlock::new()).collect();
    let base = suites.as_ptr() as usize;
    let stride = std::mem::size_of::<SuiteBlock>();
    std::mem::forget(suites); // process-lifetime (static dialect)
                              // SAFETY: SUITES is this module's private static; the Vec header was
                              // mem::forget'd into process-lifetime SuiteBlocks, so overwriting the header
                              // leaks (already-leaked) storage instead of double-dropping. Runs once in
                              // populate_all before any consumer reads (the dlopen/resolve contract).
    unsafe {
        (*std::ptr::addr_of_mut!(SUITES)) = None; // (leaked; header dropped)
    }
    let type_idx = name_index("PyType_Type").unwrap();
    let type_cell = &mut cells[type_idx] as *mut TypeLayoutCell;
    for (i, name) in LAYOUT_NAMES.iter().enumerate() {
        let cell = &mut cells[i] as *mut TypeLayoutCell;
        let sb = (base + i * stride) as *mut SuiteBlock;
        // SAFETY: cell/sb/type_cell point inside the caller's cells array and the
        // leaked suites vector (bounded by cells.len()); populate only writes through
        // those live, correctly-sized regions.
        unsafe {
            populate(cell, sb, type_cell, name);
        }
    }
}

/// The layout face of a symbol address (for tests): a cell is layout-
/// backed iff its tp_name reads as a valid C string and basicsize non-zero.
pub fn is_layout_populated(cell_addr: usize) -> bool {
    // SAFETY: cell_addr is a populated layout cell (static symbol or test array)
    // — the two words read lie inside the type-object-sized region.
    unsafe {
        let name = *((cell_addr + OFF_TP_NAME) as *const u64);
        if name == 0 {
            return false;
        }
        let basicsz = *((cell_addr + OFF_TP_BASICSIZE) as *const u64);
        basicsz != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round2_cell_is_the_type_object() {
        let mut cells: [TypeLayoutCell; LAYOUT_NAMES.len()] =
            std::array::from_fn(|_| TypeLayoutCell::new());
        unsafe { populate_all(&mut cells) };
        let cell_addr = cells.as_ptr() as usize;
        // THE round-1 crash shape, verbatim: ldp x9,x10,[x8,#0x68] where
        // x8 = THE SYMBOL ADDRESS, then ldr x9,[x9,#0x10]:
        let x8 = cell_addr;
        // SAFETY: x8 is the first cell of the live 28-cell array (cells.as_ptr()) —
        // in-bounds word reads at documented slot offsets.
        let seq = unsafe { *((x8 + 0x68) as *const u64) };
        // SAFETY: same live cells array; +0x70 word in bounds.
        let map = unsafe { *((x8 + 0x70) as *const u64) };
        assert_ne!(seq, 0, "tp_as_sequence must be non-null AT THE SYMBOL");
        assert_ne!(map, 0, "tp_as_mapping must be non-null AT THE SYMBOL");
        // SAFETY: seq is the tp_as_sequence word populate() just set — a pointer
        // into the leaked suite blocks; +0x10 word read is in bounds.
        let sub_read = unsafe { *((seq + 0x10) as *const u64) };
        let _ = sub_read; // must not fault (defined memory)
                          // header fields readable at the symbol:
                          // SAFETY: live cells array word read (populate wrote basicsize=32).
        assert_eq!(unsafe { *((x8 + OFF_TP_BASICSIZE) as *const u64) }, 32);
        // SAFETY: live cells array; tp_name word populate wrote.
        let tp_name = unsafe { *((x8 + OFF_TP_NAME) as *const u64) };
        // SAFETY: tp_name is the leaked static C string populate installed — live
        // and NUL-terminated.
        let name = unsafe { std::ffi::CStr::from_ptr(tp_name as *const std::ffi::c_char) };
        assert_eq!(name.to_str().unwrap(), "tuple");
        // ob_type -> the type cell
        // SAFETY: live cells array; ob_type word in bounds.
        let ob_type = unsafe { *((x8 + OFF_OB_TYPE) as *const u64) } as usize;
        assert_eq!(
            ob_type,
            cell_addr + name_index("PyType_Type").unwrap() * std::mem::size_of::<TypeLayoutCell>()
        );
    }

    #[test]
    fn every_layout_populated() {
        let mut cells: [TypeLayoutCell; LAYOUT_NAMES.len()] =
            std::array::from_fn(|_| TypeLayoutCell::new());
        unsafe { populate_all(&mut cells) };
        for i in 0..cells.len() {
            let a = cells.as_ptr() as usize + i * std::mem::size_of::<TypeLayoutCell>();
            assert!(
                is_layout_populated(a),
                "cell {} unpopulated",
                LAYOUT_NAMES[i]
            );
        }
    }
}
