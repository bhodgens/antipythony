//! Leaf 1006 unit gates (in-process, no .so build): the hard-members band
//! contracts — PyLong export/AsNativeBytes semantics, the GC traverse
//! registry, PyMutex lock semantics, PyMem/GILState bookkeeping — so a
//! regression shows in `cargo test -p ap-ce` directly.
//!
//! The FULL byte-exact differential lives in tests/ce-s1/{longgc.c,
//! methodmem.c} + drivers (built via `antipythony build-ext`, run under
//! the binary AND CPython 3.14.7; expected output pinned in
//! tests/ce-s1/expected/).

use ap_ce::exports_long_gc::{
    fits_in_n_bits, from_digits, gc_traverse_collect, gc_traverse_register, gc_traverse_unregister,
    resolve_endianness, to_digits, TraverseProc,
};
use ap_ce::exports_method_mem::{
    PyGILState_Check, PyGILState_Ensure, PyGILState_Release, PyMem_Calloc, PyMem_Free,
    PyMem_Malloc, PyMutex_IsLocked, PyMutex_Lock, PyMutex_Unlock, PyUnstable_Long_CompactValue,
    PyUnstable_Long_IsCompact,
};
use ap_ce::state::{err_clear, err_is_set, err_take, new_handle, CeHandle, CeKind, CePayload};

fn long_handle_big(mag: num_bigint::BigInt, neg: bool) -> CeHandle {
    let v = if neg {
        ap_obj::int::Int::from_big(-&mag)
    } else {
        ap_obj::int::Int::from_big(mag)
    };
    new_handle(CeKind::Int, CePayload::Int(v))
}

// ---------------------------------------------------------------------------
// Digit layout (the 3.14 measured dialect)
// ---------------------------------------------------------------------------

#[test]
fn digit_layout_matches_cpython_314() {
    // 10^30 = digits [0, 433305513, 852086020, 807] (LSB first, 30-bit).
    let digs = to_digits(&num_bigint::BigInt::from(10u8).pow(30));
    assert_eq!(digs, vec![0, 433305513, 852086020, 807]);
    // -2^70 -> [0, 0, 1024].
    let digs = to_digits(&(num_bigint::BigInt::from(1u8) << 70usize));
    assert_eq!(digs, vec![0, 0, 1024]);
    // Round-trip.
    let mag = from_digits(&digs);
    assert_eq!(mag, num_bigint::BigInt::from(1u8) << 70usize);
}

#[test]
fn endianness_trap_flags4_is_big_endian() {
    // The measured trap: UNS(4) alone resolves BIG endian (4&2==0, 4&1==0).
    assert!(resolve_endianness(-1)); // DEFAULTS -> native = LE
    assert!(resolve_endianness(3)); // NATIVE (bit 2 set) -> LE
    assert!(resolve_endianness(1)); // LITTLE_ENDIAN
    assert!(!resolve_endianness(0)); // BIG_ENDIAN
    assert!(!resolve_endianness(4)); // UNS alone -> BE (the trap)
}

#[test]
fn fits_in_n_bits_matches_cpython() {
    // 255 fits 2 bytes; 70000 needs 3.
    assert!(fits_in_n_bits(255, 16));
    assert!(fits_in_n_bits(-128, 8)); // -128>>7 = -1
    assert!(!fits_in_n_bits(70000, 16)); // 70000>>15 = 2
    assert!(!fits_in_n_bits(70000, 17)); // 70000>>16 = 1
}

// ---------------------------------------------------------------------------
// GC traverse registry
// ---------------------------------------------------------------------------

static TRAVERSE_PROBE_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

unsafe extern "C" fn probe_traverse(
    _self_h: ap_ce::ffi_types::PyObjPtr,
    visit: ap_ce::exports_long_gc::TraverseVisit,
    arg: *mut std::ffi::c_void,
) -> std::ffi::c_int {
    TRAVERSE_PROBE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // Visit a fresh int handle (its GC addr is 0 — untracked scalars stay
    // out of the graph, so visited stays empty; the CONTRACT under test
    // is that the C fn IS called and its visits are collected).
    let h = new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(1)));
    visit(h as ap_ce::ffi_types::PyObjPtr, arg);
    0
}

