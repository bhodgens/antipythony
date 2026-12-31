//! The ap-run <-> ap-ce bridge (leaf 10.02 spike): routes C-extension
//! dispatch into the ap-ce registries.
//!
//! Three seams:
//! 1. `call_ce_marker` — a `__ap_ce__.<spec>#<entry>` marker callable
//!    (tp_new/tp_init/methods/getsets from PyType_FromSpec). Parses the
//!    spec index, converts args to C handles, calls the C fn pointer,
//!    converts the result back / raises the C error state.
//! 2. `call_ce_module_fn` — dotted `mod.name` markers for registered
//!    PyMethodDef functions (PyModule_AddFunctions route).
//! 3. `native_ce_module` — the import seam: `import spike` finds a
//!    registered extension module, runs its registered PyInit fn (which
//!    registers methods/types through the header shim), and materializes
//!    the module Value from the ns.

use crate::exc_hier::ExceptionValue;
use crate::Flow;
use ap_ce::ffi_types::PyObjPtr;
use ap_ce::state::{ce_newref, from_value, CeHandle, CeKind, CePayload};
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Tuple, Value};

// ---------------------------------------------------------------------------
// Leaf 10.04: the call-back registration. Installed once (first ce import);
// PyObject_Call family in ap-ce dispatches back through this pointer. The
// interpreter handle rides the runtime's existing thread-local
// (interp::current_interp_handle — the 02.09 per-worker model).
// ---------------------------------------------------------------------------

static PYCALL_INSTALL: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// T5 descfunc (gh #75): the CPython property(fget[, fset[, fdel[, doc]]])
/// ctor VALUE (the runtime Descriptor, make_property contract: fget in
/// self_value, fset in func, fdel in dunders["fdel"], doc in __doc__).
fn make_property_ctor_value(args: &[Value]) -> Value {
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::Descriptor, "property");
    *o.descr_kind.lock().unwrap_or_else(|p| p.into_inner()) = Some("property".to_string());
    *o.self_value.lock().unwrap_or_else(|p| p.into_inner()) = args.first().cloned(); // fget
    *o.func.lock().unwrap_or_else(|p| p.into_inner()) = args.get(1).cloned(); // fset
    if let Some(fd) = args.get(2) {
        if !matches!(fd, Value::None) {
            let _ = o
                .dunders
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new("fdel")), fd.clone());
        }
    }
    if let Some(doc) = args.get(3) {
        if !matches!(doc, Value::None) {
            let _ = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new("__doc__")), doc.clone());
        }
    }
    Value::Obj(o)
}

/// MED-7: what the cell-as-callable branch is permitted to do for a layout
/// cell. The branch is RESTRICTED to the cells it is meant for: only the
/// property cell takes property semantics; only the dict cell takes the
/// empty-dict ctor (a separate, measured builtin-container consumer). Any
/// OTHER of the 28 layout cells falls through to normal dispatch — the
/// pre-fix code fabricated a "cannot create '<X>' instances" TypeError for
/// every cell, bypassing dispatch entirely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellCtor {
    Property,
    Dict,
    None,
}

/// MED-7: classify a layout-cell name for the cell-as-callable branch.
fn cell_ctor_kind(cell: Option<&str>) -> CellCtor {
    match cell {
        Some("PyProperty_Type") => CellCtor::Property,
        Some("PyDict_Type") => CellCtor::Dict,
        _ => CellCtor::None,
    }
}

/// Read the positional arg values from an args-tuple handle.
///
/// MED-7: `args` is NULL/kinds-checked before the CeObject deref — the old
/// property branches cast `args` straight to a `CeHandle` and borrowed its
/// payload with no NULL or minted-handle guard (any non-tuple `args` was a
/// raw deref). A NULL or unminted handle yields no positional args.
fn tuple_arg_values(args: PyObjPtr) -> Vec<Value> {
    if args.is_null() || !ap_ce::state::is_minted(args as CeHandle) {
        return Vec::new();
    }
    // SAFETY: args is non-null and passed the minted-handle gate above — a
    // Box::into_raw'd CeObject that is never freed, so the deref is valid;
    // the payload RefCell borrow is short and non-re-entrant here.
    // gh #100: a tuple BLOCK (PyTuple_New face) has no CeObject payload at
    // +0x10 — route through the unified face (a direct borrow here locked
    // the block's ob_size word as an RwLock state = the descfunc hang).
    let arg_handles: Vec<CeHandle> =
        ap_ce::exports_pyfunc::tuple_payload_handles(args as CeHandle).unwrap_or_default();
    arg_handles
        .iter()
        .filter_map(|h| ap_ce::value_conv::to_value(*h))
        .collect()
}

/// Build the CPython `property(...)` Descriptor handle from a (possibly NULL
/// or non-tuple) args handle.
///
/// LOW-13: `from_value` already mints a handle at CPython's NEW-REFERENCE
/// refcount (1); the pre-fix code added a `ce_newref` (making it 2), which
/// CPython's `property(...)` — and every constructor — never does. The extra
/// incref is dropped: the emulation never reclaims handles (the tracing GC
/// owns memory), so the counter is advisory and a C caller's single
/// `Py_DECREF` lands on the value CPython would show.
fn property_ctor_handle(args: PyObjPtr) -> PyObjPtr {
    let arg_vals = tuple_arg_values(args);
    let prop = make_property_ctor_value(&arg_vals);
    from_value(&prop) as PyObjPtr
}

/// The CPython-layout NUMPY-SCALAR BLOCK for the bitwise-identity values
/// (-1/0/1 only — the ufunc identity set): ob_refcnt@0x0 immortal,
/// ob_type@0x8 = the SCALAR TYPE block itself (numpy's PyLongArrType_Type
/// static — the callable we intercepted), obval@0x10 = the i64 value
/// (PyLongScalarObject shape: PyObject_HEAD + npy_long). The ob_type word
/// is the DIVERGENCE-CRITICAL field: it must NOT be the PyLong_Type cell.
/// numpy's get_initial_from_ufunc converts the raw PyLong(-1) identity
/// through &PyLongArrType_Type precisely so PyArray_Pack's
/// discover_dtype_from_pyobject classifies the result as the Int64 DType
/// (via numpy's own registered scalar-type mapping) and casts
/// int64(-1) -> uint8 by raw low-byte truncation (= 0xFF, the by-design
/// all-ones bitwise identity). A plain-PyLong ob_type would instead pin
/// discovery to the FIXED unsigned DType (python_builtins_are_known_
/// scalar_types accepts PyLong_Type) and route to UBYTE_safe_pyint_setitem
/// -> OverflowError (the wall this leaf removes). A CoObject payload is
/// co-allocated at +0x20 (registered via the pylong-block registry) so the
/// runtime faces (to_value, PyNumber_Long) read the SAME value the C
/// layout shows. Returns null when the callable is null (pre-install —
/// callers fall back to the plain from_value handle).
fn mint_pylong_layout_block(scalar_type: usize, n: i64) -> CeHandle {
    use ap_obj::int::Int as ApInt;
    if scalar_type == 0 {
        return std::ptr::null_mut();
    }
    // 0x20 window (PyLongScalarObject: HEAD + npy_long obval) + a CeObject
    // payload tail (the runtime reader route).
    let total = 0x20 + std::mem::size_of::<ap_ce::state::CeObject>() + 64;
    let layout = std::alloc::Layout::from_size_align(total, 8)
        .unwrap_or_else(|_| std::alloc::Layout::from_size_align(128, 8).unwrap());
    // SAFETY: layout valid (fallback pinned); alloc_zeroed => digits 0.
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let words = raw as *mut std::sync::atomic::AtomicU64;
    // SAFETY: raw is the fresh zeroed allocation of `total` bytes; every
    // write below lands inside the 0x20 window or the co-allocated CeObject.
    unsafe {
        // ob_refcnt@0x0: immortal-shared (macro INCREF/DECREF skipped).
        std::ptr::write_unaligned(
            words.add(0),
            std::sync::atomic::AtomicU64::new(ap_ce::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT),
        );
        // ob_type@0x8: the SCALAR TYPE block itself (numpy's
        // PyLongArrType_Type static — the callable we intercepted). This is
        // the divergence-critical word: numpy's scalar-type machinery
        // (PyArray_IsScalar(op, Long) / Generic-subtype discovery) reads it.
        std::ptr::write_unaligned(
            words.add(1),
            std::sync::atomic::AtomicU64::new(scalar_type as u64),
        );
        // obval@0x10: the npy_long payload (PyLongScalarObject shape).
        std::ptr::write_unaligned(words.add(2), std::sync::atomic::AtomicU64::new(n as u64));
        // The CeObject payload after the 0x20 window (the to_value route).
        let ce = raw.add(0x20) as *mut ap_ce::state::CeObject;
        std::ptr::write(
            ce,
            ap_ce::state::CeObject {
                ob_refcnt: std::sync::atomic::AtomicIsize::new(1),
                ob_type: std::sync::atomic::AtomicU64::new(scalar_type as u64),
                payload: ap_ce::state::PayloadSlot::new(Some(ap_ce::state::CePayload::Int(
                    ApInt::from_i64(n),
                ))),
            },
        );
        // ONLY the CeObject address is a runtime handle (its +0x10 is the
        // PayloadSlot the to_value payload borrow walks). The BLOCK start
        // (raw) is numpy's C-layout view; it is NOT registered minted —
        // registering it would make to_value borrow the obval word as a
        // RefCell state. The raw→ce mapping rides the pylong-block registry
        // (ap-ce::exports_pyfunc — ap-ce owns the block registries).
        ap_ce::state::note_minted(ce as usize);
        ap_ce::exports_pyfunc::pylong_block_register(raw as usize, ce as usize);
        // t5-scalar R36 - the mint-seam address pin (env-gated trace): the
        // block start address, printed the instant the mint lands, so a
        // crash-pc address can be compared against THIS run's mints.
        if std::env::var_os("APX_CE_R36_MINTTRACE").is_some() {
            eprintln!(
                "[t5scalar] R36 MINT pylong block raw={:#x} ce={:#x} n={}",
                raw as usize, ce as usize, n
            );
        }
    }
    raw as CeHandle
}

