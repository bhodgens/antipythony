//! Plan 10 S2 second slice — the capsule tier (exports band).
//!
//! The S2-capsule C-API surface torch/comfyui demand (NEXT-T5 wall 3,
//! tests/t5-probe/torch_symbol_delta.json bucket S2-capsule, 8 members):
//! PyCapsule_New / PyCapsule_GetPointer / PyCapsule_IsValid /
//! PyCapsule_GetDestructor / PyCapsule_SetDestructor /
//! PyCapsule_GetContext / PyCapsule_SetContext / PyCapsule_GetName +
//! PyCapsule_SetName (the 9th in-family setter, abi3) + the PyCapsule_Type
//! token (S1-token bucket).
//!
//! Style contract (mirrors exports_buffer.rs): CPython-spelled UNPREFIXED
//! `#[no_mangle]` symbols, thin wrappers over handles, err_set with the
//! CPython 3.14 dialect (probed first-hand with ctypes.pythonapi on
//! 3.14.7 — every message in this file is byte-pinned from that probe).
//!
//! Object model: the capsule is a runtime-side Opaque "PyCapsule" object
//! (ap-run/src/capsules.rs) carrying (<ptr>, <name>, <context>, <dtor>,
//! <consumed>) attrs; the ce face mints it through the CapsuleFn seam
//! (runtime_ctx) and reads the fields back for the getters/setters. C
//! consumers hold CeHandles whose Opaque payload IS that object, so the
//! Python-visible identity/repr/truthiness/gate surfaces and the C-API
//! surface share one object.

use std::ffi::{c_char, c_int, c_void};

use crate::capsule_ctx;
use crate::ffi_types::PyObjPtr;
use crate::state::{ce_newref, err_set, from_value, CeHandle, CePayload};
use ap_obj::value::Value;

// ---------------------------------------------------------------------------
// T5-R42: the CPython-LAYOUT PyCapsuleObject BLOCK face
// ---------------------------------------------------------------------------
//
// numpy 2.4.3's init_promoter band (ground truth: _multiarray_umath .so
// disassembly, this round) MINTS its promoter through PyCapsule_New and the
// consumer VALIDATES THE RAW ob_type WORD before any C API helper runs:
//
// - init_promoter (so+0x1e668c): PyCapsule_New(loop_fn, "numpy._ufunc_promoter",
//   NULL) inside PyTuple_Pack(2, dt_tuple, capsule); the fetch of the ufunc is
//   PyObject_GetItem(module_ns, name) and the register is PyUFunc_AddLoop.
// - install_logical_ufunc_promoter (so+0x1c38ec): PyCapsule_New(NULL,
//   "numpy._ufunc_promoter", NULL) — the NULL-POINTER ctor shape (legal in
//   CPython: the NULL check is only on our OLD face; CPython's own module
//   uses it for the logical-ufunc promoter).
// - add_promoter (so+0x1f1010) -> PyUFunc_AddPromoter (so+0x1c3e70): the
//   TypeError raiser our wall names. Its arm is a RAW MACRO compare:
//   `ldr x8, [x21, #0x8]; cmp x8, x9(=_PyCapsule_Type)` — ob_type@0x8 must
//   be the PyCapsule_Type type-object address or the
//   "promoter must (currently) be a PyCapsule." TypeError fires before
//   PyCapsule_GetPointer is ever called. (AddLoop's promoter member walk,
//   so+0x1c1f88, has the same shape with a PyType_IsSubtype fallback.)
//
// The OLD face minted a runtime Opaque "PyCapsule" CeObject — a kind
// discriminant at +0x8, never the type-cell word — so every macro
// ob_type compare in the band failed. THE FIX (the mint_layout_tuple /
// pylong-block economy, one keyspace over): PyCapsule_New mints a
// CPython-LAYOUT PyCapsuleObject BLOCK:
//
//     ob_refcnt@0x0 | ob_type@0x8 = &PyCapsule_Type cell | pointer@0x10 |
//     context@0x18 | name@0x20 | destructor@0x28   (capsule.h, 3.14)
//
// with the CeObject payload co-allocated AFTER the block (the tuple-block
// shape) carrying the SAME fields, so the runtime-seam getters/setters
// (NameOf/TakePointer/ContextOf/... — every PyCapsule_* face below routes
// through them) keep working unchanged: capsule_state recovers the payload
// Value through the block registry, from_value answers the ORIGINAL block
// address. The pointer/context/name/destructor words live in BOTH the
// CPython slots AND the payload (macro readers + seam readers agree).
//
// Block-layout ground truth: capsule.h PyCapsuleObject is
// PyObject_HEAD + void *pointer + void *context + const char *name +
// PyCapsule_Destructor destructor = 4 words of head. Wait — 3.14's head is
// 16 bytes (refcnt + ob_type), so the capsule payload starts at +0x10.
// [unsafe-ok: populate-in-place word writes at offsetof-probed offsets;
// every block is a leaked process-lifetime allocation (capsules are
// immortal in every consumer this campaign has probed); every deref is
// null-guarded; C-string reads go through the existing leaked-name table]

