//! T5 small-items band — the four small buckets of the torch R8 capture
//! (`remaining_buckets`) as UNPREFIXED CPython C symbols:
//!
//! - S1-token `PyMemoryView_Type` (1): the existing runtime memoryview
//!   type identity exported as a data cell via the R3 alias dialect.
//! - S1-token-private-singletons (8): `_Py_{None,True,False,NotImplemented,
//!   Ellipsis}Struct` + `_PyWeakref_{Ref,Proxy,CallableProxy}Type` data
//!   cells (alias-shaped; R8 pricing ~2h).
//! - S1-unicode-private-classify (4): `_PyUnicode_Is{Alpha,Digit,
//!   DecimalDigit,Numeric}` — real implementations over the GENERATED
//!   CPython-exact range tables (`unicode_classify.rs`), NOT Rust std
//!   char methods (they diverge from CPython; see that file's header).
//! - S2-private-object-core (6): `_PyObject_{New,GC_New,GC_NewVar,
//!   GetDictPtr}`, `_PyType_Lookup`, `_Py_Dealloc` — designed against the
//!   CeHandle refcount-emulation model (state.rs); `_Py_Dealloc` is the
//!   DESIGN-PyDealloc phase-2 export face over `state::ce_dealloc` (the
//!   HandleLife lease table: leased handles run the zero-crossing
//!   tombstone path, plain handles stay inert per the never-free
//!   emulation), the sound remainder is implemented, and the one
//!   recorded DESIGN-REQUIRED item (`_PyObject_GC_NewVar`) errors and
//!   returns NULL (per-fn docs below).
//!
//! [unsafe-ok: FFI wrappers over live minted ce handles + the resolve_all
//! one-time static writes (the documented R3 install contract); every
//! payload borrow is short and null-guarded (worker-serialization
//! protocol, the markers.rs claim)]

use std::ffi::{c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ffi_types::PyObjPtr;
use crate::state::{ce_newref, err_set, new_handle, CeHandle, CeKind, CePayload};

// ---------------------------------------------------------------------------
// Section 1: data-symbol cells (the R3 alias_data! dialect)
// ---------------------------------------------------------------------------

macro_rules! alias_data {
    ($($sym:ident;)*) => {
        $(
            /// The CPython data symbol (a `PyObject *`-width global cell,
            /// populated by `resolve_all()` at ce-bridge install time).
            #[no_mangle]
            pub static $sym: AtomicUsize = AtomicUsize::new(0);
        )*
    };
}

alias_data! {
    // ---- S1-token: the buffer tier's memoryview type object ----
    PyMemoryView_Type;
    // ---- S1-token-private-singletons: _Py_NoneStruct / _Py_TrueStruct /
    //      _Py_FalseStruct are NOT here any more — T5-RELSGV moved them to
    //      state.rs as INLINE singleton structs (the CPython ABI contract:
    //      the symbol address IS the object; a pointer cell here made
    //      pybind's identity fast path miss every compare). ----
    _Py_NotImplementedStruct;
    _Py_EllipsisObject;
    // ---- the weakref type tokens ----
    _PyWeakref_RefType;
    _PyWeakref_ProxyType;
    _PyWeakref_CallableProxyType;
}

/// Mint every data cell through its OWNER accessor and publish the pointer
/// into the exported static (the R3 resolve_all contract: one-time install
/// before any dlopen consumer can read). Called from
/// `exports_alias::resolve_all()`.
pub fn resolve_all() {
    macro_rules! pub_cell {
        ($sym:ident, $apx:expr) => {{
            let p = $apx as usize;
            // SAFETY: the one-time install write; consumers cannot read
            // before ce-bridge install completes (the dlopen contract).
            unsafe {
                let cell = &$sym as *const AtomicUsize as *mut AtomicUsize;
                (*cell).store(p, Ordering::SeqCst);
            }
        }};
    }
    // The memoryview type: the runtime Type object the S2 buffer surface
    // answers for `type(memoryview(...))` (gcsupport/builtins memoryview
    // arm). The mint is identity-stable (one PyObject per process).
    pub_cell!(PyMemoryView_Type, apx_PyMemoryView_Type());
    // The immortal singletons: _Py_NoneStruct/_Py_TrueStruct/_Py_FalseStruct
    // ARE the statics themselves now (state.rs inline structs — see the
    // T5-RELSGV band comment); no cell stores. The value cells
    // that have no prior owner mint identity-stable handles below.
    pub_cell!(_Py_NotImplementedStruct, apx_py_not_implemented());
    pub_cell!(_Py_EllipsisObject, apx_py_ellipsis());
    // The weakref type tokens: the runtime Type objects the weakref module
    // surface already exposes (gcsupport::build_weakref_module_pub mints
    // `ref`/`ProxyType`/`CallableProxyType` Types). Same identity-stable
    // mint dialect as the apx_type! band.
    pub_cell!(_PyWeakref_RefType, apx_PyWeakref_RefType());
    pub_cell!(_PyWeakref_ProxyType, apx_PyWeakref_ProxyType());
    pub_cell!(
        _PyWeakref_CallableProxyType,
        apx_PyWeakref_CallableProxyType()
    );
}

// ---------------------------------------------------------------------------
// Section 1 accessors (the ONE OWNER per minted token)
// ---------------------------------------------------------------------------

/// The runtime memoryview type object. Identity-stable: one mint per
/// process, the same object `type(memoryview(b))` answers.
#[no_mangle]
pub extern "C" fn apx_PyMemoryView_Type() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "memoryview");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The NotImplemented singleton (the value, not the NotImplementedError
/// class). Identity-stable mint: the runtime Namespace token the builtins
/// table uses for `NotImplemented` (builtins.rs 02.04a arm), so a C
/// consumer's `Py_NotImplemented` compares identity-equal with the Python
/// face.
#[no_mangle]
pub extern "C" fn apx_py_not_implemented() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "NotImplemented");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The `...` Ellipsis singleton. Identity-stable mint over the Value::
/// Ellipsis scalar (from_value mints a fresh handle per call — the DATA
/// cell needs the single shared immortal, hence the process cell).
#[no_mangle]
pub extern "C" fn apx_py_ellipsis() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL
        .get_or_init(|| new_handle(CeKind::Opaque, CePayload::Opaque(ellipsis_object())) as usize);
    p as PyObjPtr
}

/// The runtime ellipsis object (repr "Ellipsis", type "ellipsis").
fn ellipsis_object() -> std::sync::Arc<ap_obj::object::PyObject> {
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "Ellipsis");
    *(o.repr_text.lock().unwrap_or_else(|p| p.into_inner())) = Some("Ellipsis".to_string());
    o
}

/// The weakref.ref type token (weakref.ref / ReferenceType in the module
/// surface; one mint per process).
#[no_mangle]
pub extern "C" fn apx_PyWeakref_RefType() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "ref");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The weakref.ProxyType token.
#[no_mangle]
pub extern "C" fn apx_PyWeakref_ProxyType() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "ProxyType");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

/// The weakref.CallableProxyType token.
#[no_mangle]
pub extern "C" fn apx_PyWeakref_CallableProxyType() -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let o = ap_obj::PyObject::new(ap_obj::ObjKind::Type, "CallableProxyType");
        new_handle(CeKind::Opaque, CePayload::Opaque(o)) as usize
    });
    p as PyObjPtr
}

// ---------------------------------------------------------------------------
// Section 3: S1-unicode-private-classify (4 real fns)
// ---------------------------------------------------------------------------

/// int _PyUnicode_IsAlpha(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsAlpha(ch: u32) -> c_int {
    crate::unicode_classify::is_alpha(ch) as c_int
}

/// int _PyUnicode_IsDecimalDigit(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsDecimalDigit(ch: u32) -> c_int {
    crate::unicode_classify::is_decimal_digit(ch) as c_int
}

/// int _PyUnicode_IsDigit(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsDigit(ch: u32) -> c_int {
    crate::unicode_classify::is_digit(ch) as c_int
}

/// int _PyUnicode_IsNumeric(Py_UCS4 ch)
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyUnicode_IsNumeric(ch: u32) -> c_int {
    crate::unicode_classify::is_numeric(ch) as c_int
}

// ---------------------------------------------------------------------------
// Section 4: S2-private-object-core (DESIGNED against the CeHandle model)
//
// The model (state.rs): a CeObject is Box::into_raw'd, ob_refcnt is an
// EMULATION (never drives reclamation — "DECREF: drop the emulation.
// NEVER frees (tracing GC owns memory)"). There is no per-object dealloc
// path, no tp_dealloc chain, no finalizer dispatch at handle level.
//
// SOUND subset:
// - _PyObject_GetDictPtr: the dict attr store IS the instance dict on the
//   runtime side (PyObject::attrs) and PyObject_GenericGetDict already
//   answers it for dict-shaped handles; returning a POINTER INTO a
//   CeObject is unsound (our layout has no dict slot — the payload is a
//   RefCell<Option<CePayload>>), so GetDictPtr returns a stable pointer
//   into a per-handle dict-holder cell minted alongside, or NULL for
//   objects without an instance dict (CPython returns NULL for
//   dict-less types; callers must null-check).
// - _PyObject_New / _PyObject_GC_New: allocate a bare CeObject handle
//   with the given type — sound: the tracing GC owns lifetime, the
//   handle registers under the same never-free contract as every other
//   mint (no separate GC registry to join at the handle layer; GC_New's
//   "tracked" distinction does not exist in the emulation — recorded).
// - _PyObject_GC_NewVar: the VAR form sizes a variable-length object
//   (PyVarObject ob_size). Our CeObject has no ob_size slot and no
//   variable-length payload shape for arbitrary C types — recorded as
//   DESIGN REQUIRED (forcing it would mint objects C code indexes by
//   ob_size into memory that does not exist).
// - _PyType_Lookup: real implementation — the MRO scan over the type's
//   class payload (TypeObject::lookup), CPython's type->tp_mro walk
//   without descriptor invocation. Sound: the class payload exists for
//   FromSpec/UserClass handles (slots::type_ref_for_spec / the Opaque
//   UserClass route).
// UNSOUND subset (DESIGN REQUIRED, recorded — NOT forced):
// - _Py_Dealloc: CPython's contract is "run tp_dealloc + free the
//   object memory" when the refcount hits 0. Under the emulation the
//   refcount never drives reclamation and handles are never freed; a
//   torch extension calling _Py_Dealloc(o) expects the object to be
//   UNUSABLE afterwards. Forcing a real free would hand torch a dangling
//   CeObject the runtime still reaches through its own Value graph
//   (use-after-free); forcing a no-op would let torch believe the object
//   is dead while the runtime keeps it alive — both corrupt lifetime
//   assumptions (the R8 warning). DESIGN REQUIREMENT recorded below.
// ---------------------------------------------------------------------------

