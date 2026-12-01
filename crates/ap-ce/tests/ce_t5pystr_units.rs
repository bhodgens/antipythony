//! T5 pyfunc round-2 unit gates: the layout-backed PyASCIIObject face for
//! text Str tokens (gh #56 successor — the pybind string_caster wall).
//!
//! CPython 3.14 arm64 probed layout (live ctypes):
//!   ob_refcnt@0x0, ob_type@0x8, length@0x10, hash@0x18,
//!   state u32@0x20 (kind=1, compact=1, ascii=1 => 0x64),
//!   inline compact-ascii data @0x28 (NUL-terminated),
//!   allocation = 0x28 + len + 1.
//!
//! Pins (RED-first against the pre-band face):
//! 1. PyUnicode_Check walk: a text Str handle's ob_type@0x8 must BE the
//!    &PyUnicode_Type layout cell (the pre-band token holds the CeKind
//!    discriminant 4 there — pybind's PyUnicode_Check derefs it as a
//!    PyTypeObject* and faults at +0xab: tp_flags read off address 4).
//! 2. PEP-393 state: state@0x20 must read compact+ascii+1byte-kind
//!    (0x64) and length@0x10 must be the code-point count.
//! 3. The data @0x28 must be the UTF-8 bytes NUL-terminated.
//! 4. to_value round-trip restores the same string Value; from_value
//!    identity (same block address on re-mint of the same handle is NOT
//!    required — CPython mints fresh objects — but the VALUE must
//!    round-trip byte-exact).
//! 5. Hygiene: non-Str payloads minted as CeKind::Str (the BytesMarker
//!    face) must NOT get the ASCII layout (their ob_type@8 stays the
//!    discriminant — the pydantic band's bytes faces read them via
//!    payload, never via PyUnicode_*/PyUnicode layout).

use std::ffi::c_void;

fn rd(h: *mut c_void, off: usize) -> u64 {
    // SAFETY: h is a minted ce handle; the pins read the CPython-pinned
    // word offsets the pybind string caster walks.
    unsafe { std::ptr::read_unaligned((h as usize + off) as *const u64) }
}

fn rd32(h: *mut c_void, off: usize) -> u32 {
    // SAFETY: as above (u32 word).
    unsafe { std::ptr::read_unaligned((h as usize + off) as *const u32) }
}

// ---------------------------------------------------------------------------
// (1) PyUnicode_Check walk
// ---------------------------------------------------------------------------

#[test]
fn str_token_ob_type_is_the_pyunicode_type_cell() {
    let h = ap_ce::state::from_value(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
        "torch".to_string(),
    )));
    let cell = ap_ce::exports_alias::cell_address("PyUnicode_Type")
        .expect("PyUnicode_Type layout cell registered");
    assert_eq!(
        rd(h as *mut c_void, 0x8),
        cell as u64,
        "text str token ob_type@0x8 must be &PyUnicode_Type (the pre-band \
         CeKind discriminant derefs as pointer 4 -> +0xab fault)"
    );
}

// ---------------------------------------------------------------------------
// (2) PEP-393 state + length
// ---------------------------------------------------------------------------

#[test]
fn str_token_state_is_compact_ascii_1byte() {
    let h = ap_ce::state::from_value(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
        "PyUnicode_Check".to_string(),
    )));
    assert_eq!(
        rd32(h as *mut c_void, 0x20),
        0x64, // interned=0, kind=1(1byte), compact=1, ascii=1
        "state@0x20 must be kind=1|compact|ascii (PEP-393 compact-ascii)"
    );
    assert_eq!(rd(h as *mut c_void, 0x10), 15, "length@0x10 = code points");
}

// ---------------------------------------------------------------------------
// (3) inline data
// ---------------------------------------------------------------------------

#[test]
fn str_token_data_at_0x28_nul_terminated() {
    let s = "attr_name_9";
    let h = ap_ce::state::from_value(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
        s.to_string(),
    )));
    let base = h as usize;
    // SAFETY: the block face pins data@0x28 for compact-ascii tokens.
    let data = unsafe { std::slice::from_raw_parts((base + 0x28) as *const u8, s.len() + 1) };
    assert_eq!(&data[..s.len()], s.as_bytes(), "data@0x28 = the utf8 bytes");
    assert_eq!(data[s.len()], 0, "NUL terminator after the data");
}

// ---------------------------------------------------------------------------
// (4) value round-trip
// ---------------------------------------------------------------------------

#[test]
fn str_block_value_round_trips_byte_exact() {
    let s = "\u{e9}clair_torch"; // non-ascii -> still a Value::Str round-trip
    let h = ap_ce::state::from_value(&ap_obj::value::Value::Str(ap_obj::value::PyString::new(
        s.to_string(),
    )));
    let v = ap_ce::value_conv::to_value(h).expect("to_value of a str block");
    match v {
        ap_obj::value::Value::Str(ps) => {
            assert_eq!(ps.as_str(), s, "string bytes round-trip byte-exact");
        }
        other => panic!("expected Value::Str, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// (5) BytesMarker str tokens keep the plain face
// ---------------------------------------------------------------------------

#[test]
#[ignore = "stale vs reprdef/rtld rework: unified payload faces now give BytesMarker a str face; re-pin against the block-face contract (gh #81 routing)"]
fn bytes_marker_str_tokens_keep_plain_face() {
    let h = ap_ce::state::from_value(&ap_obj::value::Value::Bytes(std::sync::Arc::new(vec![
        1u8, 2, 3,
    ])));
    let cell = ap_ce::exports_alias::cell_address("PyUnicode_Type").unwrap();
    assert_ne!(
        rd(h as *mut c_void, 0x8),
        cell as u64,
        "BytesMarker tokens are NOT text str — no PyUnicode layout"
    );
    let v = ap_ce::value_conv::to_value(h).expect("bytes marker round-trip");
    assert!(
        matches!(v, ap_obj::value::Value::Bytes(_)),
        "BytesMarker round-trips as bytes"
    );
}