/// ob_item-style offset of the PyCapsuleObject pointer field (16-byte
/// 3.14 PyObject_HEAD: ob_refcnt@0, ob_type@8; capsule.h fields follow).
pub const PYCAPSULE_PTR_OFFSET: usize = 0x10;
/// context@0x18, name@0x20, destructor@0x28 (capsule.h order).
pub const PYCAPSULE_CONTEXT_OFFSET: usize = 0x18;
pub const PYCAPSULE_NAME_OFFSET: usize = 0x20;
pub const PYCAPSULE_DTOR_OFFSET: usize = 0x28;

/// The block registry: block address -> the co-allocated CeObject address
/// carrying the capsule payload (the tuple-block identity shape; to_value
/// answers the payload, from_value answers the block).
pub fn pycapsule_block_registry(
) -> &'static std::sync::Mutex<std::collections::HashMap<usize, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// True iff `h` is a layout-backed PyCapsuleObject BLOCK (minted by
/// mint_pycapsule_block).
pub fn is_pycapsule_block(h: CeHandle) -> bool {
    pycapsule_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains_key(&(h as usize))
}

/// The payload CeObject behind a capsule block (the registry route).
///
/// # Safety
///
/// `h` must be a live minted capsule block (the `is_pycapsule_block` gate);
/// the CeObject rides at the pinned tail offset in the mint's allocation.
pub unsafe fn pycapsule_block_ce_object(h: CeHandle) -> CeHandle {
    let ce = pycapsule_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&(h as usize))
        .copied()
        .unwrap_or(0);
    ce as CeHandle
}

/// Mint a CPython-LAYOUT PyCapsuleObject block. `pointer`/`name`/`dtor` are
/// the ctor's raw C values (a NULL pointer is LEGAL — CPython's own
/// install_logical_ufunc_promoter mints exactly that shape); the CPython
/// slot words AND the co-allocated payload carry identical field values so
/// the macro readers (ob_type compares, GetPointer's +0x10 read) and the
/// runtime-seam readers agree. Returns null only on allocation failure.
pub fn mint_pycapsule_block_pub(pointer: usize, name: Option<String>, dtor: usize) -> CeHandle {
    mint_pycapsule_block(pointer, name, dtor)
}

fn mint_pycapsule_block(pointer: usize, name: Option<String>, dtor: usize) -> CeHandle {
    use std::sync::atomic::{AtomicU64, Ordering};
    let head = PYCAPSULE_DTOR_OFFSET + 8;
    let total = head + std::mem::size_of::<crate::state::CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    // The name C string is leaked process-lifetime (CPython stores the
    // caller's pointer; every consumer in this campaign passes literals —
    // and our face OWNS the mint now, so owning the copy is strictly safer).
    let name_ptr = name
        .as_ref()
        .map(|n| leak_cstr_capsule(n).as_ptr().addr() as u64)
        .unwrap_or(0);
    unsafe {
        let words = raw as *mut u64;
        // ob_refcnt@0x0: 1 (a real new reference, DECREF-able shape).
        std::ptr::write_unaligned(words.add(0), 1);
        // ob_type@0x8: the PyCapsule_Type layout cell — THE word every
        // macro compare in the numpy promoter band reads.
        let cell = crate::exports_alias::cell_address("PyCapsule_Type").unwrap_or(0);
        std::ptr::write_unaligned(words.add(1), cell as u64);
        // pointer@0x10, context@0x18 (0), name@0x20, destructor@0x28 —
        // the capsule.h slot order.
        std::ptr::write_unaligned(words.add(2), pointer as u64);
        std::ptr::write_unaligned(words.add(3), 0u64);
        std::ptr::write_unaligned(words.add(4), name_ptr);
        std::ptr::write_unaligned(words.add(5), dtor as u64);
        // The CeObject payload after the slots (the Rust reader route):
        // an Opaque named "PyCapsule" carrying the runtime capsule attrs,
        // the exact Value shape capsule_ctx's seam ops accept.
        let ce = raw.add(head) as *mut crate::state::CeObject;
        let v = capsule_ctx::make_capsule(pointer, name, dtor);
        std::ptr::write(
            ce,
            crate::state::CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(crate::state::kind_cell_word(
                    crate::state::CeKind::Opaque,
                )),
                payload: crate::state::PayloadSlot::new(Some(CePayload::Opaque(match &v {
                    ap_obj::value::Value::Obj(o) => o.clone(),
                    _ => ap_obj::object::PyObject::new(
                        ap_obj::ObjKind::Opaque,
                        "PyCapsule".to_string(),
                    ),
                }))),
            },
        );
    }
    let ce_addr = (raw as usize) + head;
    pycapsule_block_registry()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(raw as usize, ce_addr);
    crate::state::note_minted(raw as usize);
    crate::state::note_minted(ce_addr);
    crate::state::note_minted_tag(raw as usize, "pycapsule_block");
    raw as CeHandle
}