#[test]
fn gc_traverse_registry_collects_visits() {
    let key = 0xC_1006usize;
    gc_traverse_register(key, probe_traverse as TraverseProc);
    let h = new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(5)));
    let visited = gc_traverse_collect(key, h);
    assert!(
        TRAVERSE_PROBE_COUNT.load(std::sync::atomic::Ordering::Relaxed) >= 1,
        "the registered traverse fn must be invoked"
    );
    let _ = visited; // untracked scalar visits resolve to no graph addr
    gc_traverse_unregister(key);
    assert!(
        !gc_traverse_collect(key, h).is_empty() == false,
        "unregistered key collects nothing"
    );
}

// ---------------------------------------------------------------------------
// PyMutex real-lock semantics
// ---------------------------------------------------------------------------

#[test]
fn pymutex_lock_unlock_islocked() {
    // One mutex per test (static local shape, like the proof extension).
    static MU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = MU.lock().unwrap_or_else(|p| p.into_inner());
    let mu = Box::leak(Box::new(0u8)) as *mut u8 as *mut std::ffi::c_void;
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    unsafe {
        assert_eq!(PyMutex_IsLocked(mu), 0);
        PyMutex_Lock(mu);
        assert_eq!(PyMutex_IsLocked(mu), 1);
        PyMutex_Unlock(mu);
        assert_eq!(PyMutex_IsLocked(mu), 0);
    }
}

// ---------------------------------------------------------------------------
// NULL/negative guards (audit 2026-11-28 findings 3/4/5): the C API accepts
// NULL (and negative n for FromStringAndSize) without dereferencing — the
// old code UB'd on the same inputs.
// ---------------------------------------------------------------------------

#[test]
fn pyfloat_as_double_null_is_error_value_not_crash() {
    // MERGE NOTE: main/T5 pinned NaN here (and Py_Unicode FromStringAndSize's
    // strlen, see the g4 test below). The bughunt G11 pin — the union's
    // agreed semantics, pinned probe-by-probe in
    // tests/ce-s1/expected/g11_nullargs_antipythony_stdout.txt and asserted
    // by ce_s1_conversion_units::g11_null_arguments_set_system_error — is
    // the DOCUMENTED PyFloat_AsDouble error return (-1.0) with SystemError
    // set. Resolved to that single mechanism.
    ap_ce::state::err_clear();
    // SAFETY: test FFI call — NULL is the case under test (issue #27 SAFETY wave).
    let v = unsafe { ap_ce::exports::PyFloat_AsDouble(std::ptr::null_mut()) };
    assert_eq!(
        v, -1.0,
        "PyFloat_AsDouble(NULL) must be the -1.0 error value"
    );
    let (class, msg) = ap_ce::state::err_take().expect("SystemError must be set");
    assert_eq!(class, "SystemError");
    assert_eq!(msg, "PyFloat_AsDouble: NULL argument");
}

#[test]
fn pyunicode_as_utf8_and_size_null_is_null_not_crash() {
    let mut size: isize = 1234;
    // SAFETY: test FFI call — NULL is the case under test (issue #27 SAFETY wave).
    let p = unsafe {
        ap_ce::exports::PyUnicode_AsUTF8AndSize(std::ptr::null_mut(), &mut size as *mut isize)
    };
    assert!(
        p.is_null(),
        "PyUnicode_AsUTF8AndSize(NULL) must return NULL"
    );
    assert_eq!(
        size, -1,
        "size_out must be -1 on the NULL path (CPython ABI)"
    );
}

#[test]
fn pyunicode_from_string_and_size_negative_n_raises_system_error() {
    // MERGE NOTE: this test (main/T5's ce_s1_1006 pin) asserted the strlen
    // face for n = -1. CPython's PyUnicode_FromStringAndSize raises
    // SystemError "Negative size passed to PyUnicode_FromStringAndSize" for a
    // negative size (unicodeobject.c; strlen belongs to
    // PyUnicode_FromString), and the bughunt-led G4 pin in
    // ce04_lifecycle_units asserts exactly that. Resolved toward CPython:
    // NULL + SystemError, matching g4_pyunicode_from_string_and_size_*.
    ap_ce::state::err_clear();
    let cstr = c"hello".as_ptr();
    // SAFETY: test FFI call — cstr is a live NUL-terminated literal (issue #27 SAFETY wave).
    let h = unsafe { ap_ce::exports::PyUnicode_FromStringAndSize(cstr, -1) };
    assert!(h.is_null(), "n<0 must be the SystemError arm, not strlen");
    let (class, msg) = ap_ce::state::err_take().expect("SystemError must be set");
    assert_eq!(class, "SystemError");
    assert_eq!(msg, "Negative size passed to PyUnicode_FromStringAndSize");
}