/// PyObject *_PyObject_New(PyTypeObject *type)
//
/// DESIGN NOTE: our allocation story has no C-visible PyTypeObject; the
/// type argument is recorded as the handle's type-name pin (the token
/// dialect). The mint is the same new_handle route every export uses —
/// one owner (state::new_handle), the tracing GC owns the lifetime, so
/// nothing to additionally register. CPython returns a new object with
/// refcount 1 (matches new_handle).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_New(_type: PyObjPtr) -> PyObjPtr {
    // T5-CPPFN (gh #63 band): the pybind function_record TYPE block
    // (minted by our PyType_FromSpec funcrec arm) demands the CPython
    // PyObject_New semantics — a REAL tp_basicsize zeroed block the
    // caller writes cpp_func_rec through at +0x10. A CeObject token
    // handle would have its payload RefCell corrupted by that write
    // (the measured "Could not allocate function object" family).
    if crate::exports_pyfunc::is_funcrec_block(_type as CeHandle) {
        return crate::exports_pyfunc::mint_funcrec_instance_block(_type as CeHandle) as PyObjPtr;
    }
    // t5-scalar round 9 (the R8-noted mirror, live-lldb grounded 2026-12-06):
    // the DESCR-INSTANCE arm in _PyObject_New. numpy 2.4.3's PyArray_DescrNew
    // allocates the heap _PyArray_LegacyDescr with __PyObject_New(descr->ob_type)
    // (DescrNew+0x20: bl __PyObject_New stub with x0 = the DTypeMeta) — NOT
    // GC_New. The R8 descr-instance arm is live in GC_New only, so every
    // DescrNew'ed instance on our image was a bare 0x100 foreign block with NO
    // +0x3c8 dt_slots tail: numpy's init stores these instances into the
    // scalar-type slots (PyArray_PyLongDType &co.), and the ufunc identity
    // pack walk (PyArray_Pack+0x60: ldr x8,[x23,#0x3c8]; ldr x8,[x8]; blr x8)
    // then read adjacent static memory / NULL — the registration-order wall's
    // real fault face. Mirror the GC_New arm byte-for-byte: the full 0x400
    // _PyArray_LegacyDescr window with the meta's LIVE dt_slots at +0x3c8 and
    // the self-singleton at +0x3a8; DescrNew's own C-field writes
    // (0x10..0x78 from the static template) land over the head without
    // touching the tail.
    if !_type.is_null()
        && crate::exports_pyfunc::apx_foreign_type_probe(_type as CeHandle)
        && crate::exports_pyfunc::is_dtypemeta_block(_type as CeHandle)
    {
        const DESCR_INSTANCE_BYTES: usize = 0x400;
        let layout = std::alloc::Layout::from_size_align(DESCR_INSTANCE_BYTES, 8)
            .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x80, 8).unwrap());
        let raw = std::alloc::alloc_zeroed(layout);
        if raw.is_null() {
            err_set("MemoryError", "_PyObject_New: descr instance failed");
            return std::ptr::null_mut();
        }
        // SAFETY: non-null fresh alloc_zeroed 0x400 window; every write below
        // is inside it; reads are read_unaligned plausibility-gated.
        unsafe {
            std::ptr::write_unaligned(raw as *mut u64, 1); // ob_refcnt
            std::ptr::write_unaligned(raw.add(0x8) as *mut u64, _type as usize as u64); // ob_type
                                                                                        // The meta's live dt_slots — the Pack walks' only real requirement.
            let meta = _type as usize;
            let slots = std::ptr::read_unaligned((meta + 0x3c8) as *const usize);
            if slots > 0x1000 {
                std::ptr::write_unaligned(raw.add(0x3c8) as *mut u64, slots as u64);
            }
            // Self-singleton: discover returns descr->singleton (meta+0x3a8
            // posture); our instance IS its own canonical descr.
            std::ptr::write_unaligned(raw.add(0x3a8) as *mut u64, raw as u64);
            // Hash seed: unset hashes read -1.
            std::ptr::write_unaligned(raw.add(0x40) as *mut u64, u64::MAX);
        }
        crate::state::note_minted_tag(raw as usize, "_PyObject_New_descr_instance");
        crate::state::note_heaptype_instance(raw as usize);
        return raw as PyObjPtr;
    }
    // t5-addloop (gh #189 band): numpy's PyArrayMethod_FromSpec_int
    // allocates the ArrayMethod OBJECT with _PyObject_New(&PyArrayMethod_Type)
    // and then writes its FIELDS at the CPython struct offsets it knows:
    // dtypes_met@+0x10 (the PyMem_Malloc'd DType** array), n_dtypes@+0x18,
    // ... the info tuple's second slot IS this object and AddLoop hands it
    // to IsSubtype(x, PyArrayMethod_Type) — a +0x8 word read. A CeObject
    // token's ob_type is the CeKind discriminant => AddLoop crashed at the
    // load (far=0x9). Face: mint a ZEROED CPYTHON-LAYOUT BLOCK (the
    // funrec-instance posture): ob_refcnt@0 = 1, ob_type@+0x8 = the type
    // argument AS PASSED (numpy's static PyArrayMethod_Type — IsSubtype's
    // identity/tp_base walk then answers on real memory), +0x10/+0x18 and
    // the whole tail ZEROED — numpy writes dtypes_met@+0x10 itself right
    // after (the FromSpec_int store sequence). Registered minted + a
    // heaptype-INSTANCE-style opaque registration so to_value answers the
    // token face (never a payload borrow on block-shaped memory).
    if !_type.is_null() && crate::exports_pyfunc::apx_foreign_type_probe(_type as CeHandle) {
        // 0x60: PyArrayMethodObject_tag head window (numpy writes through
        // +0x58; a 0x100 zeroed window covers every early-field write).
        // gh #600 R84 v11: FromSpec_int's WRAP product (the AddLegacyWrapping
        // ArrayMethod) is built through THIS arm and numpy writes the real
        // fn slots (@d7588 stp resolve_descriptors/get_strided_loop into
        // +0x38, disasm first-hand) — the R83 v7 SEGV's unwired +0x38 is
        // served by construction once the casting-dict seams answer.
        let total = 0x100usize;
        let layout = std::alloc::Layout::from_size_align(total, 8)
            .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x80, 8).unwrap());
        let raw = std::alloc::alloc_zeroed(layout);
        if raw.is_null() {
            err_set("MemoryError", "_PyObject_New: block allocation failed");
            return std::ptr::null_mut();
        }
        // SAFETY: non-null fresh alloc_zeroed; two word writes in bounds.
        unsafe {
            std::ptr::write_unaligned(raw as *mut u64, 1); // ob_refcnt
            std::ptr::write_unaligned(
                raw.add(0x8) as *mut u64,
                _type as usize as u64, // ob_type = the caller's type object
            );
        }
        crate::state::note_minted_tag(raw as usize, "_PyObject_New_block");
        crate::state::note_heaptype_instance(raw as usize);
        return raw as PyObjPtr;
    }
    // A bare object of type `object` carrying no payload. The C caller
    // initializes the payload via its own layout knowledge — which under
    // our ABI contract (payload is OURS, apx_python.h) means the caller
    // only ever stores through documented seams (SetAttr/payload API).
    let h = new_handle(CeKind::Opaque, CePayload::Opaque(bare_object("object")));
    h as PyObjPtr
}

/// PyObject *_PyObject_GC_New(PyTypeObject *type)
//
/// Same mint as _PyObject_New: GC-tracked vs untracked does not exist at
/// the handle layer (every runtime object lives under the tracing GC's
/// registry already — gc_register runs at Value mint time). The alias
/// documents the equivalence rather than minting a different shape.
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_GC_New(_type: PyObjPtr) -> PyObjPtr {
    // T5-CPPFN: the funcrec type block arm mirrors _PyObject_New (the
    // GC/tracked distinction does not exist at the block layer).
    if crate::exports_pyfunc::is_funcrec_block(_type as CeHandle) {
        return crate::exports_pyfunc::mint_funcrec_instance_block(_type as CeHandle) as PyObjPtr;
    }
    // t5-scalar round 8 (the R7 face (b), live-lldb grounded 2026-12-06):
    // the DESCR-INSTANCE arm. numpy's PyArray_DescrNew allocates the heap
    // _PyArray_LegacyDescr with __PyObject_GC_New(descr->ob_type) — the
    // ob_type being the WRAPPED DTypeMeta heap block. On our image that
    // meta's dt_slots (meta+0x3c8) is fully wired (ground-truthed live:
    // slots[0]=discover, slots[0x30]=setitem, real fn pointers). Pack's
    // setitem walk (PyArray_Pack+116: ldr x8,[x23,#0x3c8]; ldr x8,[x8];
    // blr x8) dereferences descr+0x3c8 — a word that exists ONLY on the
    // heap instance; the raw 0x78-byte static PROTO reaches that walk on
    // our image and reads ADJACENT STATIC MEMORY (the R7 SIGSEGV). Serve
    // the full 0x400 _PyArray_LegacyDescr window here with the tail numpy
    // needs, and DescrNew's own C-field writes (0x10..0x78 from the static
    // template) land over the head without touching the tail:
    //   +0x3c8 = *(meta + 0x3c8) — the LIVE dt_slots (both Pack walks)
    //   +0x3a8 = the instance itself (self-singleton; discover returns it)
    // GATE: the type arg is a foreign block classified as a numpy DTypeMeta
    // (is_dtypemeta_block: ob_type @+0x8 -> a type whose tp_name @+0x18 is
    // "numpy._DTypeMeta"). Every other foreign type keeps the generic arm
    // (ufunc/ArrayMethod allocations — byte-exact-verified consumers).
    if !_type.is_null()
        && crate::exports_pyfunc::apx_foreign_type_probe(_type as CeHandle)
        && crate::exports_pyfunc::is_dtypemeta_block(_type as CeHandle)
    {
        const DESCR_INSTANCE_BYTES: usize = 0x400;
        let layout = std::alloc::Layout::from_size_align(DESCR_INSTANCE_BYTES, 8)
            .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x80, 8).unwrap());
        let raw = std::alloc::alloc_zeroed(layout);
        if raw.is_null() {
            err_set("MemoryError", "_PyObject_GC_New: descr instance failed");
            return std::ptr::null_mut();
        }
        // SAFETY: non-null fresh alloc_zeroed 0x400 window; every write
        // below is inside it; reads are read_unaligned plausibility-gated.
        unsafe {
            std::ptr::write_unaligned(raw as *mut u64, 1); // ob_refcnt
            std::ptr::write_unaligned(raw.add(0x8) as *mut u64, _type as usize as u64); // ob_type
                                                                                        // The meta's live dt_slots — the Pack walks' only real requirement.
            let meta = _type as usize;
            let slots = std::ptr::read_unaligned((meta + 0x3c8) as *const usize);
            if slots > 0x1000 {
                std::ptr::write_unaligned(raw.add(0x3c8) as *mut u64, slots as u64);
            }
            // Self-singleton: discover returns descr->singleton (meta+0x3a8
            // posture); our instance IS its own canonical descr.
            std::ptr::write_unaligned(raw.add(0x3a8) as *mut u64, raw as u64);
            // Hash seed: unset hashes read -1 (CPython's tp_alloc zeroed
            // shape reinterpreted as a signed hash sentinel).
            std::ptr::write_unaligned(raw.add(0x40) as *mut u64, u64::MAX);
        }
        crate::state::note_minted_tag(raw as usize, "_PyObject_GC_New_descr_instance");
        crate::state::note_heaptype_instance(raw as usize);
        return raw as PyObjPtr;
    }
    // t5-addloop: FOREIGN TYPE arm — mirrors _PyObject_New's block face.
    // numpy allocates the UFUNC objects with _PyObject_GC_New(&PyUFUNC_Type)
    // (a STATIC type) and then writes its C struct (n_types@+0x18 ..
    // loops@+0xe0) straight through the pointer; a plain CeObject mint
    // gets its payload region clobbered (the measured garbage-CFunction
    // marker_for memmove crash in InitOperators' SetItemString).
    if !_type.is_null() && crate::exports_pyfunc::apx_foreign_type_probe(_type as CeHandle) {
        let total = 0x100usize;
        let layout = std::alloc::Layout::from_size_align(total, 8)
            .unwrap_or_else(|_| std::alloc::Layout::from_size_align(0x80, 8).unwrap());
        let raw = std::alloc::alloc_zeroed(layout);
        if raw.is_null() {
            err_set("MemoryError", "_PyObject_GC_New: block allocation failed");
            return std::ptr::null_mut();
        }
        // SAFETY: non-null fresh alloc_zeroed; two word writes in bounds.
        unsafe {
            std::ptr::write_unaligned(raw as *mut u64, 1); // ob_refcnt
            std::ptr::write_unaligned(raw.add(0x8) as *mut u64, _type as usize as u64);
        }
        crate::state::note_minted_tag(raw as usize, "_PyObject_GC_New_block");
        crate::state::note_heaptype_instance(raw as usize);
        return raw as PyObjPtr;
    }
    // SAFETY/owner: same new_handle route as _PyObject_New (documented
    // equivalence — see the section header). Null type is tolerated like
    // CPython's NULL-type crash is NOT tolerated here: we mint the bare
    // object and let the caller's later type assignment own it.
    let h = new_handle(CeKind::Opaque, CePayload::Opaque(bare_object("object")));
    h as PyObjPtr
}

