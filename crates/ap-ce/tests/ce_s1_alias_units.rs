//! T5 R3 alias-band unit gates (in-process): the identity-stability
//! contract the band lands — the apx_ token accessors (PyExc_ + _Type)
//! are process-lifetime singletons (CPython's data-symbol dialect), and
//! the exported alias statics resolve to those same tokens.
//!
//! The FULL byte-exact differential lives in tests/ce-s1/alias38.c +
//! alias38_driver.py (built via `antipythony build-ext`, run under the
//! binary AND CPython 3.14.7; expected output pinned in
//! tests/ce-s1/expected/alias38_cpython314_stdout.txt).

use std::sync::atomic::Ordering;

#[test]
fn apx_exc_tokens_are_identity_stable() {
    let a = ap_ce::exports::apx_PyExc_ValueError();
    let b = ap_ce::exports::apx_PyExc_ValueError();
    assert_eq!(
        a, b,
        "PyExc_ValueError must be a process-lifetime singleton"
    );
    let t1 = ap_ce::exports::apx_PyExc_TypeError();
    let t2 = ap_ce::exports::apx_PyExc_TypeError();
    assert_eq!(t1, t2);
    assert_ne!(a, t1, "distinct tokens mint distinct handles");
}

#[test]
fn apx_type_tokens_are_identity_stable() {
    let a = ap_ce::exports_pydantic::apx_PyType_Type();
    let b = ap_ce::exports_pydantic::apx_PyType_Type();
    assert_eq!(a, b, "PyType_Type must be a process-lifetime singleton");
    let bt = ap_ce::exports_pydantic::apx_PyBool_Type();
    assert_ne!(a, bt);
}

#[test]
fn alias_data_cells_resolve_to_the_tokens() {
    // resolve_all publishes the token pointers into the exported cells;
    // the cell value must BE the accessor's token (same handle).
    // R14 round-2: PyType_Type is now a LAYOUT-BACKED symbol (the cell IS
    // a 416-byte PyTypeObject block) — the check is "populated layout",
    // not "holds the token". PyExc_ValueError stays an AtomicUsize token
    // cell (torch does not layout-deref the exc objects).
    ap_ce::exports_alias::resolve_all();
    assert!(
        ap_ce::exports_typelayout::is_layout_populated(
            &ap_ce::exports_alias::PyType_Type as *const _ as usize
        ),
        "PyType_Type symbol must be a populated PyTypeObject layout"
    );
    let tok = ap_ce::exports::apx_PyExc_ValueError() as usize;
    let cell = ap_ce::exports_alias::PyExc_ValueError.load(Ordering::SeqCst);
    assert_eq!(
        cell, tok,
        "PyExc_ValueError cell must hold the token pointer"
    );
}

#[test]
fn pyiter_check_forwarder_matches_the_owner() {
    use ap_ce::ffi_types::PyObjPtr;
    // A non-object handle answers 0 on both routes (the forwarder adds
    // no behavior of its own — same answer as the apx_ owner).
    let none = ap_ce::state::py_none() as PyObjPtr;
    let via_alias = unsafe { ap_ce::exports_alias::PyIter_Check(none) };
    let via_owner = unsafe { ap_ce::exports_objproto::apx_PyIter_Check(none) };
    assert_eq!(via_alias, via_owner);
}