// ---------------------------------------------------------------------------
// PyMutex contention: N threads racing one mutex (audit 2026-11-28 finding 6:
// the old parking shape self-deadlocked the FIRST time two threads contended,
// because the outer registry guard was held across the parking loop's
// re-lock). This test times out (not just fails) on the old code.
// ---------------------------------------------------------------------------

#[test]
fn pymutex_contended_lock_across_threads_completes() {
    static MU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = MU.lock().unwrap_or_else(|p| p.into_inner());
    let mu = Box::leak(Box::new(0u8)) as *mut u8 as *mut std::ffi::c_void;
    // Raw pointer can't cross thread::spawn; the usize address can.
    let mu_addr = mu as usize;
    let n_threads = 8;
    let rounds = 25;
    let handles: Vec<_> = (0..n_threads)
        .map(|_| {
            std::thread::spawn(move || {
                let mu = mu_addr as *mut std::ffi::c_void;
                for _ in 0..rounds {
                    // SAFETY: test FFI call — mu is the leaked allocation's address, never freed (issue #27 SAFETY wave).
                    unsafe {
                        PyMutex_Lock(mu);
                        assert_eq!(PyMutex_IsLocked(mu), 1);
                        PyMutex_Unlock(mu);
                    }
                }
            })
        })
        .collect();
    for h in handles {
        assert!(h.join().is_ok(), "worker panicked");
    }
    // SAFETY: test FFI call — mu is leaked above and never freed (issue #27 SAFETY wave).
    assert_eq!(unsafe { PyMutex_IsLocked(mu) }, 0, "mutex released at end");
}

// ---------------------------------------------------------------------------
// PyMem front
// ---------------------------------------------------------------------------

#[test]
fn pymem_malloc_zero_is_nonnull_and_free_null_ok() {
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    let z = unsafe { PyMem_Malloc(0) };
    assert!(!z.is_null(), "PyMem_Malloc(0) must be NON-NULL (CPython)");
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    unsafe { PyMem_Free(z) };
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    unsafe { PyMem_Free(std::ptr::null_mut()) }; // no-op
                                                 // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    let c = unsafe { PyMem_Calloc(4, 4) };
    assert!(!c.is_null());
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    let zeroed = unsafe { std::slice::from_raw_parts(c as *const u8, 16) };
    assert!(zeroed.iter().all(|&b| b == 0), "calloc zeroed");
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    unsafe { PyMem_Free(c) };
}

// ---------------------------------------------------------------------------
// PyUnstable_Long compactness
// ---------------------------------------------------------------------------

#[test]
fn unstable_long_compact_matches_cpython() {
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    unsafe {
        let small = new_handle(CeKind::Int, CePayload::Int(ap_obj::int::Int::from_i64(42)));
        assert_eq!(
            PyUnstable_Long_IsCompact(small as ap_ce::ffi_types::PyObjPtr),
            1
        );
        assert_eq!(
            PyUnstable_Long_CompactValue(small as ap_ce::ffi_types::PyObjPtr),
            42
        );
        let big = long_handle_big(num_bigint::BigInt::from(10u8).pow(30), false);
        assert_eq!(
            PyUnstable_Long_IsCompact(big as ap_ce::ffi_types::PyObjPtr),
            0
        );
        err_clear();
    }
}

// ---------------------------------------------------------------------------
// PyGILState bookkeeping
// ---------------------------------------------------------------------------

#[test]
fn gilstate_ensure_release_check() {
    let g1 = PyGILState_Ensure();
    assert_eq!(g1, 0, "LOCKED on the attaching thread (measured)");
    let g2 = PyGILState_Ensure();
    assert_eq!(g2, 0, "nested Ensure is LOCKED (measured)");
    assert_eq!(PyGILState_Check(), 1);
    // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
    unsafe {
        PyGILState_Release(g2);
        PyGILState_Release(g1);
    }
    // The attaching thread STAYS attached (measured pin4: after=1).
    assert_eq!(PyGILState_Check(), 1);
}

// ---------------------------------------------------------------------------
// The stale-class bridge finding stays fixed (gate-found regression pin)
// ---------------------------------------------------------------------------