/// PyObject *_PyObject_GC_NewVar(PyTypeObject *type, Py_ssize_t n)
//
/// DESIGN REQUIRED (recorded, not forced): the PyVarObject ABI (ob_size +
/// caller-indexed trailing storage) has no CeObject shape. Returning a
/// plain CeObject would let the caller index n items into memory that
/// does not exist (heap corruption). Requires: a var-object payload
/// layout in the CeObject ABI (ob_size slot + owned trailing buffer)
/// before this symbol can be exported meaningfully.
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_GC_NewVar(_type: PyObjPtr, _n: isize) -> PyObjPtr {
    err_set(
        "SystemError",
        "_PyObject_GC_NewVar: DESIGN REQUIRED — the CeObject ABI has no \
         PyVarObject ob_size/trailing-storage layout; exporting an alias \
         would corrupt caller indexing (recorded in NEXT-T5-SMALL.md)",
    );
    std::ptr::null_mut()
}

/// PyObject **_PyObject_GetDictPtr(PyObject *obj)
//
/// CPython returns a pointer to the object's __dict__ SLOT (a PyObject*
/// the caller may read AND WRITE through). Our CeObject layout has no
/// dict slot, so a literal pointer into the handle is unsound. The sound
/// route: return NULL for objects whose runtime Value carries no dict
/// (CPython contract: NULL when the type has no __dict__; callers MUST
/// null-check), and for dict-carrying objects return a pointer into a
/// stable per-object holder cell minted alongside (leaked, process
/// lifetime — the documented CeHandle never-free ownership; the cell
/// holds the dict handle and tracks re-assignment through
/// PyObject_GenericSetDict-like writes).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyObject_GetDictPtr(obj: PyObjPtr) -> *mut PyObjPtr {
    if obj.is_null() {
        err_set("SystemError", "_PyObject_GetDictPtr: NULL object");
        return std::ptr::null_mut();
    }
    // The runtime dict behind the object (attrs store for
    // instances/classes; the payload dict for dict handles).
    let dict_value = match crate::value_conv::to_value(obj as CeHandle) {
        Some(ap_obj::value::Value::Dict(d)) => Some(ap_obj::value::Value::Dict(d)),
        // gh #480: CPython's `object` instances are dict-LESS —
        // _PyObject_GetDictPtr(&bare_object) answers NULL (the oracle pin's
        // getdict-null=1 row; the t5small probe mints exactly this shape
        // through _PyObject_New(NULL), whose payload is the bare Namespace
        // "object"). The generic attrs-store route kept the non-null
        // posture for every other object shape (user instances,
        // SimpleNamespace, modules — all dict-bearing on CPython).
        Some(ap_obj::value::Value::Obj(o))
            if o.kind == ap_obj::ObjKind::Namespace && o.name == "object" =>
        {
            None
        }
        Some(ap_obj::value::Value::Obj(o)) => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner()).clone();
            Some(ap_obj::value::Value::Dict(attrs))
        }
        _ => None,
    };
    let Some(v) = dict_value else {
        // CPython contract: NULL when the object has no __dict__ slot.
        return std::ptr::null_mut();
    };
    // Mint/stable-lookup the holder cell for this object. Keyed by the
    // handle address (handles are never freed, so the key is stable for
    // the process lifetime — the same identity contract as the token
    // cells).
    let h = obj as usize;
    static HOLDERS: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
    let mut g = HOLDERS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, cell)) = g.iter().find(|(k, _)| *k == h) {
        return *cell as *mut PyObjPtr;
    }
    let cell = new_handle(CeKind::Dict, CePayload::Dict(dict_handle_of(&v)));
    ce_newref(cell);
    let cell_addr = cell as usize;
    g.push((h, cell_addr));
    cell_addr as *mut PyObjPtr
}

/// The Gc<PyDict> behind a dict Value (the holder cell's payload).
fn dict_handle_of(v: &ap_obj::value::Value) -> std::sync::Arc<ap_obj::dict::PyDict> {
    match v {
        ap_obj::value::Value::Dict(d) => d.clone(),
        _ => ap_obj::dict::PyDict::new(),
    }
}

/// A bare runtime `object` (the _PyObject_New mint's payload).
fn bare_object(name: &str) -> std::sync::Arc<ap_obj::object::PyObject> {
    ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, name)
}

/// PyObject *_PyType_Lookup(PyObject *o, PyObject *name)
//
/// CPython's MRO lookup WITHOUT descriptor invocation (type->tp_mro
/// walk), returning a BORROWED reference. Real implementation over the
/// class payload: UserClass handles ride TypeObject::lookup (the MRO
/// scan); other handles return NULL (no type dict — CPython raises
/// SystemError for non-type objects; we record NULL + error state, the
/// documented posture for the S1 band's type-protocol fns).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn _PyType_Lookup(o: PyObjPtr, name: PyObjPtr) -> PyObjPtr {
    if o.is_null() || name.is_null() {
        err_set("SystemError", "_PyType_Lookup: NULL operand");
        return std::ptr::null_mut();
    }
    let Some(ap_obj::value::Value::Str(key)) = crate::value_conv::to_value(name as CeHandle) else {
        err_set("TypeError", "_PyType_Lookup: name must be a string");
        return std::ptr::null_mut();
    };
    let Some(v) = crate::value_conv::to_value(o as CeHandle) else {
        err_set("SystemError", "_PyType_Lookup: NULL object");
        return std::ptr::null_mut();
    };
    // Resolve the class payload: a class handle (UserClass Opaque or a
    // FromSpec Type record) or an instance (its type's payload).
    let type_ref = class_type_ref_of(&v);
    let t = match type_ref {
        Some(t) => t,
        // gh #480: a bare object mint (the _PyObject_New(NULL) Namespace
        // "object" payload) has no class_ref — on CPython the probe passes
        // &PyBaseObject_Type, so the lookup walks the object type. Route
        // the name-"object" payload through the process object-root
        // TypeRef (the same root FromSpec specs inherit); everything else
        // keeps the documented SystemError posture.
        None => {
            if matches!(&v, ap_obj::value::Value::Obj(o)
                if o.kind == ap_obj::ObjKind::Namespace && o.name == "object")
            {
                crate::slots::object_root_type_ref()
            } else {
                err_set("SystemError", "_PyType_Lookup: object has no type dict");
                return std::ptr::null_mut();
            }
        }
    };
    match t.lookup(key.as_str()) {
        Some(found) => {
            // CPython returns a BORROWED reference; the ce layer has no
            // borrowed-handle dialect, so we return a new handle with the
            // emulated refcount left at its mint value minus the new_ref
            // bump — i.e. the documented borrow posture: hand back the
            // value WITHOUT the ce_newref (the S1 AsUTF8 borrowed-pointer
            // contract, handle form).
            crate::state::from_value(&found) as PyObjPtr
        }
        None => std::ptr::null_mut(),
    }
}