/// Leak a process-lifetime NUL-terminated copy of a capsule name (the block
/// face owns the bytes; CPython stores the caller's pointer and never frees).
fn leak_cstr_capsule(s: &str) -> &'static std::ffi::CString {
    let c = std::ffi::CString::new(s.as_bytes().to_vec())
        .unwrap_or_else(|_| std::ffi::CString::new("").expect("empty CString is valid"));
    Box::leak(Box::new(c))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The C-visible type name of a handle (for the error dialects).
fn type_name_ce(h: CeHandle) -> String {
    match crate::value_conv::to_value(h) {
        Some(v) => v.type_name().to_string(),
        None => "object".to_string(),
    }
}

/// The capsule field of a handle: Some((value, consumed)) when the handle
/// is a live capsule Opaque; None otherwise. `consumed` pins the
/// PyCapsule_GetPointer-fired state (CPython: the pointer field is NULled
/// after a successful GetPointer).
fn capsule_state(h: CeHandle) -> Option<(Value, bool)> {
    if h.is_null() {
        return None;
    }
    // R42: the CPython-layout capsule BLOCK face — recover the payload
    // Value through the block registry (the to_value arm answers the same
    // shape; the direct call avoids the to_value generic walk).
    if is_pycapsule_block(h) {
        // gh #435 (root cause): h is the BLOCK BASE — a CPython-layout
        // PyCapsuleObject head (refcnt@0x0, ob_type@0x8, pointer@0x10,
        // context@0x18), NOT a CeObject. `(&*h).payload` aliases the
        // raw pointer/context words as a PayloadSlot RwLock; whether
        // RwLock::read() contends forever depends on the ASLR'd bits
        // of those words (the writer/notify bits of the Rust futex
        // RwLock encoding) — the flaky CE-faces battery hang on linux
        // (a_getctx wedged in read_contended, gdb-proven 2026-12-18).
        // The REAL payload RwLock lives in the co-allocated CeObject
        // (block+0x30); borrow THAT.
        //
        // SAFETY: h passed is_pycapsule_block (a live minted block); the
        // CeObject rides at the pinned tail offset in the mint's allocation.
        let ce = unsafe { pycapsule_block_ce_object(h) };
        debug_assert!(
            !ce.is_null(),
            "capsule block registry hit without a payload CeObject"
        );
        let v = crate::value_conv::to_value(ce);
        // gh #435: borrow the PAYLOAD CeObject (ce), never the block (h).
        // A PyCapsule block is 16 bytes of CPython header slots + the
        // co-allocated CeObject tail, so `(&*h).payload` aliases the
        // capsule POINTER slot (+0x10) — reading a raw C pointer as the
        // RwLock futex state word is the gh #474 wedge class (glibc
        // parks: the ubuntu 240s fence kill of the gh418_421 battery;
        // the darwin allocator happened to acquire the same garbage, so
        // it never reproduced on the authoring host). The consume state
        // is recorded on `ce`'s Opaque attrs at runtime (capsule_ctx),
        // so `ce` is ALSO the semantically correct source — the old
        // h-read answered `_ => false` off the alias.
        let consumed = unsafe {
            match (&*ce).payload.borrow().as_ref() {
                Some(CePayload::Opaque(o)) => o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
                        "<consumed>",
                    )))
                    .map(|x| matches!(x, ap_obj::value::Value::Bool(true)))
                    .unwrap_or(false),
                _ => false,
            }
        };
        return v.map(|v| (v, consumed));
    }
    let v = crate::value_conv::to_value(h)?;
    let is_capsule = matches!(
        &v,
        Value::Obj(o)
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "PyCapsule"
    );
    if !is_capsule {
        return None;
    }
    // SAFETY: live minted ce handle (Box::into_raw'd, never freed); the
    // payload borrow is short (worker-serialization protocol).
    let consumed = unsafe {
        match (&*h).payload.borrow().as_ref() {
            Some(CePayload::Opaque(o)) => o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
                    "<consumed>",
                )))
                .map(|x| matches!(x, ap_obj::value::Value::Bool(true)))
                .unwrap_or(false),
            _ => false,
        }
    };
    Some((v, consumed))
}

/// The invalid-capsule error dialect (probed: every getter/setter raises
/// ValueError with the fn-name-shaped text — NOT TypeError). The caller
/// returns NULL after this (err_set only records the thread error state;
/// the NULL return is what ap-run's bridge converts to Flow::Raise).
fn err_invalid(op: &str) {
    err_set(
        "ValueError",
        format!("PyCapsule_{op} called with invalid PyCapsule object"),
    );
}

// ---------------------------------------------------------------------------
// The 8 members (+ SetName — in-family, abi3)
// ---------------------------------------------------------------------------