/// t5-scalar R23 — THE CAST-INFO +0x38 SEED (the R22-classified
/// init_cast_info+0x73c stop's face).
///
/// DISASSEMBLY GROUND TRUTH (this round, the live numpy .so file bytes —
/// owner-authorized read):
/// - init_cast_info+0x8c (0x113328): `ldr x8,[x22,#0x38]; add x1/x2…; blr
///   x8` — the call target is the CAST-IMPLEMENTATION block's
///   get_strided_loop FUNCTION POINTER at +0x38 (never a CString slot).
/// - x22 = PyArray_GetCastingImpl(descr_from, descr_to)'s answer: the
///   PyArrayMethodObject numpy's OWN PyArrayMethod_FromSpec_int built.
///   Every +0x38 store inside FromSpec_int (d7588 stp / d75ec / d7698)
///   writes a numpy-CODE address; the DEFAULT (no-spec-loop) value is
///   base+0xd8448 — _boundarraymethod__simple_strided_call's shared
///   error-epilogue, which PyErr_SetString's "cannot perform method call
///   with the given dtypes." and answers rc<0 (the CPython-exact guard).
/// OUR divergence: on this image the reachable cast-impl/slots block's
/// +0x38 word can hold a stale non-code pointer (the R22 CString leak),
/// so numpy's blr transferred into a string and Bus-errored (rc=138 3/3).
/// THE FACE: reach the block through the LONG_Descr +0x3c8 chain the R22
/// repairs maintain, and when its +0x38 word is NOT a plausible
/// image-code pointer, seed numpy's OWN default guard fn there. Heap
/// store, image-gated, idempotent (the code-shape gate never rewrites a
/// word numpy itself filled). The LONG/band word0 repairs (d106f ->
/// d1038) remain the PREREQUISITE — they bring the probe to this stop.
fn seed_cast_info_loop_slot(trace: bool) {
    let base = ap_ce::state::numpy_image_base();
    if base <= 0x10000 || base & 0xfff != 0 {
        return;
    }
    // t5-scalar R25 — FACE (e): the [&PyLongArrType_Type+0x30] REAL-CODE-
    // POINTER seed. R24 ground truth: the crash-time [+0x30] word is a dyld-
    // fixup artifact — base+0x29fcdd, an UNALIGNED __cstring ref (&7==5,
    // "numpy._core._multiarray_umath" @ 0x29fcd8) that the scalar-ctor call
    // the type static mediates blr's into (the heap udf-block stop, rc=138
    // 3/3). The fixup row 0x2f9228->0x8c4b8 names the INTENDED target:
    // numpy's own object_arrtype_call (a 2-instruction stub: `ldr
    // x0,[x0,#0x10]; b tail-call`). THE FACE: when the static's +0x30 word
    // is not plausible image code (0, low bits set, or outside the image),
    // store base+0x8c4b8. Content-class gated + idempotent (the stored stub
    // is in-image and word-aligned, so the gate never rewrites it); NO
    // pre-widening to the walk band (foreign-static wiring rule).
    // CRITICAL pre-check: the stub loads [x0+0x10] on entry and its tail
    // consumes that word as the new self — a 0/+0x10 there means the stub
    // itself would fault, so face (e) stays OFF for that static.
    {
        // Registry path (preferred): the registered Int64 DTypeMeta's
        // singleton descr (@+0x3A8, the same tail the R12 face reads) whose
        // typeobj word (@+0x10) IS the PyLongArrType_Type static. Fallback:
        // the nm ground truth static (base+0x2f9828).
        let callable_static = ap_ce::state::dtypemeta_class_block("numpy.dtypes.Int64DType")
            .and_then(|b| {
                // SAFETY: registry blocks are numpy-mapped dtypemetas; +0x3A8
                // is the singleton tail this same seam already reads.
                let s = unsafe { std::ptr::read_unaligned((b + 0x3A8) as *const usize) };
                (s > 0x1000).then_some(s)
            })
            .map(|s| unsafe {
                // SAFETY: s passed the mapped-plausible gate; +0x10 (typeobj)
                // is within the descr's own allocation.
                std::ptr::read_unaligned((s + 0x10) as *const usize)
            })
            .filter(|t| *t > 0x1000)
            .unwrap_or(base + (ap_ce::numpy_image::pylong_arrtype()));
        if callable_static >= base && callable_static < base + 0x400000 {
            let w10 = unsafe { std::ptr::read_unaligned((callable_static + 0x10) as *const usize) };
            if w10 > 0x1000 {
                let slot = callable_static + 0x30;
                // SAFETY: slot is inside the mapped __DATA static band (the
                // image base gate above bounds it); the store mirrors the
                // fixup row's own intended mapping.
                let w30 = unsafe { std::ptr::read_unaligned(slot as *const usize) };
                let in_img = w30 >= base && w30 < base + 0x400000;
                let plausible_code = in_img && w30 & 0x7 == 0;
                if !plausible_code {
                    let stub = base + (ap_ce::numpy_image::object_arrtype_call()); // object_arrtype_call
                    unsafe {
                        std::ptr::write_unaligned(slot as *mut u64, stub as u64);
                    }
                    if trace {
                        eprintln!(
                            "[t5scalar] +0x30 seeded: {w30:#x} -> {stub:#x} (static={callable_static:#x}, +0x10={w10:#x})"
                        );
                    }
                } else if trace {
                    eprintln!(
                        "[t5scalar] +0x30 already plausible code: {w30:#x} (static={callable_static:#x})"
                    );
                }
            } else if trace {
                eprintln!(
                    "[t5scalar] +0x30 SKIP: static +0x10 not live ({w10:#x}) — stub would fault"
                );
            }
        }
    }
    let ld = base + (ap_ce::numpy_image::long_descr()); // the LONG_Descr static (nm ground truth)
                                                        // t5-scalar R26 — PREREQUISITE (b) LIVE DUMP + FACE (f), same seam.
                                                        //
                                                        // Prereq (b): read [PyArrayDescr_TypeFull+0x10] LIVE before trusting any
                                                        // transfer through it. FILE TRUTH (this round's file-bytes decode, corrected
                                                        // vs the R25 doc): the R25 doc's base+0x2f1510 target is WRONG — nm gives
                                                        // _PyArrayDescr_TypeFull = 0x301510 (0x2f1510 is a __DATA_CONST word the
                                                        // descr band OVERLAPS: the 0x78-stride overlap face from R14). The true
                                                        // static's file words: +0x0=0x50000c0000000 (immortal tag), +0x8=0x0,
                                                        // +0x10=0x0, +0x30=0x10254c (arraydescr_dealloc — REAL code). So the
                                                        // TypeFull+0x10 slot is FILE-ZERO: a br through it would fault. The R25
                                                        // doc's 0x3ce54 read was read from the WRONG (overlapped) address.
                                                        //
                                                        // Prereq (a) answered from the transfer-shape evidence (no lldb this
                                                        // round — lldb-under-debugserver open() stall, documented in the R26 doc):
                                                        // the scalar-ctor's `blr [x0+0x30]` with x0=LONG_Descr enters
                                                        // gentype_dealloc. In a 3.14 PyTypeObject +0x30 IS tp_dealloc — numpy is
                                                        // calling descr dealloc. numpy NEVER deallocates its own file-static
                                                        // descrs (word0 = the 0x50000c0000000 static-immortal tag): the DECREF
                                                        // that reached 0 on a descr numpy still owns can only come from OUR
                                                        // refcount path (ce_xdecref/drop_refcnt on a foreign-shaped block the
                                                        // is-faces don't classify, or a minted re-mint product sharing the descr
                                                        // identity). ROOT CAUSE CLASS: our refcount path, not numpy's own walk.
                                                        //
                                                        // FACE (f): repair [LONG_Descr+8] (the descr's ob_type word) when it is
                                                        // 0 or outside the image — target base+0x301510 (the nm-TRUE static the
                                                        // file fixup names: LONG_Descr's FILE +0x8 = 0x301510, read this round).
                                                        // CONTENT-CLASS gated + idempotent. NOTE the R25-doc premise that the
                                                        // live [LONG_Descr+8] is "the R12/R23 re-mint product" is FALSIFIED for
                                                        // THIS seed order: the descr-repair faces run before us and the trace
                                                        // below prints the live word every seam pass — evidence, not guesswork.
    unsafe {
        let w8 = std::ptr::read_unaligned((ld + 0x8) as *const usize);
        let w0 = std::ptr::read_unaligned(ld as *const usize);
        // Prereq (b) live word: nm-TRUE TypeFull at +0x301510, +0x10 at +0x301520.
        let tf10 = std::ptr::read_unaligned(
            (base + (ap_ce::numpy_image::descr_type_full() + 0x10)) as *const usize,
        );
        // t5-scalar R28 arm 1 — THE LIVE [LONG_Descr+0x30] WORD (never before
        // printed live; the file value is 0x8 — see fixup_audit: LONG_Descr+0x30
        // file word = 0x8, NOT the 0x10254c arraydescr_dealloc code word that
        // TypeFull+0x30 carries). Our wire faces only write +0x8/+0x3a8/+0x3c8,
        // so a live value that differs from the file 0x8 names a NEW writer.
        // Read the +0x30 words of BOTH the LONG_Descr static AND the
        // PyLongArrType_Type static (base+0x2f9828 — the callable at the
        // SCALAR-CTOR stop): R25's crash shape was `blr [x0+0x30]` with
        // x0 = the LONG-CLASS static; the crashing +0x30 may be either's.
        // R28 A/B: gated behind APX_CE_R28_DUMP so the read itself can be
        // excluded from a run (the read targets mapped statics, but the A/B
        // discipline requires the off-arm to exist).
        let r28_dump = std::env::var_os("APX_CE_R28_DUMP").is_some();
        if r28_dump {
            let w30 = std::ptr::read_unaligned((ld + 0x30) as *const usize);
            let arr_static = base + (ap_ce::numpy_image::pylong_arrtype());
            let arr_w30 = std::ptr::read_unaligned((arr_static + 0x30) as *const usize);
            eprintln!(
                "[t5scalar] R28 live +0x30: LONG_Descr+0x30={w30:#x} file=0x8 | PyLongArrType+0x30={arr_w30:#x} (statics ld={ld:#x} arr={arr_static:#x})"
            );
        }
        // t5-scalar R29 arm D — the +0x30 CALL-SHAPE DECODE, arr-static
        // slots at the seam: +0x8 (tp_name-adjacent), +0x10 (the slot
        // object_arrtype_call ldrs on entry), +0x30 (the live
        // gentype_dealloc writer = tp_dealloc in the 3.14 PyTypeObject
        // layout), +0x38 (the next type slot — the plan's second dump
        // word). Env-gated like R28 (APX_CE_R29_DUMP), reads only.
        if std::env::var_os("APX_CE_R29_DUMP").is_some() {
            let arr_static = base + (ap_ce::numpy_image::pylong_arrtype());
            let a8 = unsafe { std::ptr::read_unaligned((arr_static + 0x8) as *const usize) };
            let a10 = unsafe { std::ptr::read_unaligned((arr_static + 0x10) as *const usize) };
            let a30 = unsafe { std::ptr::read_unaligned((arr_static + 0x30) as *const usize) };
            let a38 = unsafe { std::ptr::read_unaligned((arr_static + 0x38) as *const usize) };
            eprintln!(
                "[t5scalar] R29 arr-static slots: +8={a8:#x} +0x10={a10:#x} +0x30={a30:#x} +0x38={a38:#x} (arr={arr_static:#x} base={base:#x})"
            );
        }
        if trace {
            eprintln!(
                "[t5scalar] LONG_Descr live: w0={w0:#x} ob_type(+8)={w8:#x} TypeFull+0x10={tf10:#x}"
            );
        }
        // t5-scalar R39 — THE GATE WIDEN + TypeFull TAIL WIRE (same-instant
        // lldb decode this round): Pack's SECOND hop (PyArray_Pack+188
        // `ldr x8,[x8,#0x30]`, x22 = the discover result = the LONG static
        // itself) walks [[LONG+8]+0x3c8]+0x30. The OLD gate treated an
        // ALIGNED HEAP ob_type word (numpy's live WRAPPED Int64 DTypeMeta —
        // exactly what dtypemeta_wrap's Py_SET_TYPE leaves there) as
        // implausible and OVERWROTE it with &PyArrayDescr_TypeFull, whose
        // +0x3c8 is 0 — Pack's second hop then loaded NULL and faulted at
        // +188 (the entire classified stop; the trace line "face(f):
        // descr ob_type repaired 0x… -> TypeFull" fired 3/3 right before
        // it). Widen: an aligned heap pointer IS numpy's product — keep it.
        let in_img = w8 >= base && w8 < base + 0x400000;
        let heap_meta = w8 > 0x10000 && w8 & 0x7 == 0 && !in_img;
        let plausible_type = in_img && w8 & 0x7 == 0;
        if !plausible_type && !heap_meta {
            let tf = base + (ap_ce::numpy_image::descr_type_full()); // nm-TRUE &PyArrayDescr_TypeFull
            std::ptr::write_unaligned((ld + 0x8) as *mut u64, tf as u64);
            // R39: TypeFull's +0x3c8 is 0 in the file and numpy never fills
            // it (the wrap targets the descr, not the base type) — wire the
            // walk shell so the second hop through THIS word stays live.
            let (wmeta, _) = ap_ce::state::numpy_walk_shells();
            let tfc8 = tf + 0x3c8;
            let cur = unsafe { std::ptr::read_unaligned(tfc8 as *const usize) };
            if cur == 0 && wmeta > 0x10000 {
                // SAFETY: tf+c8 inside numpy's mapped writable __DATA (the
                // static type band; the same store class as the R15 faces).
                unsafe {
                    std::ptr::write_unaligned(tfc8 as *mut u64, wmeta as u64);
                }
            }
            if trace {
                eprintln!(
                    "[t5scalar] face(f): descr ob_type repaired {w8:#x} -> {tf:#x} (TypeFull+0x10={tf10:#x}, +3c8 -> shell {wmeta:#x})"
                );
            }
        } else if trace && heap_meta {
            eprintln!(
                "[t5scalar] R39 face(f) widened: ob_type={w8:#x} heap wrapped-meta KEPT (in_img={in_img})"
            );
        }
    }
    // SAFETY: ld is numpy's mapped image; the read is the same chain the
    // R22 repair faces walk.
    let blk = unsafe { std::ptr::read_unaligned((ld + 0x3c8) as *const usize) };
    // The block is numpy's HEAP cast/slots product (out-of-image, like the
    // R22-repaired blocks); an in-image word is a static — leave it alone.
    // gh #448: the immortal-TAG class (0x5000_0000_0000_0000 top byte, the
    // static-immortal encoding) is NEVER a heap block — the class-A crash
    // was the gate accepting the tag word0 (aligned, out-of-image) and
    // reading [tag+0x38] as code. Decline before any deref.
    if blk <= 0x10000
        || blk & 0x7 != 0
        || (blk >> 56) == 0x5
        || blk >= 0x1000000000000
        || (blk >= base && blk < base + 0x400000)
    {
        return;
    }
    // SAFETY: blk passed the heap-shape gate; +0x38 is within numpy's own
    // allocation (the 0x3e8-byte dt_slots copy the wrap memcpy's — its
    // +0x38 slot is exactly what init_cast_info blr's).
    let w38 = unsafe { std::ptr::read_unaligned((blk + 0x38) as *const usize) };
    let w38_is_code = w38 >= base && w38 < base + 0x400000 && w38 & 0x3 == 0;
    if w38_is_code {
        return;
    }
    let default_guard = base + (ap_ce::numpy_image::fromspec_guard());
    // SAFETY: the store mirrors numpy's own FromSpec_int default
    // (d7588 stp x11/x9 — x11 = base+0xd8448) into the same slot;
    // idempotent via the code-shape gate above.
    unsafe {
        std::ptr::write_unaligned((blk + 0x38) as *mut u64, default_guard as u64);
    }
    if trace {
        eprintln!(
            "[t5scalar] cast-info +0x38 seeded: blk={blk:#x} {w38:#x} -> guard {default_guard:#x}"
        );
    }
    // t5-scalar R29 arm F — THE FAULT-PC CATCHER. The .ips stream is
    // crash-reporter-deduped/throttled this session (a poison run produced
    // NO new .ips within 60s), so the poison differential cannot be
    // attributed from .ips files alone. This in-runtime catcher prints the
    // faulting pc DIRECTLY from the machine context on the first SIGSEGV/
    // SIGBUS (sync fault) — no .ips needed. Installed at the last seam call
    // before Pack; signal-exit discipline: the handler prints ONE line and
    // restores SIG_DFL so the process still dies with its true signal
    // (rc unchanged from the baseline; nothing is masked).
    if std::env::var_os("APX_CE_R29_FAULTPC").is_some() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static INSTALLED: AtomicBool = AtomicBool::new(false);
        if !INSTALLED.swap(true, Ordering::SeqCst) {
            unsafe extern "C" {
                fn sigaction(
                    signum: i32,
                    act: *const libc::sigaction,
                    oldact: *mut libc::sigaction,
                ) -> i32;
            }
            // SAFETY: the closure is a plain extern "C" fn; the async-signal
            // work is a single write() of fixed-format lines (async-signal-
            // safe) plus one atomic swap. Layout ground truth: the host's
            // arm64 libc — uc_mcontext is a POINTER at uctx+0x30
            // (sys/_types/_ucontext.h); inside mcontext64: es.far @0x0,
            // es.esr @0x8, ss.x[i] @0x10+i*8, fp @0xF8, lr @0x100,
            // sp @0x108, pc @0x110. EMPIRICALLY PINNED on this host
            // (R30 mcprobe.c: deliberate SEGV, offsets verified first-hand;
            // the mcprobe's R29style cross-check showed the old fixed
            // 0xb8/0x150 windows read ucontext/stack words, NOT registers
            // — the R29 "pc=0x120001000" decode was misread stack garbage
            // shaped like a constant).
            unsafe extern "C" fn r29_fault_handler(
                signum: i32,
                _info: *mut libc::siginfo_t,
                uctx: *mut libc::c_void,
            ) {
                static CAUGHT: AtomicBool = AtomicBool::new(false);
                if !CAUGHT.swap(true, Ordering::SeqCst) {
                    // X0 FIRST (the R30 instrument-debt fix): capture the
                    // mcontext pointer and x0 before any other work so the
                    // handler prologue cannot shadow the faulting object
                    // word. fp/lr/sp/pc follow the pinned offsets above.
                    let mc = unsafe {
                        std::ptr::read_unaligned((uctx as *const u8).add(0x30) as *const u64)
                    };
                    let line_head = format!("[t5scalar] R30 FAULT: signum={signum} ");
                    unsafe {
                        libc::write(
                            2,
                            line_head.as_ptr() as *const libc::c_void,
                            line_head.len(),
                        );
                    }
                    if mc > 0x1000 {
                        let m = mc as *const u8;
                        let far = unsafe { std::ptr::read_unaligned(m.add(0x0) as *const u64) };
                        let esr = unsafe { std::ptr::read_unaligned(m.add(0x8) as *const u64) };
                        let x0 = unsafe { std::ptr::read_unaligned(m.add(0x10) as *const u64) };
                        let fp = unsafe { std::ptr::read_unaligned(m.add(0xF8) as *const u64) };
                        let lr = unsafe { std::ptr::read_unaligned(m.add(0x100) as *const u64) };
                        let sp = unsafe { std::ptr::read_unaligned(m.add(0x108) as *const u64) };
                        let pc = unsafe { std::ptr::read_unaligned(m.add(0x110) as *const u64) };
                        // gh #600 R116: dump the ARRAY-INDEX registers too —
                        // the generic_fastcall fault iterates [x27 + x8]
                        // (entry array + byte index); name the poisoned slot.
                        // arm64 ucontext64: uc_mcontext->ss is at +0x30 from
                        // uctx? The R30 face reads mc = [uctx+0x30] then far
                        // @mc+0 — the register AREA lives at mc+0x10 (x0) in
                        // 8-byte strides: x8 = mc+0x50, x27 = mc+0xE8.
                        let x8 = unsafe { std::ptr::read_unaligned(m.add(0x50) as *const u64) };
                        let x25 = unsafe { std::ptr::read_unaligned(m.add(0xD8) as *const u64) };
                        let x27 = unsafe { std::ptr::read_unaligned(m.add(0xE8) as *const u64) };
                        let msg = format!(
                            "[t5scalar] R30 MC: pc={pc:#x} far={far:#x} esr={esr:#x} x0={x0:#x} sp={sp:#x} lr={lr:#x} fp={fp:#x} x8={x8:#x} x25={x25:#x} x27={x27:#x}\n"
                        );
                        unsafe {
                            libc::write(2, msg.as_ptr() as *const libc::c_void, msg.len());
                        }
                        // gh #600 R68 — THE VICTIM-OBJECT MINT-TAG
                        // CLASSIFICATION (the R67 priced one-word fix): x0
                        // at the RwLock-band fault is the PayloadSlot INSIDE
                        // the victim CeObject (offset +0x10 by the CeObject
                        // layout), so x0-0x10 is the victim block base.
                        // Classify it against the mint registry (origin tag =
                        // WHICH producer minted the outer holder's victim)
                        // and dump the victim words [-0x8..+0x30] (refcnt,
                        // ob_type cell, the RwLock state word at +0x10, the
                        // payload words = the R67-named arg handles). All
                        // reads fault-free (apx_read_words); the registry
                        // lookups go through the published snapshot (no
                        // locks in the handler). One run names the outer
                        // lock holder.
                        if x0 > 0x10000 + 0x10 {
                            let victim = (x0 - 0x10) as u64;
                            let vtag = ap_ce::state::mint_snapshot_classify(victim as usize);
                            let vorigin = ap_ce::state::mint_origin_of(victim as usize);
                            let mut vw = [0u64; 6];
                            let mut vgot: u64 = 0;
                            let mut vok: i32 = 0;
                            unsafe extern "C" {
                                fn apx_read_words_r68(
                                    addr: u64,
                                    out: *mut u64,
                                    got: *mut u64,
                                    ok: *mut i32,
                                );
                            }
                            // Same shim symbol the R31 arm resolves (dlsym
                            // RTLD_DEFAULT); declared locally so the extern
                            // block stays out of the non-crash path.
                            let sym = unsafe {
                                libc::dlsym(
                                    libc::RTLD_DEFAULT,
                                    b"apx_read_words\0".as_ptr() as *const libc::c_char,
                                )
                            };
                            if !sym.is_null() {
                                let rw: unsafe extern "C" fn(u64, *mut u64, *mut u64, *mut i32) =
                                    unsafe { std::mem::transmute(sym) };
                                unsafe { rw(victim, vw.as_mut_ptr(), &mut vgot, &mut vok) };
                            }
                            let line = format!(
                                "[t5scalar] R68 VICTIM victim={victim:#x} mint={} origin={vorigin:?} words[0..6]: {}{:x} {:x} {:x} {:x} {:x} {:x}\n",
                                vtag.unwrap_or("UNREGISTERED"),
                                if vok == 1 { "" } else { "UNREADABLE " },
                                vw[0], vw[1], vw[2], vw[3], vw[4], vw[5]
                            );
                            unsafe {
                                libc::write(2, line.as_ptr() as *const libc::c_void, line.len());
                            }
                        }
                        // t5-scalar R31 — THE READ-GATED FAR-PAGE WORD DUMP
                        // + THE MINT-REGISTRY CLASSIFICATION. pc==far==heap
                        // (the R30 ground truth) means the blr target WORD
                        // is the heap VA itself: the crash pc's page holds
                        // the bytes numpy's walk jumped INTO. Read the 4
                        // words at the pc's page-aligned base through the
                        // shim's fault-free vm_read_overwrite (NEVER a raw
                        // deref — a second fault inside the handler would
                        // loop), then classify the address against the
                        // mint snapshot published at the seam. READ-GATED
                        // twice: (a) the address must be a plausible heap
                        // VA (nonzero, not image-static band, page
                        // aligned); (b) the read itself goes through
                        // apx_read_words (KERN_INVALID_ADDRESS answers 0,
                        // no fault loop).
                        {
                            static APX_READ_WORDS: std::sync::atomic::AtomicUsize =
                                std::sync::atomic::AtomicUsize::new(0);
                            // Resolve the shim symbol once via dlsym (the
                            // shim is linked into this binary; the handler
                            // resolves lazily so the extern block stays out
                            // of the non-crash path entirely).
                            let sym = APX_READ_WORDS.load(Ordering::SeqCst);
                            type ReadWordsFn =
                                unsafe extern "C" fn(u64, *mut u64, *mut u64, *mut i32);
                            let read_words: Option<ReadWordsFn> = if sym != 0 {
                                Some(unsafe { std::mem::transmute(sym) })
                            } else {
                                let name = b"apx_read_words\0";
                                unsafe {
                                    let h = libc::dlsym(
                                        libc::RTLD_DEFAULT,
                                        name.as_ptr() as *const libc::c_char,
                                    );
                                    if h.is_null() {
                                        None
                                    } else {
                                        APX_READ_WORDS.store(h as usize, Ordering::SeqCst);
                                        Some(std::mem::transmute(h))
                                    }
                                }
                            };
                            if let Some(read_words) = read_words {
                                // t5-scalar R31b: ALSO the words AT the pc
                                // (the 32-byte window containing it) — the
                                // page BASE words are allocator metadata;
                                // the transfer lands at pc itself, and the
                                // window around it names the target block's
                                // exact content class (code bytes? tag? junk
                                // data?).
                                let pcwin = pc & !0x1f;
                                let mut pw = [0u64; 4];
                                let mut pgot: u64 = 0;
                                let mut pok: i32 = 0;
                                unsafe { read_words(pcwin, pw.as_mut_ptr(), &mut pgot, &mut pok) };
                                // ALSO the preceding 32-byte window (pc may sit
                                // mid-block; the preceding words name the block
                                // start's content class) and the exact-match
                                // offset of pc relative to the registered mint.
                                let mut pw2 = [0u64; 4];
                                let mut pgot2: u64 = 0;
                                let mut pok2: i32 = 0;
                                unsafe {
                                    read_words(
                                        pcwin - 0x20,
                                        pw2.as_mut_ptr(),
                                        &mut pgot2,
                                        &mut pok2,
                                    )
                                };
                                let pcwin_line = if pok == 1 {
                                    format!(
                                        "[t5scalar] R31 PCWIN pc_window={pcwin:#x} words: {:x} {:x} {:x} {:x} prev: {}{:x} {:x} {:x} {:x}\n",
                                        pw[0], pw[1], pw[2], pw[3],
                                        if pok2 == 1 { "" } else { "UNREADABLE " },
                                        pw2[0], pw2[1], pw2[2], pw2[3]
                                    )
                                } else {
                                    format!(
                                        "[t5scalar] R31 PCWIN pc_window={pcwin:#x} UNREADABLE (got={pgot})\n"
                                    )
                                };
                                unsafe {
                                    libc::write(
                                        2,
                                        pcwin_line.as_ptr() as *const libc::c_void,
                                        pcwin_line.len(),
                                    );
                                }
                                let page = pc & !0xfff;
                                let mut words = [0u64; 4];
                                let mut got: u64 = 0;
                                let mut ok: i32 = 0;
                                unsafe { read_words(page, words.as_mut_ptr(), &mut got, &mut ok) };
                                if ok == 1 {
                                    let m1 = format!(
                                        "[t5scalar] R31 FARPAGE pc_page={page:#x} words: {:x} {:x} {:x} {:x}\n",
                                        words[0], words[1], words[2], words[3]
                                    );
                                    unsafe {
                                        libc::write(
                                            2,
                                            m1.as_ptr() as *const libc::c_void,
                                            m1.len(),
                                        );
                                    }
                                } else {
                                    let m1 = format!(
                                        "[t5scalar] R31 FARPAGE pc_page={page:#x} UNREADABLE (got={got})\n"
                                    );
                                    unsafe {
                                        libc::write(
                                            2,
                                            m1.as_ptr() as *const libc::c_void,
                                            m1.len(),
                                        );
                                    }
                                }
                                // THE CLASSIFICATION: the crash pc against
                                // the published mint snapshot (exact-match
                                // only — no locks, no guesses). Also the
                                // LIVE chain word AT the crash: x0 is the
                                // LONG_Descr static (R30 ground truth), so
                                // [x0+0x3c8] read through the shim names the
                                // descr-tail target in the exact crash
                                // instant (the seam dump can be stale — a
                                // later writer may re-point it before Pack).
                                let mut cls = String::new();
                                match ap_ce::state::mint_snapshot_classify(pc as usize) {
                                    Some(t) => {
                                        // t5-scalar R32 — THE LIVE-BYTES
                                        // CROSS-CHECK (the classification
                                        // catcher's lifetime tooth): a
                                        // registry hit now implies the
                                        // block is pinned for the process
                                        // lifetime (note_minted_tag / the
                                        // new_handle_sized deliberate leak),
                                        // so the hit should name LIVE bytes
                                        // of ours. Verify: word0 of a live
                                        // CeObject mint is the emulated
                                        // refcnt (small positive or the
                                        // immortal tag), NOT a foreign
                                        // control-block constant. A hit
                                        // whose word0 is not refcnt-class
                                        // is REPORTED as STALE — it can
                                        // only mean a pre-R32 binary or a
                                        // broken pin (audit signal, never
                                        // a silent misclassification).
                                        // t5-scalar R35 TIGHTEN: w0 < 0x1000
                                        // accepted 0x5 (the foreign
                                        // control-block shape). A real
                                        // new_handle mint answers word0 == 1
                                        // (ob_refcnt init); the tightened
                                        // gate is w0==1 || small nonzero ||
                                        // immortal-band — a foreign-shaped
                                        // resident can no longer re-classify
                                        // as "(live)" (an exact-snapshot hit
                                        // with foreign bytes = ADDRESS
                                        // COLLISION with a registered mint).
                                        let w0 =
                                            unsafe { std::ptr::read_unaligned(pc as *const u64) };
                                        let immortal_band = (w0 >> 56) == 0x5;
                                        let refcnt_class =
                                            w0 == 1 || (w0 > 0 && w0 < 0x100) || immortal_band;
                                        if refcnt_class {
                                            cls.push_str(&format!(" pc_class={t} (live)"));
                                        } else {
                                            cls.push_str(&format!(
                                                " pc_class={t}-STALE w0={w0:#x}"
                                            ));
                                        }
                                    }
                                    None => cls.push_str(" pc_class=UNREGISTERED"),
                                }
                                match ap_ce::state::mint_snapshot_classify(far as usize) {
                                    Some(t) => cls.push_str(&format!(" far_class={t}")),
                                    None => cls.push_str(" far_class=UNREGISTERED"),
                                }
                                // t5-scalar R34 ARM B — THE MINT-SHAPE AUDIT
                                // (priced step 2 of NEXT-T5-SCALAR-R33.md):
                                // when the pc names a LIVE minted block, dump
                                // its words [0x0..0x40] plus the origin's kind
                                // tag — decides whether the block is a
                                // descr-instance product some FFI consumer
                                // CASTS to a fn pointer, and WHICH producer
                                // minted it. Read-only: every word through
                                // read_words (the block is ours-live per the
                                // R32 pin, but the handler stays fully
                                // fault-free).
                                if let Some(tag34) =
                                    ap_ce::state::mint_snapshot_classify(pc as usize)
                                {
                                    if tag34.starts_with("minted") && pc > 0x10000 {
                                        let mut mw = [0u64; 8];
                                        let mut mgot: u64 = 0;
                                        let mut mok: i32 = 0;
                                        unsafe {
                                            read_words(
                                                pc as u64,
                                                mw.as_mut_ptr(),
                                                &mut mgot,
                                                &mut mok,
                                            )
                                        };
                                        let origin34 = ap_ce::state::mint_origin_of(pc as usize);
                                        let shape = if mok == 1 {
                                            format!(
                                                "[t5scalar] R34 MINTSHAPE pc_block origin={origin34:?} words: {:x} {:x} {:x} {:x} | {:x} {:x} {:x} {:x}\n",
                                                mw[0], mw[1], mw[2], mw[3],
                                                mw[4], mw[5], mw[6], mw[7]
                                            )
                                        } else {
                                            format!(
                                                "[t5scalar] R34 MINTSHAPE pc_block origin={origin34:?} UNREADABLE (got={mgot})\n"
                                            )
                                        };
                                        unsafe {
                                            libc::write(
                                                2,
                                                shape.as_ptr() as *const libc::c_void,
                                                shape.len(),
                                            );
                                        }
                                    }
                                }
                                // t5-scalar R37 ARM 1 — THE KIND-CELL
                                // IDENTIFICATION (priced step 1 of
                                // NEXT-T5-SCALAR-R36.md): the pc block's
                                // word1 IS the kind CELL address — resolve
                                // it through the full 33-cell reverse map
                                // (kind_cell_name, handler-safe: OnceLock
                                // build, no locks) and NAME the mint's
                                // kind. A FunRec/pycfunc-shaped kind names
                                // the mint numpy blr'd directly; an
                                // Opaque/Str kind narrows the producer set
                                // to the conversion mints. Read-only.
                                if let Some(tag37) =
                                    ap_ce::state::mint_snapshot_classify(pc as usize)
                                {
                                    if tag37.starts_with("minted") && pc > 0x10000 {
                                        let mut kw = [0u64; 2];
                                        let mut kgot: u64 = 0;
                                        let mut kok: i32 = 0;
                                        unsafe {
                                            read_words(
                                                pc as u64,
                                                kw.as_mut_ptr(),
                                                &mut kgot,
                                                &mut kok,
                                            )
                                        };
                                        if kok == 1 {
                                            let kname = ap_ce::state::kind_cell_name(kw[1]);
                                            let kline = format!(
                                                "[t5scalar] R37 KINDCELL pc_block word1={:#x} kind={kname}\n",
                                                kw[1]
                                            );
                                            unsafe {
                                                libc::write(
                                                    2,
                                                    kline.as_ptr() as *const libc::c_void,
                                                    kline.len(),
                                                );
                                            }
                                        }
                                    }
                                }
                                // [x0+0x3c8] at the crash (read-gated) + its
                                // class + its word0.
                                if x0 > 0x10000 {
                                    let mut chain = [0u64; 1];
                                    let mut cgot: u64 = 0;
                                    let mut cok: i32 = 0;
                                    unsafe {
                                        read_words(
                                            (x0 as u64).wrapping_add(0x3c8),
                                            chain.as_mut_ptr(),
                                            &mut cgot,
                                            &mut cok,
                                        )
                                    };
                                    if cok == 1 && chain[0] > 0x10000 {
                                        let ld_c8 = chain[0] as usize;
                                        let mut cw = [0u64; 4];
                                        let mut wgot: u64 = 0;
                                        let mut wok: i32 = 0;
                                        unsafe {
                                            read_words(
                                                ld_c8 as u64,
                                                cw.as_mut_ptr(),
                                                &mut wgot,
                                                &mut wok,
                                            )
                                        };
                                        let ccls = ap_ce::state::mint_snapshot_classify(ld_c8);
                                        let chain_line = format!(
                                            "[t5scalar] R31 CHAIN_AT_CRASH [x0+0x3c8]={ld_c8:#x} class={} w0..3: {}{:x} {:x} {:x} {:x}\n",
                                            ccls.unwrap_or("unregistered"),
                                            if wok == 1 { "" } else { "UNREADABLE " },
                                            cw[0], cw[1], cw[2], cw[3]
                                        );
                                        cls.push_str(&chain_line);
                                    } else {
                                        cls.push_str(&format!(
                                            "[t5scalar] R31 CHAIN_AT_CRASH [x0+0x3c8] unreadable (ok={cok} v={:#x})\n",
                                            if cok == 1 { chain[0] } else { 0 }
                                        ));
                                    }
                                }
                                cls.push('\n');
                                unsafe {
                                    libc::write(2, cls.as_ptr() as *const libc::c_void, cls.len());
                                }
                                // t5-scalar R33 — THE WIDENED CLASSIFIED SLOT-SCAN
                                // (priced in NEXT-T5-SCALAR-R32.md step 1): dump the
                                // FULL x0 tail [x0+0x0 .. x0+0x3e8] per-word AT the
                                // crash instant (in-handler, read-gated via
                                // apx_read_words — 32-byte windows, never a raw deref),
                                // each word classified:
                                //   (a) a mint-snapshot hit -> WHICH mint (its kind tag)
                                //   (b) in-image [base, base+0x400000) -> offset +
                                //       nearest known static symbol
                                //   (c) the immortal-band tag -> tag class
                                //   (d) small-int / zero / foreign -> raw
                                // THE GOAL: name WHICH slot of the LONG_Descr tail
                                // holds the blr-sourced word — the holder slot is the
                                // slot whose word EQUALS the crash pc. The scan is
                                // read-only; the handler still restores SIG_DFL and
                                // dies with the true signal (rc unchanged).
                                if x0 > 0x10000 {
                                    let base33 = ap_ce::state::numpy_image_base();
                                    let mut scan = String::from(
                                        "[t5scalar] R33 SLOTSCAN x0 tail (hits only):\n",
                                    );
                                    let mut win = [0u64; 4];
                                    let mut wgot: u64 = 0;
                                    let mut wok: i32 = 0;
                                    let mut unreadable = 0usize;
                                    // gh #600 R68: HITS-ONLY (same fence-40-line
                                    // reason as the STACKSCAN below). The scan
                                    // still names every pc-holding slot.
                                    for off in (0usize..0x3e8).step_by(32) {
                                        let addr = (x0 as u64).wrapping_add(off as u64);
                                        unsafe {
                                            read_words(addr, win.as_mut_ptr(), &mut wgot, &mut wok)
                                        };
                                        if wok != 1 {
                                            unreadable += 4;
                                            continue;
                                        }
                                        for k in 0..4usize {
                                            let o = off + k * 8;
                                            if o >= 0x3e8 {
                                                break;
                                            }
                                            let w = win[k];
                                            // gh #600 R68: HITS-ONLY (fence
                                            // 40-line window; the scan still
                                            // names every pc-holding slot).
                                            if w as u64 != pc {
                                                continue;
                                            }
                                            scan.push_str(&format!(
                                                "  +{o:#05x} {w:#018x} <== BLR-SOURCE (== pc)\n"
                                            ));
                                        }
                                    }
                                    let _ = unreadable;
                                    unsafe {
                                        libc::write(
                                            2,
                                            scan.as_ptr() as *const libc::c_void,
                                            scan.len(),
                                        );
                                    }
                                    // t5-scalar R33b — x0-tail MISS EXTENSION: the
                                    // first runs showed NO x0-tail slot equals pc
                                    // (the source is NOT in the LONG_Descr tail).
                                    // The GPR dump names heap descr blocks the
                                    // inner walk holds (w21/w22 — equal per-run,
                                    // the discover-desr receiver; w15 — near it).
                                    // Scan THEIR tails the same way: the holder
                                    // slot of the blr-sourced word lives in
                                    // whichever object a slot equals pc.
                                    for (ridx, lo, hi) in [
                                        (15usize, 0usize, 0x3e8usize),
                                        (21, 0, 0x3e8),
                                        (22, 0, 0x3e8),
                                    ] {
                                        let r = unsafe {
                                            std::ptr::read_unaligned(
                                                m.add(0x10 + ridx * 8) as *const u64
                                            )
                                        };
                                        if r <= 0x10000 || r == x0 as u64 {
                                            continue;
                                        }
                                        let mut s2 = format!(
                                            "[t5scalar] R33 SLOTSCAN w{ridx}={r:#x} tail:\n"
                                        );
                                        for off in (lo..hi).step_by(32) {
                                            let addr = r.wrapping_add(off as u64);
                                            unsafe {
                                                read_words(
                                                    addr,
                                                    win.as_mut_ptr(),
                                                    &mut wgot,
                                                    &mut wok,
                                                )
                                            };
                                            if wok != 1 {
                                                for k in 0..4 {
                                                    let o = off + k * 8;
                                                    if o >= hi {
                                                        break;
                                                    }
                                                    s2.push_str(&format!(
                                                        "  +{o:#05x} UNREADABLE\n"
                                                    ));
                                                }
                                                continue;
                                            }
                                            for k in 0..4usize {
                                                let o = off + k * 8;
                                                if o >= hi {
                                                    break;
                                                }
                                                let w = win[k];
                                                // gh #600 R68: HITS-ONLY (fence
                                                // 40-line window; the scan still
                                                // names every pc-holding slot).
                                                if w != pc {
                                                    continue;
                                                }
                                                s2.push_str(&format!(
                                                    "  +{o:#05x} {w:#018x} <== BLR-SOURCE (== pc)\n"
                                                ));
                                            }
                                        }
                                        unsafe {
                                            libc::write(
                                                2,
                                                s2.as_ptr() as *const libc::c_void,
                                                s2.len(),
                                            );
                                        }
                                    }
                                    // t5-scalar R33c — THE STACK SAVE-SLOT SCAN:
                                    // lr==pc==far in every run AND fp clobbered to a
                                    // heap data block (fp==w21==w22) — the shape of
                                    // an epilogue frame-restore (ldp fp, lr, [sp];
                                    // ret) whose saved-x30 slot carries a DATA word
                                    // (a LIVE minted block base). Scan the stack
                                    // frame window [sp-0x40 .. sp+0x400] per-word;
                                    // the slot whose word == pc IS the holder (a
                                    // caller save-slot), and its frame offset names
                                    // the restore pair to wire.
                                    let sp33 = sp;
                                    if sp33 > 0x10000 && (sp33 & 0xf) == 0 {
                                        // gh #600 R68: HITS-ONLY (the fence's
                                        // crash-report window keeps the LAST 40
                                        // stderr lines; the full per-word scan
                                        // (~34 lines) pushed the R30 MC / R68
                                        // VICTIM lines out of every captured
                                        // run). Non-holding slots are dropped;
                                        // the scan still names every
                                        // pc-holding slot + the frame offsets.
                                        let mut s3 = String::from(
                                            "[t5scalar] R33 STACKSCAN sp frame (hits only):\n",
                                        );
                                        let lo: u64 = sp33.wrapping_sub(0x40);
                                        let hi: u64 = sp33.wrapping_add(0x400);
                                        for off in ((lo..hi).step_by(32)) {
                                            unsafe {
                                                read_words(
                                                    off as u64,
                                                    win.as_mut_ptr(),
                                                    &mut wgot,
                                                    &mut wok,
                                                )
                                            };
                                            if wok != 1 {
                                                continue;
                                            }
                                            for k in 0..4usize {
                                                let a = off + (k as u64) * 8;
                                                if a >= hi {
                                                    break;
                                                }
                                                let w = win[k];
                                                if w != pc {
                                                    continue;
                                                }
                                                let rel = if a >= sp33 {
                                                    format!("sp+{:#x}", a - sp33)
                                                } else {
                                                    format!("sp-{:#x}", sp33 - a)
                                                };
                                                s3.push_str(&format!(
                                                    "  {rel} {w:#018x} <== SAVED-X30 SLOT (== pc)\n"
                                                ));
                                            }
                                        }
                                        unsafe {
                                            libc::write(
                                                2,
                                                s3.as_ptr() as *const libc::c_void,
                                                s3.len(),
                                            );
                                        }
                                    }
                                    // t5-scalar R35 ARM A — THE WALK-SHELL
                                    // ANSWER-PATH AUDIT AT THE CRASH (the
                                    // R35 priced primary; supersedes the R34
                                    // frame-chain as the decision evidence).
                                    // At the crash instant, classify the LIVE
                                    // [x0+0x3c8] word one more hop: if it is
                                    // the walk_meta shell, its word0 must be a
                                    // CODE pointer (base+0xd1038) — any other
                                    // value (a minted-block base, an
                                    // unaligned-tagged word) is THE answer-path
                                    // defect named at the transfer site itself,
                                    // in the exact same instant the blr took its
                                    // x8. Read-gated via read_words (never a
                                    // raw deref); read-only.
                                    if x0 > 0x10000 {
                                        let mut ans = [0u64; 1];
                                        let mut agot: u64 = 0;
                                        let mut aok: i32 = 0;
                                        unsafe {
                                            read_words(
                                                (x0 as u64).wrapping_add(0x3c8),
                                                ans.as_mut_ptr(),
                                                &mut agot,
                                                &mut aok,
                                            )
                                        };
                                        if aok == 1 && ans[0] > 0x10000 {
                                            let shell = ans[0] as u64;
                                            let mut sw = [0u64; 1];
                                            let mut sgot: u64 = 0;
                                            let mut sok: i32 = 0;
                                            unsafe {
                                                read_words(
                                                    shell,
                                                    sw.as_mut_ptr(),
                                                    &mut sgot,
                                                    &mut sok,
                                                )
                                            };
                                            let scls = ap_ce::state::mint_snapshot_classify(
                                                shell as usize,
                                            );
                                            let w0txt = if sok == 1 {
                                                format!("{:#x}", sw[0])
                                            } else {
                                                "UNREADABLE".to_string()
                                            };
                                            let w0cls = if sok == 1 {
                                                match ap_ce::state::mint_snapshot_classify(
                                                    sw[0] as usize,
                                                ) {
                                                    Some(t) => format!("mint:{}", t),
                                                    None => {
                                                        let b35 = ap_ce::state::numpy_image_base();
                                                        if b35 > 0x10000
                                                            && sw[0] as usize >= b35
                                                            && (sw[0] as usize) < b35 + 0x400000
                                                        {
                                                            format!(
                                                                "image+{:#x}",
                                                                sw[0] as usize - b35
                                                            )
                                                        } else if (sw[0] & 0x7) == 0x7 {
                                                            "unaligned-tagged".to_string()
                                                        } else if sw[0] < 0x1000 {
                                                            "small-int".to_string()
                                                        } else {
                                                            "foreign".to_string()
                                                        }
                                                    }
                                                }
                                            } else {
                                                "-".to_string()
                                            };
                                            // ALSO the live [pc-window +0x10] word:
                                            // the minted block's word1 (its CeObject
                                            // pointer) resolves the mint's OWNER.
                                            let pcwin35 = pc & !0x1f;
                                            let mut mw = [0u64; 2];
                                            let mut mgot35: u64 = 0;
                                            let mut mok35: i32 = 0;
                                            unsafe {
                                                read_words(
                                                    pcwin35,
                                                    mw.as_mut_ptr(),
                                                    &mut mgot35,
                                                    &mut mok35,
                                                )
                                            };
                                            let w1cls = if mok35 == 1
                                                && mw[1] > 0x10000
                                                && (mw[1] as usize)
                                                    != (mw[0] as usize).wrapping_add(8)
                                            {
                                                match ap_ce::state::mint_snapshot_classify(
                                                    mw[1] as usize,
                                                ) {
                                                    Some(t) => format!("mint:{}", t),
                                                    None => "unregistered".to_string(),
                                                }
                                            } else if mok35 == 1 {
                                                format!("adjacent(+8):{:#x}", mw[1])
                                            } else {
                                                "UNREADABLE".to_string()
                                            };
                                            let a35 = format!(
                                                "[t5scalar] R35 ANSWORD [x0+0x3c8]={shell:#x} class={} word0={w0txt} ({w0cls}) | pc_block word1={w1cls}\n",
                                                scls.unwrap_or("unregistered"),
                                            );
                                            unsafe {
                                                libc::write(
                                                    2,
                                                    a35.as_ptr() as *const libc::c_void,
                                                    a35.len(),
                                                );
                                            }
                                            // t5-scalar R35 ARM A2 — THE X23 TAIL
                                            // PROBE: the R34 decode names Pack's
                                            // x23 (Pack+0xb0: ldr x8,[x23,#0x3c8];
                                            // ldr x8,[x8]; blr x8). GPR ground
                                            // truth: x23 == x0 == LONG_Descr in the
                                            // dump — yet the blr target names a
                                            // minted block and [x0+0x3c8] reads the
                                            // healthy shell. Print the live x23
                                            // tail the SAME instant: [x23+0x3c8]
                                            // via the shim, classified. If it reads
                                            // a MINTED block whose word0 is
                                            // refcnt-class (5), the transfer is
                                            // [[minted+0x3c8]] with x23 = a MINTED
                                            // descr instance (our _PyObject_New
                                            // descr face whose +0x3c8 = the meta's
                                            // live dt_slots word — for the
                                            // scalar_type minted meta that word IS
                                            // the minted_meta base: the blr then
                                            // jumps to minted_meta+0 = the refcnt
                                            // bytes = exactly the observed pc/far).
                                            let x23 = unsafe {
                                                std::ptr::read_unaligned(
                                                    m.add(0x10 + 23 * 8) as *const u64
                                                )
                                            };
                                            if x23 > 0x10000 {
                                                let mut x23w = [0u64; 1];
                                                let mut x23got: u64 = 0;
                                                let mut x23ok: i32 = 0;
                                                unsafe {
                                                    read_words(
                                                        (x23 as u64).wrapping_add(0x3c8),
                                                        x23w.as_mut_ptr(),
                                                        &mut x23got,
                                                        &mut x23ok,
                                                    )
                                                };
                                                let x23line = if x23ok == 1 && x23w[0] > 0x10000 {
                                                    let tgt = x23w[0] as usize;
                                                    let mut tw = [0u64; 1];
                                                    let mut tgot: u64 = 0;
                                                    let mut tok: i32 = 0;
                                                    unsafe {
                                                        read_words(
                                                            tgt as u64,
                                                            tw.as_mut_ptr(),
                                                            &mut tgot,
                                                            &mut tok,
                                                        )
                                                    };
                                                    let tcls =
                                                        ap_ce::state::mint_snapshot_classify(tgt);
                                                    format!(
                                                        "[t5scalar] R35 X23TAIL x23={x23:#x} +3c8={tgt:#x} class={} w0={:#x} (refcnt-class={})\n",
                                                        tcls.unwrap_or("unregistered"),
                                                        if tok == 1 { tw[0] } else { 0 },
                                                        tok == 1 && tw[0] < 0x1000,
                                                    )
                                                } else {
                                                    format!(
                                                        "[t5scalar] R35 X23TAIL x23={x23:#x} +3c8 UNREADABLE-or-small (ok={x23ok} w={:#x})\n",
                                                        if x23ok == 1 { x23w[0] } else { 0 }
                                                    )
                                                };
                                                unsafe {
                                                    libc::write(
                                                        2,
                                                        x23line.as_ptr() as *const libc::c_void,
                                                        x23line.len(),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // Full GPR dump (x0..x28, es-relative @0x10): x0 IS
                        // the first word read (before any format work) so
                        // Pack's rejected-object pointer survives the
                        // handler prologue.
                        let mut buf = String::new();
                        // t5-scalar R34 ARM A — THE SAVE-SLOT PROVENANCE
                        // FRAME CHAIN (priced step 1 of NEXT-T5-SCALAR-R33.md):
                        // sweep the stack window [sp .. sp+0x2000] per-word
                        // (read-gated via read_words, fault-free); print every
                        // word that looks like a numpy-image CODE pointer.
                        // Those words are the return addresses of the foreign
                        // numpy/CPython frames above the faulting frame — the
                        // offline symbol-map pass resolves them into the call
                        // chain that carries our handle. Read-only.
                        let sp34 = sp;
                        if sp34 > 0x10000 && (sp34 & 0xf) == 0 {
                            let base34 = ap_ce::state::numpy_image_base();
                            // re-resolve the shim (this scope predates the
                            // read_words binding deeper in the handler).
                            let name34 = b"apx_read_words\0";
                            let h34 = unsafe {
                                libc::dlsym(
                                    libc::RTLD_DEFAULT,
                                    name34.as_ptr() as *const libc::c_char,
                                )
                            };
                            if base34 > 0x10000 && !h34.is_null() {
                                let read_words34: unsafe fn(u64, *mut u64, *mut u64, *mut i32) =
                                    unsafe { std::mem::transmute(h34) };
                                let mut fc = String::from(
                                    "[t5scalar] R34 FRAMECHAIN (numpy-image code words in [sp..sp+0x2000]):\n",
                                );
                                let mut fwin = [0u64; 4];
                                let mut fgot: u64 = 0;
                                let mut fok: i32 = 0;
                                let mut nimg: usize = 0;
                                let mut off: u64 = 0;
                                while off < 0x2000 {
                                    unsafe {
                                        read_words34(
                                            sp34.wrapping_add(off),
                                            fwin.as_mut_ptr(),
                                            &mut fgot,
                                            &mut fok,
                                        )
                                    };
                                    if fok == 1 {
                                        for k in 0..4usize {
                                            let w = fwin[k];
                                            let wa = w as usize;
                                            if wa >= base34 && wa < base34 + 0x400000 {
                                                nimg += 1;
                                                // gh #600 R68: bounded to the
                                                // first 8 hits (fence 40-line
                                                // window; the total count line
                                                // below still reports the full
                                                // extent).
                                                if nimg <= 8 {
                                                    fc.push_str(&format!(
                                                        "  sp+{off:#x} {w:#x} image+{:#x}\n",
                                                        wa - base34
                                                    ));
                                                }
                                            }
                                        }
                                    }
                                    off += 32;
                                }
                                fc.push_str(&format!("  ({nimg} image words total)\n"));
                                unsafe {
                                    libc::write(2, fc.as_ptr() as *const libc::c_void, fc.len());
                                }
                            }
                        }
                        // t5-scalar R36 ARM 1 - THE PC-BLOCK PROVENANCE
                        // (priced step 1 of NEXT-T5-SCALAR-R35.md): compare
                        // the crash pc against EVERY registered pylong mint
                        // block (exact hit / nearest neighbors). Decides
                        // whether the pc names OUR scalar mint or a foreign
                        // resident at a colliding address. Read-only.
                        {
                            let prov = ap_ce::exports_pyfunc::pylong_block_provenance(pc as usize);
                            let (below_m, above_m) =
                                ap_ce::state::mint_snapshot_neighbors(pc as usize)
                                    .unwrap_or((0, 0));
                            let prov = format!(
                                "{prov}  mint-neighborhood: below={below_m:#x} (pc-b={:#x}) above={above_m:#x} (b-pc={:#x})\n",
                                (pc as usize).saturating_sub(below_m),
                                above_m.saturating_sub(pc as usize)
                            );
                            let line = format!("[t5scalar] R36 PROVENANCE pc={pc:#x}\n{prov}");
                            unsafe {
                                libc::write(2, line.as_ptr() as *const libc::c_void, line.len());
                            }
                        }
                        // t5-scalar R37 ARM 3 - THE UNSCANNED-SLOT WALK
                        // (priced step 3 of NEXT-T5-SCALAR-R36.md): every
                        // holder word instrumented so far reads healthy at
                        // the crash — sweep the FULL faulting frame
                        // [sp .. sp+0x2000] per-word (read-gated via the
                        // shim, fault-free) and classify each word against
                        // the published mint snapshot; the slot whose value
                        // EQUALS the pc is the transfer source (one
                        // candidate by definition). Also prints the fp
                        // window the GPR names. Read-only.
                        if sp > 0x10000 && (sp & 0xf) == 0 {
                            let name37 = b"apx_read_words\0";
                            let h37 = unsafe {
                                libc::dlsym(
                                    libc::RTLD_DEFAULT,
                                    name37.as_ptr() as *const libc::c_char,
                                )
                            };
                            if !h37.is_null() {
                                let read_words37: unsafe fn(u64, *mut u64, *mut u64, *mut i32) =
                                    unsafe { std::mem::transmute(h37) };
                                let mut sw = String::from(
                                    "[t5scalar] R37 SLOTWALK (pc-holding slots in [sp..sp+0x2000]):\n",
                                );
                                let mut wwin = [0u64; 4];
                                let mut wgot: u64 = 0;
                                let mut wok: i32 = 0;
                                let mut woff: u64 = 0;
                                let mut nhits: usize = 0;
                                while woff < 0x2000 {
                                    unsafe {
                                        read_words37(
                                            sp.wrapping_add(woff),
                                            wwin.as_mut_ptr(),
                                            &mut wgot,
                                            &mut wok,
                                        )
                                    };
                                    if wok == 1 {
                                        for k in 0..4usize {
                                            let w = wwin[k];
                                            if w == pc as u64 {
                                                nhits += 1;
                                                sw.push_str(&format!(
                                                    "  sp+{:#x} == pc (TRANSFER-SOURCE SLOT)\n",
                                                    woff + (k as u64) * 8
                                                ));
                                            }
                                        }
                                    }
                                    woff += 32;
                                }
                                sw.push_str(&format!("  ({nhits} pc-holding slots)\n"));
                                unsafe {
                                    libc::write(2, sw.as_ptr() as *const libc::c_void, sw.len());
                                }
                            }
                        }
                        buf.push_str("[t5scalar] R30 GPR ");
                        for i in 0..29usize {
                            let v = unsafe {
                                std::ptr::read_unaligned(m.add(0x10 + i * 8) as *const u64)
                            };
                            buf.push_str(&format!("w{i}={v:#x} "));
                        }
                        buf.push('\n');
                        // R60: dump [x1] word0/+8 (the NewFromDescr_int descr chain head) —
                        // via the fault-free apx_read_words shim (dlsym-resolved, the same
                        // posture the R31b pc-window dump uses).
                        unsafe {
                            static APX_READ_WORDS_F: std::sync::atomic::AtomicUsize =
                                std::sync::atomic::AtomicUsize::new(0);
                            let x1 = std::ptr::read_unaligned(m.add(0x10 + 1 * 8) as *const u64);
                            let sym = APX_READ_WORDS_F.load(Ordering::SeqCst);
                            type ReadWordsFn2 =
                                unsafe extern "C" fn(u64, *mut u64, *mut u64, *mut i32);
                            let read_words2: Option<ReadWordsFn2> = if sym != 0 {
                                Some(std::mem::transmute(sym))
                            } else {
                                let name = b"apx_read_words\0";
                                let h = libc::dlsym(
                                    libc::RTLD_DEFAULT,
                                    name.as_ptr() as *const libc::c_char,
                                );
                                if h.is_null() {
                                    None
                                } else {
                                    APX_READ_WORDS_F.store(h as usize, Ordering::SeqCst);
                                    Some(std::mem::transmute(h))
                                }
                            };
                            if let Some(rw) = read_words2 {
                                let mut w = [0u64; 4];
                                let mut got = 0u64;
                                let mut ok = 0i32;
                                rw(x1, w.as_mut_ptr(), &mut got, &mut ok);
                                let buf2 = if ok == 1 && got >= 2 {
                                    format!(
                                        "[t5scalar] R60 descr x1={x1:#x} [x1]={:#x} [x1+8]={:#x}\n",
                                        w[0], w[1]
                                    )
                                } else {
                                    format!("[t5scalar] R60 descr x1={x1:#x} UNREADABLE\n")
                                };
                                libc::write(2, buf2.as_ptr() as *const libc::c_void, buf2.len());
                            }
                        }
                        unsafe {
                            libc::write(2, buf.as_ptr() as *const libc::c_void, buf.len());
                        }
                    } else {
                        let msg = format!(
                            "[t5scalar] R30 MC: uc_mcontext pointer implausible ({mc:#x}) — no register state\n"
                        );
                        unsafe {
                            libc::write(2, msg.as_ptr() as *const libc::c_void, msg.len());
                        }
                    }
                }
                // Restore the default disposition and re-raise: the process
                // dies with its true signal exactly as before.
                unsafe {
                    let mut sa: libc::sigaction = std::mem::zeroed();
                    sa.sa_sigaction = libc::SIG_DFL;
                    sigaction(signum, &sa, std::ptr::null_mut());
                    libc::kill(libc::getpid(), signum);
                }
            }
            let mut sa: libc::sigaction = unsafe { std::mem::zeroed() };
            sa.sa_sigaction = r29_fault_handler as usize;
            sa.sa_flags = libc::SA_SIGINFO;
            for s in [libc::SIGSEGV, libc::SIGBUS] {
                unsafe {
                    sigaction(s, &sa, std::ptr::null_mut());
                }
            }
            if trace {
                eprintln!("[t5scalar] R29 fault-pc catcher installed");
            }
        }
    }
}

/// The DType-class -> singleton-descr registry (t5-scalar follow-up, live
/// lldb-grounded 2026-12-06): the dtypemeta face records
/// (dtypemeta block -> singleton descr) when it answers a construct call;
/// the CLASS-VALUE call face reads it back. The identity chain is: the
/// dtypemeta arm's non-parametric singleton answer lets numpy's
/// use_new_as_default store the descr; but the class VALUE (a Type token
/// minted via to_value->from_value round-trip, whose identity does NOT
/// round-trip to the foreign dtypemeta block) gets CALLED by numpy's
/// default_descr path — the generic class-call face then minted an opaque
/// INSTANCE of the class and that instance reached PyArray_Pack as descr0
/// (w1 = PyType_Type cell, w3 = the class's tp_name tail write), whose
/// NULL C-fields crashed the setitem walk. When the callable is such a
/// Type token whose class name is a registered numpy DType class, answer
/// the ORIGINAL singleton descr instead.
/// (kept: the registry shape may serve future faces; currently the
/// class-VALUE call arm resolves through ap_ce::state::dtypemeta_class_block)
fn dtype_class_singleton_registry(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, usize>> {
    static T: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, usize>>> =
        std::sync::OnceLock::new();
    T.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// C ABI: (callable, args tuple, kwargs dict-or-NULL) -> result handle.
///
/// t5-scalar (gh #189 band, the identity-packing wall): the helper below
/// classifies a SCALAR-TYPE call — numpy's `np.int64(-1)` (the scalar type
/// PyLongArrType_Type, called via _PyObject_CallFunctionObjArgs from
/// _get_initial_from_ufunc identity packing) whose tp_new CPython answers
/// with a REAL numeric scalar. Our pre-arm face answered a `__value__`
/// UserInstance wrapper, which numpy's discover_dtype cannot classify, so
/// Pack fell through to the raw PyLong(-1) and numpy's own wraparound
/// range check fired OverflowError. The arm answers the raw numeric value
/// (from_value -> a real handle); numpy's own safe_pyint_setitem stays the
/// authority for genuinely out-of-bounds args (no added range check here).
unsafe fn scalar_type_ctor_value(
    callable: PyObjPtr,
    args: PyObjPtr,
) -> Option<Result<Value, CeHandle>> {
    use ap_obj::int::Int as ApInt;
    let trace = std::env::var_os("APX_CE_TRACE").is_some();
    // t5-scalar r11 (face (a) — the static-descr-tail wiring face, deferred):
    // the scalar-type call IS the ufunc identity pack's entry (numpy calls
    // &PyLongArrType_Type(-1) right before PyArray_Pack walks the descr). By
    // this moment every legacy wrap has registered its DTypeMeta and numpy's
    // early set_typeinfo walks are done — wire the statics' tails once. The
    // real-CPython init does these same stores at import; our image never
    // executes them (first-hand probe 2026-12-07: post-import tails
    // byte-identical to the file), so Pack blr's the file garbage. Idempotent
    // t5-scalar R14: EVERY identity-pack event re-runs the wire — the bulk
    // pass is once-per-process (state.rs WIRE_ONCE), but the LONG_Descr
    // repair arm re-asserts the correct slots word on every call. numpy's
    // late in-place legacy wrap clobbers LONG_Descr+0x3c8 per-ufunc during
    // InitOperators (R14 watchpoint ground truth); the repair must run on
    // the LAST event before the crashing Pack, so no once-guard here.
    ap_ce::state::wire_numpy_static_descr_tails();
    // t5-scalar R22: ALSO repair numpy's OWN wrapped heap blocks — the wire
    // re-asserts our shell at [LONG+0x3c8], but numpy's wrap re-installs
    // ITS block (word0 = the unaligned relocated label) between events; the
    // repair rewrites that block's word0 to the aligned discover ENTRY
    // (in-place heap store, exact-word gate). Runs every identity-pack
    // event (no once-guard) — the wrap fires per-ufunc during
    // InitOperators. The walk-band copies get the same repair below via
    // repair_all_numpy_descr_blocks.
    // R22 A/B: BOTH repairs disabled at this seam (repair_all regressed
    // strdtype 11/0 -> 8/3; A/B the LONG repair alone next).
    let _ = trace;
    if trace && !callable.is_null() {
        let ot = unsafe { std::ptr::read_unaligned((callable as usize + 0x8) as *const usize) };
        eprintln!(
            "[t5scalar] GATE0 callable={:#x} minted={} ob_type={ot:#x}",
            callable as usize,
            ap_ce::state::is_minted(callable as CeHandle)
        );
    }
    // The callable must be a FOREIGN static scalar type: an UNMINTED block
    // whose ob_type (@+0x8) is another foreign static type (the DType
    // class, e.g. numpy.dtypes.Int64DType), OR a MINTED Type token that
    // round-tripped the same class (numpy's PyLongArrType_Type symbol
    // resolves to our token; the identity-packing call
    // CallFunctionObjArgs(&PyLongArrType_Type, -1) arrives with callable =
    // the token). This is the exact shape of the PyLongArrType_Type
    // family — NOT a dtypemeta (whose ob_type is the "numpy._DTypeMeta"
    // metatype static), NOT any minted/foreign instance that merely
    // happens to be callable (those fail the scalar-family tp_name gate).
    if callable.is_null() {
        return None;
    }
    let minted_callable = ap_ce::state::is_minted(callable as CeHandle);
    let ob_type = unsafe { std::ptr::read_unaligned((callable as usize + 0x8) as *const usize) };
    if trace {
        eprintln!(
            "[t5scalar] GATE1 ob_type={ob_type:#x} minted={minted_callable}",
            minted_callable = minted_callable
        );
    }
    // TWO ground-truthed image shapes for the failing scalar-type call:
    //  (a) ob_type == the metatype static (tp_name "numpy._DTypeMeta") —
    //      the wrap face some images produce;
    //  (b) ob_type == 0 — the raw .so static's relocated ob_type word
    //      never wired on our image (ground-truthed 2026-12-06: GATE1
    //      ob_type=0x0 on the failing np.int64 call, 6x). For (b) the
    //      callable's own tp_name (@+0x18) is the scalar-family name
    //      ("numpy.int64"/"numpy.float64"… — CPython-image measured).
    //  (c) MINTED Type token (ob_type = the PyType_Type cell; the token's
    //      own tp_name @+0x18 is the scalar-family name
    //      "numpy.dtypes.Int64DType" — the round-tripped class). Gate on
    //      the token's own tp_name.
    let is_scalar_family = |n: &str| {
        n.starts_with("numpy.")
            && (n.contains("int")
                || n.contains("float")
                || n.contains("bool")
                || n.contains("long")
                || n.contains("half"))
    };
    if minted_callable {
        // Token face: the scalar-construction arm answers the raw value
        // (never a layout block — the token is a runtime mint).
        match ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle) {
            Some(n) if is_scalar_family(&n) => {
                // Build the arg list; EXACTLY ONE numeric scalar arg.
                let arg_handles: Vec<CeHandle> =
                    if !args.is_null() && ap_ce::state::is_minted(args as CeHandle) {
                        ap_ce::exports_pyfunc::tuple_payload_handles(args as CeHandle)
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                if arg_handles.len() != 1 {
                    return None;
                }
                let Some(v) = ap_ce::value_conv::to_value(arg_handles[0]) else {
                    return None;
                };
                if !matches!(v, Value::Int(_) | Value::Float(_) | Value::Bool(_)) {
                    return None;
                }
                if trace {
                    eprintln!("[t5scalar] TOKEN-SCALAR name={n:?}");
                }
                return Some(Ok(match v {
                    Value::Bool(b) => Value::Int(ap_obj::int::Int::from_i64(if b { 1 } else { 0 })),
                    other => other,
                }));
            }
            _ => return None,
        }
    }
    if ob_type >= 0x1000 {
        match ap_ce::exports_pyfunc::foreign_type_name(ob_type as CeHandle) {
            Some(n) if n == "numpy._DTypeMeta" => {}
            other => {
                if trace {
                    eprintln!(
                        "[t5scalar] DIAG callable={:#x} ob_type={ob_type:#x} tp_name={other:?} (early-out)",
                        callable as usize
                    );
                }
                return None;
            }
        }
    } else if ob_type != 0 {
        return None;
    } else {
        match ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle) {
            Some(n)
                if n.starts_with("numpy.")
                    && (n.contains("int")
                        || n.contains("float")
                        || n.contains("bool")
                        || n.contains("long")
                        || n.contains("half")) => {}
            other => {
                if trace {
                    eprintln!(
                        "[t5scalar] DIAG callable={:#x} tp_name={other:?} NOT-SCALAR-FAMILY (early-out)",
                        callable as usize
                    );
                }
                return None;
            }
        }
    }
    // The scalar_type back-pointer (@0x3B8, header-grounded) and the
    // singleton descr's typeobj word were probed as candidate faces —
    // ground-truthed 2026-12-06 on the LIVE runtime image both read 0 at
    // the failing call (numpy fills scalar_type later in the wrap; the
    // singleton descr is only wired post-registration). The GATE that
    // uniquely identifies this call on our image (and never fires on the
    // CPython image, where np.int64.ob_type is PyType_Type — measured):
    // ob_type's tp_name == "numpy._DTypeMeta" (matched above) — the
    // callable IS the scalar type of the wrapped DType class, because
    // numpy's dtypemeta_wrap sets the scalar type's ob_type word to the
    // class dtypemeta during legacy wrap registration on our runtime
    // (ground truth: trace callable=0x…828, ob_type=…468 tp_name
    // "numpy._DTypeMeta"). Combined with the ONE-NUMERIC-ARG shape and
    // the NUMERIC|!PARAMETRIC flag gate below, only the identity-packing
    // scalar-type call reaches the construction arm.
    // The call must carry EXACTLY ONE numeric scalar argument (the
    // identity-packing shape: CallFunctionObjArgs(type, -1, NULL)); a
    // non-tuple args degrades to "no args" (the property-path posture).
    let arg_handles: Vec<CeHandle> = if !args.is_null() && ap_ce::state::is_minted(args as CeHandle)
    {
        ap_ce::exports_pyfunc::tuple_payload_handles(args as CeHandle).unwrap_or_default()
    } else {
        Vec::new()
    };
    if trace {
        eprintln!(
            "[t5scalar] GATE2 args_null={} args_minted={} n={}",
            args.is_null(),
            !args.is_null() && ap_ce::state::is_minted(args as CeHandle),
            arg_handles.len()
        );
    }
    if arg_handles.len() != 1 {
        return None;
    }
    let Some(v) = ap_ce::value_conv::to_value(arg_handles[0]) else {
        if trace {
            eprintln!("[t5scalar] GATE3 to_value=None");
        }
        return None;
    };
    if trace {
        eprintln!("[t5scalar] GATE3 v={:?}", v.type_name());
    }
    // The arg itself must be a runtime numeric scalar (a handle minted
    // from a Value::Int/Float/Bool — e.g. the PyLong(-1) identity).
    if !matches!(v, Value::Int(_) | Value::Float(_) | Value::Bool(_)) {
        return None;
    }
    // The dtypemeta NUMERIC|!PARAMETRIC gate: only meaningful on the
    // metatype face (shape (a)); shape (b) (ob_type == 0, the raw .so
    // static) has no dtypemeta word to read — the ob_type read above IS
    // the zero word, so a 0x3C0 load would fault at 0x3c0 (ground-
    // truthed: EXC_BAD_ACCESS address=0x3c0). Shape (b) is already
    // identified by the numpy.-scalar-family tp_name gate; shape (a)
    // keeps the PARAMETRIC plausibility guard (header-grounded
    // NPY_DT_PARAMETRIC = 1<<2, numpy 2.4.3 dtype_api.h:374).
    if ob_type >= 0x1000 {
        const OFF_FLAGS: usize = 0x3C0;
        let flags_word =
            unsafe { std::ptr::read_unaligned((ob_type as usize + OFF_FLAGS) as *const u64) };
        const NPY_DT_PARAMETRIC: u64 = 1 << 2;
        if flags_word & NPY_DT_PARAMETRIC != 0 {
            return None;
        }
    }
    // Byte-exactness (numpy-2.4.3-source grounded, this session's
    // CORRECTION to the inherited design): CPython's np.int64(-1) is a
    // PyLongScalarObject whose ob_type IS PyLongArrType_Type — numpy's
    // registered scalar type for the Int64 DType. PyArray_Pack's
    // discover_dtype_from_pyobject classifies it via that registration ->
    // tmp_descr = Int64 -> setitem(-1) clean -> npy_cast_raw_scalar_item
    // low-byte truncation (the -1 -> all-ones identity semantics). The
    // mint below carries ob_type = THE SCALAR TYPE BLOCK (the callable we
    // intercepted) — NOT the PyLong_Type cell: a plain-PyLong ob_type
    // would classify as int (python_builtins_are_known_scalar_types),
    // pin discovery to the fixed UNSIGNED descr and route to
    // UBYTE_safe_pyint_setitem -> OverflowError (the inherited mint's
    // wall, root-caused live: GATE0/GATE1 mint -> "Python integer -1 out
    // of bounds" 3/3). The identity values only ever reach this face as
    // -1/0/1 (the bitwise-identity set); the block ALSO carries a
    // registered CeObject payload so every runtime face (to_value,
    // PyNumber_Long) reads the same value.
    let scalar = match v {
        Value::Bool(b) => Value::Int(ApInt::from_i64(if b { 1 } else { 0 })),
        other => other,
    };
    // (moved-value note: `scalar` owns the converted arg value; the arms
    // below re-borrow by ref — no second move.)

    // t5-scalar round 5 (live-lldb grounded 2026-12-06, second crash face):
    // the layout-block mint is DEAD. CPython's np.int64(-1) scalar is a
    // 4-word PyLongScalarObject (0x00 refcnt / 0x08 type / 0x10 obval /
    // 0x18 data) — our 0x18-word block mint overwrote that word with the
    // co-allocated CeObject pointer, so numpy's own setitem
    // (LONG->UBYTE cast chain, obval read at +0x10 is fine but the LONG
    // setitem family reads a second word) dereferenced garbage
    // (EXC_BAD_ACCESS at 0x50000c0000000 = the ob_refcnt tag read as a
    // pointer). CPython-ground truth: PyArray_Pack discovers a PLAIN
    // PyLong(-1) (python_builtins_is_known_scalar_type) to the SIGNED
    // Int64 descr and casts to UBYTE by low-byte truncation — the SAME
    // 0xFF bytes, no scalar-type ob_type needed. The raw from_value mint
    // is a real runtime PyLong handle whose C layout the setitem family
    // reads correctly. The identity set only ever feeds -1/0/1 here;
    // genuinely out-of-bounds args keep numpy's own OverflowError.
    // (The layout-mint face stays below, unreached, for provenance.)
    // t5-scalar round 9 (the ufunc type_descrs registration-order mirror,
    // 2026-12-06): CPython's get_initial_from_ufunc converts the identity
    // through PyObject_CallFunctionObjArgs(&PyLongArrType_Type, identity) —
    // a REAL np.int64 scalar whose ob_type IS the SIGNED Int64 scalar type,
    // which is what makes numpy's discover_descr_from_pyobject map the
    // value to the SIGNED Int64 descr before the (descr0=UBYTE) pack-cast
    // (0xFF low byte — the bitwise-identity semantics). Our previous raw
    // plain-PyLong answer classified as plain `int` instead, and the
    // fixed-unsigned UBYTE descr's own safe_pyint range check then rejected
    // the -1 with OverflowError ("Python integer -1 out of bounds") — the
    // classified registration-face wall. Mirror CPython: for the identity
    // set (-1/0/1) answer a PyLongScalarObject-shaped LAYOUT BLOCK whose
    // ob_type @0x8 is the SIGNED scalar type (the singleton descr's
    // typeobj word of the REGISTERED Int64 DType — the same live memory
    // CPython's np.int64 class points at), the payload words carrying the
    // value. to_value reads the block back through the pylong-block
    // registry (the Int payload CeObject co-allocated past the 4-word
    // window — the R5 pointer-in-data-word crash face stays structurally
    // fixed). Genuinely out-of-bounds args (non-identity set) keep the raw
    // mint so numpy's own safe_pyint authority still answers OverflowError.
    if let Value::Int(ref i) = scalar {
        if let Some(n) = i.to_i64() {
            if (-1..=1).contains(&n) {
                // t5-scalar R23 — THE CAST-INFO +0x38 SEED (the
                // init_cast_info+0x73c classified stop's face). Runs at the
                // identity-pack seam, AFTER the repairs above have brought
                // [LONG+0x3c8] to a live heap block. See the helper's
                // disassembly-ground-truth comment.
                seed_cast_info_loop_slot(trace);
                // t5-scalar R31 — THE LONG-TAIL WALK AUDIT + THE MINT
                // SNAPSHOT PUBLISH (env-gated APX_CE_R31_WALK, reads only,
                // same run as the catcher): publish the classification
                // snapshot FIRST (so a crash in THIS event classifies),
                // then dump the live [LONG_Descr+0x3c8] -> [blk] ->
                // [+0x0/+0x8/+0x38] chain AT THE SEAM. The R30 ground truth
                // (x0 = the LONG_Descr static, pc==far==heap) makes the
                // crash pc a word reachable FROM this chain: matching the
                // dumped chain words against the per-run crash pc (same
                // process, same run) names the blr source word.
                if std::env::var_os("APX_CE_R31_WALK").is_some() {
                    let base = ap_ce::state::numpy_image_base();
                    if base > 0x10000 && base & 0xfff == 0 {
                        ap_ce::state::publish_mint_snapshot(trace);
                        let ld = base + (ap_ce::numpy_image::long_descr());
                        // SAFETY: ld is numpy's mapped image (the same read
                        // every repair face performs at this seam).
                        let blk = unsafe { std::ptr::read_unaligned((ld + 0x3c8) as *const usize) };
                        let mut line = format!(
                            "[t5scalar] R31 WALK seam: base={base:#x} ld={ld:#x} ld_c8={blk:#x}"
                        );
                        if blk > 0x10000 && blk & 0x7 == 0 {
                            // SAFETY: blk passed the heap-shape gate (the
                            // same gate seed_cast_info_loop_slot applies).
                            let w0 = unsafe { std::ptr::read_unaligned(blk as *const usize) };
                            let w8 =
                                unsafe { std::ptr::read_unaligned((blk + 0x8) as *const usize) };
                            let w38 =
                                unsafe { std::ptr::read_unaligned((blk + 0x38) as *const usize) };
                            let w3a8 =
                                unsafe { std::ptr::read_unaligned((blk + 0x3a8) as *const usize) };
                            let _ = w3a8;
                            line.push_str(&format!(
                                " blk_w0={w0:#x} blk_w8={w8:#x} blk_w38={w38:#x}"
                            ));
                            // Name each chain word against the registry.
                            for (label, w) in [("blk", blk), ("w0", w0), ("w8", w8), ("w38", w38)] {
                                let c = match ap_ce::state::mint_snapshot_classify(w) {
                                    Some(t) => t,
                                    None => "unregistered",
                                };
                                line.push_str(&format!(" {label}_class={c}"));
                            }
                        }
                        eprintln!("{line}");
                    }
                }
                // t5-scalar R37 ARM 2 — THE MINT-PRODUCER CENSUS (env-gated
                // APX_CE_R36_MINTTRACE, the same gate as the mint pin):
                // drain the per-mint origin tags recorded since the last
                // identity-pack seam event and print the TAIL (the newest
                // mints). The pc's producer falls out by comparing the
                // crash pc against these addresses (the handler-side
                // PROVENANCE/KINDCELL lines carry the pc; this line carries
                // the producer tag per address).
                if std::env::var_os("APX_CE_R36_MINTTRACE").is_some() {
                    let pairs = ap_ce::state::mint_census_drain();
                    if !pairs.is_empty() {
                        // R37 instrument refinement: the pc mint may mint
                        // AFTER this seam drain (it does — the R36 pin fires
                        // post-drain), so the census covers the PRECEDING
                        // window. Print the TAIL only when small; when the
                        // window saturated, ALSO print any pair within
                        // 0x100000 of a probe: none (the producer answers
                        // by elimination instead).
                        let tail = pairs.len().saturating_sub(24);
                        let mut c = String::from(&format!(
                            "[t5scalar] R37 CENSUS {} mints since last seam (tail):\n",
                            pairs.len()
                        ));
                        for (a, t) in pairs[tail..].iter() {
                            c.push_str(&format!("  {a:#x} {t}\n"));
                        }
                        eprintln!("{c}");
                    }
                }
                // The SIGNED scalar type word: the registered Int64
                // dtypemeta block's singleton descr (tail @0x3A8), whose
                // typeobj @+0x10 IS numpy's PyLongArrType_Type static —
                // exactly what CPython's np.int64 scalar carries in ob_type.
                // t5-scalar R12: capture the singleton itself — the
                // LONG_Descr static (base+0x2f5218) — to anchor the
                // __common cache at this guaranteed-reached point.
                let int64_singleton =
                    ap_ce::state::dtypemeta_class_block("numpy.dtypes.Int64DType").and_then(|b| {
                        let s = unsafe { std::ptr::read_unaligned((b + 0x3A8) as *const usize) };
                        (s > 0x1000).then_some(s)
                    });
                let signed_type = int64_singleton
                    .map(|s| unsafe { std::ptr::read_unaligned((s + 0x10) as *const usize) })
                    .filter(|t| *t > 0x1000);
                // t5-scalar R35 — THE SCALAR-STATIC DT_SLOTS MIRROR FACE (the
                // answer-path face, priced step 3 of NEXT-T5-SCALAR-R34.md).
                // GROUND TRUTH (this round's instruments, 3/3 release): the
                // crash transfer IS [[x23+0x3c8]] with x23 == x0 ==
                // LONG_Descr (the R35 X23TAIL line names it live: +0x3c8 =
                // walk_meta_shell, word0 = discover, refcnt-class=false) and
                // [x0+0x3c8] reads the SAME healthy shell in the same
                // instant — the walk-shell answer path is HEALTHY. The
                // minted_new_handle block under the pc carries words
                // {5, heap-ptr, 0, 0xffffffffffffff00}: an ob_refcnt=5
                // CeObject whose word1 is an unregistered heap pointer and
                // whose word3 is 0xff..00 — NOT the walk shell's shape and
                // NOT any face this layer writes. The ONLY identity-pack
                // actor whose product still reaches Pack unwalked is the
                // SIGNED-SCALAR static (scalar_type == the PyLongArrType_Type
                // static, base+0x2f9828): its file dt_slots (+0x3c8) is 0x0
                // (file-verified this round) — real numpy fills it in its own
                // legacy wrap, which never runs on our image. The R9 face
                // minted the scalar block with ob_type = THAT static, so
                // Pack's Py_GenericArrType-typed pass dereferences the
                // static's dead +0x3c8 chain and lands on adjacent heap
                // garbage (the minted-block-address transfer R31-R34
                // classified). THE FACE (mirror of the R16 walk shells,
                // content-gated): when the scalar_type static's +0x3c8 is
                // dead (0 or in-image static), mirror the walk_meta shell
                // into it — word0 = discover (code, blr-safe), +0x8 =
                // metatype static, +0x3c8 = walk_slots, +0x30 = real setitem,
                // +0x3a8 = the LONG singleton — the exact dtypemeta-shaped
                // answer every descr walk (Pack's two-hop transfer, the
                // lazy-dict walk, the setitem hop) requires. The shell is
                // process-lifetime and shared; the store is in numpy's own
                // mapped __DATA (writable, the same page class every repair
                // face writes); idempotent (the dead-gate never rewrites a
                // word numpy itself filled).
                if let Some(st) = signed_type {
                    let st_tail = st + 0x3c8;
                    // SAFETY: st is numpy's mapped static (the same word the
                    // R9 face reads its typeobj from); the plausibility gate
                    // below classifies the live content before any store.
                    let cur = unsafe { std::ptr::read_unaligned(st_tail as *const usize) };
                    let base_now = ap_ce::state::numpy_image_base();
                    let (wmeta, wslots) = ap_ce::state::numpy_walk_shells();
                    // t5-scalar R35 (instrument-decode correction, this
                    // round): the static's +0x3c8 live word is
                    // base+0x932f4 — a MID-INSTRUCTION __TEXT address
                    // (file word 0xa9017bfda9be4ff4 = stp/ldp prologue
                    // bytes, read straddling the instruction stream). A
                    // data walk through it reads instruction bytes as
                    // object words — the same corruption shape the R21
                    // file-byte decode named. The dead-gate therefore
                    // accepts any word that is not the shell (the walk
                    // shell is the only content that serves both walks),
                    // and the preserved branch reports when numpy itself
                    // already owns the word (code-gated: an in-image
                    // ALIGNED word is treated as a numpy product and
                    // kept).
                    let numpy_owned = base_now > 0x10000
                        && cur >= base_now
                        && cur < base_now + 0x400000
                        && cur & 0x7 == 0;
                    if !numpy_owned && wmeta > 0x10000 {
                        // SAFETY: st_tail is inside numpy's mapped writable
                        // __DATA (the static band the R25/R26 repair faces
                        // already store into); the mirror target is the
                        // process-lifetime walk shell.
                        unsafe {
                            std::ptr::write_unaligned(st_tail as *mut u64, wmeta as u64);
                        }
                        if trace {
                            eprintln!(
                                "[t5scalar] R35 scalar-static dt_slots mirrored: st={st:#x} +3c8 {cur:#x} -> walk_meta {wmeta:#x} (slots={wslots:#x})"
                            );
                        }
                    } else if trace {
                        eprintln!(
                            "[t5scalar] R35 scalar-static dt_slots preserved: st={st:#x} +3c8={cur:#x} (numpy-owned={numpy_owned} wmeta={wmeta:#x})"
                        );
                    }
                }
                // THE R12 ANCHOR (fires exactly when the signed-block face
                // is live = the identity-pack band, pre-Pack): write the
                // identity-stable dict block into numpy's __common cache
                // word BEFORE the mint's answer reaches discover.
                if let Some(s) = int64_singleton {
                    ap_ce::state::anchor_numpy_common_cache_from_singleton(s, trace);
                }
                let scalar_type = match signed_type {
                    Some(t) => t,
                    // No registered Int64 dtypemeta yet (an early wrap's
                    // identity call): keep the raw mint (the R5 face —
                    // numpy's own safe_pyint stays the authority) rather
                    // than a block whose ob_type is a raw .so static (the
                    // R7 stale-registry crash face — ground-truthed
                    // 2026-12-06: the static ob_type word is 0 and
                    // discover's subtype walk reads the stale __common
                    // cache => EXC_BAD_ACCESS 0x50000c0000000).
                    None => {
                        if trace {
                            eprintln!("[t5scalar] SCALAR-CTOR signed-block SKIP (no Int64 dtypemeta) n={n}");
                        }
                        // t5-scalar R12 (the lookup-miss wire face): when
                        // the Int64 meta is NOT registered but numpy IS in
                        // the identity-pack band (this very call), the
                        // scalar type came through the raw-static shape —
                        // derive the image base from the CALLABLE itself
                        // (the PyLongArrType_Type static, base+0x2f9828)
                        // and anchor the __common cache + wire the LONG
                        // static tail from the callable's meta word
                        // ([static+0x8] = the wrap's Py_SET_TYPE product —
                        // the Int64 DTypeMeta when numpy wired it).
                        if !minted_callable && ob_type == 0 && callable as usize > 0x10000 {
                            // R13: seed the image base from the R9-grounded
                            // symbol (PyLongArrType_Type = base+0x2f9828)
                            // so the post-exec fallback tail wire can run
                            // even when the Int64 registry lookup misses.
                            // R13 GATE RULING: do NOT call
                            // anchor_numpy_common_cache here — its LONG
                            // tail wire writes [LONG+0x3c8] = a MINTED
                            // heap block (word0 = the immortal tag),
                            // OVERWRITING the pre-exec wire's
                            // _pylongdtype_slots pointer and re-creating
                            // the Pack blr-through-tag crash (R13 lldb
                            // ground truth: Pack-entry +0x3c8 = minted
                            // block after this call). The cache anchor +
                            // tail wire ran at exec entry (pre-PyInit).
                            ap_ce::state::set_numpy_image_base(
                                (callable as usize)
                                    .saturating_sub((ap_ce::numpy_image::pylong_arrtype())),
                            );
                        }
                        return Some(Ok(scalar));
                    }
                };
                if trace {
                    eprintln!("[t5scalar] SCALAR-CTOR signed-block n={n} type={scalar_type:#x}");
                }
                let h = mint_pylong_layout_block(scalar_type, n);
                if !h.is_null() {
                    // t5-scalar R29 arm E — THE MINTED-BLOCK DUMP at the
                    // stop pass (env-gated APX_CE_R29_DUMP, reads only):
                    // the plan's [mint+0x0..0x40] dump — word0 (the immortal
                    // tag), ob_type (the arr static), obval, and the first
                    // CeObject words. Establishes exactly what Pack is fed
                    // the instruction before the SIGSEGV.
                    if std::env::var_os("APX_CE_R29_DUMP").is_some() {
                        let mp = h as *const u64;
                        let words: Vec<String> = (0..8)
                            .map(|i| {
                                format!("{:#x}", unsafe { std::ptr::read_unaligned(mp.add(i)) })
                            })
                            .collect();
                        eprintln!(
                            "[t5scalar] R29 mint block {:#x} [0x0..0x40]: {}",
                            h as usize,
                            words.join(" ")
                        );
                    }
                    // t5-scalar R29 arm P — THE WORD0-POISON DIFFERENTIAL
                    // (env-gated APX_CE_R29_POISON, a WRITE arm): overwrite
                    // the mint's word0 immortal tag (0x50000c0000000) with
                    // a ONE-HEX-DIGIT-OFF value (0x50000b0000000). The
                    // crash .ips faults at pc=0x50000c0000000 — exactly the
                    // tag value. If the poisoned run faults at pc shifted
                    // WITH the poison, the descr/mint word0 IS the pc
                    // (Pack consumes word0 as a code word — the
                    // word0-tag-as-pc shape); if the fault is unchanged
                    // (same pc / same stop), the pc comes from elsewhere
                    // and the +0x30 call-slot shape stands. One digit off
                    // keeps every shape-class property (immortal-band
                    // value, nonzero, same width) so downstream consumers
                    // behave identically up to the crash itself.
                    if std::env::var_os("APX_CE_R29_POISON").is_some() {
                        let mp = h as *mut u64;
                        unsafe {
                            std::ptr::write_unaligned(mp, 0x5000_0b00_0000_0000_u64);
                        }
                        if trace {
                            eprintln!("[t5scalar] R29 poison: mint word0 -> 0x5000_0b00_0000_0000");
                        }
                    }
                    // t5-scalar R30 arm L — THE LIVE-WORD0 READ at the seam
                    // (env-gated APX_CE_R30_LIVEWORD, reads only): numpy's
                    // OWN live scalar immortal encoding on THIS image = the
                    // callable static's word0 ([scalar_type+0x0], the same
                    // word CPython's np.int64 class carries; stock-CPython
                    // ground truth 2026-12-09: statics carry
                    // 0x50000c0000000, HEAP np.int64(1) scalars carry plain
                    // refcnt word0=0x4). Names exactly what "numpy's live
                    // encoding" is before the face writes it.
                    if std::env::var_os("APX_CE_R30_LIVEWORD").is_some() {
                        let live = unsafe { std::ptr::read_unaligned(scalar_type as *const u64) };
                        let mintw0 = unsafe { std::ptr::read_unaligned(h as *const u64) };
                        eprintln!(
                            "[t5scalar] R30 liveword: numpy_static[scalar_type+0x0]={live:#x} mint_word0={mintw0:#x} ours={:#x} equal={}",
                            ap_ce::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT,
                            live == ap_ce::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT
                        );
                    }
                    // t5-scalar R30 — THE MINT-BLOCK OBJECT-PRECONDITION
                    // FACE (env-gated APX_CE_R30_FACE, a WRITE arm, priced
                    // in NEXT-T5-SCALAR-R29.md step 1): mint the block with
                    // numpy's LIVE scalar immortal word0 encoding instead
                    // of our PY_IMMORTAL_SHARED_REFCNT, so PyArray_Pack's
                    // tagged-refcount probe accepts the block. GATED: the
                    // rewrite happens ONLY when the mint's current word0
                    // equals OUR encoding (never clobbers a foreign word),
                    // and the LIVE encoding is read from numpy's own static
                    // word ([scalar_type+0x0]) — a word numpy itself
                    // initialized at its registration; implausible reads
                    // (0, non-aligned-tag junk) leave the mint untouched.
                    // Idempotent (equal values are a no-op store).
                    if std::env::var_os("APX_CE_R30_FACE").is_some() {
                        let ours = ap_ce::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT;
                        let cur = unsafe { std::ptr::read_unaligned(h as *const u64) };
                        if cur == ours {
                            let live =
                                unsafe { std::ptr::read_unaligned(scalar_type as *const u64) };
                            // Plausibility gate on the live word: nonzero,
                            // and either numpy's own static encoding class
                            // (immortal band, low word bit31 set) or a small
                            // plain refcnt (numpy heap scalars: word0=0x4 on
                            // stock CPython 3.14) — both satisfy Pack's
                            // tbnz w8,#0x1f probe semantics; junk does not
                            // get copied.
                            let immortal_class = live & 0x7fff_ffff_ffff_ffff != 0
                                && (live & 0xffff_ffff) & 0x8000_0000 != 0;
                            let plain_refcnt = live > 0 && live < 0x1000;
                            if immortal_class || plain_refcnt {
                                unsafe {
                                    std::ptr::write_unaligned(h as *mut u64, live);
                                }
                                if trace {
                                    eprintln!(
                                        "[t5scalar] R30 face: mint word0 {cur:#x} -> live encoding {live:#x} (scalar_type={scalar_type:#x})"
                                    );
                                }
                            } else if trace {
                                eprintln!(
                                    "[t5scalar] R30 face: live word {live:#x} implausible class — mint left at {cur:#x}"
                                );
                            }
                        } else if trace {
                            eprintln!(
                                "[t5scalar] R30 face: mint word0 {cur:#x} != our encoding — GATE CLOSED, no write"
                            );
                        }
                    }
                    // t5-scalar R30 arm B — THE HEAP-CLASS DIFFERENTIAL
                    // (env-gated APX_CE_R30_PLAIN, a WRITE arm): stock
                    // CPython ground truth (measured 2026-12-09) is that a
                    // REAL heap np.int64(1) carries a PLAIN refcnt word0
                    // (0x4) — numpy immortalizes only its statics. If Pack's
                    // probe wants the heap-class encoding, THIS arm passes
                    // it while the static-class face above cannot. Same
                    // gate discipline: only when the current word0 equals
                    // our encoding.
                    if std::env::var_os("APX_CE_R30_PLAIN").is_some() {
                        let cur = unsafe { std::ptr::read_unaligned(h as *const u64) };
                        if cur == ap_ce::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT {
                            unsafe {
                                std::ptr::write_unaligned(h as *mut u64, 4_u64);
                            }
                            if trace {
                                eprintln!(
                                    "[t5scalar] R30 plain: mint word0 {cur:#x} -> 0x4 (numpy heap-scalar refcnt class)"
                                );
                            }
                        } else if trace {
                            eprintln!(
                                "[t5scalar] R30 plain: mint word0 {cur:#x} != our encoding — GATE CLOSED, no write"
                            );
                        }
                    }
                    // The block IS the answer (the C-layout scalar with the
                    // SIGNED ob_type numpy's discovery classifies Int64);
                    // no refcount adjustment (LOW-13 new-ref parity — the
                    // mint starts at the immortal encoding).
                    return Some(Err(h));
                }
            }
        }
    }
    if let Value::Int(ref i) = scalar {
        if let Some(n) = i.to_i64() {
            if (-1..=1).contains(&n) {
                if trace {
                    eprintln!("[t5scalar] SCALAR-CTOR raw-int n={n}");
                }
                return Some(Ok(scalar));
            }
        }
    }
    if let Value::Int(ref i) = scalar {
        if let Some(n) = i.to_i64() {
            if (-1..=1).contains(&n) {
                // The scalar type IS the callable (the PyLongArrType_Type
                // static numpy itself passed as the ctor).
                let h = mint_pylong_layout_block(callable as usize, n);
                if !h.is_null() {
                    if trace {
                        eprintln!("[t5scalar] SCALAR-CTOR scalar-block n={n}");
                    }
                    // The block IS the answer (the C-layout scalar); no
                    // refcount adjustment (LOW-13: from_value new-ref
                    // parity — the mint starts at the immortal encoding).
                    return Some(Err(h));
                }
            }
        }
    }
    // Trace-only diagnostic (the t5scalar FAIL-arm posture: costs nothing
    // un-traced).
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[t5scalar] SCALAR-CTOR ob_type={ob_type:#x} typeobj_word={:#x}",
            ob_type as usize
        );
    }
    Some(Ok(scalar))
}

/// C ABI: (callable, args tuple, kwargs dict-or-NULL) -> result handle.
unsafe extern "C" fn runtime_pycall(
    callable: PyObjPtr,
    args: PyObjPtr,
    kwds: PyObjPtr,
) -> PyObjPtr {
    // T5 descfunc (gh #75, round 1): a LAYOUT-CELL callable — pybind's
    // enum_base::init calls `property(cpp_function(...))` i.e. it CALLS the
    // exported PyProperty_Type cell as a constructor (the measured
    // NOT-CALLABLE-OUTER '<foreign object>' stop: the cell address is not a
    // minted handle, so the old to_value path synthesized a Str and CALLED
    // it). CPython property(fget[, fset[, fdel[, doc]]]) semantics: build the
    // runtime Descriptor (make_property contract: fget in self_value, fset
    // in func, fdel in dunders, __doc__ attr).
    //
    // MED-7: the branch is now RESTRICTED via [`cell_ctor_kind`] to the
    // property cell (property semantics) and the dict cell (empty-dict
    // ctor). EVERY other layout cell — and every non-cell callable — falls
    // through to the normal dispatch below; the old catch-all manufactured a
    // "cannot create '<X>' instances" TypeError for any of the 28 cells,
    // which bypassed dispatch (and deref'd `args` unguarded).
    match cell_ctor_kind(ap_ce::exports_alias::name_for_cell(callable as usize)) {
        CellCtor::Property => {
            return property_ctor_handle(args);
        }
        CellCtor::Dict => {
            // T5 ENTRIES round-2: libtorch's initONNXBindings calls dict()
            // (the PyDict_Type cell as a constructor — pybind's py::dict()
            // kwargs-builder face). CPython: dict() == {}. New-reference
            // refcount (1): no extra ce_newref (LOW-13).
            let empty = ap_obj::dict::PyDict::new();
            return from_value(&Value::Dict(empty)) as PyObjPtr;
        }
        CellCtor::None => {
            // Not a cell ctor we serve: fall through to normal dispatch.
        }
    }
    // T5 descfunc (gh #75) round 2: the pybind static_property HEAP TYPE
    // (make_static_property_type → PyType_Type.tp_alloc → a minted heaptype
    // block named "pybind11_static_property") is CALLED the same way:
    // `static_property(cpp_function(fget), none(), none(), "")`. Same
    // property ctor semantics (its tp_descr_get differs — static_get — but
    // the ctor face is identical property(fget, fset, fdel, doc)). `args` is
    // NULL/kinds-checked inside [`property_ctor_handle`] (MED-7).
    if ap_ce::state::is_heaptype_block(callable as CeHandle)
        && ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle).as_deref()
            == Some("pybind11_static_property")
    {
        return property_ctor_handle(args);
    }
    // t5-scalar (gh #189 band, the identity-packing wall): a SCALAR-TYPE
    // call — numpy's `np.int64(-1)` (PyLongArrType_Type family, called via
    // _PyObject_CallFunctionObjArgs from _get_initial_from_ufunc identity
    // packing) — with ONE numeric arg and a non-parametric numeric wrap
    // answers the RAW numeric value (a real PyLong/PyFloat handle), the
    // shape CPython's descr tp_new produces. Genuinely out-of-bounds args
    // keep CPython-exact OverflowError: numpy's own safe_pyint_setitem
    // range checks stay the authority (no range check added here). The
    // arm runs BEFORE the dtypemeta face: the scalar type is NOT itself a
    // dtypemeta (its ob_type is the DType class, not the "numpy.
    // _DTypeMeta" metatype), so the two faces are disjoint and every
    // non-scalar call falls through unchanged.
    if let Some(answer) = scalar_type_ctor_value(callable, args) {
        return match answer {
            Err(h) => h as PyObjPtr,
            Ok(scalar) => from_value(&scalar) as PyObjPtr,
        };
    }
    // t5-scalar follow-up (the DType CLASS-VALUE call face): numpy's
    // default_descr path calls the class VALUE — a runtime Type token minted
    // by the to_value->from_value round-trip of the foreign dtypemeta block
    // (its identity does not survive; the token's ob_type word is the
    // PyType_Type cell, its tail carries the class tp_name). The generic
    // class-call face answered an opaque INSTANCE of the class, and that
    // instance reached PyArray_Pack as descr0 — its NULL C-fields crashed
    // the setitem walk (SIGSEGV at PyArray_Pack+100). When the callable is
    // a MINTED Type token whose class name is a registered numpy DType
    // class and the call carries NO args (the use_new_as_default shape),
    // answer the ORIGINAL dtypemeta's SINGLETON descr (the real, fully-
    // wired numpy descr — the exact object CPython's tp_new returns).
    if !callable.is_null()
        && ap_ce::state::is_minted(callable as CeHandle)
        && (args.is_null() || {
            // zero-arg or args=NULL (PyObject_CallObject shape)
            !ap_ce::state::is_minted(args as CeHandle)
                || ap_ce::exports_pyfunc::tuple_payload_handles(args as CeHandle)
                    .map(|v| v.is_empty())
                    .unwrap_or(true)
        })
    {
        let name = ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle);
        if let Some(n) = name {
            if let Some(block) = ap_ce::state::dtypemeta_class_block(&n) {
                // The singleton descr of the block (PyArray_DTypeMeta tail
                // @0x3A8, probed per the dtypemeta arm's offsets).
                let singleton =
                    unsafe { std::ptr::read_unaligned((block + 0x3A8) as *const usize) };
                if singleton > 0x1000 {
                    return singleton as PyObjPtr;
                }
            }
        }
    }
    // t5-strdtype (gh #189 band, the StringDType wall): a NUMPY DTypeMeta
    // block is CALLED as a constructor — init_string_dtype's
    // `use_new_as_default` runs PyObject_CallObject((PyObject *)self, NULL)
    // (the metaclass call, CPython type_call -> tp_new), and numpy's own
    // stringdtype repr paths call the class too. CPython routes the call
    // through the DTypeMeta's tp_new:
    //   - legacy wrapped dtypes: legacy_dtype_default_new — parametric ones
    //     (datetime/timedelta/str/unicode/void) REJECT instantiation
    //     ("Flexible/Parametric legacy DType '%S' can only be instantiated
    //     using `np.dtype(...)`"), non-parametric ones return self->singleton;
    //   - StringDType: stringdtype_new -> new_stringdtype_instance ->
    //     PyArrayDescr_Type.tp_new(&PyArray_StringDType, NULL, NULL) — a
    //     fresh descr INSTANCE of the class.
    // OUR pre-fix face: to_value minted the dtypemeta as a plain payload-less
    // UserClass and the call died "SystemError: created class without
    // payload" (classes.rs meta-__new__ arms) => exec slot failed =>
    // `import numpy` ImportError. The face answers the tp_new CONTRACT
    // directly (never a UserClass mint): non-parametric => the DType class
    // VALUE itself (numpy treats the returned singleton as its dtype class
    // for the legacy band), parametric => the CPython-exact TypeError,
    // anything else (StringDType-family / unknown slots word) => a fresh
    // descr instance of the class (CPython new_stringdtype_instance shape).
    if std::env::var_os("APX_CE_TRACE").is_some() && !callable.is_null() {
        let idm = ap_ce::exports_pyfunc::is_dtypemeta_block(callable as CeHandle);
        let tn = ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle);
        eprintln!(
            "[t5scalar] DTMETA-GATE callable={:#x} minted={} is_dtypemeta={} name={tn:?}",
            callable as usize,
            ap_ce::state::is_minted(callable as CeHandle),
            idm
        );
    }
    if ap_ce::exports_pyfunc::is_dtypemeta_block(callable as CeHandle) {
        let name = ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle)
            .unwrap_or_else(|| "numpy._DTypeMeta".to_string());
        // The candidate's PyArray_DTypeMeta tail (offsets probed by cc on
        // THIS host against numpy 2.4.3's 3.14 headers: PyHeapTypeObject
        // head = 0x3A8, so singleton=0x3A8, flags=0x3C0, dt_slots=0x3C8;
        // plausibility-gated before use — an uninitialized static reads 0).
        const OFF_SINGLETON: usize = 0x3A8;
        const OFF_FLAGS: usize = 0x3C0;
        const OFF_DT_SLOTS: usize = 0x3C8;
        let flags_word =
            unsafe { std::ptr::read_unaligned((callable as usize + OFF_FLAGS) as *const u64) };
        let dt_slots =
            unsafe { std::ptr::read_unaligned((callable as usize + OFF_DT_SLOTS) as *const usize) };
        let singleton = unsafe {
            std::ptr::read_unaligned((callable as usize + OFF_SINGLETON) as *const usize)
        };
        const NPY_DT_PARAMETRIC: u64 = 1 << 1;
        const NPY_DT_LEGACY: u64 = 1;
        // numpy's wrap: the LEGACY+PARAMETRIC bits ride the DTypeMeta tail
        // flags word (set in dtypemeta_wrap_legacy_descriptor / initialize_
        // struct_from_spec). Parametric legacy wraps REJECT instantiation
        // (legacy_dtype_default_new's first arm). The StringDType static is
        // parametric too (NPY_DT_PARAMETRIC in its spec) but its tp_new is
        // stringdtype_new — it CONSTRUCTS. Distinguish by singleton: the
        // legacy wraps have theirs set before any class call arrives
        // (dtypemeta_wrap assigns dtype_class->singleton = descr), while
        // StringDType's singleton is only minted BY the call we're serving
        // (init_string_dtype -> NPY_DT_CALL_default_descr). So: parametric
        // AND singleton!=NULL => the reject arm; otherwise => construct.
        let parametric = (flags_word & (NPY_DT_LEGACY | NPY_DT_PARAMETRIC))
            == (NPY_DT_LEGACY | NPY_DT_PARAMETRIC)
            && singleton != 0;
        let _ = dt_slots;
        let _ = ap_ce::value_conv::to_value(callable as CeHandle); // cache warm (identity economy)
        if parametric {
            // CPython legacy_dtype_default_new, parametric arm (byte-exact
            // message; '%S' is the type name).
            ap_ce::state::err_set(
                "TypeError",
                format!(
                    "Preliminary-API: Flexible/Parametric legacy DType '{}' can only be instantiated using `np.dtype(...)`",
                    name
                ),
            );
            return std::ptr::null_mut();
        }
        // Construct arm (CPython: legacy non-parametric tp_new returns
        // self->singleton; stringdtype_new allocates a descr INSTANCE of
        // the class through PyArrayDescr_Type.tp_new).
        // t5-scalar CORRECTION (live lldb-grounded 2026-12-06): the inherited
        // face answered the runtime CLASS VALUE for legacy non-parametric
        // wraps. numpy's use_new_as_default then CALLED that class token
        // again (Int64DType()) — the runtime's class-call face minted a
        // descr instance whose cls was the TYPE TOKEN (ob_type = the
        // PyType_Type cell, singleton garbage) — and get_initial_from_ufunc
        // passed THAT broken descr as descr0 to PyArray_Pack, whose setitem
        // walk indirect-called through its NULL C-fields = SIGSEGV at
        // PyArray_Pack+100. CPython answers this call with self->singleton
        // (a REAL numpy descr, wired with kind/elsize/f-table). Return the
        // singleton descr when wired; only the StringDType-family (singleton
        // minted BY this call) keeps the descr-instance mint.
        if singleton > 0x1000 {
            // The class-VALUE call face resolves this block through the
            // (class name -> block) map ap-ce::state records at to_value
            // classify time — no name-keyed singleton copy needed here.
            return singleton as PyObjPtr;
        }
        // StringDType-family construct: the descr-instance mint (CPython
        // new_stringdtype_instance shape; numpy fills elsize/type_num right
        // after, so the zeroed C-fields are the tp_alloc-zeroed shape).
        let inst = ap_ce::exports_pyfunc::dtypemeta_descr_instance(callable as CeHandle);
        if inst.is_null() {
            // err_set already written by the allocator face.
            return std::ptr::null_mut();
        }
        return inst;
    }
    // gh #600 R70 - THE _ArrayFunctionDispatcher CALL-DELEGATION FACE (the
    // R69-priced continuation). Ground truth (numpy .so strings + CPython
    // source): _ArrayFunctionDispatcher is a C type (tp_new
    // OO:_ArrayFunctionDispatcher in _multiarray_umath). numpy/_core/
    // overrides.py:164 `public_api = _ArrayFunctionDispatcher(dispatcher,
    // implementation)` CALLS it -> PyObject_Call on the C TYPE cell -> our
    // runtime_pycall receives callable = the class cell, NOT a Python-side
    // class token — so the classes.rs instantiate ctor faces never run (the
    // R69 CTOR-FACE trace stayed silent; c1/c2/c3 has_impl=false). CPython
    // tp_new/tp_init: the instance carries _implementation = args[1] and
    // tp_call dispatches the call to it. Face: intercept here — a callable
    // block whose foreign tp_name is numpy._ArrayFunctionDispatcher answers
    // a UserInstance named the same, parked with _implementation = the
    // to_value(args[1]) value; the R69 interp.rs call face (o.name ==
    // numpy._ArrayFunctionDispatcher -> call _implementation) is the call
    // half. BuiltinFn-kind markers only for foreign faces — this is a
    // UserInstance (the CPython instance shape), so the probe-before-deref
    // and marker rules are untouched. Non-matching callables fall through
    // to the generic class-call arm unchanged.
    if !callable.is_null() {
        let tn = if ap_ce::exports_pyfunc::is_foreign_type_object(callable as CeHandle) {
            ap_ce::exports_alias::name_for_cell(callable as usize)
                .map(|s| s.to_string())
                .or_else(|| ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle))
        } else {
            ap_ce::exports_pyfunc::foreign_type_name(callable as CeHandle)
        };
        if tn.as_deref() == Some("numpy._ArrayFunctionDispatcher") {
            if std::env::var_os("APX_CE_R69_TRACE").is_some() {
                eprintln!(
                    "[r70] PYCALL dispatcher face: callable={:#x} name={tn:?}",
                    callable as usize
                );
            }
            let io = ap_obj::PyObject::new(
                ap_obj::ObjKind::UserInstance,
                "numpy._ArrayFunctionDispatcher",
            );
            let arg_handles: Vec<CeHandle> = if !args.is_null()
                && ap_ce::state::is_minted(args as CeHandle)
            {
                ap_ce::exports_pyfunc::tuple_payload_handles(args as CeHandle).unwrap_or_default()
            } else {
                Vec::new()
            };
            let impl_v = arg_handles
                .get(1)
                .and_then(|h| ap_ce::value_conv::to_value(*h));
            if let Some(iv) = impl_v {
                let _ = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .set(Value::Str(PyString::new("_implementation")), iv);
            }
            if std::env::var_os("APX_CE_R69_TRACE").is_some() {
                let has = io
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get_str("_implementation")
                    .is_some();
                eprintln!("[r70] PYCALL dispatcher face parked impl={has}");
            }
            let h = from_value(&Value::Obj(io));
            ce_newref(h);
            return h as PyObjPtr;
        }
    }
    // T5 descfunc (gh #75): a foreign (unminted) callable arriving through
    // PyObject_Call — name the C++ caller (full backtrace, libtorch frames
    // included) before the conversion synthesizes a Str.
    if std::env::var_os("APX_CE_TRACE").is_some()
        && !callable.is_null()
        && !ap_ce::state::is_minted(callable as CeHandle)
    {
        eprintln!("[t5df] PYCALL-UNMINTED callable={:#x}", callable as usize);
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        for l in bt.lines().skip(1).take(30) {
            eprintln!("[t5df]   {}", l.trim());
        }
    }
    // 1. Handles -> runtime values (faithful: Opaque arms carry clones).
    let cv = ap_ce::value_conv::to_value(callable as CeHandle);
    let Some(cv) = cv else {
        ap_ce::state::err_set("SystemError", "PyObject_Call: bad callable handle");
        return std::ptr::null_mut();
    };
    // G5: clone the arg-handle vec, then convert outside any payload lock.
    // gh #100: block-face-aware — a tuple BLOCK (PyTuple_New face) has no
    // CeObject payload at +0x10; a direct borrow here locked the block's
    // ob_size word as an RwLock state (the descfunc mint_call hang).
    // gh #144 (RT-08): NULL/minted gate FIRST, the same one tuple_arg_values
    // (ce_bridge.rs:91) got from MED-7. PyObject_Call forwards `args`
    // unvalidated, so a C caller passing NULL or a foreign (unminted)
    // pointer used to reach tuple_payload_handles' raw CeObject deref (UB)
    // on the non-block path. Minted covers BOTH plain tuple tokens and the
    // PyTuple_New block face (both note_minted); anything else degrades to
    // "no positional args" — the sibling property-path posture.
    let arg_handles: Vec<CeHandle> = if !args.is_null() && ap_ce::state::is_minted(args as CeHandle)
    {
        ap_ce::exports_pyfunc::tuple_payload_handles(args as CeHandle).unwrap_or_default()
    } else {
        Vec::new()
    };
    let arg_vals: Vec<Value> = arg_handles
        .iter()
        .filter_map(|h| ap_ce::value_conv::to_value(*h))
        .collect();
    // kwargs dict-or-NULL (CPython PyObject_Call shape).
    let kw_pairs: Vec<(String, Value)> = if kwds.is_null() {
        Vec::new()
    } else {
        match ap_ce::value_conv::to_value(kwds as CeHandle) {
            Some(Value::Dict(d)) => d
                .items()
                .iter()
                .filter_map(|(k, v)| match k {
                    Value::Str(s) => Some((s.as_str().to_string(), v.clone())),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    };
    // 2. Call into the runtime (the interpreter is the thread-local; this
    //    is re-entrant: C fn -> here -> call_value -> Python -> C fn ...).
    let interp = crate::interp::current_interp_handle();
    match crate::interp::call_value_pub(&interp, &cv, &arg_vals, &kw_pairs) {
        Ok(out) => {
            let h = from_value(&out);
            ce_newref(h);
            h as PyObjPtr
        }
        Err(flow) => {
            flow_to_err(&flow);
            std::ptr::null_mut()
        }
    }
}

/// Install the pycall pointer into ap-ce (idempotent).
fn ensure_pycall_installed() {
    PYCALL_INSTALL.get_or_init(|| {
        let _ = ap_ce::runtime_ctx::install_pycall(runtime_pycall);
        // Leaf 1005c: the error/traceband seams ride the SAME install point
        // (every C entry already funnels through ensure_pycall_installed).
        let _ = ap_ce::exports_errtb::install_frame_query(runtime_frame_query);
        let _ = ap_ce::exports_errtb::install_matches(runtime_exc_matches);
        let _ = ap_ce::exports_errtb::install_newexc(runtime_new_exception);
        let _ = ap_ce::runtime_ctx::install_errtb(runtime_errtb_dispatch);
        // Plan 10 S2: the buffer-protocol seam (PyObject_GetBuffer /
        // PyMemoryView_* / PyStructSequence_* route through it).
        let _ = ap_ce::runtime_ctx::install_buffer(crate::buffers::runtime_buffer_dispatch);
        // fix-t5-frameval: the frame-eval introspection seam (PyEval_* /
        // PyCode_Addr2Line route through it).
        let _ = ap_ce::runtime_ctx::install_frame_eval(runtime_frame_eval_dispatch);
        // Plan 10 S2 slice 2: the capsule seam (PyCapsule_* route through it).
        let _ = ap_ce::capsule_ctx::install_capsule(crate::capsules::runtime_capsule_dispatch);
        // Plan 10 S2 slice 3: the weakref + dict-watcher seam
        // (PyWeakref_* / PyObject_ClearWeakRefs / PyDict_Watch* route
        // through it).
        let _ = ap_ce::weakref_ctx::install_weakref(crate::weakrefs::runtime_weakref_dispatch);
    });
    // Leaf 1005b: the object-protocol band installs alongside (an
    // extension may hit PyObject_GetAttr before any PyObject_Call).
    crate::ce_objproto::ensure_objproto_installed();
    // T5 R3: the alias band's UNPREFIXED data symbols (PyType_Type /
    // PyExc_* cells) must be populated before any dlopen consumer binds
    // them — the install point is the earliest runtime-ready moment.
    ap_ce::exports_alias::resolve_all();
    // fix-t5-r8b (issue #51): the STARTUP-ATTACH face. CPython attaches
    // the importing thread's state for the interpreter lifetime —
    // GetUnchecked never answers NULL until an explicit detach. Without
    // this, pybind's get_python_state_dict (the UNCHECKED read, first
    // threadstate touch of the whole torch chain) answered NULL on the
    // dlopen thread and its raise_from error path crashed Py_DECREF(NULL).
    ap_ce::exports_t5small::attach_initial_thread_state();
}

/// The ce-side seam-install entry (weakref_ctx::ensure_installed calls
/// it through the extern "C" apx_ensure_ce_seams symbol — the runtime
/// binary exports it via -export_dynamic). Idempotent.
#[no_mangle]
pub extern "C" fn apx_ensure_ce_seams() {
    ensure_pycall_installed();
}

/// Leaf 10.04: tp_new payload allocation — allocate the C-visible instance
/// struct (spec tp_basicsize) + register the runtime Value so C handles
/// minted for this instance resolve back faithfully.
fn alloc_ce_instance(spec_index: usize) -> Result<Value, Flow> {
    alloc_ce_instance_with_key(spec_index, None)
}

/// G10 (bughunt 2026-11-28): `adopt_key` is a payload key a CeInstance handle
/// already owns (PyType_GenericAlloc allocated its block under a counter key
/// before any runtime object existed). We mint the runtime instance and MOVE
/// that block to the instance's ADDRESS key, so the handle, ApxInstancePayload
/// and the G12 teardown path all agree on one key.
fn alloc_ce_instance_with_key(spec_index: usize, adopt_key: Option<usize>) -> Result<Value, Flow> {
    let snap = ap_ce::slots::record_clone(spec_index)
        .ok_or_else(|| raise("SystemError", "spec lost its record"))?;
    let t = ap_ce::slots::type_ref_for_spec(spec_index)
        .ok_or_else(|| raise("SystemError", "spec lost its type payload"))?;
    // Runtime-side instance FIRST (its Arc address is the payload key —
    // stable for the object's lifetime; Gc<T> = Arc).
    let inst = crate::classes::alloc_instance(&t);
    let key = match &inst {
        Value::Obj(o) => ap_obj::Gc::as_ptr(o) as *const std::ffi::c_void as usize,
        _ => unreachable!("alloc_instance returns Value::Obj"),
    };
    let adopted = adopt_key
        .map(|k| ap_ce::payloads::payload_rekey(k, key))
        .unwrap_or(false);
    if !adopted && snap.basicsize > 0 {
        let block = ap_ce::payloads::payload_alloc(key, spec_index, snap.basicsize);
        if block.is_null() {
            return Err(raise("SystemError", "tp_basicsize payload alloc failed"));
        }
    }
    ap_ce::value_map::set_runtime_value(key, inst.clone());
    Ok(inst)
}

fn ce_instance_handle(spec_index: usize, inst: &Value) -> CeHandle {
    let key = match inst {
        Value::Obj(o) => ap_obj::Gc::as_ptr(o) as *const std::ffi::c_void as usize,
        _ => 0,
    };
    let h = ap_ce::state::new_ce_instance(spec_index, key);
    ce_newref(h);
    h
}

fn raise(class: &str, msg: impl Into<String>) -> Flow {
    let m = msg.into();
    if std::env::var_os("APX_CE_TRACE").is_some()
        && class == "AttributeError"
        && m.contains("__module__")
    {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = bt.lines().filter(|l| l.contains("ap_")).take(10).collect();
        eprintln!("[t5raise] {} {}\nbt:{}", class, m, frames.join("\n"));
    }
    Flow::Raise(ExceptionValue::msg(class, m))
}

/// gh #455 FACE 1: consume the S0 error state WITH the parked original
/// instance (PyErr_SetObject / SetRaisedException / Restore routes). When
/// an instance is present the raised ExceptionValue carries it, so the
/// handler binding sees the SAME object (identity, C-set attrs, attached
/// methods); the (class, msg) string projection stays the string face for
/// str(e)/tb rendering. String-only errors keep the byte-identical
/// ExceptionValue::msg shape.
fn take_instance_raise() -> Option<Flow> {
    let (class, msg, inst) = ap_ce::state::err_take_full()?;
    let mut ev = ExceptionValue::msg(&class, msg);
    if let Some(v) = inst {
        // gh #417 posture: the instance carries its own __dict__-shaped
        // attrs; the EV class field already names the patched class (the
        // errtb class-slot rule ran at set time).
        ev.instance = Some(v);
    }
    Some(Flow::Raise(ev))
}

/// Convert Flow -> C error state (the C fn sees "error set" on return NULL
/// via the wrapper below; used when converting incoming args fails).
fn flow_to_err(f: &Flow) {
    if let Flow::Raise(e) = f {
        ap_ce::state::err_set(
            &e.class,
            e.args
                .first()
                .map(|a| match a {
                    Value::Str(s) => s.as_str().to_string(),
                    other => ap_obj::ops::repr(other).unwrap_or_default(),
                })
                .unwrap_or_default(),
        );
    } else {
        ap_ce::state::err_set("SystemError", "bridge flow");
    }
}

/// Tuple Value -> C args tuple handle (borrowed: INCREF per CPython's
/// borrowed-arg convention so DECREF imbalance cannot free).
fn args_to_handle(args: &[Value]) -> CeHandle {
    let items: Vec<CeHandle> = args.iter().map(from_value).collect();
    // gh #600 R60 — the MACRO-PARITY tuple face. numpy's __npy_parse_arguments
    // reads the args tuple through the COMPILE-TIME PyTuple_GET_SIZE/
    // PyTuple_GET_ITEM macros (inline struct reads: ob_size@0x10, ob_item@0x20
    // — there is no call boundary a shim export can intercept), so the plain
    // CeKind::Tuple CeObject mint (PayloadSlot@0x10, Vec words@0x18) reads as
    // garbage: ob_size = the payload discriminant word, item0 = the Vec's raw
    // pointer. The dtype argument then decodes to a junk/None word inside
    // numpy's parse, the dtype slot stays Py_None, and PyArray_NewFromDescr_int
    // walks [None+8] -> [+0x3c8] -> far = NULL+0x50 (the R60 SEGV bytes).
    // Mint the REAL CPython-layout tuple block instead (macro-parity; the
    // same shape mint_pytuple_block already publishes for the tuple-object
    // faces). The CePayload::Tuple twin stays for our own Rust-side readers.
    let block = ap_ce::exports_pyfunc::mint_pytuple_block(&items);
    if (block as usize) > 0x1000 {
        return block;
    }
    let t = ap_ce::state::new_handle(CeKind::Tuple, CePayload::Tuple(items));
    ce_newref(t);
    t
}

/// T5-R71 — THE FOREIGN tp_methods ROW CALL BRIDGE. `f` is a PyMethodDef
/// entry's ml_meth from numpy's OWN image (registered block-keyed by the
/// walk face); `flags` is ml_flags. The CPython ABI forms used by ndarray's
/// method table: METH_VARARGS (+KEYWORDS) and METH_NOARGS / METH_O.
/// SAFETY: the caller verified the row is a registered FOREIGN image fn
/// (never blr'd with a synthetic self); self is the ndarray instance block.
/// The R106 scalar-result family hint: the type_num of the RECEIVER's
/// descr ([self+0x38] descr word, type_num u32 @+0x1c — the same live read
/// the R100 census proved on this image). u32::MAX = unknown (the
/// registration then declines — never guesses).
fn r106_family_hint(self_ptr: usize) -> u32 {
    if self_ptr < 0x1000 {
        return u32::MAX;
    }
    let descr = unsafe { std::ptr::read_unaligned((self_ptr + 0x38) as *const usize) };
    if descr < 0x1000
        || descr & 0x7 != 0
        || ap_ce::exports_pyfunc::foreign_block_word_dump(descr as ap_ce::state::CeHandle, 4).len()
            < 4
    {
        return u32::MAX;
    }
    let w1a = unsafe { std::ptr::read_unaligned((descr + 0x18) as *const usize) };
    let tnum = (w1a >> 32) as u32;
    if tnum <= 0x14 {
        tnum
    } else {
        u32::MAX
    }
}

pub(crate) fn call_foreign_tpmethod(
    f: ap_ce::ffi_types::PyCFunctionRaw,
    flags: i32,
    self_ptr: PyObjPtr,
    args: &[Value],
) -> Option<Result<Value, Flow>> {
    call_foreign_tpmethod_inner(f, flags, self_ptr, args)
}

/// gh #600 R131 — the kwargs thread-local for call_foreign_tpmethod (the
/// ufunc-marker seam; the module-fn bridge's R109 handoff does not reach it
/// because the marker seam in interp.rs calls this bridge directly). Set by
/// interp.rs via stage_tpmethod_kwargs / clear_tpmethod_kwargs.
thread_local! {
    static TPMETHOD_KWARGS: std::cell::RefCell<Option<(Vec<String>, Vec<CeHandle>)>> =
        const { std::cell::RefCell::new(None) };
}

/// gh #600 R131 — stage the CURRENT call's kwargs for the next
/// call_foreign_tpmethod on this thread (the names + value HANDLES; the
/// values are crossed at from_value time so the mint order matches the
/// positional mint order).
pub fn stage_tpmethod_kwargs(kwargs: &[(String, Value)]) {
    let staged: (Vec<String>, Vec<CeHandle>) = (
        kwargs.iter().map(|(k, _)| k.clone()).collect(),
        kwargs.iter().map(|(_, v)| from_value(v)).collect(),
    );
    TPMETHOD_KWARGS.with(|c| *c.borrow_mut() = Some(staged));
}

/// gh #600 R131 — drop any staged kwarg set (the stale guard; a set no
/// consuming arm took dies here, exactly the R109 module-fn contract).
pub fn clear_tpmethod_kwargs() {
    TPMETHOD_KWARGS.with(|c| *c.borrow_mut() = None);
}

fn call_foreign_tpmethod_inner(
    f: ap_ce::ffi_types::PyCFunctionRaw,
    flags: i32,
    self_ptr: PyObjPtr,
    args: &[Value],
) -> Option<Result<Value, Flow>> {
    // gh #600 R100 — THE RECEIVER-DESCR CENSUS (gated APX_CE_R100_TRACE,
    // read-only): the dot wall's dtype resolution reads [self+0x38]
    // (PyArray_DESCR — find_descriptor_from_array @0xd5120 disasm
    // first-hand). Name the receiver block's descr word + its ob_type +
    // meta flags at the call boundary so the OBJECT-dtype mis-resolution
    // names its input in bytes.
    if std::env::var_os("APX_CE_R100_TRACE").is_some() && !self_ptr.is_null() {
        static CSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if CSEEN.load(std::sync::atomic::Ordering::Relaxed) < 8 {
            CSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // SAFETY: pointer-shape-gated reads only (campaign posture).
            let w38 =
                unsafe { std::ptr::read_unaligned((self_ptr as usize + 0x38) as *const usize) };
            let w40 =
                unsafe { std::ptr::read_unaligned((self_ptr as usize + 0x40) as *const usize) };
            let (d8, d1c) = if w38 > 0x1000 {
                (
                    unsafe { std::ptr::read_unaligned((w38 + 0x8) as *const usize) },
                    unsafe { std::ptr::read_unaligned((w38 + 0x1c) as *const u32) as usize },
                )
            } else {
                (0, 0)
            };
            let (m3b0, m3b8, m3c0, m3c8) = if d8 > 0x1000 {
                (
                    unsafe { std::ptr::read_unaligned((d8 + 0x3b0) as *const u32) as usize },
                    unsafe { std::ptr::read_unaligned((d8 + 0x3b8) as *const usize) },
                    unsafe { std::ptr::read_unaligned((d8 + 0x3c0) as *const usize) },
                    unsafe { std::ptr::read_unaligned((d8 + 0x3c8) as *const usize) },
                )
            } else {
                (0, 0, 0, 0)
            };
            let w08 =
                unsafe { std::ptr::read_unaligned((self_ptr as usize + 0x8) as *const usize) };
            eprintln!(
                "[r100] tpmethod-recv self={:#x} +08={w08:#x} +38={w38:#x} +40={w40:#x} descr_ob={d8:#x} descr_type_num={d1c:#x} meta_3b0={m3b0:#x} meta_3b8={m3b8:#x} meta_3c0={m3c0:#x} meta_3c8={m3c8:#x}",
                self_ptr as usize
            );
        }
    }
    // gh #600 R100 — THE WRAP-META TNUM FIX (gated APX_CE_R100_TNUMFIX,
    // default-OFF; the census-named loss point behind A/B proof).
    // GROUND TRUTH (this round's [r100] tpmethod-recv census + disasm):
    // x.dot(x) loses the float32 lane because numpy's dtype walk reads
    // the descr's ob_type META and the half-applied wrap product carries
    // tnum [+0x3b0] = 0x21 — OUT OF the in-range numeric band the
    // discovery/GetCastingImpl tnum compares expect (0x0..0x14; the
    // oracle float32 meta carries 0xb) — while the descr itself is REAL
    // (type_num [+0x1c] = 0xb verified live in the same census). The
    // walk falls to the OBJECT default, the None-filled object temp is
    // built, the object dot loop multiplies Py_None*Py_None (our export
    // errs TypeError), array_dot answers NULL (the [r95] VOP h=0 shape).
    // THE FIX: numpy's OWN value mirrored from ITS OWN descr — when the
    // method-call boundary hands us an ndarray receiver whose descr meta
    // tnum is out-of-range (or 0) while the descr's type_num is a valid
    // numeric type_num (<= 0x14), store the descr's type_num into
    // [meta+0x3b0] (probe-before-STORE; never clobbers an in-range word;
    // no synthesis — the value IS numpy's own descr field).
    // gh #600 R110 - the casting-impl census (gated APX_CE_R110_CENSUS,
    // read-only): receiver + first arg descr -> meta -> dt_slots words.
    if std::env::var_os("APX_CE_R110_CENSUS").is_some() && !self_ptr.is_null() {
        static C110: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if C110.load(std::sync::atomic::Ordering::Relaxed) < 12 {
            C110.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            ap_ce::state::r110_castingimpl_census("recv", self_ptr as usize);
            if let Some(v0) = args.first() {
                // The arg may be another ndarray instance: walk its parked mint
                // (the R71 park carries the REAL block address in slice_parts[1]).
                let arg_arr = match v0 {
                    Value::Obj(o) if o.name == "numpy.ndarray" => o
                        .slice_parts
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(1)
                        .and_then(|v| match v {
                            Value::Int(i) => Some(i.to_i64().unwrap_or(0) as usize),
                            _ => None,
                        })
                        .filter(|m| *m > 0x1000),
                    _ => None,
                };
                if let Some(m) = arg_arr {
                    ap_ce::state::r110_castingimpl_census("arg0", m);
                }
            }
        }
    }
    // gh #600 R111 - the Pack-walk census (gated APX_CE_R111_PACKCENSUS,
    // read-only, capped 12) at the same seam: the receiver's descr ->
    // meta -> dt_slots words so PyArray_Pack's two walks (word0 discover
    // + 0x30 setitem) are named per event, f64/f32 vs int band.
    if std::env::var_os("APX_CE_R111_PACKCENSUS").is_some() && !self_ptr.is_null() {
        static C111: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if C111.load(std::sync::atomic::Ordering::Relaxed) < 12 {
            C111.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            ap_ce::state::r111_pack_walk_census("recv", self_ptr as usize);
        }
    }
    // gh #600 R111 - THE PACK-BAND MIRROR (gated APX_CE_R111_PACKMIRROR,
    // default-OFF): when the float-band receiver's descr meta dt_slots
    // +0x30 setitem is dead, wire the walk-shell word in (probe-before-
    // STORE; never clobbers a live word) so PyArray_Pack's setitem walk
    // answers and FillWithScalar's scratch scalar carries the VALUE.
    if std::env::var_os("APX_CE_R111_PACKMIRROR").is_some() && !self_ptr.is_null() {
        ap_ce::state::r111_pack_band_wire(self_ptr as usize);
    }
    if std::env::var_os("APX_CE_R100_TNUMFIX").is_some() && !self_ptr.is_null() {
        static FSEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if FSEEN.load(std::sync::atomic::Ordering::Relaxed) < 32 {
            FSEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // SAFETY: pointer-shape-gated reads only (campaign posture).
            let w38 =
                unsafe { std::ptr::read_unaligned((self_ptr as usize + 0x38) as *const usize) };
            if w38 > 0x1000 && w38 & 0x7 == 0 {
                let tnum = unsafe { std::ptr::read_unaligned((w38 + 0x1c) as *const u32) };
                let dmeta = unsafe { std::ptr::read_unaligned((w38 + 0x8) as *const usize) };
                if tnum <= 0x14 && dmeta > 0x1000 && dmeta & 0x7 == 0 {
                    let cur = unsafe { std::ptr::read_unaligned((dmeta + 0x3b0) as *const u32) };
                    if u32::from(cur) != tnum && (cur == 0 || cur > 0x14) {
                        // byte-precise store inside the aligned word (the
                        // R77 posture: probe the containing word first).
                        let aligned = (dmeta + 0x3b0) & !0x7;
                        if ap_ce::exports_pyfunc::apx_foreign_dest_writable(aligned, 8) {
                            unsafe {
                                std::ptr::write_unaligned((dmeta + 0x3b0) as *mut u32, tnum);
                            }
                            if std::env::var_os("APX_CE_R100_TRACE").is_some() {
                                eprintln!(
                                    "[r100] TNUMFIX descr={w38:#x} meta={dmeta:#x} 3b0 {cur:#x}->{tnum:#x}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    // gh #600 R129 — the crossing-time descr tailwire: at EVERY foreign
    // tpmethod crossing, re-verify the receiver's descr (+0x38) and any
    // descr-shaped arg (the astype dtype arg is METH_O) against the R129
    // anchors (tnum head / flags byte / the npar-anchored dt_slots). The
    // census-named fault descr crossed with +0x3b0=0 and a dead dt_slots
    // block NO mint-time wire had touched (an untracked mint route).
    if !self_ptr.is_null() {
        let w38 = unsafe { std::ptr::read_unaligned((self_ptr as usize + 0x38) as *const usize) };
        if w38 > 0x1000 {
            let _ = ap_ce::state::r129_descr_tailwire(w38);
        }
        if flags & 0x8 != 0 {
            if let Some(v0) = args.first() {
                // Only blocks (not tokens): from_value would mint; the
                // tailwire itself word0-gates, so pass only plausible heap
                // addrs — reuse the parked-mint route when present, else
                // decline silently (the wire is word0-gated anyway).
                let _ = v0;
            }
        }
    }
    unsafe {
        if flags & 0x1 != 0 {
            // METH_VARARGS (+KEYWORDS: kw always NULL — ndarray rows
            // accept positional; a kw-bearing call errs CPython-exact
            // downstream instead of manufacturing a dict).
            let args_h = args_to_handle(args);
            let func: ap_ce::ffi_types::PyCFunctionRaw = f;
            let r = func(self_ptr, args_h as PyObjPtr);
            // gh #600 R106 — the scalar-result seam registration (gated,
            // no-op unless APX_CE_R106_SCALARRESULT).
            ap_ce::state::r106_scalar_result_register(
                self_ptr as usize,
                r as usize,
                r106_family_hint(self_ptr as usize),
            );
            // gh #600 R107 — the output-buffer fill (gated, no-op unless
            // APX_CE_R107_OUTFILL): name + fill the dot RESULT ARRAY's
            // zeroed data buffer (the MatrixProduct2 compute band never
            // ran on our image; the fill lands only inside OUR minted
            // tp_new-park block, zero-gate + probe-before-STORE).
            ap_ce::state::r107_outfill_register(self_ptr as usize, r as usize);
            return Some(value_of_pub(r));
        }
        if flags & 0x4 != 0 {
            // METH_NOARGS: CPython passes the args tuple too (always NULL
            // for a plain noargs def; ndarray's noargs rows ignore it).
            let func: ap_ce::ffi_types::PyCFunctionRaw = f;
            let r = func(self_ptr, std::ptr::null_mut());
            // gh #600 R106 — the scalar-result seam registration (gated).
            ap_ce::state::r106_scalar_result_register(
                self_ptr as usize,
                r as usize,
                r106_family_hint(self_ptr as usize),
            );
            // gh #600 R107 — the output-buffer fill (gated).
            ap_ce::state::r107_outfill_register(self_ptr as usize, r as usize);
            return Some(value_of_pub(r));
        }
        if flags & 0x8 != 0 {
            // METH_O: exactly one arg (the single object, no tuple).
            let arg_v = args.first().cloned().unwrap_or(Value::None);
            let arg_h = from_value(&arg_v);
            let func: ap_ce::ffi_types::PyCFunctionRaw = f;
            let r = func(self_ptr, arg_h as PyObjPtr);
            // gh #600 R106 — the scalar-result seam registration (gated).
            ap_ce::state::r106_scalar_result_register(
                self_ptr as usize,
                r as usize,
                r106_family_hint(self_ptr as usize),
            );
            // gh #600 R107 — the output-buffer fill (gated).
            ap_ce::state::r107_outfill_register(self_ptr as usize, r as usize);
            return Some(value_of_pub(r));
        }
        if flags & 0x80 != 0 {
            // METH_FASTCALL: (self, args**, n[, kwargs]).
            let mut vec: Vec<CeHandle> = args.iter().map(from_value).collect();
            // gh #600 R131 — THE KWARGS PASS (the explicit-initial crossing;
            // gated APX_CE_R131_KWPASS, default-OFF). The CPython
            // _PyCFunctionFastWithKeywords contract (the R109 mirror, named
            // for the module-fn bridge): the kw VALUES ride args[n_pos..]
            // and kwnames is the real tuple block of the kw name strings;
            // nargsf = the POSITIONAL count. The ufunc.reduce row is
            // flags 0x82 = FASTCALL|KEYWORDS — without this pass numpy's
            // own parser answers initial=_NoValue for every kwarg
            // (initial=3 answered 1*1*2, the identity; initial=5.0
            // answered the identity product). The staged set comes from
            // interp.rs's marker seam (stage_tpmethod_kwargs); the
            // set-but-not-consumed case dies in the stale guard below.
            let mut kwnames_block: PyObjPtr = std::ptr::null_mut();
            let n_pos = vec.len();
            let mut kw_pass = false;
            if flags & 0x2 != 0
                && std::env::var_os("APX_CE_R131_KWPASS").is_some()
                && std::env::var_os("APX_CE_R131_KWPASS").unwrap_or_default() != "0"
            {
                let staged = TPMETHOD_KWARGS
                    .with(|c| std::mem::take(&mut *c.borrow_mut()))
                    .unwrap_or_default();
                let (kw_names, kv) = staged;
                if !kw_names.is_empty() && kv.len() == kw_names.len() {
                    for h in kv {
                        vec.push(h);
                    }
                    let name_handles: Vec<CeHandle> = kw_names
                        .iter()
                        .map(|nm| from_value(&Value::Str(PyString::new(nm.clone()))))
                        .collect();
                    kwnames_block =
                        ap_ce::exports_pyfunc::mint_pytuple_block(&name_handles) as PyObjPtr;
                    kw_pass = true;
                    if std::env::var_os("APX_CE_R131_TRACE").is_some() {
                        eprintln!(
                            "[r131] KWPASS n_pos={n_pos} n_kw={} kwnames={:#x} names={:?}",
                            kw_names.len(),
                            kwnames_block as usize,
                            kw_names
                        );
                    }
                }
            }
            let fast: ap_ce::ffi_types::FastcallRaw = std::mem::transmute::<
                ap_ce::ffi_types::PyCFunctionRaw,
                ap_ce::ffi_types::FastcallRaw,
            >(f);
            let r = fast(
                self_ptr,
                vec.as_ptr() as *const PyObjPtr,
                n_pos as isize,
                kwnames_block,
            );
            // gh #600 R131 — the stale-kwargs guard: a staged set that a
            // FASTCALL|KEYWORDS row did NOT consume (the gate OFF, a
            // kwarg-less FASTCALL row, a stage/take mismatch) dies here —
            // it must not leak into the next call (the R109 contract).
            if !kw_pass {
                clear_tpmethod_kwargs();
            }
            // gh #600 R120 — the ufunc-reduce result census (read-only,
            // gated APX_CE_R120_TRACE): the sum chain's reduce returns and
            // the answer decodes NoneType — name the raw handle + head
            // words at the seam (0 = NULL return, an error-state decline).
            if std::env::var_os("APX_CE_R120_TRACE").is_some() {
                let w0 = if r as usize > 0x1000 {
                    unsafe { std::ptr::read_unaligned((r as usize) as *const usize) }
                } else {
                    0
                };
                let ot = if r as usize > 0x1000 {
                    unsafe { std::ptr::read_unaligned((r as usize + 0x8) as *const usize) }
                } else {
                    0
                };
                if (r as usize) > 0x1000 {
                    let words = ap_ce::exports_pyfunc::foreign_block_word_dump(
                        r as ap_ce::state::CeHandle,
                        10,
                    );
                    eprintln!(
                        "[r120] RET-WORDS {} r={:#x}",
                        words
                            .iter()
                            .map(|w| format!("{w:#x}"))
                            .collect::<Vec<_>>()
                            .join(","),
                        r as usize
                    );
                }
                eprintln!(
                    "[r120] FASTCALL-RET self={:#x} r={:#x} w0={w0:#x} ob_type={ot:#x} name={:?} nargs={}",
                    self_ptr as usize,
                    r as usize,
                    if ot > 0x1000 {
                        ap_ce::exports_pyfunc::foreign_type_name(ot as ap_ce::state::CeHandle)
                    } else {
                        None
                    },
                    args.len()
                );
            }
            // gh #600 R106 — the scalar-result seam registration (gated).
            ap_ce::state::r106_scalar_result_register(
                self_ptr as usize,
                r as usize,
                r106_family_hint(self_ptr as usize),
            );
            // gh #600 R107 — the output-buffer fill (gated).
            ap_ce::state::r107_outfill_register(self_ptr as usize, r as usize);
            return Some(value_of_pub(r));
        }
    }
    None
}

/// gh #600 R113 — pub faces for the ufunc-call matmul arm (interp.rs R57
/// face): the same macros-parity args tuple, the same value-of/raise
/// translation the module-fn bridge uses. No new behavior — thin forwards.
pub(crate) fn args_to_handle_pub(args: &[Value]) -> CeHandle {
    args_to_handle(args)
}

/// gh #600 R119 — THE HEADLESS GETSET GETTER CALL. The caller has already
/// matched a tp_getset row BY NAME on the defining block (the foreign_tp_getsets
/// registry). Walk the block's tp_getset table (+0xf8, PyGetSetDef =
/// {name*, get, set, doc*, closure*} = 40 bytes, NULL-name sentinel — the same
/// bounded walk the R47 park face runs), find the row, and call numpy's own
/// getter with (self, closure) — the exact CPython tp_getset ABI. Every word
/// read is fault-free probed (foreign_block_word_dump); a NULL get declines.
/// The answer crosses value_of_pub (the standard C->Value seam).
pub(crate) fn call_foreign_getset_get(
    block: usize,
    self_handle: CeHandle,
    name: &str,
) -> Option<Result<Value, Flow>> {
    if block <= 0x1000 {
        return None;
    }
    let tpgs = unsafe { std::ptr::read_unaligned((block + 0xf8) as *const usize) };
    if tpgs <= 0x1000
        || ap_ce::exports_pyfunc::foreign_block_word_dump(tpgs as CeHandle, 1).is_empty()
    {
        return None;
    }
    let mut i = 0usize;
    loop {
        let row = tpgs + i * 40;
        if ap_ce::exports_pyfunc::foreign_block_word_dump(row as CeHandle, 5).is_empty() {
            return None;
        }
        // SAFETY: the 40-byte row window passed the readability probe.
        let name_ptr = unsafe { std::ptr::read_unaligned(row as *const usize) };
        if name_ptr < 0x1000 {
            return None; // the NULL-name sentinel / corrupt row
        }
        if !ap_ce::exports_pyfunc::foreign_cstr_plausible(name_ptr) {
            return None;
        }
        let row_name = unsafe {
            std::ffi::CStr::from_ptr(name_ptr as *const std::ffi::c_char)
                .to_string_lossy()
                .into_owned()
        };
        if row_name == name {
            let get = unsafe { std::ptr::read_unaligned((row + 0x8) as *const usize) };
            let closure = unsafe { std::ptr::read_unaligned((row + 0x20) as *const usize) };
            if get < 0x1000 {
                return None;
            }
            type GetterRaw = unsafe extern "C" fn(PyObjPtr, PyObjPtr) -> PyObjPtr;
            let g: GetterRaw = unsafe { std::mem::transmute(get) };
            let self_ptr = self_handle as PyObjPtr;
            let closure_ptr = if closure > 0x1000 {
                closure as PyObjPtr
            } else {
                std::ptr::null_mut()
            };
            if std::env::var_os("APX_CE_R129_TRACE").is_some() {
                eprintln!(
                    "[r129] GETSET name={row_name:?} block={block:#x} self={self_ptr:?} get={get:#x}"
                );
            }
            // SAFETY: get is a non-NULL, probed-readable fn pointer from
            // numpy's own PyGetSetDef row; the (self, closure) ABI is the
            // CPython tp_getset contract. The call crosses the standard
            // value_of_pub seam on return.
            let r = unsafe { g(self_ptr, closure_ptr) };
            return Some(value_of_pub(r));
        }
        i += 1;
        if i > 4096 {
            return None; // corrupt-table backstop (the R47 posture)
        }
    }
}

pub(crate) fn value_of_pub_pub(h: PyObjPtr) -> Result<Value, Flow> {
    value_of_pub(h)
}

pub(crate) fn take_instance_raise_pub() -> Option<Flow> {
    take_instance_raise()
}

/// Convert a C return handle to the Python Value result (NULL -> the
/// Python-visible error the C function already raised — surfaced as a
/// generic RuntimeError-shaped failure, the same posture module_fn uses
/// for foreign rows that answered NULL).
fn value_of_pub(h: PyObjPtr) -> Result<Value, Flow> {
    // gh #600 R95 — VOP census: the marker-call return seam (call_foreign_
    // tpmethod -> here). Names the RAW handle BEFORE any arm: if the dot
    // result never prints, the C fn answered NULL (the is_null arm below
    // took the raise); if it prints with h == the tp_new PARK mint but no
    // [r95] TV line follows, to_value was never reached.
    if std::env::var_os("APX_CE_R95_TRACE").is_some() {
        eprintln!("[r95] VOP h={:#x} null={}", h as usize, h.is_null());
    }
    if h.is_null() {
        // gh #600 R82 — the WIRE SEAM (this arm, named by the census): the
        // dot C fn returns NULL with the TypeError set — the decline fires
        // INSIDE numpy's own code and the flow surfaces through
        // take_instance_raise here. The RESULT descr numpy declined on is
        // reachable through the ERROR INSTANCE band's descr — but the
        // float32 META the decline tested is addressable from numpy's own
        // image: the wrap recorded it on the descr static band. Wire the
        // float32 band meta's flags byte here (probe-before-STORE, the R77
        // posture; inert on a real image where the byte is already 0x9).
        // gh #600 R82 — THE WIRE-SEAM CENSUS VERDICT (this whole block is
        // the R82 round's priced fix attempt + its live A/B ground truth;
        // the arm STAYS as the seam's live census — it is the only code
        // path that fires on the dot decline — but the band-static wire is
        // now proven inert: every pass reads wired=0/already=17. The
        // declining meta is numpy's own heap-minted RESULT descr wrap
        // product built mid-call inside the dot ufunc; R83 must intercept
        // numpy's OWN descr mint (the dtypemeta_wrap product at
        // _set_typeinfo / PyArray_DescrFromType time), not the static
        // band. The arm below remains as the census + a live re-wire of
        // any band meta whose flags word numpy's wrap re-zeroes mid-exec
        // (fired wired=1 on the FIRST post-exec pass this round — the R76
        // re-wire face's value is real; keep it).
        if std::env::var_os("APX_CE_R82_RESULTFLAGS").is_some() {
            let base = ap_ce::state::numpy_image_base();
            if base > 0x10000 {
                // WIRE EVERY BAND FAMILY META: the decline's descr is
                // whichever family numpy's promotion picked mid-call; the
                // band metas' flags words are the unwired population on
                // this image (the R76 METAFACE wires only copy-mint metas,
                // and numpy's own wrap RE-ZEROED these). Same probe-first
                // byte-store posture per family.
                const BAND_OFFS: [usize; 17] = [
                    0x000, 0x078, 0x0f0, 0x168, 0x1e0, 0x258, 0x2d0, 0x348, 0x3c0, 0x528, 0x5a0,
                    0x618, 0x690, 0x708, 0x780, 0x7f8, 0x870,
                ];
                let mut wired = 0usize;
                let mut already = 0usize;
                for off in BAND_OFFS {
                    let stat = base + 0x2f4ed0 + off;
                    let w0 = unsafe { std::ptr::read_unaligned(stat as *const usize) };
                    if w0 != 0x50000c0000000 {
                        continue;
                    }
                    let meta = unsafe { std::ptr::read_unaligned((stat + 0x8) as *const usize) };
                    if meta <= 0x10000
                        || meta & 0x7 != 0
                        || (meta >> 56) == 0x5
                        || meta >= 0x1000000000000
                    {
                        continue;
                    }
                    // The band static's ob_type word was REPLACED by numpy's
                    // wrap with a copy-shaped pointer — the copy itself
                    // carries its own +0x8 (the R81 ob_type seed names it
                    // descr_type_full). When the live word names a COPY
                    // (the heap copy the R63 mint produced), walk THAT
                    // copy's +0x8 instead — the result descr's meta numpy
                    // declines on rides the COPY chain, not the static's.
                    let mut target = meta;
                    let m8 = unsafe { std::ptr::read_unaligned((meta + 0x8) as *const usize) };
                    if m8 > 0x10000 && m8 & 0x7 == 0 && (m8 >> 56) != 0x5 && m8 < 0x1000000000000 {
                        target = m8;
                    }
                    let fl = unsafe { std::ptr::read_unaligned((target + 0x3c0) as *const u8) };
                    if fl == 0 {
                        let probe_addr = (target + 0x3c0) & !0x7;
                        if ap_ce::exports_pyfunc::apx_foreign_dest_writable(probe_addr, 8) {
                            unsafe {
                                std::ptr::write_unaligned((target + 0x3c0) as *mut u8, 0x9u8);
                            }
                            wired += 1;
                            if std::env::var_os("APX_CE_R82_TRACE").is_some() {
                                eprintln!("[r82] NULL-return seam wire: meta={target:#x} flags 0->9 (stat={stat:#x} first_meta={meta:#x})");
                            }
                        } else if std::env::var_os("APX_CE_R82_TRACE").is_some() {
                            eprintln!("[r82] NULL-return seam SKIP (read-only) meta={target:#x}");
                        }
                    } else {
                        already += 1;
                    }
                }
                if std::env::var_os("APX_CE_R82_TRACE").is_some() {
                    eprintln!(
                        "[r82] NULL-return band wire: wired={wired} already={already} (base={base:#x})"
                    );
                }
            }
        }
        // The C fn set a Python exception (the CPython contract for a NULL
        // return). Surface OUR bridge's captured raise first (the
        // instance-raise channel module_fn uses), then the generic shape.
        if let Some(flow) = take_instance_raise() {
            return Err(flow);
        }
        return Err(raise(
            "RuntimeError",
            "foreign ndarray method returned NULL (the C error is not translated)",
        ));
    }
    // gh #600 R82 — THE UFUNC-RESULT DESCR FLAGS WIRE (marker-call-bound;
    // see ufunc_result_flags_wire in ap-ce::state for the ground-truth
    // trail). REMOVED as a dead arm: the census proved the non-NULL arm
    // never even runs on the dot decline (the C fn returns NULL with the
    // TypeError set — the wire now lives in the h.is_null() arm above,
    // whose live trace names the f32 meta's REAL flags word: 0x9
    // "already wired" — so the numpy-side meta that actually reads flags
    // 0 is a DIFFERENT meta, the result descr's own heap-wrapped meta,
    // which numpy's code reaches through the descr it built mid-call).
    // The next-round face must wire THAT meta at the crossing that
    // carries the descr, not the band static's meta.
    // R82 census: dump the returned block's descr chain words when the
    // trace env is set (fault-free foreign_block_word_dump only).
    if std::env::var_os("APX_CE_R82_TRACE").is_some() {
        let d = ap_ce::exports_pyfunc::foreign_block_word_dump(h as CeHandle, 6);
        let m = if d.len() > 2 && d[2] > 0x1000 {
            ap_ce::exports_pyfunc::foreign_block_word_dump(d[2] as CeHandle, 4)
        } else {
            Vec::new()
        };
        eprintln!(
            "[r82] VALUE_OF_PUB h={:#x} d0={:#x} ob_type={:#x} typeobj={:#x} meta(words)={:016x?}",
            h as usize,
            d.first().copied().unwrap_or(0),
            d.get(1).copied().unwrap_or(0),
            d.get(2).copied().unwrap_or(0),
            m
        );
    }
    // gh #600 R105 — THE SCALAR-RESULT CENSUS (read-only, R105_TRACE):
    // the dot's 0-d result crosses PyArray_Return -> PyArray_Scalar (the
    // np.float32 SCALAR, not an ndarray). Name the returned block in
    // bytes: 16 words + the C-array byte view (a float32 scalar's payload
    // is a raw 4-byte float after the PyObject head).
    if std::env::var_os("APX_CE_R105_TRACE").is_some() {
        let d16 = ap_ce::exports_pyfunc::foreign_block_word_dump(h as CeHandle, 16);
        eprintln!(
            "[r105] SCALAR-RESULT h={:#x} words16={:016x?}",
            h as usize, d16
        );
    }
    // gh #600 R82 — THE UFUNC-RESULT DESCR FLAGS WIRE at the to_value
    // boundary of the tpmethod call return (the fence-routed census
    // proved the descr never crosses writable_descr_copy_for, and the
    // decline fires inside numpy's OWN error path before the result ever
    // surfaces — this boundary sees the descr the C side produced).
    // Wiring the float32 meta here is inert on a real image (flags
    // already 0x9) and repairs the half-applied-wrap image's 0. The
    // wire is byte-exact probe-before-STORE (see ufunc_result_flags_wire
    // in ap-ce::state for the shape-gated general form).
    // (The 2967 f32-meta block REMOVED: dead — the census proved this
    // non-NULL arm never runs on the dot decline and the band metas read
    // flags=0x9 already; the only live seam was the h.is_null() arm, and
    // its wire confirmed wired=0/already=17 — the band metas are all
    // wired, so the declining meta is numpy's own heap-minted result
    // descr meta that never crosses any static. The next face must
    // intercept numpy's OWN descr-mint product, not our band.)
    match ap_ce::value_conv::to_value(h as CeHandle) {
        Some(v) => Ok(v),
        None => Ok(Value::None),
    }
}

/// `SystemError: <label> returned a result with an exception set`, with the
/// C function's own error chained as `__cause__` — CPython's
/// `_Py_CheckFunctionResult` shape.
/// gh #455: same wrapper, carrying the parked instance on the cause.
fn result_with_error_inst(
    label: &str,
    class: &str,
    msg: String,
    inst: Option<ap_obj::value::Value>,
) -> Flow {
    let mut ev = ExceptionValue::msg(
        "SystemError",
        format!("{label} returned a result with an exception set"),
    );
    let mut cause = ExceptionValue::msg(class, msg);
    cause.instance = inst;
    ev.cause = Some(Box::new(cause));
    Flow::Raise(ev)
}

/// Handle -> Result<Value, Flow>: the CPython call-boundary contract
/// (`_Py_CheckFunctionResult`).
///
/// G7 (bughunt 2026-11-28): the error indicator is consulted FIRST, before
/// the returned value is even looked at. An exception set on return means
/// the value is NOT meaningful (CPython ignores it), so the boundary raises
/// `SystemError: <label> returned a result with an exception set` and
/// CONSUMES the indicator. The old code read-and-discarded it
/// (`let _ = err_is_set();`), returned the value, and left a stale flag that
/// the next unrelated C call observed (probe p3/run3c: `after stale: miss ->
/// RAISED SystemError lookup failed`).
fn handle_to_result(h: *mut ap_ce::state::CeObject, label: &str) -> Result<Value, Flow> {
    if h.is_null() {
        if let Some(flow) = take_instance_raise() {
            return Err(flow);
        }
        return Err(raise(
            "SystemError",
            format!("{label} returned NULL without setting an exception"),
        ));
    }
    if let Some((class, msg, inst)) = ap_ce::state::err_take_full() {
        return Err(result_with_error_inst(label, &class, msg, inst));
    }
    Ok(ap_ce::value_conv::to_value(h).unwrap_or(Value::None))
}

/// Route 1: a `__ap_ce__.<spec>#<entry>` marker call.
/// `args` are the PYTHON-level args (self already bound by the caller —
/// BoundMethod markers arrive with the receiver riding args[0]; plain
/// module fn markers don't).
pub fn call_ce_marker(full: &str, args: &[Value]) -> Option<Result<Value, Flow>> {
    // Leaf 10.04: make sure the call-back pointer is registered before ANY
    // C code runs (tp_new/methods may call PyObject_Call immediately).
    ensure_pycall_installed();
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!("[ap-ce] marker ENTER {full}");
    }
    let (spec_index, entry) = ap_ce::slots::parse_marker(full)?;
    let snap = ap_ce::slots::record_clone(spec_index)?;
    Some((|| {
        // tp_new: (cls, args) — cls comes from the call site as args[0].
        // tp_init: (self, args) — self rides args[0] via BoundMethod.
        // methods: (self, args) — same binding convention.
        // getters: (self,) — property fget call shape.
        let (slf, rest): (Value, &[Value]) = match entry.as_str() {
            "__object_new__" => {
                // No tp_new: allocate a plain instance (object.__new__).
                let cls = args.first().cloned().unwrap_or(Value::None);
                return object_new_for_spec(spec_index, &cls);
            }
            _ => (
                args.first().cloned().unwrap_or(Value::None),
                &args[1.min(args.len())..],
            ),
        };
        // Build the C-side (self, args_tuple) pair.
        // Leaf 10.04 (payload model): the S0 from_value mint for a
        // UserInstance would produce an Opaque handle with NO payload
        // linkage — the C side needs a CeInstance handle carrying the
        // payload key so apx_InstancePayload(self) resolves. mint_slf
        // attaches a fresh CeInstance handle for the receiver when it is
        // an instance of THIS spec (methods/getsets/tp_init paths).
        let slf_h = mint_slf(spec_index, &slf);
        let args_h = args_to_handle(rest);
        let f: ap_ce::slots::SlotFn = match entry.as_str() {
            "__new__" => snap
                .tp_new
                .ok_or_else(|| raise("SystemError", format!("spec {spec_index} has no tp_new")))?,
            "__init__" => snap
                .tp_init
                .ok_or_else(|| raise("SystemError", format!("spec {spec_index} has no tp_init")))?,
            "g" => unreachable!("getset entries carry an index"),
            e if e.starts_with('g') && e[1..].parse::<usize>().is_ok() => {
                let gi: usize = e[1..].parse().expect("checked");
                snap.getter_at(gi).ok_or_else(|| {
                    raise(
                        "AttributeError",
                        format!("attribute has no getter (spec {spec_index})"),
                    )
                })?
            }
            e if e.starts_with('m') => {
                let mi: usize = e[1..]
                    .parse()
                    .map_err(|_| raise("SystemError", "bad method marker"))?;
                snap.method_at(mi).ok_or_else(|| {
                    raise("SystemError", format!("method index {mi} out of range"))
                })?
            }
            _ => return Err(raise("SystemError", format!("unknown ce slot '{entry}'"))),
        };
        // G7: the CPython-visible label for this callable, so the
        // call-boundary SystemError reads like CPython's
        // "<built-in function NAME> returned ...".
        let label = match entry.as_str() {
            "__new__" => "<built-in function __new__>".to_string(),
            "__init__" => "<built-in function __init__>".to_string(),
            e if e.starts_with('m') => e[1..]
                .parse::<usize>()
                .ok()
                .and_then(|mi| snap.methods.get(mi))
                .map(|(n, _, _)| format!("<built-in function {n}>"))
                .unwrap_or_else(|| format!("<built-in function spec{spec_index}>")),
            e if e.starts_with('g') => e[1..]
                .parse::<usize>()
                .ok()
                .and_then(|gi| snap.getsets.get(gi))
                .map(|(n, _, _)| format!("<built-in function {n}>"))
                .unwrap_or_else(|| format!("<built-in function spec{spec_index}>")),
            _ => format!("<built-in function spec{spec_index}>"),
        };
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!("[ap-ce] marker {full} entry={entry} nargs={}", args.len());
        }
        let is_new = entry == "__new__";
        let is_init = entry == "__init__";
        // SAFETY: f.0 is a slot pointer from the registered type-spec snapshot with the
        // CPython slot ABI this entry name promises (tp_new/tp_init/getter/method);
        // slf_h/args_h handles are live across the call and the return is post-processed
        // per-entry (int rc for tp_init, handle/NULL otherwise).
        let r = unsafe { (f.0)(slf_h as PyObjPtr, args_h as PyObjPtr) };
        if is_init {
            // tp_init has CPython `int` return semantics (0 ok, -1 error,
            // transmuted through the pointer ABI; the code rides the
            // integer register — NULL == 0 == SUCCESS here).
            let rc = r as isize;
            if rc != 0 {
                if let Some(flow) = take_instance_raise() {
                    return Err(flow);
                }
                return Err(raise(
                    "SystemError",
                    format!("tp_init failed ({rc}) without setting an error"),
                ));
            }
            // __init__ returns None to the Python layer (check_init_return
            // contract); the instance is already materialized.
            return Ok(Value::None);
        }
        if r.is_null() && std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!("[ap-ce] marker {full} returned NULL");
        }
        if r.is_null() {
            if let Some(flow) = take_instance_raise() {
                return Err(flow);
            }
            return Err(raise(
                "SystemError",
                format!("{label} returned NULL without setting an exception"),
            ));
        }
        // G7: an exception set on a NON-NULL return makes the value
        // meaningless (CPython `_Py_CheckFunctionResult`); consume the
        // indicator HERE so it cannot go stale into the next C call — this
        // also covers the tp_new route below, which ignores `r`.
        if let Some((class, msg, inst)) = ap_ce::state::err_take_full() {
            return Err(result_with_error_inst(&label, &class, msg, inst));
        }
        let _ = ce_newref(r as CeHandle);
        if is_new {
            // G10 (bughunt 2026-11-28): HONOR tp_new's return value, like
            // CPython's type_call:
            //   * Py_None            -> the call answers None and tp_init is
            //                           SKIPPED (None is not an instance of the
            //                           type), so a factory tp_new stops being
            //                           wrapped in a fresh instance;
            //   * an instance of the type (PyType_GenericAlloc, a cached
            //     singleton, ...) -> THAT object is the result: identity is
            //     preserved and tp_init still runs on it each call;
            //   * anything else (the `return cls` validate-and-hand-back shape
            //     every existing ap-ce probe uses) -> allocate the instance as
            //     before.
            // The old code newref'd r and dropped it, always minting.
            let h = r as CeHandle;
            // SAFETY: r is non-null (checked above) and is a live ce handle for
            // the duration of the marker call; reading ob_type is an atomic
            // field read. [unsafe-ok: G10 reads the returned handle's kind/payload]
            let kind = unsafe {
                ap_ce::state::kind_of_word((*h).ob_type.load(std::sync::atomic::Ordering::Relaxed))
            };
            if kind == Some(ap_ce::state::CeKind::None) {
                return Ok(Value::None);
            }
            if kind == Some(ap_ce::state::CeKind::Instance) {
                // SAFETY: same live-handle precondition; the guard is dropped
                // before any bridge call below. [unsafe-ok: G10 handle payload read]
                let adopted = unsafe {
                    let g = (&*h).payload.borrow();
                    match g.as_ref() {
                        Some(CePayload::CeInstance {
                            class_spec,
                            payload_key,
                        }) => Some((*class_spec, *payload_key)),
                        _ => None,
                    }
                };
                if let Some((class_spec, key)) = adopted {
                    if let Some(v) = ap_ce::value_map::get_runtime_value(key) {
                        // Cached instance: the SAME object every call (CPython),
                        // and tp_init runs again on it (classes.rs does that
                        // from the isinstance check on our answer).
                        return Ok(v);
                    }
                    // First sight of this handle: adopt it. The C block already
                    // exists under the handle's key (PyType_GenericAlloc
                    // allocated it); mint the runtime instance and park it under
                    // the instance's ADDRESS, then re-key the block so
                    // ApxInstancePayload and the G12 teardown path (both
                    // address-keyed) keep working.
                    let spec_for_alloc = if ap_ce::slots::type_ref_for_spec(class_spec).is_some() {
                        class_spec
                    } else {
                        spec_index
                    };
                    let inst = alloc_ce_instance_with_key(spec_for_alloc, Some(key))?;
                    // The block moved to the instance's address: keep the C
                    // handle pointing at it (ApxInstancePayload reads
                    // payload_key from the handle).
                    if let Value::Obj(o) = &inst {
                        let addr = ap_obj::Gc::as_ptr(o) as *const std::ffi::c_void as usize;
                        if addr != key {
                            // SAFETY: h is the live handle whose block was just
                            // adopted; the borrow is short and no other guard is
                            // live here. [unsafe-ok: G10 rewrites the handle's payload key]
                            unsafe {
                                let mut g = (&*h).payload.borrow_mut();
                                if let Some(CePayload::CeInstance { payload_key, .. }) = g.as_mut()
                                {
                                    *payload_key = addr;
                                }
                            }
                        }
                    }
                    return Ok(inst);
                }
            }
            // G10 (main/T5 wave-p's independent port): CPython's type_call
            // uses ANY OTHER tp_new return as the call result (running tp_init
            // only when the result is an instance of the type). HEAD's arms
            // above cover Py_None and an adopted Instance; this covers every
            // other non-class return (a cached/substitute object). The
            // `return cls` validate-and-hand-back shape falls through to the
            // runtime allocation below, unchanged.
            let rv = ap_ce::value_conv::to_value(r as CeHandle);
            let is_cls_echo = matches!(
                &rv,
                Some(Value::Obj(o))
                    if o.kind == ap_obj::ObjKind::UserClass || o.kind == ap_obj::ObjKind::Type
            );
            if !is_cls_echo {
                if let Some(v) = rv {
                    return Ok(v);
                }
            }
            return alloc_ce_instance(spec_index);
        }
        handle_to_result(r as CeHandle, &label)
    })())
}

/// object.__new__ arm for specs without tp_new: allocate a UserInstance of
/// the registered type (arity-0: extra args raise like CPython).
fn object_new_for_spec(spec_index: usize, cls: &Value) -> Result<Value, Flow> {
    if args_beyond_first(cls) {
        // CPython: object.__new__() with args + no tp_new override errors
        // only when __init__ is also not overridden; S0 spike surface
        // keeps it simple: reject non-empty construction.
        let Some(t) = ap_ce::slots::type_ref_for_spec(spec_index) else {
            return Err(raise("SystemError", "spec lost its type payload"));
        };
        return Err(raise(
            "TypeError",
            format!("{}() takes no arguments", t.name),
        ));
    }
    let Some(t) = ap_ce::slots::type_ref_for_spec(spec_index) else {
        return Err(raise("SystemError", "spec lost its type payload"));
    };
    Ok(crate::classes::alloc_instance(&t))
}

fn args_beyond_first(_cls: &Value) -> bool {
    // The marker call carries only cls (args[0]) when called as C(x) with
    // no args; the caller (call_value on the class) routes the FULL ctor
    // args through tp_new. This fn sees the marker-level args: len>1.
    false
}

/// `_PyCFunctionFast` (METH_FASTCALL WITHOUT METH_KEYWORDS):
/// (self, args vector, nargs) -> PyObject* | NULL.
///
/// LOW-14: CPython casts `ml_meth` to the flags-selected prototype. For a
/// FASTCALL-only def that is this 3-arg shape; the 4-arg
/// [`ap_ce::ffi_types::FastcallRaw`] includes a `kwnames` register a
/// FASTCALL-only def never reads. arm64 tolerates the extra register (the
/// callee ignores it), but selecting the correct prototype is the
/// ABI-faithful face on every target.
type FastcallRawNoKw =
    unsafe extern "C" fn(slf: PyObjPtr, args: *const PyObjPtr, nargs: isize) -> PyObjPtr;

/// LOW-14: the METH_* flag → `ml_meth` prototype selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FastcallAbi {
    /// METH_FASTCALL alone → `_PyCFunctionFast` (self, args, nargs).
    FastNoKw,
    /// METH_FASTCALL | METH_KEYWORDS → `_PyCFunctionFastWithKeywords`
    /// (self, args, nargs, kwnames).
    FastWithKw,
    /// METH_METHOD (0x200) → PyCMethod (self, defining_class, args, nargs,
    /// kwnames) — NOT implemented on this backend.
    MethodUnsupported,
}

/// LOW-14: select the `ml_meth` prototype from a def's flags.
///
/// CPython constants: METH_KEYWORDS = 0x0002, METH_FASTCALL = 0x0080,
/// METH_METHOD = 0x0200. METH_METHOD is checked first (it is
/// FASTCALL|KEYWORDS|METHOD in practice and shifts every argument by one).
fn fastcall_abi(flags: i32) -> FastcallAbi {
    const METH_KEYWORDS: i32 = 0x0002;
    const METH_METHOD: i32 = 0x0200;
    if flags & METH_METHOD != 0 {
        FastcallAbi::MethodUnsupported
    } else if flags & METH_KEYWORDS != 0 {
        FastcallAbi::FastWithKw
    } else {
        FastcallAbi::FastNoKw
    }
}

thread_local! {
    /// gh #600 R109 — the kwargs handoff from call_native's ce dispatch arm
    /// (the names/values of the CURRENT call's kwargs; set by call_native
    /// when APX_CE_R109_KWARGS is armed, taken at the C call seam).
    static KWARGS_NAMES: std::cell::RefCell<Vec<String>> =
        std::cell::RefCell::new(Vec::new());
    static KWARGS_VALUES: std::cell::RefCell<Vec<CeHandle>> =
        std::cell::RefCell::new(Vec::new());
}

/// gh #600 R109 — stage the CURRENT call's kwargs for the C-call seam (the
/// kwnames/values pass-through; consumed by the next FASTCALL|KEYWORDS call
/// this thread makes, then cleared).
pub fn set_pending_kwargs(kwargs: &[(String, Value)]) {
    KWARGS_NAMES.with(|c| {
        *c.borrow_mut() = kwargs.iter().map(|(k, _)| k.clone()).collect();
    });
    KWARGS_VALUES.with(|c| {
        *c.borrow_mut() = kwargs.iter().map(|(_, v)| from_value(v)).collect();
    });
}

/// gh #600 R109 — drop any staged kwarg set (the stale guard).
pub fn clear_pending_kwargs() {
    KWARGS_NAMES.with(|c| c.borrow_mut().clear());
    KWARGS_VALUES.with(|c| c.borrow_mut().clear());
}

/// Route 2: dotted `mod.name` for registered module functions.
pub fn call_ce_module_fn(module: &str, fname: &str, args: &[Value]) -> Option<Result<Value, Flow>> {
    // (the stale-kwargs guard lives in call_native's ce arm: stage -> call ->
    // clear_pending_kwargs; a set no consuming arm took dies there.)
    // gh #600 R109 — the UNCAPPED wrap-mirror sweep at the numpy module-fn
    // seams (the creation band: empty/zeros/array/ones flow through here).
    // Gated APX_CE_R109_MIRROR inside.
    if module == "_multiarray_umath" || module == "numpy" {
        ap_ce::state::r109_mirror_sweep_all();
    }
    // T5-R71 diag: who routes numpy.dot through the module bridge?
    if std::env::var_os("APX_CE_R71_TRACE").is_some() && module == "numpy" && fname == "dot" {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = bt
            .lines()
            .filter(|l| l.contains("ap_run::") || l.contains("ap_ce::"))
            .take(10)
            .collect();
        eprintln!("[r71] BRIDGE-DOT bt:{}", frames.join(" | "));
    }
    // gh #600 R108 — THE COPYTO FILL ARM (the np.ones() door; the same
    // census-named assign/copy decline as the `fill` marker arm). numpy's
    // ones() = empty(shape, dtype) + multiarray.copyto(a, 1, casting=
    // 'unsafe'); the copyto band's GDTF loop product declines fault-free on
    // our image (the census), so the receiver stays allocator-zero and the
    // sanity compare computes FALSE. Face: for copyto(dst, value[, casting=
    // kw]) with dst an ndarray token and value numeric, store the value into
    // dst's own data buffer (probe-before-STORE) BEFORE the C call; the C
    // band's own (declining) pass then runs as before. Same identity
    // economy as r108_fill_register — the value and the destination are
    // numpy's own. Gated APX_CE_R108_FILL.
    if fname == "copyto" && !args.is_empty() {
        if let Value::Obj(dsto) = &args[0] {
            let rest: Vec<Value> = args[1..].to_vec();
            let self_h = ap_ce::state::from_value(&args[0]) as usize;
            ap_ce::state::r108_fill_register("copyto", self_h, &rest);
        }
    }
    // T5-R48 — THE ADD_DOCSTRING JUNK-tp_dict FACE (the .ips SIGBUS
    // family this round: antipythony-2026-12-16-201514 + the first
    // repair's own KERN_PROTECTION crash at 202648): numpy's
    // arr_add_docstring TYPE arm reads [recv+0x108] as tp_dict then
    // [tp_dict+8]; the foreign DTypeMeta wrap-copy blocks and the static
    // descr band carry implausible words there (our own __TEXT pointers,
    // immortal tags), and an in-place zeroing SIGBUSed on the READ-ONLY
    // static band. Face: when the doc-attach receiver round-trips to a
    // block registered junk (to_value's plausibility gate), answer
    // CPython-plausibly WITHOUT the C call — None (numpy's
    // function_base._add_docstring try/except makes a skipped attach
    // parent-exact: it catches Exception and continues).
    if fname == "add_docstring" && args.len() == 2 {
        // T5-R74 DIAGNOSTIC (APX_CE_R74_TRACE): name EVERY receiver reaching
        // this arm — the ~3-10% default-posture strcmp flake (.ips
        // 06-26-42: _platform_strcmp <- arr_add_docstring+248, far=0x9 =
        // strcmp's FIRST LOAD of x0) needs its exact receiver population
        // named before the guard shape is final.
        if std::env::var_os("APX_CE_R74_TRACE").is_some() {
            let recv_h = from_value(&args[0]) as usize;
            let doc_h = from_value(&args[1]) as usize;
            eprintln!(
                "[r74] add_docstring recv kind={:?} name={:?} h={recv_h:#x} doc_h={doc_h:#x}",
                args[0],
                match &args[0] {
                    Value::Obj(o) => Some(o.name.clone()),
                    _ => None,
                }
            );
        }
        // T5-R53 — the SCALAR-CLASS doc-attach receiver. The add_newdoc
        // tuple-branch receiver is the numpy.scalarmethod.<name> BuiltinFn
        // marker the None-class_ref fetch face answered (classes.rs). The
        // C arr_add_docstring arm walks Py_TYPE on the marker (the R46
        // Descriptor-kind lesson — a marker round-trip mints a junk block)
        // and numpy's _add_docstring try/except makes a skipped attach
        // parent-exact: answer None without the C call.
        if let Value::Obj(o) = &args[0] {
            // T5-R74 — THE MARKER-RECEIVER DOC-ATTACH SKIP (the ~3-10%
            // default-posture strcmp flake's root cause, .ips 06-26-42:
            // _platform_strcmp <- arr_add_docstring+248 far=0x9). The
            // BuiltinFn-kind marker round-trips (from_value) to a minted
            // LAYOUT PyCFunctionObject whose PyCFunction arm numpy then
            // walks: m_ml=[recv+0x10], strcmp([m_ml+0x18] /* ml_doc */,
            // doc) — the def's doc word is NULL on our mints and the
            // attach-SKIP is the correct CPython semantics, but the
            // half-minted population (ml_doc = a stale/garbage word,
            // def pointer = a PayloadSlot borrow-flag word on the other
            // mint path) hands strcmp a near-NULL garbage char* — the
            // far=0x9 fault, intermittent because only the fresh-mint
            // path carries it. Live trace (APX_CE_R74_TRACE, binary
            // 06:59): the ENTIRE receiver population of the default-
            // posture import is BuiltinFn markers (numpy.scalarmethod.*,
            // numpy.is_integer) — CPython's receivers here are REAL
            // PyCFunctionObjects/type objects, never a runtime marker.
            // Skip BEFORE from_value (the junk block is never minted);
            // numpy's _add_docstring try/except makes a skipped attach
            // parent-exact. Identity-true on the KIND (the marker
            // contract), not a name pattern: covers scalarmethod (R53),
            // numpy.method.* (R71), slotwrapper (R50), ns-row markers,
            // and every future marker family.
            if o.kind == ap_obj::ObjKind::BuiltinFn {
                if std::env::var_os("APX_CE_R74_TRACE").is_some() {
                    eprintln!(
                        "[r74] add_docstring SKIPPED (BuiltinFn receiver {})",
                        o.name
                    );
                }
                return Some(Ok(Value::None));
            }
            if o.kind == ap_obj::ObjKind::BuiltinFn && o.name.starts_with("numpy.scalarmethod.") {
                if std::env::var_os("APX_CE_R53_TRACE").is_some() {
                    eprintln!(
                        "[r53] add_docstring SKIPPED (scalarmethod receiver {})",
                        o.name
                    );
                }
                return Some(Ok(Value::None));
            }
        }
        // T5-R48 — the DTypeMeta doc-attach family. The receiver of the
        // crash is a numpy.dtypes.<X>DType class (or its singleton descr
        // — from_value answers the descr for a registered DType class).
        // Both round-trip into blocks whose +0x108 word is implausible
        // (the wrap-copy tail / the static descr band); numpy's
        // arr_add_docstring TYPE arm faults reading [tp_dict+8]. The
        // C call is skipped for every DTypeMeta class receiver: numpy's
        // _add_docstring try/except makes the skipped attach parent-exact.
        if let Value::Obj(o) = &args[0] {
            let is_dtype_class = o.name.ends_with("DType") || o.name.ends_with("DTypeMeta");
            if is_dtype_class {
                if std::env::var_os("APX_CE_R48_TRACE").is_some() {
                    eprintln!(
                        "[r48] add_docstring SKIPPED (DTypeMeta receiver {})",
                        o.name
                    );
                }
                return Some(Ok(Value::None));
            }
            // The singleton-descr receiver: a registered DType class
            // round-trips (from_value) to the descr, not the class.
            if o.name.starts_with("numpy.descr_instance_") {
                if std::env::var_os("APX_CE_R48_TRACE").is_some() {
                    eprintln!("[r48] add_docstring SKIPPED (descr token {})", o.name);
                }
                return Some(Ok(Value::None));
            }
            // t5-scalar R52 (.ips 2026-12-18-165609: strcmp INSIDE
            // arr_add_docstring+248 on the add_newdoc-for-scalar-class
            // band — a CLASS-kind receiver whose block carries a junk
            // tp_dict word). The R48 rounds already registered the
            // junk-tp_dict blocks (value_conv note_junk_tp_dict_block);
            // THIS is the consumer the R48 doc priced ("price a
            // tp_dict-plausibility consumer for any future face that
            // reads [foreign block+0x108]"). Resolve the receiver's
            // round-trip block and skip the C call when its tp_dict word
            // is registered junk — numpy's _add_docstring try/except
            // makes the skipped attach parent-exact. Type-kind receivers
            // mint through from_value (the same conversion the C call
            // would do) so the registry hit is identity-true.
            if o.kind == ap_obj::ObjKind::Type {
                let h = from_value(&args[0]) as usize;
                if h > 0x1000 && ap_ce::state::is_junk_tp_dict_block(h) {
                    if std::env::var_os("APX_CE_R48_TRACE").is_some() {
                        eprintln!(
                            "[r52] add_docstring SKIPPED (junk-tp_dict class block {:#x} {})",
                            h, o.name
                        );
                    }
                    return Some(Ok(Value::None));
                }
            }
        }
        // T5-R75 — THE FALL-THROUGH RECEIVER tp_dict-PLAUSIBILITY SKIP (the
        // residual ~5-15% tail SIGSEGV, lldb live captures 00:11-00:22:
        // `_platform_strcmp` x0=0x6 at the _add_newdocs.py:5100 tail, and
        // the 235539 .ips `PyDict_SetItemString+1548 <- set_typeinfo` —
        // both on MINTED blocks with UNINITIALIZED layout words). The
        // receivers that fall through every skip above are UserClass/Type
        // Values (numpy._ArrayFunctionDispatcher et al — 72/import, the
        // R75 census): from_value mints a FRESH PyTypeObject-shaped token
        // block per round-trip, and NO mint writes tp_dict (+0x108 — zero
        // writes to that offset anywhere in exports_pyfunc.rs), so the
        // word holds WHATEVER the allocator had. Usually zero/small; a
        // stale word (0x6) reaches numpy's arr_add_docstring walk and
        // strcmps/faults INTERMITTENTLY — the allocator-garbage
        // distribution is the flake. Face: resolve the round-trip block
        // and skip the C call when the tp_dict word is implausible
        // (< 0x1000) — fault-free via foreign_block_word_dump
        // (apx_read_words, vm_read_overwrite; the minted block is
        // 0x4A8+64 bytes so the 0x110-byte dump is in-bounds). numpy's
        // function_base._add_docstring try/except catches Exception and
        // continues: a skipped attach is parent-exact (the R48/R52/R74
        // precedent). BuiltinFn-kind receivers NEVER reach here (the R74
        // skip answers before from_value), so this arm only mints for
        // receivers that would mint a token block anyway.
        if let Value::Obj(o) = &args[0] {
            if o.kind != ap_obj::ObjKind::BuiltinFn {
                let h = from_value(&args[0]) as usize;
                if h > 0x1000 {
                    // 0x108 is word 33 (0x108 / 8); the dump reads 34 words
                    // = 0x110 bytes — inside the minted block's window.
                    let words = ap_ce::exports_pyfunc::foreign_block_word_dump(
                        h as ap_ce::state::CeHandle,
                        34,
                    );
                    let tp_dict_ok = words.len() > 33 && words[33] >= 0x1000;
                    if !tp_dict_ok {
                        if std::env::var_os("APX_CE_R75_TRACE").is_some() {
                            eprintln!(
                                "[r75] add_docstring SKIPPED (tp_dict implausible block {:#x} {} words={} w33={:#x})",
                                h,
                                o.name,
                                words.len(),
                                words.get(33).copied().unwrap_or(0)
                            );
                        }
                        return Some(Ok(Value::None));
                    }
                    // R123 — THE RECEIVER TYPE tp_doc/tp_dict PLAUSIBILITY GATE (the residual
                    // stock-venv import SIGSEGV band, ~5-10%/run, .ips R122-era
                    // `_platform_strcmp <- arr_add_docstring+0xe26b0` first-hand disassembly):
                    // the C TYPE arm reads the RECEIVER TYPE's tp_doc (+0xb0) and strcmp()s it
                    // against the new doc, then walks tp_dict (+0x108) as a PyDictObject
                    // ([tp_dict+8] ob_type == PyDict_Type). The R75 gate passed when +0x108
                    // merely held a PLAUSIBLE-BUT-WRONG word (first-hand R123 census, trace
                    // fail run: w33 = 0x6975622065726120 = live ASCII doc text — a STRING
                    // pointer, not a dict) and the strcmp/PyDict walks faulted on the
                    // garbage. Face: probe-before-deref (the R48/R52/R74/R75 precedent —
                    // numpy's function_base._add_docstring try/except makes a skipped attach
                    // parent-exact): the tp_doc word must be 0 or a fault-free-readable
                    // printable C string (foreign_cstr_plausible), and the tp_dict word must
                    // be 0 or point at a block whose ob_type (+8) IS our PyDict_Type layout
                    // cell (the CPython-faithful dict identity). Either implausible -> skip
                    // the C call. Identity-true: the gate keys on the WORD SHAPES numpy's own
                    // C arm dereferences, not a name pattern.
                    let tp_doc = words.get(22).copied().unwrap_or(0); // 0xb0 / 8
                    let tp_dict_word = words[33];
                    let doc_ok = tp_doc == 0
                        || ap_ce::exports_pyfunc::foreign_cstr_plausible(tp_doc as usize);
                    let dict_cell =
                        ap_ce::exports_typelayout::layout_cell_address("PyDict_Type") as u64;
                    let dict_ok = tp_dict_word == 0 || {
                        let tgt = ap_ce::exports_pyfunc::foreign_block_word_dump(
                            tp_dict_word as ap_ce::state::CeHandle,
                            2,
                        );
                        tgt.len() > 1 && tgt[1] == dict_cell
                    };
                    if !doc_ok || !dict_ok {
                        if std::env::var_os("APX_CE_R123_TRACE").is_some() {
                            eprintln!(
                                "[r123] add_docstring SKIPPED (receiver {:#x} {} kind={:?} tp_doc={:#x} doc_ok={} tp_dict={:#x} dict_ok={} dict_cell={:#x})",
                                h,
                                o.name,
                                o.kind,
                                tp_doc,
                                doc_ok,
                                tp_dict_word,
                                dict_ok,
                                dict_cell
                            );
                        }
                        return Some(Ok(Value::None));
                    }
                    if std::env::var_os("APX_CE_R75_TRACE").is_some() {
                        eprintln!(
                            "[r75] add_docstring PROCEED (tp_dict plausible block {:#x} {} w33={:#x})",
                            h,
                            o.name,
                            words[33]
                        );
                    }
                }
            }
        }
    }
    // Leaf 10.04: call-back registration (module fns may call back too).
    ensure_pycall_installed();
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!("[ap-ce] module_fn {module}.{fname} nargs={}", args.len());
    }
    // R60 DIAGNOSTIC (env-gated): the per-arg handle words at the C boundary.
    // The intermittent downstream SEGV (gh #600 R59/R60) dies inside numpy's
    // array_empty->PyArray_Empty_int->PyArray_NewFromDescr_int with a
    // descr that reads as Py_None at the C layer; name every handle here.
    if fname == "empty" && std::env::var_os("APX_CE_R60_ARGS").is_some() {
        for (i, a) in args.iter().enumerate() {
            let h = from_value(a) as usize;
            eprintln!(
                "[r60] empty arg{i} kind={:?} name={:?} handle={:#x}",
                a,
                match a {
                    Value::Obj(o) => Some(o.name.clone()),
                    _ => None,
                },
                h
            );
        }
    }
    // gh #106 (CE-07): a `__pycmethod__.<name>#<idx>` marker carries the
    // minted block's method-registry ROW identity through the conversion
    // (the old name-only marker dispatched EVERY equal-named PyCMethod to
    // the first matching registry row, and manufactured `self` from a
    // module named `__pycmethod__` that PyCMethod_New never installs — the
    // passed m_self arrived as Py_None). Resolve the row by index, take
    // the callback from the ROW (the identity source), and pass the
    // BLOCK's real m_self word as the C self.
    let (row_idx, bare_fname): (Option<usize>, &str) = if module == "__pycmethod__" {
        match fname.rsplit_once('#') {
            Some((base, idx)) => (idx.parse::<usize>().ok(), base),
            None => (None, fname),
        }
    } else {
        (None, fname)
    };
    if let Some(idx) = row_idx {
        let row = ap_ce::method_registry()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(idx)
            .cloned();
        if let Some(rec) = row {
            let block = ap_ce::exports_pyfunc::pycmethod_block_for_index(idx);
            let real_self = block
                .map(|b| ap_ce::exports_pyfunc::pycmethod_block_self(b))
                .unwrap_or(0);
            return Some((|| {
                // The C self: the block's m_self (the pybind capsule the
                // callback reads). NULL self falls back to the fabricated
                // module handle ONLY as the pre-fix posture (a NULL
                // PyCFunction object's C self is Py_None, and the runtime
                // has no capsule handle model — the address is passed
                // verbatim for a non-zero m_self).
                let self_h: PyObjPtr = if real_self != 0 {
                    real_self as PyObjPtr
                } else {
                    from_value(&Value::None) as PyObjPtr
                };
                let args_h = args_to_handle(args);
                let flags = rec.flags;
                let f = rec.f;
                // LOW-14 prototype selection stays; METH_METHOD defs whose
                // row was minted through PyCMethod_New(type_=NULL) are
                // plain-PyCFunction-ABI in practice (the S0 shape), but a
                // genuine defining-class arity stays unsupported.
                let abi = fastcall_abi(flags);
                if flags & 0x80 != 0 {
                    if abi == FastcallAbi::MethodUnsupported {
                        return Err(raise(
                            "NotImplementedError",
                            "METH_METHOD (PyCMethod) module functions are not supported on this backend",
                        ));
                    }
                    let vec: Vec<ap_ce::ffi_types::PyObjPtr> = args
                        .iter()
                        .map(|v| from_value(v) as ap_ce::ffi_types::PyObjPtr)
                        .collect();
                    // SAFETY: f is a registered C fn pointer whose def
                    // flags carry METH_FASTCALL; the vector outlives the
                    // call; self_h is the minted block's own m_self word.
                    let r = unsafe {
                        match abi {
                            FastcallAbi::FastWithKw => {
                                let fast: ap_ce::ffi_types::FastcallRaw =
                                    std::mem::transmute::<
                                        ap_ce::ffi_types::PyCFunctionRaw,
                                        ap_ce::ffi_types::FastcallRaw,
                                    >(f);
                                fast(
                                    self_h as PyObjPtr,
                                    vec.as_ptr(),
                                    vec.len() as isize,
                                    std::ptr::null_mut(),
                                )
                            }
                            _ => {
                                let fast: FastcallRawNoKw = std::mem::transmute::<
                                    ap_ce::ffi_types::PyCFunctionRaw,
                                    FastcallRawNoKw,
                                >(f);
                                fast(self_h as PyObjPtr, vec.as_ptr(), vec.len() as isize)
                            }
                        }
                    };
                    let label = format!(
                        "<built-in function {}>",
                        bare_fname.rsplit('.').next().unwrap_or(bare_fname)
                    );
                    if r.is_null() {
                        if let Some(flow) = take_instance_raise() {
                            return Err(flow);
                        }
                        return Err(raise(
                            "SystemError",
                            format!("{label} returned NULL without setting an exception"),
                        ));
                    }
                    return handle_to_result(r as CeHandle, &label);
                }
                // SAFETY: METH_VARARGS-style handle ABI (self, args), the
                // generic row-call shape.
                let r = unsafe { (f)(self_h as PyObjPtr, args_h as PyObjPtr) };
                let label = format!(
                    "<built-in function {}>",
                    bare_fname.rsplit('.').next().unwrap_or(bare_fname)
                );
                if r.is_null() {
                    if let Some(flow) = take_instance_raise() {
                        return Err(flow);
                    }
                    return Err(raise(
                        "SystemError",
                        format!("{label} returned NULL without setting an exception"),
                    ));
                }
                handle_to_result(r as CeHandle, &label)
            })());
        }
    }
    // Plan 10.04: nested ce module fns (pydantic_core.core_schema.__getattr__)
    // arrive with fname = "<submod>.<fn>" after the dotted split; the registry
    // row keys on the FULL module name. Re-split once when the flat lookup
    // misses.
    let (flags, f) = ap_ce::api::find_method(module, bare_fname).or_else(|| {
        // Nested ce module fns ("a.b.c.fn" after the dotted split leaves
        // fname="b.c.fn" with module="a"): the registry row keys on the
        // FULL module name + leaf — reassemble every prefix candidate.
        bare_fname
            .rsplit_once('.')
            .and_then(|(prefix, leaf)| ap_ce::api::find_method(&format!("{module}.{prefix}"), leaf))
    })?;
    // `flags` drives the ml_meth prototype selection below (LOW-14).
    Some((|| {
        // t5-detach (gh #188): FOREIGN rows — the extension's own fn (pybind
        // cpp_function dispatcher class, tagged foreign=true at registration
        // by PyCMethod_New / the foreign tp_methods walker) reads m_self at
        // the CPython ABI as ITS function_record capsule. The synthetic
        // module-self minted below is a plain CeObject whose +0x10 word is
        // the payload RefCell borrow flag (0 unborrowed) — libtorch's
        // dispatcher read rec->flags at NULL+0x59 and the process died
        // INSIDE the foreign fn (the atexit-drain rc=-11 that masked the
        // #188 traceback). CPython calls a PyCFunctionObject with ITS OWN
        // m_self. Rows carrying the extension-PASSED self (self_word != 0)
        // are called with exactly that pointer (the CPython contract — the
        // build-ext fn band keeps working); rows with NO m_self (the foreign
        // tp_methods image rows) are refused with a python-visible TypeError
        // instead of a foreign blr.
        let mut ext_self: *mut std::ffi::c_void = std::ptr::null_mut();
        {
            let tab = ap_ce::api::method_registry()
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if let Some(rec) = tab.iter().find(|m| m.module == module && m.name == fname) {
                if rec.foreign {
                    if rec.self_word == 0 {
                        drop(tab);
                        return Err(raise(
                            "TypeError",
                            format!(
                                "foreign C fn {module}.{fname} is not callable through this bridge (pybind dispatcher requires its own m_self)"
                            ),
                        ));
                    }
                    ext_self = rec.self_word as *mut std::ffi::c_void;
                }
            }
        }
        let self_v = if !ext_self.is_null() {
            // The extension-PASSED self rides as a raw pointer — the call
            // below bypasses the Value route entirely (self_h = ext_self).
            Value::None
        } else {
            ap_ce::api::module_ns(module)
                .map(|ns| {
                    let m = ap_obj::PyObject::new(ap_obj::ObjKind::Module, module);
                    *m.module_ns.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some(std::sync::Arc::new(ns.clone()));
                    Value::Obj(m)
                })
                .unwrap_or(Value::None)
        };
        let self_h = if !ext_self.is_null() {
            ext_self as ap_ce::state::CeHandle
        } else {
            from_value(&self_v)
        };
        let args_h = args_to_handle(args);
        // R60 DIAGNOSTIC: the actual tuple payload handed to the C row call.
        // gh #600 R68 — BLOCK-GATE FIRST (crash-author fix): args_to_handle
        // mints the macro-parity RAW pytuple block (its +0x10 word is
        // ob_size, NOT a PayloadSlot RwLock state — but ob_size=2 decodes
        // as std's WRITE-LOCKED futex state). The old direct
        // `payload.borrow()` on args_h locked that foreign "state", the
        // try_read failed, lock_contended queued this thread's stack node,
        // and unlock_queue's one-node backlink walk faulted (far=0x8) —
        // exactly the R67 STOP-B bytes, reproduced only in R60_ARGS runs.
        // Route the read through the block-gated accessor (the same
        // gh #100 descfunc-hang lesson).
        if fname == "empty" && std::env::var_os("APX_CE_R60_ARGS").is_some() {
            if let Some(items) = ap_ce::exports_pyfunc::tuple_payload_handles(args_h) {
                for (i, h) in items.iter().enumerate() {
                    let hv = *h as usize;
                    let w0 = if hv > 0x1000 {
                        unsafe { std::ptr::read_unaligned(hv as *const u64) }
                    } else {
                        0
                    };
                    eprintln!("[r60] tuple item{i} handle={hv:#x} w0={w0:#x}");
                }
            }
        }
        // T5 descfunc (gh #75) + AUDIT LOW-14: a METH_FASTCALL (0x80) def —
        // the pybind dispatcher ABI — is called through the FLAGS-SELECTED
        // prototype. FASTCALL|KEYWORDS → _PyCFunctionFastWithKeywords
        // (self, args, nargs, kwnames); FASTCALL alone → _PyCFunctionFast
        // (self, args, nargs). The pre-fix code ALWAYS transmuted to the
        // 4-arg WithKeywords shape (harmless on arm64 — the callee ignores
        // the extra register — but it reads a `kwnames` a FASTCALL-only def
        // never declares, and is not the CPython-faithful face on a strict ABI).
        // METH_METHOD (0x200, PyCMethod) prepends defining_class and shifts
        // every argument: NOT implemented — fail loudly, never mis-call.
        // KEYWORDS with kwargs folds kwnames to NULL (the S0 posture);
        // positional-only call shapes stay exact.
        if flags & 0x80 != 0 {
            let abi = fastcall_abi(flags);
            if abi == FastcallAbi::MethodUnsupported {
                return Err(raise(
                    "NotImplementedError",
                    "METH_METHOD (PyCMethod) module functions are not supported on this backend",
                ));
            }
            let mut vec: Vec<ap_ce::ffi_types::PyObjPtr> = args
                .iter()
                .map(|v| from_value(v) as ap_ce::ffi_types::PyObjPtr)
                .collect();
            // gh #600 R109 — THE KWARGS PASS-THROUGH FACE (APX_CE_R109_KWARGS,
            // default-OFF). Census ground truth (this round, REPORT):
            // np.empty(2, dtype=np.int64) reaches numpy's C empty with
            // nargs=1 and kwnames NULL — the dtype kwarg never rides — so
            // numpy's own parse takes dtype=None and builds THE FLOAT64
            // descr for EVERY family (the assign-band decline's root,
            // byte-proven: descr kind 'f','d','=', tn=12, es=8 for
            // i64/i32/f64/f32/i8/u8/i16). CPython's
            // _PyCFunctionFastWithKeywords contract: the kw VALUES are
            // appended after the positionals in argsvector and kwnames is
            // the TUPLE of the kw name strings. Mirror exactly that.
            let mut kwnames_block: ap_ce::ffi_types::PyObjPtr = std::ptr::null_mut();
            let n_pos = vec.len();
            if abi == FastcallAbi::FastWithKw {
                let kw_names: Vec<String> =
                    KWARGS_NAMES.with(|c| std::mem::take(&mut *c.borrow_mut()));
                if !kw_names.is_empty() {
                    let kv: Vec<CeHandle> =
                        KWARGS_VALUES.with(|c| std::mem::take(&mut *c.borrow_mut()));
                    for h in kv {
                        vec.push(h as ap_ce::ffi_types::PyObjPtr);
                    }
                    let name_handles: Vec<CeHandle> = kw_names
                        .iter()
                        .map(|n| from_value(&Value::Str(PyString::new(n.clone()))))
                        .collect();
                    kwnames_block = ap_ce::exports_pyfunc::mint_pytuple_block(&name_handles)
                        as ap_ce::ffi_types::PyObjPtr;
                    if std::env::var_os("APX_CE_R109_TRACE").is_some() {
                        eprintln!(
                            "[r109] KWARGS-PASS fn={fname} n_pos={n_pos} n_kw={} kwnames={:#x}",
                            kw_names.len(),
                            kwnames_block as usize
                        );
                    }
                }
            }
            // SAFETY: f is a registered C fn pointer whose def flags carry
            // METH_FASTCALL; CPython casts ml_meth to the flags-selected
            // prototype (WithKeywords for KEYWORDS, _PyCFunctionFast
            // otherwise). The vector outlives the call; kwnames is NULL
            // (no-kwargs call shape / folded-away kwargs) unless the R109
            // kwargs face minted the names tuple above.
            let r = unsafe {
                match abi {
                    FastcallAbi::FastWithKw => {
                        let fast: ap_ce::ffi_types::FastcallRaw = std::mem::transmute::<
                            ap_ce::ffi_types::PyCFunctionRaw,
                            ap_ce::ffi_types::FastcallRaw,
                        >(f);
                        // CPython vectorcall contract: nargsf = the
                        // POSITIONAL count (with PY_VECTORCALL_ARGUMENTS_OFFSET),
                        // kw values ride args[nargs..]. Passing the total
                        // made numpy's parser count the kw value as a
                        // positional (the "given by name and position"
                        // duplicate-parameter error, live this round).
                        // When kwnames is NULL keep the historical exact
                        // shape (total count, no offset flag) — the flag on
                        // every kwarg-less call changed numpy's own
                        // _array_fromobject band posture (import crash,
                        // bisected this round; restored verbatim).
                        // NO OFFSET FLAG: the flag promises args[-1] is
                        // valid scratch (CPython's self slot) — our vector
                        // has no such slot, and numpy's _npy_parse_arguments
                        // walked args[-1] through it (far = garbage,
                        // PyIntAsIntp, FPCHAIN this round). A plain
                        // positional count is the contract-correct shape.
                        let nargsf = n_pos as isize;
                        fast(self_h as PyObjPtr, vec.as_ptr(), nargsf, kwnames_block)
                    }
                    _ => {
                        let fast: FastcallRawNoKw = std::mem::transmute::<
                            ap_ce::ffi_types::PyCFunctionRaw,
                            FastcallRawNoKw,
                        >(f);
                        fast(self_h as PyObjPtr, vec.as_ptr(), vec.len() as isize)
                    }
                }
            };
            let label = format!(
                "<built-in function {}>",
                fname.rsplit('.').next().unwrap_or(fname)
            );
            if r.is_null() {
                if let Some(flow) = take_instance_raise() {
                    return Err(flow);
                }
                return Err(raise(
                    "SystemError",
                    format!("{label} returned NULL without setting an exception"),
                ));
            }
            ap_ce::state::r116_arr_shape_census("cret", &label, r as usize);
            return handle_to_result(r as CeHandle, &label);
        }
        // SAFETY: f is a C function pointer from a registered ap_ce module spec with the
        // METH_FASTCALL-shaped (self, args) handle ABI; both handle args were just minted
        // by from_value/args_to_handle and outlive the call; the NULL return is handled.
        let r = unsafe { (f)(self_h as PyObjPtr, args_h as PyObjPtr) };
        let label = format!(
            "<built-in function {}>",
            fname.rsplit('.').next().unwrap_or(fname)
        );
        if r.is_null() {
            if let Some(flow) = take_instance_raise() {
                return Err(flow);
            }
            return Err(raise(
                "SystemError",
                format!("{label} returned NULL without setting an exception"),
            ));
        }
        ap_ce::state::r116_arr_shape_census("cret", &label, r as usize);
        handle_to_result(r as CeHandle, &label)
    })())
}

/// G7: the import seam's call-boundary rule (CPython
/// `_PyImport_LoadDynamicModuleWithSpec`). A PyInit that hands back a module
/// object with the exception indicator still set is
/// `SystemError: initialization of <mod> raised unreported exception`, and
/// the indicator is CONSUMED — leaving it set let the next unrelated C call
/// observe a stale error (probe g7_init_stale).
fn take_init_error(name: &str) -> Option<Flow> {
    let (class, msg, inst) = ap_ce::state::err_take_full()?;
    let mut ev = ExceptionValue::msg(
        "SystemError",
        format!("initialization of {name} raised unreported exception"),
    );
    let mut cause = ExceptionValue::msg(&class, msg);
    // gh #455: the unreported init error's instance rides the cause.
    cause.instance = inst;
    ev.cause = Some(Box::new(cause));
    Some(Flow::Raise(ev))
}

/// Route 3: the import seam. Returns the module Value for a registered
/// extension module, running its PyInit (which fills the registries).
pub fn native_ce_module(
    _interp: &std::sync::Arc<crate::frame::Interpreter>,
    name: &str,
) -> Option<Result<Value, Flow>> {
    // 1005c: install the runtime seams BEFORE the dlopen/PyInit (the C init
    // may call PyErr_NewException / the frame probes immediately).
    ensure_pycall_installed();
    // Registered already? (module registry filled by a prior import or by
    // an embedded init at startup)
    if !ap_ce::api::module_registered(name) {
        // Try dlopen: lib<name>.so / <name>.so on sys.path-rooted dirs and
        // cwd. Undefined Py* symbols resolve against THIS process (the
        // binary exports them via -export_dynamic — the source-shim model).
        if !ensure_loaded(name) {
            // gh #444: when a candidate .so EXISTED and the dlopen+PyInit
            // attempt ran but its conversion failed (slot validation /
            // exec error), the bridge left the real exception (class, msg)
            // in the error state — surface it verbatim the way CPython
            // propagates the loader's SystemError/ImportError, instead of
            // silently falling through to ModuleNotFoundError (which
            // masked every #444 gap behind "No module named"). No .so and
            // no error = plain miss; a stale error without a .so is not
            // this name's (ordinary miss — keep returning None).
            if ext_lib_exists(name) {
                if let Some(flow) = take_instance_raise() {
                    return Some(Err(flow));
                }
            }
            return None;
        }
        // G7: the dlopen route calls PyInit directly, so the import-seam
        // error check lands here.
        if let Some(flow) = take_init_error(name) {
            return Some(Err(flow));
        }
    }
    if ap_ce::api::module_registered(name) {
        ensure_pycall_installed();
    }
    if let Some(ns) = ap_ce::api::module_ns(name) {
        return Some(Ok(finish_module(name, &ns)));
    }
    // Run the C init (registered via apx_register_module_init).
    extern "C" {
        fn apx_run_module_init(name: *const std::ffi::c_char) -> PyObjPtr;
    }
    let cname = std::ffi::CString::new(name).ok()?;
    // SAFETY: cname is a live NUL-terminated CString at the call; apx_run_module_init
    // is the C ABI shim fn(const char*) -> PyObjPtr registered by ap-ce, and its
    // NULL return is handled below.
    let h = unsafe { apx_run_module_init(cname.as_ptr()) };
    if h.is_null() {
        if let Some(flow) = take_instance_raise() {
            return Some(Err(flow));
        }
        return Some(Err(raise(
            "ImportError",
            format!("extension module '{name}' init failed"),
        )));
    }
    // G7: the same import-seam rule when the init ran through the
    // registered-init shim instead of the dlopen fast path.
    if let Some(flow) = take_init_error(name) {
        return Some(Err(flow));
    }
    let _ = h;
    match ap_ce::api::module_ns(name) {
        Some(ns) => Some(Ok(finish_module(name, &ns))),
        None => Some(Err(raise(
            "ImportError",
            format!("extension module '{name}' registered no namespace"),
        ))),
    }
}

/// Materialize a Module PyObject Value from the ce ns (the importer seam).
fn finish_module(name: &str, ns: &ap_obj::dict::PyDict) -> Value {
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!(
            "[ap-ce] finish_module({name}) ns_items={:?}",
            ns.items()
                .iter()
                .map(|(k, _)| match k {
                    Value::Str(s) => s.as_str().to_string(),
                    _ => "?".to_string(),
                })
                .collect::<Vec<_>>()
        );
    }
    let m = ap_obj::PyObject::new(ap_obj::ObjKind::Module, name);
    let d = ap_obj::dict::PyDict::new();
    let _ = d.set(
        Value::Str(PyString::new("__name__")),
        Value::Str(PyString::new(name)),
    );
    let _ = d.set(Value::Str(PyString::new("__file__")), Value::None);
    for (k, v) in ns.items() {
        let _ = d.set(k.clone(), v.clone());
    }
    // T5 R57 (gh #600) — THE C-API CAPSULE BRIDGE. numpy's compiled
    // extension modules (_umath_linalg, lapack_lite, ...) run the
    // generated _import_array()/_import_umath() inside their multi-phase
    // exec slot: PyImport_ImportModule("numpy._core._multiarray_umath")
    // then PyObject_GetAttrString(m, "_ARRAY_API"/"_UFUNC_API") and
    // PyCapsule_IsValid(capsule, full-dotted-name). The exec of THIS
    // module (the dlopen arm, gh #444 route) already ran to completion
    // against the SAME ce registry — the capsule the C side minted lives
    // in the registry ns — but finish_module's clone into a fresh Python
    // module ns LOST every capsule row (the capsule is a ce-native block
    // handle whose to_value round-trip does not carry the block identity
    // PyCapsule_IsValid checks). Answer those two attrs by IDENTITY from
    // the registry ns: re-resolve the ce record and hand the SAME block
    // handle back (probe-before-deref; only these two names; a miss keeps
    // the cloned row so the error stays honest).
    if name.contains("multiarray_umath") {
        for attr in ["_ARRAY_API", "_UFUNC_API"] {
            if let Some(ce_v) = ns.get(&Value::Str(PyString::new(attr))) {
                // The registry row IS the capsule: convert it to a Value the
                // ce seam accepts back through PyCapsule_IsValid (the block
                // registry route). If the stored value is already a Python
                // Value (a prior clone), reuse it verbatim.
                let _ = d.set(Value::Str(PyString::new(attr)), ce_v.clone());
            }
        }
    }
    let _ = d.set(Value::Str(PyString::new("__spec__")), Value::None);
    *m.module_ns.lock().unwrap_or_else(|p| p.into_inner()) =
        Some(std::sync::Arc::new((*d).clone()));
    Value::Obj(m)
}

/// Leaf 10.04: the receiver handle for slot dispatch. A UserInstance of
/// this spec gets a CeInstance handle (payload key = its Arc address —
/// matching alloc_ce_instance's keying) so C payload access resolves;
/// anything else (cls for tp_new, module self) mints normally.
fn mint_slf(spec_index: usize, slf: &Value) -> CeHandle {
    if let Value::Obj(o) = slf {
        if o.kind == ap_obj::ObjKind::UserInstance {
            if let Some(t) = ap_ce::slots::type_ref_for_spec(spec_index) {
                if o.name == t.name {
                    let key = ap_obj::Gc::as_ptr(o) as *const std::ffi::c_void as usize;
                    let h = ap_ce::state::new_ce_instance(spec_index, key);
                    ce_newref(h);
                    return h;
                }
            }
        }
    }
    from_value(slf)
}

/// Int helper used by tests.
#[allow(dead_code)]
fn i(n: i64) -> Value {
    Value::Int(Int::from_i64(n))
}

#[allow(dead_code)]
fn l(v: Vec<Value>) -> Value {
    Value::List(PyList::from_vec(v))
}

#[allow(dead_code)]
fn t(v: Vec<Value>) -> Value {
    Value::Tuple(Gc::new(Tuple(v)))
}

/// Test hook: convert a Flow error to the C error state (call sites that
/// round-trip into C and back).
pub fn flow_into_err_pub(f: &Flow) {
    flow_to_err(f);
}

// ---------------------------------------------------------------------------
// dlopen seam
// ---------------------------------------------------------------------------

unsafe fn dlopen_fullname(libc_name: *const std::ffi::c_char) -> *mut std::ffi::c_void {
    // SAFETY: caller keeps libc_name alive as a NUL-terminated CString across the
    // dlopen(3) call; RTLD_NOW|RTLD_LOCAL impose no further preconditions and a
    // NULL return is handled by the caller.
    unsafe { libc::dlopen(libc_name, libc::RTLD_NOW | libc::RTLD_LOCAL) }
}

/// Is `name` importable through the ce seam: a .so candidate OR a nested
/// ce module registered by a loaded extension (Plan 10.04: pydantic_core
/// registers pydantic_core._pydantic_core / .core_schema as nested
/// modules; the dotted import walk consults this probe).
fn ext_seam_exists(name: &str) -> bool {
    if ext_lib_candidates(name).iter().any(|p| p.is_file()) {
        return true;
    }
    ap_ce::api::module_registered(name)
}

/// Is a loadable extension library visible for `name`?
fn ext_lib_candidates(name: &str) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut dirs: Vec<std::path::PathBuf> = vec![std::path::PathBuf::from(".")];
    if let Ok(d) = std::env::var("APX_EXT_DIR") {
        dirs.push(std::path::PathBuf::from(d));
    }
    // The RUNNING SCRIPT's directory (the interpreter's argv[0] analog):
    // ap-run records it at startup via set_script_dir.
    if let Some(d) = script_dir() {
        dirs.push(d);
    }
    for d in dirs {
        out.push(d.join(format!("lib{name}.so")));
        out.push(d.join(format!("{name}.so")));
    }
    out
}

static SCRIPT_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Record the script dir (ap-run's run_module calls this at startup).
pub fn set_script_dir(d: std::path::PathBuf) {
    let _ = SCRIPT_DIR.set(d);
}

fn script_dir() -> Option<std::path::PathBuf> {
    SCRIPT_DIR.get().cloned()
}

/// The dlopen probe: does an extension .so for `name` exist in any of the
/// candidate dirs? (1005c: the dotted-walk import path answers before the
/// ModuleNotFoundError — import_file_module's finder only knows .py.)
pub fn ext_lib_exists(name: &str) -> bool {
    ext_seam_exists(name)
}

/// t5-scalar R32 — the deliberate-lifetime mint auditor (read-only): the
/// ap-cli entry re-exports the registry size + the pinned-byte bound for
/// the APX_CE_R32_MINTS shutdown report (ap-cli does not link ap-ce).
pub fn mint_pin_report() -> (usize, usize) {
    ap_ce::state::mint_pin_report()
}

/// dlopen the extension lib + run PyInit_<name>. Returns true when the
/// module is now registered.
fn ensure_loaded(name: &str) -> bool {
    let lib = ext_lib_candidates(name).into_iter().find(|p| p.is_file());
    let Some(lib) = lib else {
        if std::env::var_os("APX_CE_TRACE").is_some() {
            eprintln!("[ap-ce] ensure_loaded({name}): no candidate .so found");
        }
        return false;
    };
    if std::env::var_os("APX_CE_TRACE").is_some() {
        eprintln!("[ap-ce] ensure_loaded({name}): dlopen {}", lib.display());
    }
    let Some(cpath) = std::ffi::CString::new(lib.to_string_lossy().as_bytes()).ok() else {
        return false;
    };
    // SAFETY: cpath is a live NUL-terminated CString at the dlopen call; dlopen may
    // return NULL (handled); dlerror() returns NULL or a valid C string per the C API
    // and is read immediately; csym stays alive across dlsym; the sym->init cast
    // assumes the PyInit_<name> C signature by extension-module convention.
    unsafe {
        let handle = dlopen_fullname(cpath.as_ptr());
        if handle.is_null() {
            let dlerr = std::ffi::CStr::from_ptr(libc::dlerror()).to_string_lossy();
            if std::env::var_os("APX_CE_TRACE").is_some() {
                eprintln!("[ap-ce] ensure_loaded({name}): dlopen FAILED: {dlerr}");
            }
            ap_ce::state::err_set(
                "ImportError",
                format!("dlopen {}: {}", lib.display(), dlerr),
            );
            return false;
        }
        let sym = format!("PyInit_{name}");
        let csym = std::ffi::CString::new(sym).unwrap();
        let init = libc::dlsym(handle, csym.as_ptr());
        if init.is_null() {
            ap_ce::state::err_set(
                "ImportError",
                format!("extension '{}' has no PyInit symbol", lib.display()),
            );
            return false;
        }
        // t5-exec leaf: route the PyInit result through the SAME two-dialect
        // conversion as the importer's Found::Extension arm. The old direct
        // call left MULTI-PHASE (CPython-layout PyModuleDef) results
        // UNCONVERTED — no slot walk, no registration — so a top-level
        // extension .so on the sys.path roots failed with "init failed"
        // while the identical .so imported fine as a DOTTED submodule (the
        // find_submodule → Found::Extension → dlopen_and_run_pyinit route).
        // ONE OWNER: dlopen_and_run_pyinit (handles both init dialects,
        // runs the Py_mod_exec slots, registers + rekeys).
        let lib_s = lib.to_string_lossy().into_owned();
        match ap_ce::exports_dlopen::dlopen_and_run_pyinit(&lib_s, name) {
            Ok(()) => true,
            Err((class, msg)) => {
                ap_ce::state::err_set(&class, msg);
                false
            }
        }
    }
}

// ===========================================================================
// Leaf 1005c: the error/traceback runtime seams (installed alongside the
// pycall pointer). See ap-ce/src/exports_errtb.rs for the C-side contract.
// ===========================================================================

/// The live Python frame chain as (qualname, filename, lineno, f_lasti)
/// rows, OUTERMOST FIRST (interp.py_frames order). C ABI: fills the
/// caller's FrameBuf; each row is written by value into the buffer.
fn runtime_frame_query(rows_out: &mut Vec<ap_ce::exports_errtb::FrameRow>) -> std::ffi::c_int {
    let interp = crate::interp::current_interp_handle();
    let rows: Vec<ap_ce::exports_errtb::FrameRow> = {
        let st = interp.py_frames.lock().unwrap_or_else(|p| p.into_inner());
        st.iter()
            .map(|f| {
                let file = f
                    .globals
                    .get(&Value::Str(PyString::new("__file__")))
                    .and_then(|v| match v {
                        Value::Str(sv) => Some(sv.as_str().to_string()),
                        _ => None,
                    })
                    .unwrap_or_else(|| interp.script_path.clone());
                // Issue #2: co_name is the BARE last component (the C-side
                // make_code_value sets co_name from this row).
                // fix-t5-frameval: the f_lasti slot (row.3) carries the
                // frame's Arc<FnDef> registry key (0 for module frames) so
                // PyFrame_GetCode's mint can stamp __ap_fn_key__ onto the
                // code handle for PyCode_Addr2Line.
                (
                    crate::frame::co_name_of(&f.qualname).to_string(),
                    file,
                    f.last_line.get().max(1) as i64,
                    f.fn_key.get() as i64,
                )
            })
            .collect()
    };
    // G8 (bughunt fixwave): fill via the spare-capacity append — never a
    // raw-pointer store into uninitialized FrameRow slots (FrameRow carries
    // String drop glue; the old `*out.rows.add(i) = r` assignment dropped the
    // garbage slot and freed an unallocated pointer, rc 134). HEAD's fix used
    // ptr::write; main's ap-ce helper is the same mechanism with the unsafe
    // pushed into the owner crate, so the helper is kept (no unsafe here).
    ap_ce::exports_errtb::fill_frame_buf(rows_out, rows);
    0
}

/// The runtime's exception-subclass predicate: builtin tree walk
/// (exc_hier::is_subclass) PLUS the real class payloads (user classes
/// derive through their MRO — the except-clause semantics).
unsafe extern "C" fn runtime_exc_matches(
    raised: *const std::ffi::c_char,
    target: *const std::ffi::c_char,
) -> std::ffi::c_int {
    if raised.is_null() || target.is_null() {
        return 0;
    }
    let r = std::ffi::CStr::from_ptr(raised)
        .to_string_lossy()
        .into_owned();
    let t = std::ffi::CStr::from_ptr(target)
        .to_string_lossy()
        .into_owned();
    if r == t {
        return 1;
    }
    // 1. The builtin tree (names).
    if crate::exc_hier::is_subclass(&r, &t) {
        return 1;
    }
    // 2. Real class payloads: a USER class named `raised` deriving from a
    //    builtin (or another user class) matches through its MRO.
    let interp = crate::interp::current_interp_handle();
    if let Some(rc) = crate::classes::exc_class(&interp, &r) {
        if let Some(tc) = crate::classes::exc_class(&interp, &t) {
            if rc.is_subclass(&tc) {
                return 1;
            }
        } else if crate::exc_hier::is_subclass(&t, "BaseException")
            && rc
                .mro
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .any(|m| m.name == t)
        {
            return 1;
        }
    }
    // 3. user_subclasses edges (class statements deriving from exceptions).
    {
        let edges = interp
            .user_subclasses
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        // Transitive walk over user edges (child -> parent), rooted at r.
        let mut cur = r.clone();
        for _ in 0..16 {
            if cur == t {
                return 1;
            }
            let parent = edges
                .iter()
                .find(|(c, _)| *c == cur)
                .map(|(_, p)| p.clone());
            match parent {
                Some(p) => cur = p,
                None => break,
            }
        }
    }
    0
}

/// PyErr_NewException backend: build a REAL exception class via
/// dynamic_type (base Exception defaults; is_exception flows from the
/// base). The class Value parks in the ce->runtime value map under the
/// returned key (usize::MAX on failure; error state set).
unsafe extern "C" fn runtime_new_exception(
    name: *const std::ffi::c_char,
    base: *const std::ffi::c_char,
    doc: *const std::ffi::c_char,
) -> usize {
    if name.is_null() {
        ap_ce::state::err_set("SystemError", "PyErr_NewException: NULL name");
        return usize::MAX;
    }
    let full = std::ffi::CStr::from_ptr(name)
        .to_string_lossy()
        .into_owned();
    // CPython: __name__ is the BARE tail ("custom"); the dotted name only
    // rides the repr. Our class payload carries ONE identity string, and
    // type(e).__name__ reads it — so the BARE tail wins here (the
    // __bases__ repr divergence is recorded as a leaf finding).
    let bare = full.rsplit('.').next().unwrap_or(&full).to_string();
    let base_name = if base.is_null() {
        "Exception".to_string()
    } else {
        std::ffi::CStr::from_ptr(base)
            .to_string_lossy()
            .into_owned()
    };
    let interp = crate::interp::current_interp_handle();
    // The base VALUE: the interned exception class (exc_classes carries
    // the real BaseException tree); PyErr_NewException-created classes
    // register under their DOTTED name in user_class_values (below), so
    // a chained NewException base resolves through that table too.
    let base_v = crate::classes::exc_class_value(&interp, &base_name)
        .or_else(|| {
            interp
                .user_class_values
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&base_name)
                .cloned()
        })
        .unwrap_or_else(|| {
            Value::Obj(ap_obj::PyObject::new(
                ap_obj::ObjKind::Type,
                base_name.clone(),
            ))
        });
    let ns = ap_obj::dict::PyDict::new();
    let _ = ns.set(
        Value::Str(PyString::new("__module__")),
        Value::Str(PyString::new("errtb")),
    );
    // PyErr_NewExceptionWithDoc: the doc lands in the class dict (CPython
    // help()/__doc__ read it there).
    if !doc.is_null() {
        let d = std::ffi::CStr::from_ptr(doc).to_string_lossy().into_owned();
        if !d.is_empty() {
            let _ = ns.set(
                Value::Str(PyString::new("__doc__")),
                Value::Str(PyString::new(d)),
            );
        }
    }
    // CPython class identity: the dotted NAME is the class's repr shape
    // (<class 'errtb.custom'>) — dynamic_type's t.name carries it.
    match crate::classes::dynamic_type(&interp, &bare, &[base_v], ns, &[]) {
        Ok(class_v) => {
            // PyErr_NewExceptionWithDoc: also park the doc on the class
            // VALUE's attrs (the class-attr reader's dict arm answers None
            // for __doc__ on object-rooted classes — the attrs path is
            // what the isinstance/attr walkers consult first).
            if !doc.is_null() {
                let d = std::ffi::CStr::from_ptr(doc).to_string_lossy().into_owned();
                if !d.is_empty() {
                    if let Value::Obj(co) = &class_v {
                        let _ = co.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
                            Value::Str(PyString::new("__doc__")),
                            Value::Str(PyString::new(d)),
                        );
                    }
                }
            }
            let key = ap_obj::Gc::as_ptr(match &class_v {
                Value::Obj(o) => o,
                _ => unreachable!("dynamic_type returns a class Value::Obj"),
            }) as *const std::ffi::c_void as usize;
            ap_ce::value_map::set_runtime_value(key, class_v.clone());
            // Register under the dotted name so chained NewException bases
            // resolve to the REAL class (is_exception propagates through
            // the MRO — the bare name-Type fallback broke custom_sub).
            interp
                .user_class_values
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(bare.clone(), class_v.clone());
            // G6 (bughunt 2026-11-28): ALSO register in the exception table the
            // `except`/isinstance predicate actually reads (classes::exc_class).
            // Without it a dynamic class was catchable only by OBJECT identity
            // (`except exc_obj`): `except Exception:` and `except ValueError:`
            // look the RAISED name up in exc_classes, missed, and the exception
            // escaped the handler (rc 1). Same table, same MRO as the static
            // builtin exceptions, so subclass matching is identical.
            interp
                .exc_classes
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(bare.clone(), class_v.clone());
            if std::env::var_os("APX_CE_TRACE").is_some() {
                eprintln!("[ap-ce] NewException({bare}) key={key:#x}");
            }
            key
        }
        Err(f) => {
            if let Flow::Raise(e) = &f {
                if std::env::var_os("APX_CE_TRACE").is_some() {
                    eprintln!(
                        "[ap-ce] NewException({bare}) FAILED: {} {}",
                        e.class,
                        e.py_str().unwrap_or_default()
                    );
                }
                ap_ce::state::err_set(&e.class, e.py_str().unwrap_or_default());
            } else {
                ap_ce::state::err_set("SystemError", "PyErr_NewException failed");
            }
            usize::MAX
        }
    }
}

/// The value-level ErrTbOp interpreter (ap-ce runtime_ctx::ErrTbOp).
/// Every op is total: Some -> ErrTbOut::Value, None -> None_/NoIdx.
unsafe extern "C" fn runtime_errtb_dispatch(
    op: *const ap_ce::runtime_ctx::ErrTbOp,
    out: *mut ap_ce::runtime_ctx::ErrTbOut,
) -> std::ffi::c_int {
    let Some(op) = op.as_ref() else {
        return -1;
    };
    let out = &mut *out;
    match op {
        ap_ce::runtime_ctx::ErrTbOp::MakeFrame(idx) => {
            let interp = crate::interp::current_interp_handle();
            match crate::builtins::py_frame_stub(&interp, *idx) {
                v @ Value::Obj(_) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(v),
                _ => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
            }
        }
        ap_ce::runtime_ctx::ErrTbOp::MakeCode(name, file, lineno) => {
            // The s016 `<code>` Namespace stub shape (co_name/co_filename/
            // co_firstlineno), byte-compatible with py_frame_stub's code.
            let code = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "<code>");
            let a = code.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let _ = a.set(
                Value::Str(PyString::new("co_name")),
                Value::Str(PyString::new(name.clone())),
            );
            let _ = a.set(
                Value::Str(PyString::new("co_filename")),
                Value::Str(PyString::new(file.clone())),
            );
            let _ = a.set(
                Value::Str(PyString::new("co_firstlineno")),
                Value::Int(Int::from_i64(*lineno)),
            );
            drop(a);
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Obj(code));
        }
        ap_ce::runtime_ctx::ErrTbOp::MakeTb(rows) => {
            // The `<tb>` Namespace snapshot shape the traceback walkers
            // (traceback.py's StackSummary over __ap_tb__ tuples) consume.
            let tb = ap_obj::PyObject::new(ap_obj::ObjKind::Namespace, "<traceback>");
            let entries: Vec<Value> = rows
                .iter()
                .map(|(q, f, l)| {
                    Value::Tuple(Gc::new(Tuple(vec![
                        Value::Str(PyString::new(q.clone())),
                        Value::Int(Int::from_i64(*l as i64)),
                        Value::Str(PyString::new(f.clone())),
                    ])))
                })
                .collect();
            let a = tb.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let _ = a.set(
                Value::Str(PyString::new("__ap_tb__")),
                Value::List(PyList::from_vec(entries)),
            );
            drop(a);
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Obj(tb));
        }
        ap_ce::runtime_ctx::ErrTbOp::FrameAttr(v, attr) => {
            // Route through the interpreter's own attr surface: `<frame>`
            // values answer f_locals/f_globals/f_lineno (f_lineno LIVE via
            // the s016-fix2 arm; f_locals mirrors the snapshot shape).
            let interp = crate::interp::current_interp_handle();
            match crate::interp::attr_get_public(&interp, v, attr) {
                Ok(Some(av)) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(av),
                _ => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
            }
        }
        ap_ce::runtime_ctx::ErrTbOp::FrameGetVar(v, name) => {
            let interp = crate::interp::current_interp_handle();
            match crate::interp::attr_get_public(&interp, v, "f_locals") {
                Ok(Some(Value::Dict(d))) => match d.get(&Value::Str(PyString::new(name.clone()))) {
                    Some(av) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(av.clone()),
                    None => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
                },
                _ => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
            }
        }
        ap_ce::runtime_ctx::ErrTbOp::GeneratorCode(v) => {
            // gi_code on a generator value (interp.rs Generator arm
            // synthesizes a `<code>` Namespace stub).
            let interp = crate::interp::current_interp_handle();
            match crate::interp::attr_get_public(&interp, v, "gi_code") {
                Ok(Some(cv)) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(cv),
                _ => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
            }
        }
        ap_ce::runtime_ctx::ErrTbOp::CodeAttr(v, attr) => {
            // The PyCode_Get* projection: the runtime's code stubs carry
            // the real attrs when present (py_frame_stub's <code>); a miss
            // answers the CPython-documented empty shape (co_code b"",
            // co_varnames/cellvars/freevars the empty tuple) instead of
            // NULL — CPython's own getters always return the attr.
            let interp = crate::interp::current_interp_handle();
            let hit = crate::interp::attr_get_public(&interp, v, attr)
                .ok()
                .flatten();
            let value = hit.or_else(|| match attr.as_str() {
                "co_code" => Some(Value::Bytes(Gc::new(Vec::new()))),
                "co_varnames" | "co_cellvars" | "co_freevars" | "co_names" | "co_consts" => {
                    Some(Value::Tuple(Gc::new(Tuple(Vec::new()))))
                }
                _ => None,
            });
            match value {
                Some(cv) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(cv),
                None => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
            }
        }
        ap_ce::runtime_ctx::ErrTbOp::FrameIndex(v) => {
            // The `<frame>` stub carries its py_frames index in
            // slice_parts[0] (builtins::py_frame_stub contract) and also
            // as the __ap_pf_index__ attr.
            let slice_idx = match v {
                Value::Obj(o) => o
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .first()
                    .and_then(|x| x.as_int())
                    .and_then(|i| i.to_i64()),
                _ => None,
            };
            let idx = match slice_idx {
                Some(i) if i >= 0 => Some(i as usize),
                _ => {
                    // Attr fallback (the s016 __ap_pf_index__ carrier).
                    let interp = crate::interp::current_interp_handle();
                    match crate::interp::attr_get_public(&interp, v, "__ap_pf_index__") {
                        Ok(Some(av)) => av
                            .as_int()
                            .and_then(|i| i.to_i64())
                            .filter(|i| *i >= 0)
                            .map(|i| i as usize),
                        _ => None,
                    }
                }
            };
            match idx {
                Some(i) => *out = ap_ce::runtime_ctx::ErrTbOut::Idx(i),
                None => *out = ap_ce::runtime_ctx::ErrTbOut::NoIdx,
            }
        }
        ap_ce::runtime_ctx::ErrTbOp::ExcDescribe(v) => {
            // (class, str(exc)) as a 2-tuple; the runtime's own py_str
            // dialect (KeyError repr etc.) via ExceptionValue.
            let ev = exception_value_of(v);
            let class = match v {
                Value::Obj(o) => o.name.clone(),
                other => other.type_name().to_string(),
            };
            let text = ev
                .map(|e| e.py_str().unwrap_or_default())
                .unwrap_or_else(|| ap_obj::ops::to_str(v).unwrap_or_default());
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Tuple(Gc::new(Tuple(vec![
                Value::Str(PyString::new(class)),
                Value::Str(PyString::new(text)),
            ]))));
        }
        ap_ce::runtime_ctx::ErrTbOp::MakeExceptionInstance(class, text) => {
            let interp = crate::interp::current_interp_handle();
            // Materialize the SAME shape Python's `except` binding sees:
            // exception_instance over a class+msg ExceptionValue.
            let ev = crate::exc_hier::ExceptionValue::msg(class, text.clone());
            let inst = crate::interp::exception_instance_value(&ev);
            let _ = interp;
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(inst);
        }
        ap_ce::runtime_ctx::ErrTbOp::ClassNameOf(v) => {
            // The CLASS name behind a class-or-instance value: exception
            // instances report their class via class_of_value's payload;
            // classes report their own name.
            let interp = crate::interp::current_interp_handle();
            let name = match crate::classes::class_of_value(&interp, v) {
                Some(t) => Some(t.name.clone()),
                None => match v {
                    Value::Obj(o)
                        if o.kind == ap_obj::ObjKind::UserClass
                            || o.kind == ap_obj::ObjKind::Type =>
                    {
                        Some(o.name.clone())
                    }
                    _ => None,
                },
            };
            match name {
                Some(n) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Str(PyString::new(n))),
                None => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
            }
        }
        ap_ce::runtime_ctx::ErrTbOp::GetAttr(v, attr) => {
            let interp = crate::interp::current_interp_handle();
            match crate::interp::attr_get_public(&interp, v, attr) {
                Ok(Some(av)) => *out = ap_ce::runtime_ctx::ErrTbOut::Value(av),
                _ => *out = ap_ce::runtime_ctx::ErrTbOut::None_,
            }
        }
    }
    0
}