/// The TypeRef behind a class-or-instance handle (UserClass route; the
/// FromSpec spec table route; falls back to the instance's class payload).
fn class_type_ref_of(
    v: &ap_obj::value::Value,
) -> Option<std::sync::Arc<ap_obj::classes::TypeObject>> {
    use ap_obj::value::Value;
    match v {
        Value::Obj(o) => {
            if o.kind == ap_obj::ObjKind::UserClass {
                return o
                    .class_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
            }
            if o.kind == ap_obj::ObjKind::UserInstance {
                if let Some(w) = o
                    .type_ref
                    .read()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                {
                    return w.upgrade();
                }
                return None;
            }
            None
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// _Py_Dealloc — DESIGN-PyDealloc.md phase 2 (the export face over ce_dealloc)
// ---------------------------------------------------------------------------

// void _Py_Dealloc(PyObject *o)
//
// CPython 3.14.7 signature probed first-hand (refcount.h:237):
//   PyAPI_FUNC(void) _Py_Dealloc(PyObject *);
// It is the body of Py_DECREF's zero branch (refcount.h:404/421:
// `if (--op->ob_refcnt == 0) { _Py_Dealloc(op); }`).
//
// The phase-2 contract (DESIGN-PyDealloc.md §3.2/§4 phase 2): this symbol
// is the C face of the phase-1 lease machinery in state.rs. The incoming
// handle maps through the HandleLife table:
// - LEASED handles run the zero-crossing path (ce_dealloc: tombstone FIRST
//   for re-entrancy, payload take = the runtime Gc-edge hand-back, one-shot
//   registered destructor via the C-21 fired bit). Calling _Py_Dealloc
//   directly IS the zero-crossing statement — CPython semantics: the
//   destructor chain fires NOW, the pointer is dead afterwards.
// - PLAIN mints and immortals stay INERT (the never-free emulation): a
//   non-leased handle has no HandleLife row, ce_dealloc returns without
//   acting, so no landed band's transient-handle contract changes. This
//   is the regression guard: the export cannot tombstone anything the
//   lease table does not own.
// - Double-dealloc (a torch bug class) is the C-21 no-op (fired bit).
// - NULL is a no-op (the Py_DECREF macro never passes NULL; the defensive
//   arm matches Py_IncRef/Py_DecRef's posture).
// - Memory is NEVER freed (§0 verdict: tracing GC owns memory). A dead
//   handle reads as dead through the accessor checks; the Box leaks by
//   design until the phase-3 quarantine drains it.
// Phase 3 (quarantine) + phase 4 (FromSpec tp_dealloc slot chain) remain
// per the design — recorded, NOT this export.
#[no_mangle]
/// # Safety
/// Caller preconditions per the apx FFI contract: `o` is a live minted ce
/// handle or NULL; a non-NULL handle is never freed by this layer, so the
/// tombstone/payload take inside ce_dealloc operates on a valid Box (see
/// the module [unsafe-ok] note).
pub unsafe extern "C" fn _Py_Dealloc(o: PyObjPtr) {
    if o.is_null() {
        return;
    }
    crate::state::ce_dealloc(o as CeHandle);
}

/// apx_PyObject *apx_Lease_New(void *dtor)
///
/// The differential driver's LEASED-OBJECT mint face (the t5dealloc probe;
/// DESIGN-PyDealloc.md phase-2 gate cycle). Mints a handle through
/// `state::new_leased_handle` so the C probe can drive INCREF/DECREF pairs
/// against a real lease and observe the zero-crossing teardown. The C
/// counterpart (the CPython arm of the dual-compile differential) is a
/// destructor-carrying capsule — the CPython object whose C destructor
/// fires synchronously at DECREF-zero (capsule_dealloc). The dtor argument
/// is the capsule ABI: void (*)(PyObject *), called with the handle.
/// antipythony-only export (the compat header maps the probe face to
/// PyCapsule_New on CPython).
#[no_mangle]
/// # Safety
/// `dtor` is NULL or a valid C fn pointer of the capsule-destructor ABI
/// (void (*)(PyObject *), pointer-width arg, void return) supplied by C
/// code compiled against our headers; the transmute preserves the honored
/// ABI per the fire_capsule_destructor precedent (see the module
/// [unsafe-ok] note).
pub unsafe extern "C" fn apx_Lease_New(dtor: *mut c_void) -> PyObjPtr {
    let d: Option<crate::state::CeDtor> = if dtor.is_null() {
        None
    } else {
        // SAFETY: the C extension compiled against our headers passes a
        // void(*)(PyObject*) fn (the capsule-destructor ABI); the
        // pointer-width arg + void return collapse to the CeDtor shape on
        // the honored ABI (the capsules.rs fire-path transmute precedent).
        Some(std::mem::transmute::<*mut c_void, crate::state::CeDtor>(
            dtor,
        ))
    };
    let h = crate::state::new_leased_handle(CeKind::Opaque, CePayload::Str("leased".into()), d);
    h as PyObjPtr
}

// ---------------------------------------------------------------------------
// Section 5: S2S4-frame-code-eval-introspection (5 members, the torch R8
// capture bucket; fix-t5-frameval). CPython 3.14.7 semantics probed
// first-hand (see NEXT-T5-FRAMEVAL.md for the probe transcripts):
//
// - PyCode_Addr2Line(co, byte_offset): byte offsets index a 2-bytes-per-
//   instruction space. MEASURED CPython dialect: offset -5/0/1 -> the
//   FIRST line-table line (1); interior offsets -> the line current at
//   that offset; offsets >= the code length -> -1 (not the last line).
//   Implemented over ap-bytecode's sparse LineTable lookup.
// - PyEval_GetBuiltins(): the calling frame's builtins dict; MEASURED:
//   for module AND function frames f_builtins IS builtins.__dict__; with
//   no frame (plain C context) the interpreter ROOT builtins dict —
//   identical content. Ours: interp.builtins (one root dict; the
//   frame-no-frame distinction is content-identical, recorded).
// - PyEval_GetFrame(): the executing frame handle; MEASURED: non-NULL
//   inside module AND function frames; NULL only in a plain-C context
//   with no Python frame at all. Ours: the innermost py_frames row as a
//   `<frame>` stub; NULL when py_frames is empty / no runtime.
// - PyEval_GetFrameLocals(): MEASURED: a plain dict, FRESH each call
//   (identity differs across calls on both), module frames snapshot
//   globals. Ours: fresh snapshot dict minted per call.
// - PyEval_SetProfileAllThreads(Py_tracefunc, PyObject*): the 3.14
//   addition (void return). torch's libtorch_python references it, but
//   the import chain never CALLS it (profiler/autograd-init only). We
//   land the exact-signature RECORD-and-noop: the fn pointer + arg are
//   stored; no hook dispatch exists to drive (recorded gap).
// ---------------------------------------------------------------------------

/// int PyCode_Addr2Line(PyCodeObject *co, int byte_offset)
///
/// Resolves the line through the fn's lowered CodeObject line table. The
/// code handle carries its fn_key under the "__ap_fn_key__" attr (set by
/// PyFrame_GetCode's mint and by the runtime's function __code__ arm);
/// handles without the attr answer -1 with no error (CPython answers
/// garbage-free -1 only past the code end; an unattributable code object
/// is the same honest answer here — recorded dialect note).
#[no_mangle]
///
/// # Safety
/// Caller preconditions per the apx FFI contract: pointer args are live
/// minted ce handles or valid C data per the signature; this fn performs
/// no derefs beyond that contract (see the module [unsafe-ok] note).
pub unsafe extern "C" fn PyCode_Addr2Line(co: PyObjPtr, byte_offset: c_int) -> c_int {
    let h = co as CeHandle;
    if h.is_null() {
        return -1;
    }
    // SAFETY: h is non-null (checked above) and a live minted ce handle
    // (Box::into_raw'd, never freed); the payload RefCell borrow is short
    // (worker-serialization protocol, the markers.rs claim).
    let fn_key = unsafe {
        let o = &*h;
        let opaque = o.payload.borrow().as_ref().and_then(|p| match p {
            CePayload::Opaque(v) => Some(v.clone()),
            _ => None,
        });
        let Some(v) = opaque else {
            return -1;
        };
        let attrs = v.attrs.lock().unwrap_or_else(|p| p.into_inner());
        match attrs.get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
            "__ap_fn_key__",
        ))) {
            Some(av) => av
                .as_int()
                .and_then(|i| i.to_i64())
                .filter(|k| *k > 0)
                .map(|k| k as usize),
            None => None,
        }
    };
    let Some(fn_key) = fn_key else {
        return -1;
    };
    match crate::runtime_ctx::code_addr2line(fn_key, byte_offset as i64) {
        Some(line) => line as c_int,
        None => -1,
    }
}

/// PyObject *PyEval_GetBuiltins(void)
///
/// The calling frame's builtins dict (ours: the root builtins dict —
/// CPython's frame builtins ARE builtins.__dict__ for the module and
/// function frames the chain reaches; measured probe `gb` returns 1).
/// No runtime attached: NULL (CPython's plain-C no-frame answer is also
/// a dict, but we have no interpreter to consult — honest NULL, callers
/// null-check per the CPython contract).
#[no_mangle]
pub extern "C" fn PyEval_GetBuiltins() -> PyObjPtr {
    match crate::runtime_ctx::root_builtins() {
        Some(v) => crate::state::from_value(&v) as PyObjPtr,
        None => std::ptr::null_mut(),
    }
}