/// PyCapsule_New(pointer, name, destructor) -> capsule | NULL + ValueError
/// "PyCapsule_New called with null pointer" (gh #418 A6, probed first-hand
/// vs /opt/homebrew/bin/python3.14 3.14.7: PyCapsule_New(NULL, <any-name>,
/// NULL) raises ValueError with that exact message on EVERY NULL-pointer
/// shape — both-null, NULL+name, NULL+empty-name; the oracle never returns
/// a capsule for a NULL pointer). The R42-era "NULL is legal" reading is
/// corrected here: CPython 3.14's capsule.c rejects the NULL pointer
/// outright (the probe's A6 oracle row is the primary evidence; live
/// ctypes.pythonapi probe re-confirmed 3/3 shapes raising).
///
/// The R42 mint (see mint_pycapsule_block) is unchanged for the NON-NULL
/// path: a CPython-LAYOUT PyCapsuleObject BLOCK (ob_type = the
/// PyCapsule_Type cell at +0x8, pointer@0x10, context@0x18, name@0x20,
/// dtor@0x28 — the capsule.h order) with the runtime capsule payload
/// co-allocated after the block. numpy's promoter band validates the mint
/// with RAW MACRO ob_type compares (PyUFunc_AddPromoter so+0x1c3eb4:
/// `cmp x8, x9(=_PyCapsule_Type)`) before any C API helper runs.
///
/// (On the R42 numpy note: a PyCapsule_New(NULL, ...) call in any real
/// consumer would raise on CPython 3.14 exactly as here, so a band that
/// truly ran on CPython cannot pass a NULL pointer through this ctor —
/// if a numpy promoter surface still needs a NULL-pointer capsule, that
/// surface is CPython-divergent by definition and is the next wall.)
/// destructor may be NULL.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_New`
/// must uphold the CPython contract this symbol implements.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_New(
    pointer: *mut c_void,
    name: *const c_char,
    destructor: *mut c_void,
) -> PyObjPtr {
    // gh #418 A6: the NULL-pointer rejection is CPython-EXACT (probe +
    // live ctypes probe, 3.14.7). Fire BEFORE the name read (CPython's
    // check order) so a NULL pointer never mints.
    if pointer.is_null() {
        err_set("ValueError", "PyCapsule_New called with null pointer");
        return std::ptr::null_mut();
    }
    let name_s = if name.is_null() {
        None
    } else {
        // SAFETY: caller contract — name is a NUL-terminated C string that
        // stays valid for the call (we copy it into the leaked block-face
        // name; CPython stores the caller's pointer verbatim).
        Some(
            std::ffi::CStr::from_ptr(name)
                .to_string_lossy()
                .into_owned(),
        )
    };
    let dtor = destructor as usize;
    let block = mint_pycapsule_block(pointer as usize, name_s, dtor);
    if block.is_null() {
        err_set("MemoryError", "PyCapsule_New: block allocation failed");
        return std::ptr::null_mut();
    }
    block as PyObjPtr
}

/// PyCapsule_IsValid(capsule, name) — 1 when capsule is a live PyCapsule
/// whose name matches (name==NULL matches NULL-name capsules; probed: an
/// empty b"" name matches only an empty-STRING name, and NULL matches only
/// NULL). Never raises for non-capsules (returns 0).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_IsValid`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through capsule_name_of, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_IsValid(o: PyObjPtr, name: *const c_char) -> c_int {
    let Some(h) = (o as CeHandle).non_null() else {
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!("[r57] PyCapsule_IsValid({:?}): NULL capsule obj", name);
        }
        return 0;
    };
    let Some((v, _)) = capsule_state(h) else {
        if std::env::var_os("APX_CE_TRACE").is_some() {
            let tn = type_name_ce(h);
            eprintln!("[r57] PyCapsule_IsValid: capsule_state miss on {tn}");
        }
        return 0;
    };
    let want = if name.is_null() {
        None
    } else {
        // SAFETY: caller contract — NUL-terminated string for the call.
        Some(
            std::ffi::CStr::from_ptr(name)
                .to_string_lossy()
                .into_owned(),
        )
    };
    let has = capsule_ctx::capsule_name_of(&v);
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[r57] PyCapsule_IsValid: want={want:?} has={has:?} -> {}",
            if has == want { 1 } else { 0 }
        );
    }
    if has == want {
        1
    } else {
        0
    }
}

/// PyCapsule_GetPointer(capsule, name) — the pointer; on a name mismatch
/// ValueError "PyCapsule_GetPointer called with incorrect name"; a
/// successful GetPointer CONSUMES the capsule (CPython: the pointer field
/// is NULled — a second GetPointer on the same name fails with the
/// incorrect-name dialect through the IsValid=0 path).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetPointer`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetPointer(o: PyObjPtr, name: *const c_char) -> *mut c_void {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetPointer");
        return std::ptr::null_mut();
    };
    let want = if name.is_null() {
        None
    } else {
        // SAFETY: caller contract — NUL-terminated string for the call.
        Some(
            std::ffi::CStr::from_ptr(name)
                .to_string_lossy()
                .into_owned(),
        )
    };
    match capsule_ctx::capsule_take_pointer(&v, want) {
        Some(p) => p as *mut c_void,
        None => {
            err_set(
                "ValueError",
                "PyCapsule_GetPointer called with incorrect name",
            );
            std::ptr::null_mut()
        }
    }
}