/// The ExceptionValue behind an exception-instance value (None when the
/// value is not an exception instance). Uses the runtime's own
/// instance->EV conversion so user-class instances keep their args.
fn exception_value_of(v: &Value) -> Option<crate::exc_hier::ExceptionValue> {
    match crate::interp::exception_value_of_instance_pub(v) {
        Ok(ev) => Some(ev),
        Err(_) => None,
    }
}

// ===========================================================================
// fix-t5-frameval: the frame-eval introspection dispatch (ap-ce
// runtime_ctx::FrameEvalOp). Every op is total: Some -> ErrTbOut, None ->
// None_/NoIdx.
// ===========================================================================

/// The fn's lowered line for a CPython-convention BYTE offset (2 bytes per
/// instruction). Dialect measured on CPython 3.14.7 (/tmp/t5fprobe):
/// offsets before/at the first entry -> the FIRST recorded line; interior
/// offsets -> the line current at that offset; offsets >= the code length
/// (>= 2 * instr_count) -> -1. Resolves fn_key -> Arc<FnDef> by registry
/// scan, then lowers (cold path; the interpreter's own BC_CACHE is
/// thread-local and this op may run on a ce-worker thread — a fresh
/// lower_fn gives the identical line table).
fn addr2line_for_fn_key(
    interp: &crate::frame::Interpreter,
    fn_key: usize,
    byte_offset: i64,
) -> Option<i64> {
    // Resolve the def Arc behind the key: scan both fn tables.
    let def: std::sync::Arc<ap_ir::item::FnDef> = {
        let mut found = None;
        let reg = interp
            .registry
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(reg) = reg {
            for id in reg.entry_ids() {
                if let Some(e) = reg.entry(id) {
                    if std::sync::Arc::as_ptr(&e.def) as usize == fn_key {
                        found = Some(e.def.clone());
                        break;
                    }
                }
            }
        }
        if found.is_none() {
            for e in interp
                .functions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
            {
                if std::sync::Arc::as_ptr(&e.def) as usize == fn_key {
                    found = Some(e.def.clone());
                    break;
                }
            }
        }
        if found.is_none() {
            for e in interp
                .nested_functions
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
            {
                if std::sync::Arc::as_ptr(&e.def) as usize == fn_key {
                    found = Some(e.def.clone());
                    break;
                }
            }
        }
        found?
    };
    // Lower (pure fn of the def — same table the interpreter runs).
    let code = match ap_bytecode::lower_fn(&def) {
        ap_bytecode::lower::LowerOutcome::Code(c) => c,
        ap_bytecode::lower::LowerOutcome::Fallback(_) => return None,
    };
    let n = code.instrs.len() as i64;
    // CPython byte-offset space: 2 bytes per instruction.
    if byte_offset >= n * 2 {
        return Some(-1);
    }
    let idx = if byte_offset < 0 {
        0u32
    } else {
        (byte_offset / 2) as u32
    };
    Some(code.lines.line_for(idx) as i64)
}