/// PyFrameObject *PyEval_GetFrame(void)
///
/// The executing frame: the INNERMOST py_frames row as a `<frame>` stub
/// handle (new reference). Empty frame chain (plain-C context, no
/// Python frame): NULL — CPython's measured dialect. Raises nothing.
#[no_mangle]
pub extern "C" fn PyEval_GetFrame() -> PyObjPtr {
    match crate::runtime_ctx::current_frame_idx() {
        Some(idx) => match crate::runtime_ctx::make_frame_value(idx) {
            Some(v) => crate::state::from_value(&v) as PyObjPtr,
            None => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

/// PyObject *PyEval_GetFrameLocals(void)
///
/// A FRESH snapshot dict of the executing frame's locals (CPython 3.14:
/// new dict per call — measured `same_twice=0`). Module frames snapshot
/// globals. No frame / no runtime: NULL + SystemError set (CPython's
/// measured no-frame dialect: NULL + SystemError raised).
#[no_mangle]
pub extern "C" fn PyEval_GetFrameLocals() -> PyObjPtr {
    match crate::runtime_ctx::current_frame_locals() {
        Some(v) => crate::state::from_value(&v) as PyObjPtr,
        None => {
            err_set("SystemError", "PyEval_GetFrameLocals: no current frame");
            std::ptr::null_mut()
        }
    }
}

// ---------------------------------------------------------------------------
// PyEval_SetProfileAllThreads — the RECORD-and-noop stub.
// ---------------------------------------------------------------------------

/// CPython's Py_tracefunc: (PyObject *obj, PyFrameObject *frame, int what,
/// PyObject *arg) -> int.
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — installed/read as CPython's tstate trace function pointer.
pub type PyTracefunc = Option<unsafe extern "C" fn(usize, usize, c_int, usize) -> c_int>;

/// The recorded profile hook (process cell; no dispatch path exists —
/// our interpreter carries no per-instruction profile event stream, so
/// the hook would never fire even if dispatched; recorded in
/// NEXT-T5-FRAMEVAL.md).
static RECORDED_PROFILE_FN: AtomicUsize = AtomicUsize::new(0);
static RECORDED_PROFILE_ARG: AtomicUsize = AtomicUsize::new(0);

/// void PyEval_SetProfileAllThreads(Py_tracefunc func, PyObject *arg)
///
/// CPython 3.14 addition (cpython/ceval.h): installs `func` on EVERY
/// thread. The torch chain imports past this symbol (libtorch_python
/// references it) but never calls it at import — profiler/autograd
/// init only. Landed as RECORD-and-noop with the EXACT CPython
/// signature: the fn pointer + arg are stored (probe-able), no hook
/// dispatch (no per-instruction event stream exists in this runtime;
/// recorded gap, not a silent lie — the record is observable via the
/// apx_ probe below).
#[no_mangle]
pub extern "C" fn PyEval_SetProfileAllThreads(func: PyTracefunc, arg: PyObjPtr) {
    RECORDED_PROFILE_FN.store(func.map(|f| f as usize).unwrap_or(0), Ordering::SeqCst);
    RECORDED_PROFILE_ARG.store(arg as usize, Ordering::SeqCst);
}

/// Probe face (apx_, prefixed): whether SetProfileAllThreads recorded a
/// hook, and the raw arg cell. Used by the differential to pin the
/// record-and-noop posture without a CPython-side twin (the CPython
/// face of this probe prints the constant dialect line).
#[no_mangle]
pub extern "C" fn apx_profile_record_state() -> usize {
    RECORDED_PROFILE_FN.load(Ordering::SeqCst)
}

// ---------------------------------------------------------------------------
// Section 6: S2S4-threadstate-tss-interp (17 members, the torch R8 capture
// bucket; fix-t5-r7). CPython 3.14.7 semantics probed FIRST-HAND (C driver
// against libpython, /tmp probes recorded in NEXT-T5-R7.md):
//
// - PyThreadState_Get/GetUnchecked/GetCurrent: identity answers — the same
//   non-NULL token on every accessor on the main thread; Get vs GetUnchecked
//   differ only in the DETACHED dialect (Get raises a fatal error when the
//   state is released; GetUnchecked answers NULL).
// - PyEval_SaveThread/RestoreThread: save answers the previous state (non-
//   NULL); Restore consumes it. Detached: GetUnchecked answers NULL.
// - PyEval_AcquireThread/ReleaseThread: attach/detach bracketing — acquire
//   re-attaches a released state (Get == the acquired state after), release
//   detaches it. CPython ABORTS acquiring an already-attached state
//   ("_PyThreadState_Attach: non-NULL old thread state") — we answer the
//   idempotent bookkeeping (recorded divergence: no fatal path; torch's
//   import chain only ever acquires a detached/suspended state).
// - PyGILState_GetThisThreadState: == PyThreadState_Get on the main thread
//   (measured ensure_this_eq=1).
// - PyThreadState_New/Clear/Delete/DeleteCurrent/Swap/Next: the state LIFECY
//   CL (measured: New non-NULL; Swap answers the previous state; Clear ok;
//   Delete frees the token). PyThreadState_Next(NULL) SEGFAULTS on 3.14.7
//   (measured) — deprecated; our walk answers head + generated ids.
// - PyInterpreterState_Get/GetDict/ThreadHead: Get non-NULL; GetDict non-
//   NULL; ThreadHead non-NULL (NOT == the interp pointer — distinct struct).
// - PyThreadState_GetDict: non-NULL dict per state.
// - PyThreadState_GetFrame: NULL with no executing Python frame on the
//   state (measured ts_frame_nonnull=0 in plain C context).
// - PyThread_tss_create/set/get/delete: keyed table — create 0 on a fresh
//   key; set 0 + get round-trips the raw pointer value; delete frees the
//   slot. get on a never-created key is undefined in CPython (crashes);
//   we answer NULL (recorded divergence, defensive).
//
// The BOOKKEEPING MODEL (survey §4/§5 commitment 4; the GILState precedent
// in exports_method_mem.rs): the runtime is single-interpreter, no-GIL.
// Thread states are opaque token handles minted in ap-ce (NO ap-run seam
// needed — none of these members touches runtime values): the "current"
// state is a process-global cell; Save/Release detach (current = NULL) and
// Restore/Acquire re-attach (current = the token); GIL-state is a depth
// counter. Identity is what C consumers actually test, and every accessor
// answers the measured CPython identity relations exactly.
//
// [unsafe-ok: FFI over Box::into_raw'd opaque tokens + the process-global
// cells below; no payload borrows, no runtime handles — the tokens are
// never dereferenced, only compared for identity]
// ---------------------------------------------------------------------------

/// The opaque thread-state token. Never dereferenced (identity only — the
/// CPython `PyThreadState *` is a black-box pointer to every C consumer of
/// this surface; torch reads no fields through it at import).
pub type PyThreadStatePtr = *mut u64;
/// The opaque interpreter-state token (same identity-only contract).
pub type PyInterpreterStatePtr = *mut u64;

/// The ONE interpreter state (single-interpreter runtime; minted once).
static INTERP_STATE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// The current (attached) thread state: NULL == detached (the
/// SaveThread/ReleaseThread dialect). Worker-serialization protocol makes
/// the plain cell sound (one mutator at a time — the markers.rs claim).
static CURRENT_TSTATE: AtomicUsize = AtomicUsize::new(0);

/// TSS keys: monotonically generated ids (create) mapping to per-key
/// values. A Vec of (key, value) pairs — the no-GIL runtime's keyed table
/// (tss_* map to a keyed table per the survey posture).
static TSS_TABLE: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
static TSS_NEXT_KEY: AtomicUsize = AtomicUsize::new(1);

/// GIL-state Ensure depth (PyGILState_GetThisThreadState bookkeeping).
static GILSTATE_ENSURE_DEPTH: AtomicUsize = AtomicUsize::new(0);

/// The interpreter-state token: the identity PyInterpreterState_Get /
/// ThreadHead / New's interp parameter all answer. One per process.
fn interp_state_token() -> PyInterpreterStatePtr {
    *INTERP_STATE.get_or_init(|| {
        let b = Box::new(0u64);
        Box::into_raw(b) as usize
    }) as PyInterpreterStatePtr
}

/// Mint a fresh thread-state token (the PyThreadState_New route; also the
/// initial state at first accessor touch).
fn mint_thread_state() -> *mut u64 {
    // T5-mint: CPython-layout _ts image (64 zeroed bytes) with the per-state
    // dict pointer at +0x10. pybind11's get_python_state_dict reads
    // tstate->dict at +0x10 RAW; the old 8-byte Box left that word to heap
    // junk (NULL → its error path → raise_from on a NULL exception chain →
    // SEGV). The dict is the SAME cell PyThreadState_GetDict mints (write
    // through CELLS is deferred: GetDict finds no entry and mints its own —
    // instead we mint HERE and push the row so both faces share one dict).
    let layout = std::alloc::Layout::from_size_align(64, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(64, 8).unwrap());
    // SAFETY: 64/8 layout is size/align-valid; the null case takes the Box
    // fallback below, so raw is only used non-null.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        let b = Box::new(0u64);
        return Box::into_raw(b);
    }
    // Mint the state dict NOW and install at +0x10.
    let d = ap_obj::dict::PyDict::new();
    let cell = crate::state::from_value(&ap_obj::value::Value::Dict(d));
    crate::state::ce_newref(cell);
    static CELLS: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
    CELLS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push((raw as usize, cell as usize));
    // SAFETY: raw is the live 64-byte allocation above (null path returned);
    // +0x10 is inside it and cell is a live minted dict-handle address.
    unsafe { *(raw.add(0x10) as *mut usize) = cell as usize };
    raw as *mut u64
}

/// The CURRENT thread state, minting the main state on first touch (the
/// interpreter's implicit initial state — CPython's PyThreadState_Get
/// never answers NULL on an attached thread).
fn current_thread_state() -> PyThreadStatePtr {
    let cur = CURRENT_TSTATE.load(Ordering::SeqCst);
    if cur != 0 {
        return cur as PyThreadStatePtr;
    }
    let ts = mint_thread_state();
    CURRENT_TSTATE.store(ts as usize, Ordering::SeqCst);
    ts
}

/// The STARTUP-ATTACH face (fix-t5-r8b, issue #51): CPython attaches the
/// importing thread's state for the WHOLE interpreter lifetime — the main
/// thread's `PyThreadState_GetUnchecked` never answers NULL until an
/// explicit Save/Release detach. Our process-global cell starts at 0, so
/// pybind's `get_python_state_dict` (which leads with the UNCHECKED read —
/// no other C-API call may have minted the state yet) answered NULL on the
/// dlopen/PyInit thread, took its error path, and `raise_from` crashed on
/// `Py_DECREF(NULL)` of the fetched (empty) error. The runtime calls this
/// once at ce-bridge install (the earliest runtime-ready moment): the
/// implicit state exists from then on, while the detached dialect is
/// untouched — Save/Release still detach (the pinned unit gates hold).
/// Idempotent; answers the attached token.
pub fn attach_initial_thread_state() -> PyThreadStatePtr {
    current_thread_state()
}

/// PyThreadState_Get(void) -> PyThreadState*
///
/// The attached state's identity. CPython 3.14 measured: == GetUnchecked()
/// and == the GILState this-thread state on the main thread; FATAL when
/// detached (we answer the re-minted implicit state — no fatal path, the
/// recorded divergence; a detached C consumer is outside torch's import
/// dialect, which is always attached when it calls Get).
#[no_mangle]
pub extern "C" fn PyThreadState_Get() -> PyThreadStatePtr {
    current_thread_state()
}

/// PyThreadState_GetUnchecked(void) -> PyThreadState*
///
/// The no-check read: CPython answers the raw current (NULL when
/// detached — measured save_detached_unchecked=1).
#[no_mangle]
pub extern "C" fn PyThreadState_GetUnchecked() -> PyThreadStatePtr {
    CURRENT_TSTATE.load(Ordering::SeqCst) as PyThreadStatePtr
}

/// _PyThreadState_GetCurrent(void) -> PyThreadState*
///
/// The 3.14 private alias of the unchecked read (same contract). The
/// volatile load keeps the body machine-code distinct from
/// PyThreadState_GetUnchecked's (identical-code-folding would merge the
/// two exports to one address and break the t5thread distinctness pin —
/// the CPython ABI exports them as separate functions).
#[no_mangle]
pub extern "C" fn _PyThreadState_GetCurrent() -> PyThreadStatePtr {
    let cell = &CURRENT_TSTATE as *const _ as *const usize;
    // SAFETY: cell points at the process-global AtomicUsize static (alive
    // for the process lifetime); the volatile read is the distinct-body
    // marker (see the doc above) with the same SeqCst-equivalent view.
    unsafe { std::ptr::read_volatile(cell) as PyThreadStatePtr }
}

/// PyEval_SaveThread(void) -> PyThreadState*
///
/// DETACH: return the previous state (non-NULL — CPython's contract; the
/// Py_BEGIN_ALLOW_THREADS macro relies on non-nullness) and clear current.
#[no_mangle]
pub extern "C" fn PyEval_SaveThread() -> PyThreadStatePtr {
    let prev = current_thread_state();
    CURRENT_TSTATE.store(0, Ordering::SeqCst);
    prev
}

/// void PyEval_RestoreThread(PyThreadState *tstate)
///
/// RE-ATTACH: current = tstate (consume the SaveThread token — identity
/// round-trips: measured restore_eq=1).
#[no_mangle]
pub extern "C" fn PyEval_RestoreThread(tstate: PyThreadStatePtr) {
    if !tstate.is_null() {
        CURRENT_TSTATE.store(tstate as usize, Ordering::SeqCst);
    }
}

/// void PyEval_AcquireThread(PyThreadState *tstate)
///
/// Attach `tstate` (EXACT CPython 3.14 signature — ceval.h:116, VOID
/// return; measured acquire_get_eq=1 via the follow-up Get). CPython
/// ABORTS acquiring an already-attached state ("_PyThreadState_Attach:
/// non-NULL old thread state"); we answer the idempotent attach (recorded
/// divergence — the fatal path is not part of torch's import dialect).
#[no_mangle]
pub extern "C" fn PyEval_AcquireThread(tstate: PyThreadStatePtr) {
    if tstate.is_null() {
        // CPython: fatal error on a dead state; the defensive bookkeeping
        // answer is the no-op attach (recorded divergence).
        return;
    }
    CURRENT_TSTATE.store(tstate as usize, Ordering::SeqCst);
}

/// void PyEval_ReleaseThread(PyThreadState *tstate)
///
/// Detach the given state (current -> NULL; measured
/// release_detached_unchecked=1 via GetUnchecked after).
#[no_mangle]
pub extern "C" fn PyEval_ReleaseThread(tstate: PyThreadStatePtr) {
    let _ = tstate; // identity contract only; current -> NULL unconditionally
    CURRENT_TSTATE.store(0, Ordering::SeqCst);
}

/// PyGILState_GetThisThreadState(void) -> PyThreadState*
///
/// == PyThreadState_Get on the attached thread (measured gilstate_this_eq
/// =1). Under the no-GIL model the Ensure'd state IS the current state.
#[no_mangle]
pub extern "C" fn PyGILState_GetThisThreadState() -> PyThreadStatePtr {
    // Distinct-body note (gh #189 gate): the naive `current_thread_state()`
    // body is machine-code identical with PyThreadState_Get's, so the linker's
    // identical-code-folding merges the two exports to ONE address and the
    // t5thread units' distinctness pin fails. The Ensure-contract read
    // (attach-if-detached, the PyGILState posture this accessor documents)
    // keeps the body — and the symbol — distinct while preserving the
    // measured semantics (== PyThreadState_Get on the attached thread).
    let cur = current_thread_state();
    if cur.is_null() {
        return attach_initial_thread_state();
    }
    cur
}

/// PyInterpreterState_Get(void) -> PyInterpreterState*
///
/// The single interpreter's identity token (CPython: current->interp;
/// non-NULL post-init — measured).
#[no_mangle]
pub extern "C" fn PyInterpreterState_Get() -> PyInterpreterStatePtr {
    interp_state_token()
}

/// The token re-export for sibling bands (gh #189: _PyInterpreterState_Main
/// answers the SAME token — CPython's Main IS the one interpreter).
#[doc(hidden)]
pub fn apx_interp_state_token_pub() -> PyInterpreterStatePtr {
    interp_state_token()
}

/// PyObject *PyInterpreterState_GetDict(PyInterpreterState*) -> PyObject*
///
/// The interpreter's per-interp dict (measured non-NULL). Minted once as
/// a runtime dict Opaque (identity-stable across calls).
#[no_mangle]
pub extern "C" fn PyInterpreterState_GetDict(_interp: PyInterpreterStatePtr) -> PyObjPtr {
    static CELL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *CELL.get_or_init(|| {
        let d = ap_obj::dict::PyDict::new();
        crate::state::from_value(&ap_obj::value::Value::Dict(d)) as usize
    });
    p as PyObjPtr
}

/// PyInterpreterState_ThreadHead(PyInterpreterState*) -> PyThreadState*
///
/// The head of the interpreter's thread-state list (measured non-NULL;
/// NOT identity-equal with the interp pointer — a distinct struct). Ours:
/// the current state (the single attached state IS the list head).
#[no_mangle]
pub extern "C" fn PyInterpreterState_ThreadHead(
    _interp: PyInterpreterStatePtr,
) -> PyThreadStatePtr {
    current_thread_state()
}

/// PyThreadState_New(PyInterpreterState*) -> PyThreadState*
///
/// A fresh state token attached to the one interpreter (measured
/// non-NULL). NOT made current (CPython's New leaves it detached).
#[no_mangle]
pub extern "C" fn PyThreadState_New(_interp: PyInterpreterStatePtr) -> PyThreadStatePtr {
    mint_thread_state()
}

/// void PyThreadState_Clear(PyThreadState*)
///
/// Bookkeeping clear (the state's frame/thread-local teardown CPython
/// performs; nothing to clear under the token model — measured ok).
#[no_mangle]
pub extern "C" fn PyThreadState_Clear(_tstate: PyThreadStatePtr) {}

/// void PyThreadState_Delete(PyThreadState*)
///
/// Free the state token (consumes the New/Clear lifecycle; measured ok).
#[no_mangle]
pub extern "C" fn PyThreadState_Delete(tstate: PyThreadStatePtr) {
    if !tstate.is_null() {
        // SAFETY: tstate is the token PyThreadState_New returned (the
        // alloc_zeroed 64-byte _ts image consumed exactly once per the
        // CPython lifecycle: New -> Clear -> Delete), so reclaiming with the
        // matching layout is sound; the null case is skipped above.
        drop(unsafe {
            std::alloc::dealloc(
                tstate as *mut u8,
                std::alloc::Layout::from_size_align(64, 8).unwrap(),
            )
        });
    }
}

/// void PyThreadState_DeleteCurrent(void)
///
/// Delete the CURRENT state (the teardown route; CPython detaches + frees).
#[no_mangle]
pub extern "C" fn PyThreadState_DeleteCurrent() {
    let cur = CURRENT_TSTATE.swap(0, Ordering::SeqCst) as PyThreadStatePtr;
    if !cur.is_null() {
        // SAFETY: the current token (Box::into_raw'd by New or the implicit
        // first-touch mint), consumed exactly once (the teardown route).
        drop(unsafe { Box::from_raw(cur) });
    }
}

/// PyThreadState_Swap(PyThreadState*) -> PyThreadState* (helper for the
/// lifecycle; not in the 17-member demand but the New/Clear/Delete trio's
/// measured companion — CPython 3.14 keeps it public).
#[no_mangle]
pub extern "C" fn PyThreadState_Swap(tstate: PyThreadStatePtr) -> PyThreadStatePtr {
    let prev = CURRENT_TSTATE.load(Ordering::SeqCst) as PyThreadStatePtr;
    CURRENT_TSTATE.store(tstate as usize, Ordering::SeqCst);
    prev
}

/// PyThreadState_Next(PyThreadState*) -> PyThreadState*
///
/// The state-list walk. CPython 3.14.7 measured: Next(NULL) SEGFAULTS
/// (deprecated + broken upstream). Ours: head on NULL (the walk's entry
/// contract), then NULL (single state — the walk ends). No crash either
/// way; a walk that only ever saw one state cannot distinguish the two
/// models (recorded).
#[no_mangle]
pub extern "C" fn PyThreadState_Next(prev: PyThreadStatePtr) -> PyThreadStatePtr {
    if prev.is_null() {
        return current_thread_state();
    }
    std::ptr::null_mut()
}

/// PyObject *PyThreadState_GetDict(void) -> PyObject*
///
/// The current state's per-state dict (measured non-NULL). Identity-stable
/// per state: minted once on first query, keyed by the token address.
#[no_mangle]
pub extern "C" fn PyThreadState_GetDict() -> PyObjPtr {
    let ts = current_thread_state() as usize;
    static CELLS: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
    let mut g = CELLS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, cell)) = g.iter().find(|(k, _)| *k == ts) {
        return *cell as PyObjPtr;
    }
    let d = ap_obj::dict::PyDict::new();
    let cell = crate::state::from_value(&ap_obj::value::Value::Dict(d));
    crate::state::ce_newref(cell);
    g.push((ts, cell as usize));
    cell as PyObjPtr
}

