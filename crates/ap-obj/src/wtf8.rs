//! V016 / B2+F1: WTF-8 byte helpers for PyString.
//!
//! A lone surrogate (U+D800..U+DFFF) cannot be a Rust `char`, so it can
//! never appear in a `str` — `str` requires every byte sequence to decode
//! to Unicode scalar values, which is STRONGER than byte-well-formedness.
//! U+D800 is encoded as the 3-byte sequence ED A0 80 .. ED BF BF (WTF-8).
//! That byte string must therefore never be handed to `str` (the pre-B2
//! code did so via `from_utf8_unchecked`; see
//! `.hermes/audits/2026-11-29-surrogate-repr-design.md`).
//!
//! The container is [`Wtf8Bytes`] — a boxed byte slice — plus the
//! `PyString::StrRepr::Wtf8` variant. A `str` is only ever produced by a
//! CHECKED `std::str::from_utf8`, so UB is unconstructible rather than
//! merely undesired. Non-surrogate strings never enter this module's
//! fallible paths: they keep the exact byte sequence, hash, and fast paths
//! they had before.
//!
//! This module is the ONE place that knows the encoding. Consumers that
//! must be code-point-correct (len, ord, chr, repr, encode/decode,
//! ordering) route through here; byte-level ops (find/replace/concat with
//! ASCII patterns) stay on the raw bytes — WTF-8 is self-synchronizing.
//!
//! The same helpers live in ap-parse::surrogates for the parser shim;
//! ap-obj cannot depend on ap-parse (crate-layering rule: the object model
//! sits below the frontend), so the small codec is duplicated here with a
//! cross-reference. Keep the two in sync.

/// A WTF-8 byte payload: boxed bytes that may encode lone surrogates.
///
/// The only legal way for a surrogate to travel through the pipeline.
/// `as_str()` is deliberately NOT implemented — use [`Self::as_bytes`] or
/// `std::str::from_utf8` when the payload is known surrogate-free.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Wtf8Bytes(Box<[u8]>);

impl Wtf8Bytes {
    pub fn new(b: Box<[u8]>) -> Self {
        Wtf8Bytes(b)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn into_boxed(self) -> Box<[u8]> {
        self.0
    }

    pub fn byte_len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl AsRef<[u8]> for Wtf8Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl std::ops::Deref for Wtf8Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for Wtf8Bytes {
    fn from(v: Vec<u8>) -> Self {
        Wtf8Bytes(v.into_boxed_slice())
    }
}

impl From<Wtf8Bytes> for Vec<u8> {
    fn from(w: Wtf8Bytes) -> Self {
        w.0.into_vec()
    }
}

impl From<Wtf8Bytes> for Box<[u8]> {
    fn from(w: Wtf8Bytes) -> Self {
        w.0
    }
}

impl From<Box<[u8]>> for Wtf8Bytes {
    fn from(b: Box<[u8]>) -> Self {
        Wtf8Bytes(b)
    }
}

/// True if `b` contains a WTF-8 lone-surrogate sequence (ED A0..BF ..).
/// Valid UTF-8 never contains these bytes, so this can never false-positive.
pub fn has_surrogates_bytes(b: &[u8]) -> bool {
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i] == 0xED && (0xA0..=0xBF).contains(&b[i + 1]) {
            return true;
        }
        i += 1;
    }
    false
}

/// True if `s` contains a WTF-8 lone-surrogate sequence (ED A0..BF ..).
/// Always false for a well-formed `str`'s own bytes.
pub fn has_surrogates(s: &str) -> bool {
    has_surrogates_bytes(s.as_bytes())
}

/// Encode one code point (possibly a lone surrogate) as WTF-8 bytes.
///
/// No `unsafe`: the bytes are appended raw, never wrapped in a `str`.
pub fn push_cp(out: &mut Vec<u8>, cp: u32) {
    let mut buf = [0u8; 4];
    let n = if cp < 0x80 {
        buf[0] = cp as u8;
        1
    } else if cp < 0x800 {
        buf[0] = 0xC0 | (cp >> 6) as u8;
        buf[1] = 0x80 | (cp & 0x3F) as u8;
        2
    } else if cp < 0x10000 {
        buf[0] = 0xE0 | (cp >> 12) as u8;
        buf[1] = 0x80 | ((cp >> 6) & 0x3F) as u8;
        buf[2] = 0x80 | (cp & 0x3F) as u8;
        3
    } else {
        buf[0] = 0xF0 | (cp >> 18) as u8;
        buf[1] = 0x80 | ((cp >> 12) & 0x3F) as u8;
        buf[2] = 0x80 | ((cp >> 6) & 0x3F) as u8;
        buf[3] = 0x80 | (cp & 0x3F) as u8;
        4
    };
    out.extend_from_slice(&buf[..n]);
}

