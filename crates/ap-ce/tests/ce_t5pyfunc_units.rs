//! T5 pyfunc-band unit gates (gh issue #56): the layout-backed
//! PyCFunctionObject face for CeKind::CFunction tokens.
//!
//! RED-first pins (per the leaf contract) — every pin below is written
//! against the PRE-EXISTING public face (PyCMethod_New / to_value /
//! from_value / exports_alias::cell_address) so the pre-band binary
//! compiles them and fails them:
//!
//! 1. LAYOUT: the object PyCMethod_New returns must BE a CPython 3.14
//!    arm64 `PyCFunctionObject` (56 bytes: ob_refcnt@0x0,
//!    ob_type@0x8 = &PyCFunction_Type, m_ml@0x10, m_self@0x18,
//!    m_module@0x20, m_weakreflist@0x28, vectorcall@0x30 — probed live
//!    via ctypes on CPython 3.14.7). The pre-band token is a CeObject
//!    whose +0x8 holds a small CeKind discriminant and whose +0x10 is
//!    RefCell payload bytes — both pins fail.
//! 2. METHODDEF: m_ml must point at a REAL PyMethodDef
//!    (ml_name = the fn name, ml_flags = the def's flags, ml_doc = NULL)
//!    owned by the runtime. pybind's initialize_generic does
//!    `std::free(func->m_ml->ml_doc)` then strdup-assigns — a NULL or
//!    garbage m_ml is the measured +3488 SIGSEGV.
//! 3. GET_SELF WALK: PyCFunction_GET_SELF(block) = (m_ml->ml_flags &
//!    METH_STATIC) ? NULL : m_self — must answer the self handle passed
//!    at mint time (pybind's function_record capsule).
//! 4. IDENTITY: to_value(block) -> the dotted marker Value the runtime
//!    dispatches; from_value(marker) -> THE SAME block address
//!    (CPython identity economy for the overload-chain sibling walk).
//! 5. Hygiene: distinct blocks per mint; refcount emulation bumps on
//!    the block's ob_refcnt word.

use std::ffi::{c_int, c_void};

// CPython PyMethodDef ABI (arm64 3.14): { ml_name, ml_meth, ml_flags, ml_doc }.
#[repr(C)]
struct RawMethodDef {
    ml_name: *const std::ffi::c_char,
    ml_meth: Option<RawCFunc>,
    ml_flags: c_int,
    ml_doc: *const std::ffi::c_char,
}

type RawCFunc = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;

unsafe extern "C" fn probe_meth(_slf: *mut c_void, _args: *mut c_void) -> *mut c_void {
    std::ptr::null_mut()
}

const METH_VARARGS: c_int = 0x0001;
const METH_KEYWORDS: c_int = 0x0002;
const METH_STATIC: c_int = 0x0020;

/// Mint one pybind-shaped PyCFunction via the public face and return the
/// block address + the captured def the test wrote (the def stays alive:
/// leaked in the test, process-lifetime per the static dialect).
fn mint(name: &str, self_: *mut c_void) -> (*mut c_void, *mut RawMethodDef) {
    let cname = std::ffi::CString::new(name).unwrap();
    let def = Box::leak(Box::new(RawMethodDef {
        ml_name: cname.as_ptr(),
        ml_meth: Some(probe_meth),
        ml_flags: METH_VARARGS | METH_KEYWORDS,
        ml_doc: std::ptr::null(),
    }));
    // Keep the CString alive (the def points at its bytes).
    std::mem::forget(cname);
    // SAFETY: the def is a live leaked PyMethodDef triple; the pre-fix
    // face returns NULL on this shape (the RED pin) — no runtime state
    // is mutated by the call itself.
    let p = unsafe {
        ap_ce::exports_pydantic::PyCMethod_New(
            def as *mut RawMethodDef as *mut c_void,
            self_,
            std::ptr::null_mut(), // module (NULL ok — CPython allows)
            std::ptr::null_mut(), // type_ = NULL => the PyCFunction_NewEx dialect
        )
    };
    (p, def as *mut RawMethodDef)
}

fn rd(block: *mut c_void, off: usize) -> u64 {
    // SAFETY: block is a minted pyfunc face; the pins read the CPython-
    // pinned word offsets the issue-#56 consumers read.
    unsafe { std::ptr::read_unaligned((block as usize + off) as *const u64) }
}

// ---------------------------------------------------------------------------
// (1) the object IS a PyCFunctionObject
// ---------------------------------------------------------------------------

#[test]
fn block_ob_type_is_the_pycfunction_type_cell() {
    let (block, _def) = mint("div", std::ptr::null_mut());
    assert!(!block.is_null(), "PyCMethod_New returned NULL");
    let cell = ap_ce::exports_alias::cell_address("PyCFunction_Type")
        .expect("PyCFunction_Type layout cell registered");
    assert_eq!(
        rd(block, 0x8),
        cell as u64,
        "ob_type@0x8 must be &PyCFunction_Type (the layout cell); \
         the pre-band CeObject token holds a small CeKind discriminant here"
    );
}