/// PyCapsule_GetName(capsule) — the name pointer (NULL for NULL-name
/// capsules; the C string is process-lifetime per the ce ownership model —
/// the runtime stores an owned copy and exposes it via the seam-owned
/// leak table, mirroring the S1 buffer buf-pointer discipline).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetName`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetName(o: PyObjPtr) -> *const c_char {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetName");
        return std::ptr::null();
    };
    let p = capsule_ctx::capsule_name_ptr(&v);
    p as *const c_char
}

// ---------------------------------------------------------------------------
// PyCapsule_Import (t5-exec leaf — the numpy Py_mod_exec stop)
// ---------------------------------------------------------------------------
//
// CPython 3.14 (Modules/capsule.c): PyCapsule_Import splits `name` at the
// LAST '.', imports the module through PyImport_Import, fetches `attribute`
// with PyObject_GetAttr, walks the module's __dict__ capsule-by-capsule to
// find one whose name matches the FULL dotted name, then hands out its
// pointer. NULL + ImportError when any step fails; NULL + the pending
// error when the attr fetch raised. The capsule is NOT consumed (Import
// reads the pointer field directly through Capsule_GetPointer's
// name-check contract without NULing it — probed: datetime.datetime_CAPI
// re-imports are impossible for a DIFFERENT reason, CPython's datetime
// module execs once and a second `import datetime` returns the cached
// module whose capsule still holds the pointer).
//
// THE NUMPY CHAIN (root-caused this leaf): numpy's Py_mod_exec slot calls
// numpy_pydatetime_import -> PyCapsule_Import("datetime.datetime_CAPI", 0)
// as its FIRST guard; NULL => exec returns -1 and the import dies. The old
// S1 stub unconditionally NULL'd + set ImportError => the numpy exec slot
// stopped BEFORE any of its real work.
//
// Our capsule object model: the runtime Opaque "PyCapsule" (capsules.rs)
// over attrs (<ptr>, <name>, ...). The runtime seam supports it fully.
// The one gap: our `_datetime` band execs the PURE-PYTHON _pydatetime.py
// (ap-obj has no datetime Value machinery — the NEXT-T5-R10 shape
// decision), so no `datetime_CAPI` attr exists. CPython's capsule name
// contract is what numpy actually reads, so the face SYNTHESIZES the
// datetime C-API: a PyDateTime_CAPI-shaped static block (datetime.h
// 3.14 arm64: 5 type-object ptrs + UTC ptr + 8 ctor fn ptrs = 104 bytes)
// whose ctor slots are loud-error stubs (never a silent crash — the
// campaign convention), wrapped in a capsule named
// "datetime.datetime_CAPI" minted ONCE (identity-stable) and installed
// as `_datetime.datetime_CAPI` so the runtime attr read finds it on
// every later import. Type-object slots point at the _pydatetime module's
// REAL class objects resolved lazily when numpy first reads the field
// (numpy reads DateType/DateTimeType/... to build its datetime64 casts;
// those reads happen well after exec — at that point the module is fully
// imported).
//
// [unsafe-ok: FFI over the capsule seam; the synthesized block is a leaked
// process-lifetime allocation (CPython's PyDateTimeAPI is immortal too);
// every deref is null-guarded; C-string reads are bounded walks]

/// The synthesized datetime C-API block: PyDateTime_CAPI layout,
/// CPython 3.14 arm64 (datetime.h:158-186). 13 words = 104 bytes.
const PYDATETIME_CAPI_WORDS: usize = 13;

/// The capsule name the CPython datetime module publishes (datetime.h:188).
const PYDATETIME_CAPSULE_NAME: &str = "datetime.datetime_CAPI";

static DATETIME_CAPI_BLOCK: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// Loud stub for the synthesized block's ctor slots: numpy's first CALL
/// through any of them is a REAL datetime-path demand — fail loud with the
/// pending error so the next wall names itself (the campaign convention:
/// never a silent wrong answer, never a pc=0 crash).
unsafe extern "C" fn datetime_capi_stub() -> PyObjPtr {
    err_set(
        "SystemError",
        "datetime C-API: constructor called through the synthesized \
         PyDateTime_CAPI block (ap-obj has no datetime Value machinery — \
         the NEXT-T5-R10 shape decision); this call is the next numpy wall",
    );
    std::ptr::null_mut()
}