unsafe extern "C" fn runtime_frame_eval_dispatch(
    op: *const ap_ce::runtime_ctx::FrameEvalOp,
    out: *mut ap_ce::runtime_ctx::ErrTbOut,
) -> std::ffi::c_int {
    let Some(op) = op.as_ref() else {
        return -1;
    };
    let out = &mut *out;
    let interp = crate::interp::current_interp_handle();
    match op {
        ap_ce::runtime_ctx::FrameEvalOp::CurrentFrameIdx => {
            let st = interp.py_frames.lock().unwrap_or_else(|p| p.into_inner());
            match st.len() {
                0 => *out = ap_ce::runtime_ctx::ErrTbOut::NoIdx,
                n => *out = ap_ce::runtime_ctx::ErrTbOut::Idx(n - 1),
            }
        }
        ap_ce::runtime_ctx::FrameEvalOp::FrameFnKey(idx) => {
            let st = interp.py_frames.lock().unwrap_or_else(|p| p.into_inner());
            match st.get(*idx) {
                Some(f) => {
                    let k = f.fn_key.get();
                    *out = ap_ce::runtime_ctx::ErrTbOut::Idx(k);
                }
                None => *out = ap_ce::runtime_ctx::ErrTbOut::NoIdx,
            }
        }
        ap_ce::runtime_ctx::FrameEvalOp::RootBuiltins => {
            // CPython: the calling frame's f_builtins == builtins.__dict__.
            // Answer the dict the PYTHON-LEVEL builtins module exposes (the
            // module's own ns when it was materialized), so a C consumer's
            // PyEval_GetBuiltins() is identity-equal with builtins.__dict__;
            // fall back to the root dict when the module face isn't there.
            let v = match crate::importer::sys_modules_get("builtins") {
                Some(Value::Obj(m)) => {
                    let ns = m.module_ns.lock().unwrap_or_else(|p| p.into_inner());
                    match ns.as_ref() {
                        Some(d) => Value::Dict(d.clone()),
                        None => Value::Dict(interp.builtins.clone()),
                    }
                }
                _ => Value::Dict(interp.builtins.clone()),
            };
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(v);
        }
        ap_ce::runtime_ctx::FrameEvalOp::CurrentFrameLocals => {
            let st = interp.py_frames.lock().unwrap_or_else(|p| p.into_inner());
            let Some(f) = st.last() else {
                *out = ap_ce::runtime_ctx::ErrTbOut::None_;
                return 0;
            };
            // CPython 3.14 measured dialect: FUNCTION frames return a
            // FRESH dict per call; MODULE frames return f_locals = the
            // globals dict ITSELF (identity stable across calls).
            if f.is_module {
                *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Dict(f.globals.clone()));
                return 0;
            }
            let snap = ap_obj::dict::PyDict::new();
            {
                for (k, loc) in f.locals.borrow().iter() {
                    let v = match loc {
                        crate::frame::Loc::Slot(c) => c.borrow().clone(),
                        crate::frame::Loc::CellSlot(c) => {
                            c.lock().unwrap_or_else(|p| p.into_inner()).clone()
                        }
                    };
                    if let Some(v) = v {
                        let _ = snap.set(Value::Str(PyString::new(k.as_str())), v);
                    }
                }
            }
            *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Dict(snap));
        }
        ap_ce::runtime_ctx::FrameEvalOp::Addr2Line(fn_key, byte_offset) => {
            match addr2line_for_fn_key(&interp, *fn_key, *byte_offset) {
                Some(line) => *out = ap_ce::runtime_ctx::ErrTbOut::Idx(line as usize),
                None => *out = ap_ce::runtime_ctx::ErrTbOut::Value(Value::Int(Int::from_i64(-1))),
            }
        }
    }
    0
}