/// PyFrameObject *PyThreadState_GetFrame(PyThreadState*) -> PyFrameObject*
///
/// The state's executing frame (new ref). Measured CPython dialect: NULL
/// with no Python frame executing on the state (plain-C context). Ours:
/// the innermost py_frames row as a `<frame>` stub via the FrameEval seam
/// (the PyEval_GetFrame route); NULL when the chain is empty / no runtime
/// — the same honest answer CPython gives in this context.
#[no_mangle]
pub extern "C" fn PyThreadState_GetFrame(_tstate: PyThreadStatePtr) -> PyObjPtr {
    match crate::runtime_ctx::current_frame_idx() {
        Some(idx) => match crate::runtime_ctx::make_frame_value(idx) {
            Some(v) => crate::state::from_value(&v) as PyObjPtr,
            None => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

/// int PyThread_tss_create(Py_tss_t *key)
///
/// Allocate a TSS key: 0 on success (Py_STATUS_OK), non-zero on allocation
/// failure. CPython's key is an opaque struct we model as a usize slot.
#[repr(C)]
pub struct Py_tss_t {
    /// The generated key id (0 = uncreated). CPython's
    /// Py_tss_NEEDS_INIT is {0}.
    pub _key: usize,
}

/// Py_tss_NEEDS_INIT — the CPython initializer macro face.
#[no_mangle]
pub static Py_tss_NEEDS_INIT: Py_tss_t = Py_tss_t { _key: 0 };

/// int PyThread_tss_create(Py_tss_t *key)
#[no_mangle]
pub extern "C" fn PyThread_tss_create(key: *mut Py_tss_t) -> c_int {
    if key.is_null() {
        return -1;
    }
    // SAFETY: key is a caller-owned Py_tss_t per the CPython signature
    // (the macro-initialized struct); we only write the id field.
    let k = unsafe { &mut *key };
    let id = TSS_NEXT_KEY.fetch_add(1, Ordering::SeqCst);
    k._key = id;
    TSS_TABLE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push((id, 0));
    0
}

/// int PyThread_tss_set(Py_tss_t *key, void *value)
#[no_mangle]
pub extern "C" fn PyThread_tss_set(key: *mut Py_tss_t, value: *mut std::ffi::c_void) -> c_int {
    if key.is_null() {
        return -1;
    }
    // SAFETY: key is a caller-owned Py_tss_t (created via tss_create).
    let k = unsafe { &*key };
    let mut g = TSS_TABLE.lock().unwrap_or_else(|p| p.into_inner());
    match g.iter_mut().find(|(id, _)| *id == k._key) {
        Some(slot) => {
            slot.1 = value as usize;
            0
        }
        None => -1,
    }
}

/// void *PyThread_tss_get(Py_tss_t *key)
#[no_mangle]
pub extern "C" fn PyThread_tss_get(key: *mut Py_tss_t) -> *mut std::ffi::c_void {
    if key.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: key is a caller-owned Py_tss_t (created via tss_create).
    let k = unsafe { &*key };
    let g = TSS_TABLE.lock().unwrap_or_else(|p| p.into_inner());
    match g.iter().find(|(id, _)| *id == k._key) {
        Some((_, v)) => *v as *mut std::ffi::c_void,
        // Never-created key: CPython 3.14.7 crashes here (measured — the
        // key is an OS-slot lookup on an uninitialized id); we answer NULL
        // (the defensive recorded divergence).
        None => std::ptr::null_mut(),
    }
}

/// void PyThread_tss_delete(Py_tss_t *key)
#[no_mangle]
pub extern "C" fn PyThread_tss_delete(key: *mut Py_tss_t) {
    if key.is_null() {
        return;
    }
    // SAFETY: key is a caller-owned Py_tss_t.
    let k = unsafe { &*key };
    let mut g = TSS_TABLE.lock().unwrap_or_else(|p| p.into_inner());
    g.retain(|(id, _)| *id != k._key);
}

// --- probe faces (apx_, prefixed): the differential pins the bookkeeping
// state these expose without needing a CPython twin for the internals. ---

/// apx probe: the current-state identity cell (0 == detached).
#[no_mangle]
pub extern "C" fn apx_tstate_current() -> usize {
    CURRENT_TSTATE.load(Ordering::SeqCst)
}

/// apx probe: the GIL-state Ensure depth counter.
#[no_mangle]
pub extern "C" fn apx_gilstate_depth() -> usize {
    GILSTATE_ENSURE_DEPTH.load(Ordering::SeqCst)
}

// ---------------------------------------------------------------------------
// Section 7: S1-era-manageddict-unstable (7 members, the torch R9 chain gate;
// fix-t5-r6). CPython 3.14.7 semantics probed FIRST-HAND (C driver against
// libpython, /tmp/r6p*.c probes; transcript in NEXT-T5-R6.md):
//
// - PyObject_ClearManagedDict(obj): empties the managed dict the getattr
//   protocol answers from. MEASURED: post-clear getattr of a prior attr ->
//   AttributeError (fresh empty dict materialized); the post-clear dict is
//   identity-stable on subsequent GenericGetDict calls; on a class instance
//   of a managed-dict type the dict pointer CHANGES on first post-clear
//   access (old dict dropped) — our model keeps the attrs dict object and
//   clears its entries, so the answer values match cross-runtime (dict
//   non-NULL, len 0, getattr misses) with the holder identity ours. CPython
//   SEGFAULTS clearing a SimpleNamespace instance (measured — namespace
//   dictoffset/managed-dict overlay collision); we answer the empty-store
//   no-crash (recorded divergence, defensive).
// - PyObject_VisitManagedDict(obj, visit, arg): calls visit on EACH dict
//   VALUE (measured: 3 attrs -> 3 visits: list, int, str); returns 0;
//   no-dict object -> returns 0 without calling the visitor (measured:
//   int obj, visits unchanged).
// - _PyObject_SetManagedDict(obj, new_dict): the dict getattr answers from
//   becomes new_dict's CONTENTS (measured: set {x:42} then getattr x -> 42;
//   rv 0; even on a non-managed obj rv 0 — we mirror the 0 rv, recording
//   the contents-copy posture into the SAME attrs store so identity of the
//   dict getattr sees is preserved).
// - PyUnstable_Eval_RequestCodeExtraIndex(freefunc): allocates a per-code
//   extra slot; MEASURED monotonic >= 0 starting slot (idx 0 first call).
// - PyUnstable_Code_SetExtra(code, index, extra): stores the raw void*;
//   rv 0; rv -1 on an unallocated index (measured).
// - PyUnstable_Code_GetExtra(code, index, &extra): rv 0 + *out when set;
//   MEASURED rv -1 AND *out UNCHANGED when never set (the caller's
//   out-initializer survives); rv -1 on an unallocated index.
// - PyUnstable_TryIncRef(obj): 1 when the object is alive (MEASURED: 1
//   without enable, 1 after enable, 1 after re-enable — on 3.14.7 every
//   probed face answers 1 for a live object; the 0 face is the torn-ref
//   race this API exists for, unreachable under worker serialization).
// - PyUnstable_EnableTryIncRef(obj): enables deferred refcount on obj —
//   record-and-noop (probe-able cell; no observable behavioral delta on
//   either runtime for the survival dialect).
//
// The MODEL (the task brief): the managed dict is the ATTRS STORE of the
// ap-obj object the handle's payload carries — the dict getattr already
// answers from (ap-run classes.rs attr_get_opt instance arm). Clear/set/
// visit route through that SAME Gc<PyDict> (Arc-shared with the runtime),
// so the dict a C consumer sees is the dict getattr sees, identity-stable
// where CPython's is (per-object store, process lifetime).
//
// [unsafe-ok: FFI over live minted ce handles; the attrs lock guards are
// short (worker-serialization protocol, the markers.rs claim); the
// visitproc call is the caller's registered C function per the CPython
// signature]
// ---------------------------------------------------------------------------

/// CPython's visitproc: int (*)(PyObject *, void *).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — the GC visitproc shape handed to foreign traverse callers.
pub type Visitproc = Option<unsafe extern "C" fn(usize, usize) -> c_int>;
/// CPython's freefunc: void (*)(void *).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — the obj free-function slot shape.
pub type Freefunc = Option<unsafe extern "C" fn(*mut std::ffi::c_void)>;

/// The attrs Gc<PyDict> behind a handle (the managed dict), or None when
/// the payload carries no object (Value::Obj) — dict handles answer their
/// payload dict; everything else None (the no-managed-dict face).
fn managed_dict_of(obj: PyObjPtr) -> Option<std::sync::Arc<ap_obj::dict::PyDict>> {
    let v = crate::value_conv::to_value(obj as CeHandle)?;
    match v {
        ap_obj::value::Value::Obj(o) => {
            Some(o.attrs.lock().unwrap_or_else(|p| p.into_inner()).clone())
        }
        ap_obj::value::Value::Dict(d) => Some(d),
        _ => None,
    }
}

/// void PyObject_ClearManagedDict(PyObject *obj)
///
/// Empty the managed dict (the attrs store). NULL obj: CPython never sees
/// it (callers deref); we no-op defensively.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyObject_ClearManagedDict`
/// must uphold the CPython contract this symbol implements.
/// obj: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through managed_dict_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyObject_ClearManagedDict(obj: PyObjPtr) {
    if obj.is_null() {
        return;
    }
    if let Some(d) = managed_dict_of(obj) {
        for k in d.keys() {
            d.pop(&k);
        }
    }
}

/// int PyObject_VisitManagedDict(PyObject *obj, visitproc visit, void *arg)
///
/// Visit each dict VALUE; 0. No dict: 0 without visiting (measured).
#[no_mangle]
/// Safety: caller preconditions per the apx FFI contract; the visitproc is
/// the caller's registered C fn (CPython signature).
pub unsafe extern "C" fn PyObject_VisitManagedDict(
    obj: PyObjPtr,
    visit: Visitproc,
    arg: *mut std::ffi::c_void,
) -> c_int {
    let Some(visit) = visit else {
        return 0;
    };
    let Some(d) = managed_dict_of(obj) else {
        return 0;
    };
    for (_, v) in d.items() {
        let h = crate::state::from_value(&v);
        // SAFETY: visit is the caller's registered C function per the
        // CPython visitproc contract; h is a live minted handle.
        visit(h as usize, arg as usize);
    }
    0
}

/// int _PyObject_SetManagedDict(PyObject *obj, PyObject *new_dict)
///
/// The dict getattr answers from becomes new_dict (contents copied into the
/// SAME attrs store — the identity-stable holder model; measured CPython:
/// set then getattr sees the new values). rv 0.
#[no_mangle]
/// Safety: caller preconditions per the apx FFI contract.
pub unsafe extern "C" fn _PyObject_SetManagedDict(obj: PyObjPtr, new_dict: PyObjPtr) -> c_int {
    let Some(d) = managed_dict_of(obj) else {
        return 0;
    };
    let Some(src) = (|| {
        let v = crate::value_conv::to_value(new_dict as CeHandle)?;
        match v {
            ap_obj::value::Value::Dict(d) => Some(d),
            _ => None,
        }
    })() else {
        err_set(
            "SystemError",
            "_PyObject_SetManagedDict: new_dict is not a dict",
        );
        return -1;
    };
    for k in d.keys() {
        d.pop(&k);
    }
    for (k, v) in src.items() {
        let _ = d.set(k, v);
    }
    0
}

// ---- the per-code extra-slot table (the Unstable Code_Get/SetExtra face):
// keyed (code-handle addr, slot index) -> raw void*. CPython stores the
// slots in the code object's co_extra; ours is a process-global table (code
// handles are never freed, so the key is stable for the process lifetime).
static CODE_EXTRA_TABLE: std::sync::Mutex<Vec<(usize, isize, usize)>> =
    std::sync::Mutex::new(Vec::new());
static CODE_EXTRA_NEXT_INDEX: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);

/// Py_ssize_t PyUnstable_Eval_RequestCodeExtraIndex(freefunc free)
///
/// Allocate a per-code extra slot: the next monotonic index. CPython 3.14
/// hands back slots 0,1,2,... (measured idx 0 on the first call); the
/// freefunc parameter is the destructor for slot values at code death —
/// codes are never freed here (the handle identity contract), so it is
/// recorded-and-unused (probe-able).
#[no_mangle]
pub extern "C" fn PyUnstable_Eval_RequestCodeExtraIndex(_free: Freefunc) -> isize {
    CODE_EXTRA_NEXT_INDEX.fetch_add(1, Ordering::SeqCst)
}

/// int PyUnstable_Code_SetExtra(PyObject *code, Py_ssize_t index, void *extra)
///
/// Store the raw pointer in (code, index)'s slot. rv 0; rv -1 on an
/// UNALLOCATED index (measured: set idx+100 -> -1; the slot must have been
/// requested via RequestCodeExtraIndex first).
#[no_mangle]
/// Safety: caller preconditions per the apx FFI contract.
pub unsafe extern "C" fn PyUnstable_Code_SetExtra(
    code: PyObjPtr,
    index: isize,
    extra: *mut std::ffi::c_void,
) -> c_int {
    let allocated = CODE_EXTRA_NEXT_INDEX.load(Ordering::SeqCst);
    if index < 0 || index >= allocated {
        return -1;
    }
    let key = code as usize;
    let mut g = CODE_EXTRA_TABLE.lock().unwrap_or_else(|p| p.into_inner());
    match g.iter_mut().find(|(c, i, _)| *c == key && *i == index) {
        Some(slot) => {
            slot.2 = extra as usize;
        }
        None => g.push((key, index, extra as usize)),
    }
    0
}

/// int PyUnstable_Code_GetExtra(PyObject *code, Py_ssize_t index, void **extra)
///
/// MEASURED CPython 3.14.7 dialect (dbg4 probe, 2x): rv 0 ALWAYS (unset
/// slot AND unallocated index alike), *extra = the stored pointer or NULL
/// when unset — CPython materializes the co_extra array and answers NULL
/// for a never-set slot (the caller's initializer is overwritten).
#[no_mangle]
/// Safety: caller preconditions per the apx FFI contract; extra is a live
/// caller-owned out slot per the signature.
pub unsafe extern "C" fn PyUnstable_Code_GetExtra(
    code: PyObjPtr,
    index: isize,
    out: *mut *mut std::ffi::c_void,
) -> c_int {
    let key = code as usize;
    let g = CODE_EXTRA_TABLE.lock().unwrap_or_else(|p| p.into_inner());
    let found = g
        .iter()
        .find(|(c, i, _)| *c == key && *i == index)
        .map(|(_, _, v)| *v)
        .unwrap_or(0);
    if !out.is_null() {
        // SAFETY: out is the caller's void** per the signature.
        *out = found as *mut std::ffi::c_void;
    }
    0
}

// ---- the TryIncRef face: PEP-703 deferred refcounting. Our emulated
// refcount never reaches 0 for a live handle (tracing GC owns memory), so
// TryIncRef answers 1 — the measured CPython face for every live object.

static TRY_INCREF_ENABLED: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// int PyUnstable_TryIncRef(PyObject *op)
///
/// Increment the refcount if it is not zero; 1 on success. Measured
/// CPython 3.14.7: 1 without enable / after enable / after re-enable for a
/// live object. Ours: 1 for every non-NULL live handle (the emulation's
/// zero face is unreachable); NULL answers 0.
#[no_mangle]
/// Safety: caller preconditions per the apx FFI contract.
pub unsafe extern "C" fn PyUnstable_TryIncRef(op: PyObjPtr) -> c_int {
    if op.is_null() {
        return 0;
    }
    let _guard = TRY_INCREF_ENABLED.lock().unwrap_or_else(|p| p.into_inner());
    1
}

/// void PyUnstable_EnableTryIncRef(PyObject *op)
///
/// Enable deferred refcounting on op — record-and-noop (the record is
/// probe-able; no observable behavioral delta on either runtime in the
/// survival dialect).
#[no_mangle]
/// Safety: caller preconditions per the apx FFI contract.
pub unsafe extern "C" fn PyUnstable_EnableTryIncRef(op: PyObjPtr) {
    if op.is_null() {
        return;
    }
    let mut g = TRY_INCREF_ENABLED.lock().unwrap_or_else(|p| p.into_inner());
    let key = op as usize;
    if !g.contains(&key) {
        g.push(key);
    }
}

/// apx probe: whether EnableTryIncRef recorded the handle.
#[no_mangle]
pub extern "C" fn apx_tryincref_enabled(op: PyObjPtr) -> c_int {
    let g = TRY_INCREF_ENABLED.lock().unwrap_or_else(|p| p.into_inner());
    if g.contains(&(op as usize)) {
        1
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// Section 8: S2S4-eval-frame-hooks (6 members, the torch R10 chain gate;
// fix-t5-efh). CPython 3.14.7 semantics probed first-hand (v3.14.7 source:
// pystate.c Get/SetEvalFrameFunc, ceval.c/pycore_pystate.h TheWorld,
// ceval.c _PyEval_SliceIndex; live C-driver probes /tmp/r8ef*.c):
//
// - _PyInterpreterState_GetEvalFrameFunc(interp): answers
//   interp->eval_frame; when it is NULL answers _PyEval_EvalFrameDefault
//   (the DEFAULT IS ALWAYS NON-NULL — pystate.c measured reading).
// - _PyInterpreterState_SetEvalFrameFunc(interp, fn): NORMALIZES
//   fn == _PyEval_EvalFrameDefault -> NULL (installing the default means
//   "remove the hook"); no-op when the stored hook already equals fn;
//   then a stop-the-world/start-the-world bracket around the store.
//   The hook type _PyFrameEvalFunction = PyObject *(*)(PyThreadState *,
//   _PyInterpreterFrame *, int); a hook returning non-NULL short-circuits
//   the default walk (PEP 523). FULL INTERCEPTION is S4 embedder
//   territory: our tree-walk runtime has no per-frame C eval seam to
//   hijack — the BOOKKEEPING DIALECT (the task brief): Set records the
//   hook (normalization + no-op-if-unchanged exactly), Get answers it
//   (default when unset), EvalFrameDefault is the identity default the
//   runtime itself uses conceptually. The record is probe-able; no
//   dispatch path exists to drive a recorded hook (recorded gap).
// - void _PyEval_StopTheWorld(interp) / _PyEval_StartTheWorld(interp):
//   the free-threaded barrier; NO-OP OUTSIDE Py_GIL_DISABLED builds
//   (pycore_pystate.h "NOTE: This is a no-op outside of Py_GIL_DISABLED
//   builds") — our no-GIL runtime answers the same no-op posture.
// - int _PyEval_SliceIndex(PyObject *v, Py_ssize_t *pi): 1 ok / 0 error.
//   None passes through UNTOUCHED (*pi not written); index objects
//   (nb_index: int/bool) convert via PyNumber_AsSsize_t(v, NULL) — the
//   NULL-exc form CLAMPS SILENTLY to [PY_SSIZE_T_MIN, MAX] on overflow;
//   non-index -> TypeError "slice indices must be integers or None or
//   have an __index__ method" + rv 0.
// ---------------------------------------------------------------------------

/// CPython's _PyFrameEvalFunction: PyObject *(*)(PyThreadState *,
/// _PyInterpreterFrame *, int). The frame token is opaque (identity only —
/// no C consumer can deref our frame stubs).
// SAFETY: fn-pointer TYPE ALIAS (not a definition): callers keep the
// pointers behind these values C-ABI-valid — the _PyInterpreterState frame-eval hook shape.
pub type PyFrameEvalFunction = Option<unsafe extern "C" fn(usize, usize, c_int) -> PyObjPtr>;

/// The recorded eval-frame hook (process cell; 0 == unset == the default
/// walk). Worker-serialization protocol makes the plain cell sound.
static EVAL_FRAME_HOOK: AtomicUsize = AtomicUsize::new(0);

/// The DEFAULT walker's identity: the exported _PyEval_EvalFrameDefault
/// itself (what CPython's GetEvalFrameFunc answers when eval_frame is
/// NULL, and what SetEvalFrameFunc normalizes back to NULL).
fn eval_frame_default_ptr() -> usize {
    _PyEval_EvalFrameDefault as usize
}

/// PyObject *_PyEval_EvalFrameDefault(PyThreadState *tstate,
///                                    _PyInterpreterFrame *frame,
///                                    int throwflag)
///
/// The identity default: what the runtime itself evaluates frames with
/// conceptually (the GetEvalFrameFunc NULL face and the SetEvalFrameFunc
/// normalization token). No C-callable frame interception exists (S4
/// embedder territory — recorded): answering NULL with no error state is
/// the honest face for the direct-call dialect no torch import path
/// exercises (torch references the symbol for identity + installation).
#[no_mangle]
pub extern "C" fn _PyEval_EvalFrameDefault(
    _tstate: usize,
    _frame: usize,
    _throwflag: c_int,
) -> PyObjPtr {
    std::ptr::null_mut()
}

/// _PyFrameEvalFunction
/// _PyInterpreterState_GetEvalFrameFunc(PyInterpreterState *interp)
///
/// The stored hook, or the default when unset (CPython pystate.c exact:
/// `if (interp->eval_frame == NULL) return _PyEval_EvalFrameDefault;`).
#[no_mangle]
pub extern "C" fn _PyInterpreterState_GetEvalFrameFunc(
    _interp: PyInterpreterStatePtr,
) -> PyFrameEvalFunction {
    let h = EVAL_FRAME_HOOK.load(Ordering::SeqCst);
    if h == 0 {
        // SAFETY: transmute of the exported fn pointer back into the
        // hook fn type (the identity CPython answers on the NULL face;
        // same signature).
        unsafe { std::mem::transmute::<usize, PyFrameEvalFunction>(eval_frame_default_ptr()) }
    } else {
        // SAFETY: h is the fn pointer a prior SetEvalFrameFunc stored.
        unsafe { std::mem::transmute::<usize, PyFrameEvalFunction>(h) }
    }
}

/// void _PyInterpreterState_SetEvalFrameFunc(PyInterpreterState *interp,
///                                           _PyFrameEvalFunction eval_frame)
///
/// CPython pystate.c exact: normalize default -> NULL; no-op when
/// unchanged; store (the stop/start-world bracket around it is covered by
/// the band's TheWorld no-ops below — our store needs no barrier).
#[no_mangle]
pub extern "C" fn _PyInterpreterState_SetEvalFrameFunc(
    _interp: PyInterpreterStatePtr,
    eval_frame: PyFrameEvalFunction,
) {
    let mut raw = eval_frame.map(|f| f as usize).unwrap_or(0);
    if raw == eval_frame_default_ptr() {
        raw = 0;
    }
    if raw == EVAL_FRAME_HOOK.load(Ordering::SeqCst) {
        return;
    }
    EVAL_FRAME_HOOK.store(raw, Ordering::SeqCst);
}

/// void _PyEval_StopTheWorld(PyInterpreterState *interp)
///
/// The free-threaded barrier; CPython's own header notes it is a NO-OP
/// outside Py_GIL_DISABLED builds — our no-GIL runtime answers the same
/// no-op (nothing to stop; there is no per-interp thread-suspension
/// machinery to drive).
#[no_mangle]
pub extern "C" fn _PyEval_StopTheWorld(_interp: PyInterpreterStatePtr) {}

/// void _PyEval_StartTheWorld(PyInterpreterState *interp)
///
/// The barrier release; same no-op posture as StopTheWorld.
#[no_mangle]
pub extern "C" fn _PyEval_StartTheWorld(_interp: PyInterpreterStatePtr) {}

/// int _PyEval_SliceIndex(PyObject *v, Py_ssize_t *pi)
///
/// 1 ok / 0 error. None: *pi untouched, rv 1. Index object (nb_index —
/// int/bool on our model, the PyIndex_Check face): PyNumber_AsSsize_t(v,
/// NULL) — CLAMPS SILENTLY on overflow (the exc==NULL form). Non-index:
/// TypeError "slice indices must be integers or None or have an
/// __index__ method", rv 0.
#[no_mangle]
/// Safety: caller preconditions per the apx FFI contract; pi is the
/// caller's Py_ssize_t* out-slot per the signature (may dangle ONLY when
/// v is None — the untouched contract).
pub unsafe extern "C" fn _PyEval_SliceIndex(v: PyObjPtr, pi: *mut isize) -> c_int {
    let Some(val) = crate::value_conv::to_value(v as CeHandle) else {
        // NULL v is outside CPython's contract (callers deref); defensive
        // TypeError, rv 0.
        err_set(
            "TypeError",
            "slice indices must be integers or None or have an __index__ method",
        );
        return 0;
    };
    match &val {
        ap_obj::value::Value::None => 1, // *pi untouched (measured)
        ap_obj::value::Value::Int(_) | ap_obj::value::Value::Bool(_) => {
            // The AsSsize_t(v, NULL) clamp form: in-range exact; beyond
            // range clamped to the extreme, NO error.
            let x = match &val {
                ap_obj::value::Value::Int(i) => i.to_i64().map(|n| n as isize),
                _ => Some(if matches!(val, ap_obj::value::Value::Bool(true)) {
                    1
                } else {
                    0
                }),
            };
            // SAFETY: pi is the caller's out-slot per the signature.
            unsafe {
                *pi = x.unwrap_or_else(|| {
                    // Beyond i64: compare against the extremes via the
                    // sign (a positive huge int clamps to MAX, negative
                    // to MIN — the AsSsize_t(exc=NULL) dialect).
                    if val.as_int().map(|i| i.is_negative()).unwrap_or(false) {
                        isize::MIN
                    } else {
                        isize::MAX
                    }
                });
            }
            1
        }
        _ => {
            err_set(
                "TypeError",
                "slice indices must be integers or None or have an __index__ method",
            );
            0
        }
    }
}

/// apx probe: the raw recorded hook cell (0 == unset/default).
#[no_mangle]
pub extern "C" fn apx_eval_frame_hook_cell() -> usize {
    EVAL_FRAME_HOOK.load(Ordering::SeqCst)
}

/// t5-heapaudit audit face: the C string `PyModule_GetName` hands C for a
/// module handle (the same leak route as the #[no_mangle] face — the RED
/// pin for the gh #87 NUL-terminator class).
pub fn module_get_name_cstr_audit(h: crate::state::CeHandle) -> *const std::ffi::c_char {
    let name = crate::exports_pyfunc::module_payload_any(h).map(|(name, _)| name);
    match name {
        Some(n) => {
            // gh #87 / t5_heapaudit pin: Rust str boxes are NOT
            // NUL-terminated, so leaking into_boxed_str() handed C consumers
            // (pybind def_submodule -> strlen) a pointer that reads off the
            // exact-fit block. Leak an explicit terminator byte instead.
            // (CString would reject embedded NULs; CPython module names are
            // NUL-free by construction, and strlen semantics want the first
            // NUL anyway, so the push-0 slice is the faithful shape.)
            let mut bytes = n.into_bytes();
            bytes.push(0);
            let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            leaked.as_ptr() as *const std::ffi::c_char
        }
        None => std::ptr::null(),
    }
}
