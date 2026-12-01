//! ce_t5reprdef_units - the T5 reprdef leaf pins (RED-first: the PyType_Type
//! tp_new slot pin observed RED pre-fix as the rc=139 pc=0 crash itself - the
//! NULL `blr x8`; the membership-gate pin RED as the UNMINTED synthetic class).

use ap_ce::state::{self, CeHandle};

/// The PyType_Type layout cell carries a NON-NULL allocator slot at +0x130
/// (the 3.14 arm64 tp_new slot pybind's make_static_property_type calls
/// through the metatype - the .ips crash frame: `blr x8` on NULL at
/// make_static_property_type+64).
#[test]
fn pytype_type_cell_has_a_working_tp_new_slot() {
    // Unit context: install the layout cells first (the dlopen path runs
    // resolve_all; here we drive it directly).
    ap_ce::exports_alias::resolve_all();
    let cell = ap_ce::exports_alias::cell_address("PyType_Type")
        .expect("PyType_Type must be layout-backed");
    let slot = unsafe { std::ptr::read_unaligned((cell + 0x130) as *const u64) };
    assert_ne!(slot, 0, "PyType_Type +0x130 tp_new slot must be populated");
}

/// The tp_new slot allocates a real PyHeapTypeObject-sized block: immortal
/// refcnt, ob_type = the PyType_Type cell, registered in the minted registry
/// AND the heaptype-block registry (to_value answers a setattr-able Value).
#[test]
fn tp_new_slot_allocates_a_registered_heaptype_block() {
    ap_ce::exports_alias::resolve_all();
    let cell = ap_ce::exports_alias::cell_address("PyType_Type").unwrap();
    let slot = unsafe { std::ptr::read_unaligned((cell + 0x130) as *const usize) };
    assert_ne!(slot, 0);
    // SAFETY: the slot is OUR populated allocator (the pin above); the
    // (type, NULL, NULL) call shape is pybind's measured (x0=&cell, x1=0).
    let blk = unsafe {
        let f: extern "C" fn(usize, usize, usize) -> usize = std::mem::transmute(slot);
        f(cell, 0, 0)
    };
    assert_ne!(blk, 0, "allocator must hand back a block");
    let refcnt = unsafe { std::ptr::read_unaligned(blk as *const u64) };
    // HIGH-2: the authoritative 3.14.7 static-immortal encoding (refcount.h):
    // 0xC0000000 | (_Py_STATIC_FLAG_BITS(5) << 48) = 0x0005_0000_C000_0000.
    assert_eq!(
        refcnt,
        ap_ce::exports_typelayout::PY_IMMORTAL_SHARED_REFCNT,
        "immortal-shared refcnt"
    );
    assert_eq!(
        refcnt, 0x0005_0000_C000_0000,
        "matches the shipped 3.14.7 header"
    );
    let ob_type = unsafe { std::ptr::read_unaligned((blk + 8) as *const u64) };
    assert_eq!(ob_type as usize, cell, "ob_type = the metatype cell");
    assert!(
        state::is_heaptype_block(blk as CeHandle),
        "block registered in the heaptype registry"
    );
    // to_value answers a class-ish Value (setattr-able), not a synthetic.
    let v = ap_ce::value_conv::to_value(blk as CeHandle).expect("to_value answers");
    match &v {
        ap_obj::value::Value::Obj(o) => {
            assert_eq!(o.kind, ap_obj::ObjKind::UserClass, "class-ish restore");
        }
        other => panic!("expected a UserClass Value, got {other:?}"),
    }
}

/// A foreign (unminted) pointer reaching to_value is answered with the
/// synthetic Str token - NEVER a payload borrow (the garbage-CFunction
/// marker_for memmove SIGBUS family).
#[test]
fn unminted_pointer_gets_the_synthetic_face_not_a_payload_borrow() {
    let fake = Box::leak(Box::new([7u64; 16])) as *mut u64 as CeHandle;
    let v = ap_ce::value_conv::to_value(fake).expect("to_value answers");
    match &v {
        ap_obj::value::Value::Str(s) => {
            assert!(
                s.as_str().contains("foreign object"),
                "synthetic repr token, got {s:?}"
            );
        }
        other => panic!("expected the synthetic Str, got {other:?}"),
    }
}

/// Every plain mint route registers its address (membership gate soundness).
#[test]
fn new_handle_registers_membership() {
    let h = state::new_handle(
        state::CeKind::Int,
        state::CePayload::Int(ap_obj::Int::from_i64(7)),
    );
    assert!(state::is_minted(h), "new_handle products are minted");
}