#[cfg(test)]
mod audit_pins {
    use super::*;
    use ap_obj::value::{PyString, Tuple};

    /// MED-7: the cell-as-callable branch is RESTRICTED to the cells it is
    /// meant for. A genuinely non-ctor layout cell (PyList_Type / PyType_Type)
    /// must NOT be intercepted — it falls through to normal dispatch: no
    /// property semantics, and (unlike the pre-fix code) no fabricated
    /// "cannot create '<X>' instances" TypeError.
    #[test]
    fn non_property_layout_cell_falls_through_to_normal_dispatch() {
        // A real layout cell address resolves to its name...
        let list_addr = ap_ce::exports_alias::cell_address("PyList_Type")
            .expect("PyList_Type layout cell registered");
        assert_eq!(
            ap_ce::exports_alias::name_for_cell(list_addr),
            Some("PyList_Type")
        );
        // ...but the branch refuses to serve it: fall-through (CellCtor::None).
        assert_eq!(
            cell_ctor_kind(ap_ce::exports_alias::name_for_cell(list_addr)),
            CellCtor::None,
            "a non-property/non-dict layout cell must dispatch normally"
        );
        let type_addr =
            ap_ce::exports_alias::cell_address("PyType_Type").expect("PyType_Type layout cell");
        assert_eq!(
            cell_ctor_kind(ap_ce::exports_alias::name_for_cell(type_addr)),
            CellCtor::None
        );
        // The property cell keeps property semantics; the dict cell its ctor.
        let prop_addr = ap_ce::exports_alias::cell_address("PyProperty_Type")
            .expect("PyProperty_Type layout cell");
        assert_eq!(
            cell_ctor_kind(ap_ce::exports_alias::name_for_cell(prop_addr)),
            CellCtor::Property
        );
        assert_eq!(cell_ctor_kind(Some("PyDict_Type")), CellCtor::Dict);
        assert_eq!(cell_ctor_kind(None), CellCtor::None);
    }

