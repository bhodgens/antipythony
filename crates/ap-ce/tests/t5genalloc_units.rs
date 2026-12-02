//! T5-GENALLOC pins (gh #182): the foreign-static-type slot-seeding face.
//!
//! WALL (measured, .ips + otool disassembly of libtorch_python):
//! THPGenerator_initDefaultGenerator+40 `ldr x8,[x0,#0x130]; blr x8` with
//! x0 = THPGeneratorClass (a libtorch __DATA static, torch._C.Generator)
//! and [x0+0x130] == 0 — a torch STATIC type whose tp_alloc is still NULL
//! when initModule+4272 allocates the default generator (rc=-11, 3/3).
//!
//! ROOT CAUSE: torch's `*_init` steps register their static types through
//! PyModule_AddType; CPython's AddType runs PyType_Ready FIRST
//! (Modules/moduleobject.c), whose slot inheritance fills tp_alloc/tp_init/
//! tp_free/tp_dealloc from tp_base. Our foreign_type_ready_and_add face
//! (exports_t5r4) minted tp_dict/tp_base/ob_type but NEVER seeded the
//! family. THE FIX: seed the family when zero at the Ready point — the
//! exact CPython contract position — with tp_new deliberately NOT seeded
//! (the live 3.14.7 reference prints new=0 for a zero-family static after
//! AddType; torch's statics carry their own pynew overrides).
//!
//! RED-first evidence: the gating RED is the t5_genalloc_differential
//! ap-cli suite (tests/ce-examples/genalloc.c) — pre-fix binary prints
//! alloc=0 + TP_ALLOC_NULL 3/3; post-fix byte-exact vs CPython 3.14.7.
//! [unsafe-ok: CPython-layout word probes on leaked test blocks; FFI slot
//! faces are registry-gated on the runtime side]

use ap_ce::state::CeHandle;

// ---------------------------------------------------------------------------
// Pin 1: foreign_type_ready_and_add seeds the family on a zeroed static block
// ---------------------------------------------------------------------------

#[test]
fn foreign_static_type_ready_seeds_alloc_family() {
    ap_ce::exports_alias::resolve_all();
    // A zeroed 512-byte CPython-layout static type image (the libtorch
    // __DATA posture: tp_name POINTER set, family zero, tp_base zero).
    let mut image = [0u8; 512];
    let name = b"pin.Thing\0";
    let name_addr = name.as_ptr() as u64;
    image[0x18..0x20].copy_from_slice(&name_addr.to_ne_bytes()); // tp_name ptr
    let basicsize = 24u64;
    image[0x20..0x28].copy_from_slice(&basicsize.to_ne_bytes());
    let flags = (1u64 << 18) | (1u64 << 31); // DEFAULT | TYPE_SUBCLASS-ish
    image[0xa8..0xb0].copy_from_slice(&flags.to_ne_bytes());
    let t = image.as_mut_ptr() as CeHandle;

    // A module to add into (the minted module face).
    let m = unsafe { ap_ce::exports_t5r4::PyModule_New(b"pinmod\0".as_ptr() as *const _) };
    assert!(!m.is_null(), "PyModule_New failed");

    // The full AddType face (the foreign-static discriminator fires inside —
    // tp_name plausible C string, ob_type zero = un-Ready'd static).
    let rc = unsafe { ap_ce::exports_t5r4::PyModule_AddType(m, t as *mut _) };
    assert_eq!(rc, 0, "PyModule_AddType failed on the foreign static");

    // THE PIN: the allocation family is seeded.
    let word = |off: usize| unsafe { std::ptr::read_unaligned((t as usize + off) as *const u64) };
    let alloc = word(0x130);
    assert_ne!(
        alloc, 0,
        "tp_alloc@0x130 still zero after AddType (gh #182)"
    );
    assert_ne!(word(0x128), 0, "tp_init@0x128 not seeded");
    assert_ne!(word(0x140), 0, "tp_free@0x140 not seeded");
    assert_ne!(word(48), 0, "tp_dealloc@48 not seeded");
    // tp_new deliberately NOT seeded (CPython's Ready leaves the image's
    // word — the live 3.14.7 reference prints new=0 for a zeroed family).
    assert_eq!(word(0x138), 0, "tp_new@0x138 must stay the image's word");
    // tp_bases/tp_mro seeded (the caster's all_type_info_populate walk).
    assert_ne!(word(0x150), 0, "tp_bases@0x150 not seeded");
    assert_ne!(word(0x158), 0, "tp_mro@0x158 not seeded");
    // tp_dict minted (the pre-existing face).
    assert_ne!(word(0x108), 0, "tp_dict@0x108 not minted");

    // The seeded tp_alloc allocates a block whose ob_type is THE TYPE
    // (the GenericAlloc contract — the THPGenerator call shape).
    let alloc_fn = unsafe {
        std::mem::transmute::<u64, unsafe extern "C" fn(CeHandle, isize) -> CeHandle>(alloc)
    };
    let obj = unsafe { alloc_fn(t, 0) };
    assert!(!obj.is_null(), "seeded tp_alloc returned NULL");
    let ob_type = unsafe { std::ptr::read_unaligned((obj as usize + 0x8) as *const usize) };
    assert_eq!(
        ob_type, t as usize,
        "allocated block ob_type != the static type (GenericAlloc contract)"
    );
}