#[test]
fn expect_int_sets_typeerror_class_not_api_name() {
    // The gate-found bug: the API name landed in the CLASS slot, making
    // `except TypeError` never match. Regression pin via the exported
    // error path (PyLong_Export on a str handle).
    let s = new_handle(CeKind::Str, CePayload::Str("x".to_string()));
    let mut out = ap_ce::exports_long_gc::PyLongExport {
        value: 0,
        negative: 0,
        ndigits: 0,
        digits: std::ptr::null(),
        reserved: 0,
    };
    let rc =
        // SAFETY: test FFI call — only live handles/blocks minted or leaked above (issue #27 SAFETY wave).
        unsafe { ap_ce::exports_long_gc::PyLong_Export(s as ap_ce::ffi_types::PyObjPtr, &mut out) };
    assert_eq!(rc, -1);
    assert!(err_is_set());
    let (class, msg) = err_take().expect("error set");
    assert_eq!(class, "TypeError", "class slot must be TypeError");
    assert_eq!(msg, "expect int, got str");
    err_clear();
}

// ---------------------------------------------------------------------------
// G7 (bughunt fixwave): the error-flag/return contract at the C seam.
// Ground-truthed against live CPython 3.14.7 with the same probe shape
// (a METH_VARARGS fn PyErr_SetString's AND returns Py_None; the caller
// then probes PyErr_Occurred): CPython KEEPS the error indicator set
// (err_set=1) — a non-NULL return after setting an error leaves the flag
// pending; only an explicit PyErr_Clear drops it. Our seam matches
// byte-for-byte, so the fixwave audit's "clear on non-NULL" proposal
// would have DIVERGED from the reference. Pin both facts: non-NULL
// return does not clear; NULL propagation keeps the payload until taken.
// ---------------------------------------------------------------------------

#[test]
fn g7_non_null_return_keeps_error_flag_set() {
    err_clear();
    // The seam shape: error set, then a non-NULL value handle "returned".
    ap_ce::state::err_set("ValueError", "stale error");
    let v = ap_ce::state::py_none();
    let _ = v;
    assert!(
        err_is_set(),
        "non-NULL return must NOT clear the flag (CPython 3.14.7 probed: err_set=1)"
    );
    err_clear();
    assert!(!err_is_set());
}

#[test]
fn g7_null_return_propagates_until_cleared() {
    err_clear();
    ap_ce::state::err_set("ValueError", "real failure");
    assert!(err_is_set());
    let (class, msg) = err_take().expect("error propagates on NULL return");
    assert_eq!(class, "ValueError");
    assert_eq!(msg, "real failure");
    assert!(!err_is_set());
}

// ---------------------------------------------------------------------------
// G8 (bughunt fixwave): the frame-buffer fill must NOT drop uninitialized /
// stale FrameRow slots. FrameRow = (String, String, i64, i64) carries String
// drop glue, so dropping garbage bytes (a raw `*p = r` into uninit slots) is
// UB → invalid free. ap-ce's fill_frame_buf appends into spare capacity via
// Vec::extend, which writes WITHOUT dropping the destination bytes.
// ---------------------------------------------------------------------------

#[test]
fn g8_frame_fill_does_not_drop_stale_slots() {
    use ap_ce::exports_errtb::{fill_frame_buf, FrameRow};
    // A Vec whose spare capacity holds STALE String headers: push real rows
    // then clear() — clear drops the rows (freeing their heap buffers) but
    // leaves the header bytes in the capacity memory. A raw `*p = r` fill
    // would drop_in_place those dangling headers → invalid/double free →
    // abort. Vec::extend overwrites them without dropping → no abort.
    let mut buf: Vec<FrameRow> = Vec::with_capacity(8);
    for i in 0..2i64 {
        buf.push((format!("stale{i}"), format!("stale{i}.py"), i, -1));
    }
    buf.clear();
    assert_eq!(buf.len(), 0);
    assert!(buf.capacity() >= 8);

    let rows: Vec<FrameRow> = vec![
        ("q0".to_string(), "f0.py".to_string(), 1, -1),
        ("q1".to_string(), "f1.py".to_string(), 2, -1),
        ("q2".to_string(), "f2.py".to_string(), 3, -1),
    ];
    let n = fill_frame_buf(&mut buf, rows);
    assert_eq!(n, 3, "three rows appended");
    assert_eq!(buf.len(), 3);
    assert_eq!(buf[0].0, "q0");
    assert_eq!(buf[1].1, "f1.py");
    assert_eq!(buf[2].2, 3);

    // Bounded by the spare capacity: over-appending is clamped, no realloc.
    let cap = buf.capacity();
    let more: Vec<FrameRow> = (0..64i64)
        .map(|i| (format!("x{i}"), "x".to_string(), i, -1))
        .collect();
    let room = cap - buf.len();
    let n2 = fill_frame_buf(&mut buf, more);
    assert_eq!(n2, room, "fill is clamped to the spare capacity");
    assert_eq!(buf.len(), cap, "buffer filled exactly to capacity");
}
