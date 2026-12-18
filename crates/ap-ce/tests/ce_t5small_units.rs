//! T5 small-items band unit gates (in-process; the ce layer is fully
//! installed by the runtime bridge seam — these exercise the pure-Rust
//! faces: the classifier tables, the token mints, the object-core
//! subset's sound routes).

use ap_ce::exports_t5small::{
    apx_PyMemoryView_Type, apx_PyWeakref_CallableProxyType, apx_PyWeakref_ProxyType,
    apx_PyWeakref_RefType, apx_py_ellipsis, apx_py_not_implemented,
};

#[test]
fn unicode_classifiers_match_cpython_tables() {
    // The generated tables ARE the CPython 3.14.7 flag sets (the
    // generator enumerates the reference interpreter); this gate pins
    // the divergence chars vs Rust std + the ASCII basics.
    use ap_ce::unicode_classify::{is_alpha, is_decimal_digit, is_digit, is_numeric};
    // (char, alpha, decimal, digit, numeric) — captured from CPython 3.14.7.
    let cases: &[(u32, bool, bool, bool, bool)] = &[
        (b'a' as u32, true, false, false, false),
        (b'Z' as u32, true, false, false, false),
        (b'1' as u32, false, true, true, true),
        (0x0663, false, true, true, true), /* ٣ arabic-indic three */
        (0x00B2, false, false, true, true), /* ² digit not decimal */
        (0x00BD, false, false, false, true), /* ½ numeric only */
        (0x216B, false, false, false, true), /* Ⅻ roman twelve (Rust-std diverges) */
        (0x2463, false, false, true, true), /* ④ circled four */
        (0x4E00, true, false, false, true), /* 一 CJK (Rust-std diverges) */
        (0x03BB, true, false, false, false), /* λ */
        (0x00B7, false, false, false, false),
        (0x00B0, false, false, false, false),
        (0x1F600, false, false, false, false),
        (0x0000, false, false, false, false),
        (0x10FFFF, false, false, false, false),
    ];
    for &(ch, a, d, dg, n) in cases {
        assert_eq!(is_alpha(ch), a, "IsAlpha U+{ch:04X}");
        assert_eq!(is_decimal_digit(ch), d, "IsDecimalDigit U+{ch:04X}");
        assert_eq!(is_digit(ch), dg, "IsDigit U+{ch:04X}");
        assert_eq!(is_numeric(ch), n, "IsNumeric U+{ch:04X}");
    }
}

#[test]
fn classifier_tokens_identity_stable() {
    // The mints are process-lifetime singletons: two reads, same pointer.
    let t1 = apx_PyMemoryView_Type();
    let t2 = apx_PyMemoryView_Type();
    assert_eq!(t1, t2);
    assert!(!t1.is_null());
    for f in [
        apx_PyWeakref_RefType,
        apx_PyWeakref_ProxyType,
        apx_PyWeakref_CallableProxyType,
    ] {
        assert_eq!(f(), f());
        assert!(!f().is_null());
    }
    assert_eq!(apx_py_not_implemented(), apx_py_not_implemented());
    assert_eq!(apx_py_ellipsis(), apx_py_ellipsis());
}

#[test]
fn data_cells_published_by_resolve_all() {
    // resolve_all publishes the token pointers into the exported static
    // cells (the R3 install contract). Call it and read the cells back.
    ap_ce::exports_t5small::resolve_all();
    let mv = apx_PyMemoryView_Type() as usize;
    assert_ne!(mv, 0, "memoryview token minted");
    // Read the published cell for the memoryview type.
    let cell = unsafe { *(ap_ce::exports_t5small::PyMemoryView_Type.as_ptr()) };
    assert_ne!(cell, 0, "resolve_all published the cell");
    for f in [
        apx_PyWeakref_RefType,
        apx_PyWeakref_ProxyType,
        apx_PyWeakref_CallableProxyType,
    ] {
        assert_ne!(f() as usize, 0);
    }
}

#[test]
fn object_core_subset_routes() {
    use ap_ce::ffi_types::PyObjPtr;
    // _PyObject_New / _PyObject_GC_New: non-null mints.
    let o1 = unsafe {
        ap_ce::exports_t5small::_PyObject_New(
            std::ptr::null_mut::<ap_ce::state::CeObject>() as PyObjPtr
        )
    };
    assert!(!o1.is_null());
    let o2 = unsafe {
        ap_ce::exports_t5small::_PyObject_GC_New(
            std::ptr::null_mut::<ap_ce::state::CeObject>() as PyObjPtr
        )
    };
    assert!(!o2.is_null());
    // GetDictPtr on the bare mint: NULL — gh #480 (the t5small battery
    // leg). CPython ground truth (the oracle-verified pin, triage gh #465):
    // an object of the bare `object` type has NO __dict__ slot, so
    // _PyObject_GetDictPtr answers NULL. The old assertion pinned OUR
    // divergence (attrs store always exists) rather than the oracle; the
    // battery pin tests/ce-s1/expected/t5small_cpython314_stdout.txt row
    // `getdict-null=1` is the contract. Non-object Namespace shapes
    // (SimpleNamespace etc.) keep the attrs-store answer.
    let dp = unsafe { ap_ce::exports_t5small::_PyObject_GetDictPtr(o1) };
    assert!(dp.is_null(), "bare object mint is dict-less per CPython");
    // GetDictPtr NULL on null input.
    let dp2 = unsafe {
        ap_ce::exports_t5small::_PyObject_GetDictPtr(
            std::ptr::null_mut::<ap_ce::state::CeObject>() as PyObjPtr
        )
    };
    assert!(dp2.is_null());
    // GC_NewVar: DESIGN REQUIRED — errors and returns NULL (the pinned
    // honest posture; no silent alias).
    let v = unsafe {
        ap_ce::exports_t5small::_PyObject_GC_NewVar(
            std::ptr::null_mut::<ap_ce::state::CeObject>() as PyObjPtr,
            4,
        )
    };
    assert!(v.is_null());
}