/// Build a [`Wtf8Bytes`] from code points (surrogates allowed).
pub fn from_code_points(cps: impl IntoIterator<Item = u32>) -> Wtf8Bytes {
    let mut out = Vec::new();
    for cp in cps {
        push_cp(&mut out, cp);
    }
    Wtf8Bytes(out.into_boxed_slice())
}

/// Decode the code point starting at byte offset `i` (WTF-8 aware: a
/// surrogate sequence decodes to its D800..DFFF value, never U+FFFD).
///
/// Returns `None` for a truncated tail (no encoder here emits one; byte
/// input in tests can). Callers that must advance use `b.len() - i`.
pub fn decode_at(b: &[u8], i: usize) -> Option<(u32, usize)> {
    if i >= b.len() {
        return None;
    }
    let x = b[i];
    let n = if x < 0x80 {
        1
    } else if x < 0xE0 {
        2
    } else if x < 0xF0 {
        3
    } else {
        4
    };
    if i + n > b.len() {
        return None;
    }
    let cp = match n {
        1 => x as u32,
        2 => ((x as u32 & 0x1F) << 6) | (b[i + 1] as u32 & 0x3F),
        3 => ((x as u32 & 0x0F) << 12) | ((b[i + 1] as u32 & 0x3F) << 6) | (b[i + 2] as u32 & 0x3F),
        _ => {
            ((x as u32 & 0x07) << 18)
                | ((b[i + 1] as u32 & 0x3F) << 12)
                | ((b[i + 2] as u32 & 0x3F) << 6)
                | (b[i + 3] as u32 & 0x3F)
        }
    };
    Some((cp, n))
}

/// Iterate the code points of a WTF-8 byte payload.
///
/// Fast path: valid UTF-8 decodes via `str::from_utf8` (CHECKED — a
/// surrogate payload simply falls through to the byte walk).
pub fn code_points(b: impl AsRef<[u8]>) -> Vec<u32> {
    let b = b.as_ref();
    // gh #431: pure-ASCII fast path — every byte IS its code point, and the
    // bulk path (from_utf8().chars().map().collect()) pays a UTF-8 validation
    // pass PLUS a per-char iterator hop (~40ns/byte measured; the re face
    // decodes every subject window, so libc_ver's chunk scan over a 100MB
    // binary spends 0.65ms per 16KB window in decode alone). An ASCII prefix
    // check is one branch; u32::from is one widening copy.
    if b.is_ascii() {
        return b.iter().map(|&c| c as u32).collect();
    }
    if let Ok(s) = std::str::from_utf8(b) {
        return s.chars().map(|c| c as u32).collect();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while let Some((cp, n)) = decode_at(b, i) {
        out.push(cp);
        i += n;
    }
    out
}

/// Code-point count of a WTF-8 byte payload.
pub fn cp_len(b: impl AsRef<[u8]>) -> usize {
    let b = b.as_ref();
    if let Ok(s) = std::str::from_utf8(b) {
        return s.chars().count();
    }
    code_points(b).len()
}

/// True if cp is a lone surrogate.
pub fn is_surrogate(cp: u32) -> bool {
    (0xD800..=0xDFFF).contains(&cp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let cps = vec![0x41, 0xD800, 0xDC00, 0x1F600, 0xE9];
        let s = from_code_points(cps.iter().copied());
        assert!(has_surrogates_bytes(s.as_bytes()));
        assert_eq!(code_points(&s), cps);
        assert_eq!(cp_len(&s), cps.len());
    }

    #[test]
    fn surrogate_bytes_are_wtf8() {
        let s = from_code_points([0xD800]);
        assert_eq!(s.as_bytes(), [0xED, 0xA0, 0x80]);
        // The payload must NOT be a valid `str` — that is the whole point.
        assert!(std::str::from_utf8(s.as_bytes()).is_err());
    }

    #[test]
    fn valid_utf8_untouched() {
        let s = "café \u{1F600}";
        assert!(!has_surrogates(s));
        assert_eq!(cp_len(s), s.chars().count());
        assert_eq!(
            code_points(s),
            s.chars().map(|c| c as u32).collect::<Vec<_>>()
        );
    }
}