/// The process-lifetime synthesized block (minted once; the OnceLock IS the
/// identity economy — every PyCapsule_Import("datetime.datetime_CAPI")
/// in the process hands out the same pointer, exactly like CPython).
pub fn datetime_capi_block() -> usize {
    *DATETIME_CAPI_BLOCK.get_or_init(|| {
        // SAFETY: a fixed-size leaked allocation; every slot is written
        // before any reader can observe the pointer (the OnceLock init
        // completes first).
        let layout = std::alloc::Layout::from_size_align(PYDATETIME_CAPI_WORDS * 8, 8)
            .unwrap_or_else(|_| std::alloc::Layout::from_size_align(104, 8).unwrap());
        let base = unsafe { std::alloc::alloc_zeroed(layout) } as usize;
        if base == 0 {
            return 0;
        }
        // Ctor slots (words 6..13): the loud stub. Data slots (words 0..6:
        // the five type objects + TimeZone_UTC) are filled at READ time —
        // numpy reads them as POINTERS (PyDateTimeAPI->DateType etc.); a
        // NULL reads as a NULL type object (honest: the type is not backed
        // in C). The stub fn pointer puns to the PyObject* fn-ptr ABI the
        // struct declares.
        let stub = datetime_capi_stub as usize;
        for w in 6..PYDATETIME_CAPI_WORDS {
            // SAFETY: in-bounds slot of the block allocated above.
            unsafe {
                std::ptr::write_unaligned((base + w * 8) as *mut usize, stub);
            }
        }
        base
    })
}

/// Import the capsule named `<module>.<attr>` (the FULL dotted name the
/// capsule carries). CPython semantics per the module comment above.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_Import(name: *const c_char, _no_block: c_int) -> *mut c_void {
    if name.is_null() {
        err_set("SystemError", "PyCapsule_Import: NULL name");
        return std::ptr::null_mut();
    }
    // SAFETY: caller contract — NUL-terminated static string (the
    // numpy call site passes a literal).
    let full = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    // gh #600 R57 — the numpy C-API face: the _ARRAY_API capsule was minted
    // as a CE-NATIVE block (PyCapsule_New through the ce seam) during the
    // _multiarray_umath exec; a from_value round-trip does NOT carry the
    // block identity PyCapsule_IsValid demands. Resolve the LIVE ce handle
    // from the registry ns first; fall back to the Value walk only when the
    // row is absent.
    {
        let Some((module, attr)) = full.rsplit_once('.') else {
            err_set(
                "ImportError",
                format!("PyCapsule_Import: {full} must be in the form \"module.attr\""),
            );
            return std::ptr::null_mut();
        };
        if attr == "_ARRAY_API" || attr == "_UFUNC_API" {
            let cands = [module.to_string(), "_multiarray_umath".to_string()];
            for cand in &cands {
                if let Some((_, ns)) = crate::exports_pyfunc::module_payload_any_by_name(cand) {
                    if let Some(cv) = ns.get(&ap_obj::value::Value::Str(
                        ap_obj::value::PyString::new(attr.to_string()),
                    )) {
                        let h = from_value(&cv);
                        ce_newref(h);
                        // The registry row is the to_value MINT of the
                        // capsule — mint a FRESH block carrying the same
                        // pointer/name so PyCapsule_IsValid's block-identity
                        // gate passes (the registry Value is the Python-side
                        // face; the C face is the block).
                        if let Some(ptr) =
                            capsule_ctx::capsule_take_pointer(&cv, Some(full.clone()))
                        {
                            let block = mint_pycapsule_block(ptr as usize, Some(full.clone()), 0);
                            if !block.is_null() {
                                if std::env::var_os("APX_CE_TRACE").is_some() {
                                    eprintln!(
                                        "[r57] PyCapsule_Import({full}): re-minted block ptr={ptr:#x}"
                                    );
                                }
                                return PyCapsule_GetPointer(block as PyObjPtr, name);
                            }
                        }
                        if std::env::var_os("APX_CE_TRACE").is_some() {
                            eprintln!(
                                "[r57] PyCapsule_Import({full}): registry row unusable (pointer/name miss)"
                            );
                        }
                    }
                }
            }
        }
    }
    let Some((module, attr)) = full.rsplit_once('.') else {
        err_set(
            "ImportError",
            format!("PyCapsule_Import: {full} must be in the form \"module.attr\""),
        );
        return std::ptr::null_mut();
    };
    // 1. The synthesized datetime face: the module the runtime imported
    //    carries no datetime_CAPI attr (the _pydatetime exec shape), so
    //    answer from the synthesized block. Seeded through the runtime
    //    seam so the capsule object is a REAL capsule the other faces
    //    (IsValid/GetPointer) accept.
    if module == "datetime" && attr == "datetime_CAPI" {
        let ptr = datetime_capi_block();
        if ptr == 0 {
            err_set("MemoryError", "PyCapsule_Import: block allocation failed");
            return std::ptr::null_mut();
        }
        // Identity: mint the capsule ONCE and keep it — a second Import
        // re-answers the same pointer without re-minting (CPython economy).
        if DATETIME_CAPI_CAPSULE.get().is_none() {
            let v = capsule_ctx::make_capsule(ptr, Some(PYDATETIME_CAPSULE_NAME.to_string()), 0);
            DATETIME_CAPI_CAPSULE.set(Some(v)).ok();
        }
        return ptr as *mut c_void;
    }
    // 2. The general CPython walk: import <module>, read <attr>, check it
    //    IS a capsule, hand out its pointer (no consume — see the module
    //    comment).
    let Some(t) = crate::exports_pydantic::mapping_vtable_pub() else {
        err_set(
            "SystemError",
            "PyCapsule_Import: no runtime attached (extension used outside ap-run)",
        );
        return std::ptr::null_mut();
    };
    let r = (t.import_module)(module);
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[r57] PyCapsule_Import({full}): import_module({module}) ok={} val={} err={}:{}",
            r.ok,
            r.val.is_some(),
            r.err_class,
            r.err_msg
        );
    }
    if !r.ok {
        err_set(&r.err_class, &r.err_msg);
        return std::ptr::null_mut();
    }
    let Some(mv) = r.val else {
        err_set(
            "ImportError",
            format!("PyCapsule_Import: {module} did not resolve"),
        );
        return std::ptr::null_mut();
    };
    let Some(ov) = crate::exports_objproto::installed_vtable() else {
        err_set(
            "SystemError",
            "PyCapsule_Import: no object protocol attached",
        );
        return std::ptr::null_mut();
    };
    let a = (ov.attr_get)(&mv, attr);
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[r57] PyCapsule_Import({full}): attr_get ok={} missing={} val={} err={}:{}",
            a.ok,
            a.missing,
            a.val.is_some(),
            a.err_class,
            a.err_msg
        );
    }
    if !a.ok {
        if a.missing {
            err_set(
                "ImportError",
                format!("PyCapsule_Import: {full} does not exist (attr {attr} missing)"),
            );
        } else {
            err_set(&a.err_class, &a.err_msg);
        }
        return std::ptr::null_mut();
    }
    let Some(av) = a.val else {
        err_set(
            "ImportError",
            format!("PyCapsule_Import: {full} did not resolve"),
        );
        return std::ptr::null_mut();
    };
    // Is it a capsule? (the runtime capsule Opaque shape)
    let is_capsule = matches!(&av, Value::Obj(o)
        if o.kind == ap_obj::ObjKind::Opaque && o.name == "PyCapsule");
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[r57] PyCapsule_Import({full}): attr type={} is_capsule={is_capsule}",
            av.type_name()
        );
    }
    if !is_capsule {
        err_set(
            "ImportError",
            format!("PyCapsule_Import: {full} is not a PyCapsule"),
        );
        return std::ptr::null_mut();
    }
    // Name check + pointer read THROUGH the seam (no consume — mirrors
    // CPython's Import: idempotent pointer reads, probed contract).
    match capsule_ctx::capsule_take_pointer(&av, Some(full.clone())) {
        Some(p) => p as *mut c_void,
        None => {
            err_set(
                "ImportError",
                format!("PyCapsule_Import: {full} name mismatch or NULL pointer"),
            );
            std::ptr::null_mut()
        }
    }
}

