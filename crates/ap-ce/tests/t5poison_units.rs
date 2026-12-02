//! T5-POISON pins (gh #100 root fix): the corrupting-WRITE faces behind the
//! initONNXBindings enum-VALUE SIGBUS (rc=138, 5/5 deterministic on main).
//!
//! ROOT CAUSE (measured, gmalloc + lldb + pybind headers):
//! 1. pybind's make_tuple does `tuple result(size)` (OUR PyTuple_New) then
//!    `PyTuple_SET_ITEM(result.ptr(), i, item)` — a MACRO write at the
//!    CPython fixed offset (+0x18 + 8i). Our old tuple face was a plain
//!    CeObject mint (payload RwLock at +0x10..): the macro write landed
//!    INSIDE the payload region and corrupted whatever CeObject occupied
//!    the neighborhood — the CFunction Strings then formatted a ~560GB
//!    marker_for reserve (GuardMalloc: "excessively large allocation").
//!    THE FIX: PyTuple_New mints a CPython-layout tuple BLOCK (ob_size +
//!    inline ob_item slots), payload co-allocated after the slots.
//! 2. The same fixed-offset family: a Type-token mint (or a no-spec class
//!    Opaque token) handed to pybind as rec.metaclass is used AS a
//!    PyTypeObject — rec.metaclass->tp_alloc reads +0x130, far past the old
//!    mint sizes (168B/0xc0). THE FIX: both faces mint FULL
//!    PyTypeObject-shaped blocks with the working slot family.
//! 3. heaptype_tp_alloc on a metaclass route with tp_basicsize==0 (pybind
//!    sets basicsize AFTER the alloc) produced a 16-byte block that pybind
//!    then pokes as a PyHeapTypeObject. THE FIX: metaclass-route allocs get
//!    the full PyHeapTypeObject window.
//!
//! RED-first evidence: the gating RED is the plain-run repro itself
//! (rc=138 3/3 on main; rc=0-continue past the wall on this tree).
//! [unsafe-ok: CPython-layout block faces in leaked allocations,
//! registry-gated; tests deref only our own minted blocks]

use ap_ce::state::CeHandle;

// ---------------------------------------------------------------------------
// Pin 1: the tuple BLOCK face (macro-parity slots)
// ---------------------------------------------------------------------------

#[test]
fn pytuple_new_mints_cpython_layout_block() {
    ap_ce::exports_alias::resolve_all();
    let n = 2isize;
    let h = unsafe { ap_ce::exports::PyTuple_New(n) } as CeHandle;
    assert!(!h.is_null(), "PyTuple_New returned NULL");
    let a = h as usize;
    // ob_type@8 = the PyTuple_Type cell.
    let ob_type = unsafe { std::ptr::read_unaligned((a + 0x8) as *const usize) };
    let cell = ap_ce::exports_alias::cell_address("PyTuple_Type").unwrap();
    assert_eq!(ob_type, cell, "tuple block ob_type is not the PyTuple cell");
    // ob_size@0x10 = n.
    let ob_size = unsafe { std::ptr::read_unaligned((a + 0x10) as *const u64) };
    if ob_size != 2 {
        let words: Vec<u64> = (0..6)
            .map(|i| unsafe { std::ptr::read_unaligned((a + i * 8) as *const u64) })
            .collect();
        panic!("tuple block ob_size != 2; words = {words:?}");
    }
    assert_eq!(ob_size, 2, "tuple block ob_size != 2");
    // THE MACRO-PARITY PIN: PyTuple_SET_ITEM writes item[i] at +0x18 + 8i.
    // Simulate the exact macro write, then PyTuple_GetItem must see it.
    let item = ap_ce::state::py_none() as usize as u64;
    unsafe {
        std::ptr::write_unaligned((a + 0x18) as *mut u64, item);
        std::ptr::write_unaligned((a + 0x20) as *mut u64, item);
    }
    let got = unsafe { ap_ce::exports::PyTuple_GetItem(h as ap_ce::ffi_types::PyObjPtr, 0) };
    assert_eq!(
        got as usize,
        ap_ce::state::py_none() as usize,
        "SET_ITEM-macro write not visible via GetItem"
    );
    let sz = unsafe { ap_ce::exports::PyTuple_Size(h as ap_ce::ffi_types::PyObjPtr) };
    assert_eq!(sz, 2, "PyTuple_Size != ob_size on the block face");
}

#[test]
fn pytuple_block_to_value_reads_slots() {
    ap_ce::exports_alias::resolve_all();
    let h = unsafe { ap_ce::exports::PyTuple_New(1) } as CeHandle;
    assert!(!h.is_null());
    // to_value on the BLOCK must answer a Tuple Value (the block face arm),
    // not a payload borrow of foreign words.
    let v = ap_ce::value_conv::to_value(h);
    let is_tuple = matches!(v, Some(ap_obj::value::Value::Tuple(_)));
    assert!(is_tuple, "to_value on a tuple block did not answer a Tuple");
}

// ---------------------------------------------------------------------------
// Pin 2: type-shaped blocks stay in bounds through the slot window
// ---------------------------------------------------------------------------

#[test]
fn type_token_block_spans_the_cpython_slot_window() {
    ap_ce::exports_alias::resolve_all();
    // The spec-route face: a class Value with a registered spec name.
    let v = ap_obj::value::Value::Obj(ap_obj::object::PyObject::new(
        ap_obj::ObjKind::UserClass,
        "torch._C._onnx.TensorProtoDataType".to_string(),
    ));
    let h = ap_ce::state::from_value(&v);
    let a = h as usize;
    // The slot window foreign code walks: +0x130 (tp_alloc — pybind's
    // make_new_python_type blr's through it), +0x150 (tp_bases), +0x158.
    let tp_alloc = unsafe { std::ptr::read_unaligned((a + 0x130) as *const u64) };
    assert_ne!(
        tp_alloc, 0,
        "type-token block +0x130 (tp_alloc) is NULL/OOB"
    );
    let tp_bases = unsafe { std::ptr::read_unaligned((a + 0x150) as *const u64) };
    assert_ne!(
        tp_bases, 0,
        "type-token block +0x150 (tp_bases) is NULL/OOB"
    );
    let tp_flags = unsafe { std::ptr::read_unaligned((a + 0xa8) as *const u64) };
    assert_ne!(
        tp_flags & 0x200,
        0,
        "HEAPTYPE flag missing on the token block"
    );
}

#[test]
fn no_spec_class_block_is_full_type_object() {
    ap_ce::exports_alias::resolve_all();
    // A runtime class WITHOUT a spec row (e.g. a metaclass object): must
    // mint a full PyTypeObject-shaped block, NOT a 168-byte Opaque token.
    let v = ap_obj::value::Value::Obj(ap_obj::object::PyObject::new(
        ap_obj::ObjKind::UserClass,
        "OpaqueBaseMeta".to_string(),
    ));
    let h = ap_ce::state::from_value(&v);
    let a = h as usize;
    let tp_alloc = unsafe { std::ptr::read_unaligned((a + 0x130) as *const u64) };
    assert_ne!(
        tp_alloc, 0,
        "no-spec class block +0x130 (tp_alloc) NULL/OOB — the rec.metaclass blr wall"
    );
    // Identity: the same class Value answers the SAME block on re-mint
    // (pybind registers the block once and re-reads it per crossing).
    let h2 = ap_ce::state::from_value(&v);
    assert_eq!(
        h as usize, h2 as usize,
        "no-spec class re-mint lost identity"
    );
}