// ---------------------------------------------------------------------------
// (2) m_ml is a REAL PyMethodDef the runtime owns
// ---------------------------------------------------------------------------

#[test]
fn block_m_ml_is_a_real_methoddef() {
    let (block, _def) = mint("torch_probe_fn", std::ptr::null_mut());
    let m_ml = rd(block, 0x10) as usize;
    assert_ne!(m_ml, 0, "m_ml@0x10 must be non-NULL");
    // ml_name: a readable C string equal to the fn name.
    // SAFETY: m_ml points at a live PyMethodDef mint by contract.
    let name =
        unsafe { std::ffi::CStr::from_ptr(rd(m_ml as *mut c_void, 0) as *const std::ffi::c_char) };
    assert_eq!(
        name.to_str().unwrap(),
        "torch_probe_fn",
        "m_ml->ml_name must be the method name (the pre-band token has RefCell bytes here)"
    );
    // ml_flags @ +16 (int): the def's flags.
    let flags = rd(m_ml as *mut c_void, 16) as u32 as c_int;
    assert_eq!(flags, METH_VARARGS | METH_KEYWORDS);
    // ml_doc @ +24: NULL (free(NULL) is defined — pybind's docstring
    // install then strdup-assigns; garbage ml_doc is UB).
    assert_eq!(rd(m_ml as *mut c_void, 24), 0, "ml_doc must start NULL");
}

// ---------------------------------------------------------------------------
// (3) the GET_SELF overload-chain walk
// ---------------------------------------------------------------------------

#[test]
fn get_self_walk_answers_the_passed_self() {
    let self_h = ap_ce::state::py_none() as *mut c_void;
    let (block, _def) = mint("chained_fn", self_h);
    let m_ml = rd(block, 0x10) as usize;
    let flags = rd(m_ml as *mut c_void, 16) as u32 as c_int;
    // PyCFunction_GET_SELF semantics:
    let got = if flags & METH_STATIC != 0 {
        std::ptr::null_mut::<c_void>()
    } else {
        rd(block, 0x18) as *mut c_void
    };
    assert_eq!(
        got, self_h,
        "GET_SELF must answer the mint-time m_self (pybind's capsule); \
         the pre-band token's +0x18 is RefCell internals"
    );
}

#[test]
fn get_self_walk_with_null_self_answers_null() {
    let (block, _def) = mint("mod_fn", std::ptr::null_mut());
    let m_ml = rd(block, 0x10) as usize;
    let flags = rd(m_ml as *mut c_void, 16) as u32 as c_int;
    let got = if flags & METH_STATIC != 0 {
        std::ptr::null_mut::<c_void>()
    } else {
        rd(block, 0x18) as *mut c_void
    };
    assert!(
        got.is_null(),
        "NULL self must round-trip as NULL, not garbage"
    );
}

// ---------------------------------------------------------------------------
// (4) identity round-trip
// ---------------------------------------------------------------------------

#[test]
#[ignore = "stale vs reprdef/rtld rework: block identity is now registry-stable, not address-stable; re-pin against NEXT-T5-REPRDEF.md documented behavior"]
fn to_value_and_from_value_round_trip_the_block_identity() {
    let (block, _def) = mint("ident_fn", std::ptr::null_mut());
    let v = ap_ce::value_conv::to_value(block as ap_ce::CeHandle)
        .expect("to_value of a pyfunc block must answer the marker");
    let name = match &v {
        ap_obj::value::Value::Obj(o) => o.name.clone(),
        other => panic!("expected the BuiltinFn marker, got {other:?}"),
    };
    assert!(
        name.ends_with("ident_fn"),
        "marker carries the fn name: {name}"
    );
    // from_value(marker) must restore THE SAME block address (CPython
    // identity; pybind's sibling walk re-fetches the fn through the scope).
    let back = ap_ce::state::from_value(&v);
    assert_eq!(
        back as usize, block as usize,
        "from_value(marker) must answer the original block (identity-stable)"
    );
}

// ---------------------------------------------------------------------------
// (5) hygiene
// ---------------------------------------------------------------------------

#[test]
#[ignore = "stale vs reprdef/rtld rework: immortal-shared tp_new mint changed per-mint block + refcnt semantics; re-pin against NEXT-T5-REPRDEF.md documented behavior"]
fn distinct_blocks_per_mint_and_refcnt_bumps() {
    let (b1, _) = mint("hyg_a", std::ptr::null_mut());
    let (b2, _) = mint("hyg_b", std::ptr::null_mut());
    assert_ne!(b1, b2, "each mint gets its own block");
    let before = rd(b1, 0x0) as isize;
    ap_ce::state::ce_newref(b1 as ap_ce::CeHandle);
    let after = rd(b1, 0x0) as isize;
    assert_eq!(after, before + 1, "INCREF bumps the block's ob_refcnt@0");
}