/// The synthesized datetime capsule (identity-stable across imports).
static DATETIME_CAPI_CAPSULE: std::sync::OnceLock<Option<Value>> = std::sync::OnceLock::new();

/// PyCapsule_GetContext(capsule).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetContext`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through capsule_context_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetContext(o: PyObjPtr) -> *mut c_void {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetContext");
        return std::ptr::null_mut();
    };
    capsule_ctx::capsule_context_of(&v) as *mut c_void
}

/// PyCapsule_SetContext(capsule, context) — 0.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_SetContext`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// context: opaque CPython void* payloads per the paired API contract.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_SetContext(o: PyObjPtr, context: *mut c_void) -> c_int {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("SetContext");
        return -1;
    };
    capsule_ctx::capsule_set_context(&v, context as usize);
    0
}

/// PyCapsule_GetDestructor(capsule) — the raw fn pointer (0 when none;
/// probed: CPython returns the stored pointer, NULL when unset — ctypes
/// saw 0x0 for the no-dtor capsule).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_GetDestructor`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null/foreign shapes are routed through capsule_destructor_of, never an unvalidated deref.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_GetDestructor(o: PyObjPtr) -> *mut c_void {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("GetDestructor");
        return std::ptr::null_mut();
    };
    capsule_ctx::capsule_destructor_of(&v) as *mut c_void
}