    /// MED-7 + LOW-13: the property ctor never derefs NULL/non-tuple args and
    /// returns a NEW-REFERENCE handle (refcount 1) — CPython's `property(...)`
    /// semantics (the pre-fix code added a ce_newref, making it 2).
    #[test]
    fn property_ctor_guards_args_and_returns_new_ref() {
        // NULL args: no deref, empty property, refcount 1.
        let h_null = property_ctor_handle(std::ptr::null_mut());
        assert!(!h_null.is_null());
        assert_eq!(ap_ce::state::refcnt(h_null as CeHandle), 1);

        // A non-null, UNMINTED pointer must NOT be dereferenced (the pre-fix
        // property branches cast straight to CeHandle and borrowed it).
        let bogus = 0x1000usize as *mut std::ffi::c_void;
        assert!(!ap_ce::state::is_minted(bogus as CeHandle));
        let h_bogus = property_ctor_handle(bogus);
        assert!(!h_bogus.is_null());
        assert_eq!(ap_ce::state::refcnt(h_bogus as CeHandle), 1);

        // A real args tuple: fget binds, refcount still 1.
        let tup = Value::Tuple(Gc::new(Tuple(vec![Value::Str(PyString::new(
            "fget_fn".to_string(),
        ))])));
        let tup_h = from_value(&tup);
        let h = property_ctor_handle(tup_h as PyObjPtr);
        assert!(!h.is_null());
        assert_eq!(
            ap_ce::state::refcnt(h as CeHandle),
            1,
            "CPython property(...) returns a new reference (refcount 1)"
        );
        // The property Descriptor carries fget in self_value (make_property
        // contract — unchanged by this fix).
        match ap_ce::value_conv::to_value(h as CeHandle) {
            Some(Value::Obj(o)) => {
                assert_eq!(
                    o.descr_kind
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_deref(),
                    Some("property")
                );
                let sv = o
                    .self_value
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                match sv {
                    Some(Value::Str(s)) => assert_eq!(s.as_str(), "fget_fn"),
                    other => panic!("fget not bound in self_value: {other:?}"),
                }
            }
            other => panic!("property handle did not round-trip to a Descriptor: {other:?}"),
        }
    }

    /// LOW-14: the METH_* flag selects the ml_meth prototype. FASTCALL
    /// alone → the 3-arg `_PyCFunctionFast`; FASTCALL|KEYWORDS → the 4-arg
    /// `_PyCFunctionFastWithKeywords`; METH_METHOD (PyCMethod) → refused
    /// (never mis-called through either prototype).
    #[test]
    fn meth_fastcall_prototype_selection() {
        // METH_FASTCALL only.
        assert_eq!(fastcall_abi(0x0080), FastcallAbi::FastNoKw);
        // METH_FASTCALL | METH_KEYWORDS.
        assert_eq!(fastcall_abi(0x0082), FastcallAbi::FastWithKw);
        // METH_METHOD | METH_FASTCALL | METH_KEYWORDS (the pybind PyCMethod
        // shape) → unsupported.
        assert_eq!(fastcall_abi(0x0282), FastcallAbi::MethodUnsupported);
        // METH_METHOD alone → still unsupported (its ABI is incompatible).
        assert_eq!(fastcall_abi(0x0200), FastcallAbi::MethodUnsupported);
    }
}