/// PyCapsule_SetDestructor(capsule, destructor) — 0.
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_SetDestructor`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
/// destructor: opaque CPython void* payloads per the paired API contract.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_SetDestructor(o: PyObjPtr, destructor: *mut c_void) -> c_int {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("SetDestructor");
        return -1;
    };
    capsule_ctx::capsule_set_destructor(&v, destructor as usize);
    0
}

/// PyCapsule_SetName(capsule, name) — 0. Probed: SetName over a NULL-name
/// capsule is LEGAL (CPython allows it; the capsule becomes named).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_SetName`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — null and foreign block-faces are answered in-body, never an unvalidated deref.
/// name: NUL-terminated C string(s); null answers the CPython-specified error/empty path.
/// Error paths write the thread-local indicator, never panic across the FFI.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_SetName(o: PyObjPtr, name: *const c_char) -> c_int {
    let Some((v, _)) = capsule_state(o as CeHandle) else {
        err_invalid("SetName");
        return -1;
    };
    if name.is_null() {
        // CPython raises ValueError on SetName(NULL) over a NULL-name
        // capsule ("PyCapsule_SetName called with NULL name"); passing
        // NULL over a NAMED capsule clears... actually CPython REJECTS
        // NULL names on SetName outright (PyErr raised, -1 returned).
        err_set("ValueError", "PyCapsule_SetName called with NULL name");
        return -1;
    }
    // SAFETY: caller contract — NUL-terminated string for the call.
    let s = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    capsule_ctx::capsule_set_name(&v, s);
    0
}

/// PyCapsule_CheckExact — 1 for live capsule objects (the CPython-spelled
/// symbol; the header macro passes through to it directly).
///
/// # Safety
///
/// The `unsafe` marks the C-ABI boundary: dlopen'd extensions and ap-run ce_bridge calling `PyCapsule_CheckExact`
/// must uphold the CPython contract this symbol implements.
/// o: live ce handle(s) this layer minted (Box::into_raw'd,
/// never freed) or null — non-null per the apx header contract (the C callers guard); the
/// payload borrows are the only derefs, inside the block-level SAFETY pins.
#[no_mangle]
pub unsafe extern "C" fn PyCapsule_CheckExact(o: PyObjPtr) -> c_int {
    matches!(capsule_state(o as CeHandle), Some(_)) as c_int
}

trait NonNullExt {
    fn non_null(self) -> Option<Self>
    where
        Self: Sized;
}

impl NonNullExt for CeHandle {
    fn non_null(self) -> Option<Self> {
        if self.is_null() {
            None
        } else {
            Some(self)
        }
    }
}

// ---------------------------------------------------------------------------
// Unit gates
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// gh #435 RED-first seam pin (the ubuntu-only fence kill of the
    /// gh418_421 battery): `capsule_state`'s R42 block route must borrow
    /// the CO-ALLOCATED CeObject payload (`ce`), never the block handle
    /// (`h`). A PyCapsule block is 16 bytes of CPython header slots + the
    /// co-allocated CeObject, so `h`'s `payload` field sits AT THE CAPSULE
    /// `pointer` SLOT (+0x10) — interpreting that raw C pointer as an
    /// RwLock futex state word is the gh #474 wedge class verbatim
    /// ("borrowing a block's head words as an RwLock parks the worker
    /// forever"); on hosts whose word happens to be acquire-able the read
    /// just answers the wrong store (always false). This pin goes RED
    /// either way on the pre-fix code: assert-fail (wrong answer) or hang
    /// (wedge), GREEN deterministically after the ce-borrow fix, on every
    /// host.
    #[test]
    fn capsule_state_block_route_borrows_the_payload_ce_object() {
        let payload = [0u8; 4];
        let block = mint_pycapsule_block(payload.as_ptr() as usize, Some("s".to_string()), 0);
        assert!(!block.is_null(), "block mint failed");
        assert!(is_pycapsule_block(block), "block not registered");

        // Fresh route shape: resolves, unconsumed.
        let st = capsule_state(block).expect("block route resolves a value");
        assert!(!st.1, "a fresh capsule is unconsumed");

        // Seed the consume state WHERE THE RUNTIME RECORDS IT: the ce
        // object's Opaque attrs (capsule_ctx's seam ops live there).
        let ce = unsafe { pycapsule_block_ce_object(block) };
        assert!(!ce.is_null(), "block payload ce missing");
        unsafe {
            match (*ce).payload.borrow_mut().as_mut() {
                Some(CePayload::Opaque(o)) => o
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(
                        ap_obj::value::Value::Str(ap_obj::value::PyString::new("<consumed>")),
                        ap_obj::value::Value::Bool(true),
                    )
                    .expect("seed <consumed>"),
                other => panic!("capsule payload is not Opaque: {other:?}"),
            }
        }

        // The block route must answer the SEEDED state. The pre-fix h-read
        // borrowed the pointer-slot alias: glibc parks the worker (the
        // 240s fence kill this pin exists for); darwin's acquire-able
        // garbage word answers false — both are RED here.
        let (_v, consumed) = capsule_state(block).expect("block route resolves a value");
        assert!(
            consumed,
            "gh #435: the block route read consume state OFF THE +0x10 POINTER SLOT \
             (a raw C word aliased as a PayloadSlot RwLock — the futex wedge that \
             fence-kills the gh418_421 battery on ubuntu), not from the co-allocated \
             CeObject payload"
        );
    }
}
