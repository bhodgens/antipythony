//! V016: surrogate-aware str.encode / bytes.decode for utf-8/ascii/
//! latin-1/utf-16/utf-32 (the builtin codec arms).
//!
//! CPython semantics probed against python3.14 (surr-probe*.py in the
//! leaf worktree, 2026-11-19):
//! - strict utf-8: lone surrogates raise; a CONSECUTIVE run of bad code
//!   points reports "characters in position N-M" (plural), a single one
//!   "character '\ud800' in position N".
//! - handlers: ignore / replace ('?' per code point) / backslashreplace
//!   (\xNN / \uNNNN / \UNNNNNNNN) / xmlcharrefreplace (&#NN;) /
//!   namereplace (\N{NAME}, surrogates fall back to \uNNNN) /
//!   surrogatepass (raw WTF-8 bytes / raw UTF-16 units) /
//!   surrogateescape (ONLY U+DC80..U+DCFF map to bytes 0x80..0xFF;
//!   other surrogates still raise).
//! - unknown handler name: LookupError "unknown error handler name 'X'"
//!   — raised only when an error actually occurs (clean input passes).
//! - utf-16/32 strict reject ALL surrogates (even paired); surrogatepass
//!   emits raw units (pairs stay two units, NOT combined).
//! - utf-16/32 BOM forms emit the NATIVE-endian BOM (little on this
//!   target); handler replacement text is encoded in the target form.

use crate::builtins_modules::{i, raise, s, tuple};
use crate::Flow;
use ap_obj::int::Gc;
use ap_obj::value::Value;
use ap_obj::wtf8;
use ap_obj::wtf8::Wtf8Bytes;

/// CPython's escape of an offending code point in error messages:
/// 0x80..0xFF -> \xNN, BMP -> \uNNNN, astral -> \UNNNNNNNN.
fn msg_escape(cp: u32) -> String {
    if (0x80..0x100).contains(&cp) {
        format!("\\x{:02x}", cp)
    } else if cp <= 0xFFFF {
        format!("\\u{:04x}", cp)
    } else {
        format!("\\U{:08x}", cp)
    }
}

/// backslashreplace escape for one code point (same shape as msg_escape).
fn backslash_escape(cp: u32) -> String {
    if cp < 0x100 {
        format!("\\x{:02x}", cp)
    } else if cp <= 0xFFFF {
        format!("\\u{:04x}", cp)
    } else {
        format!("\\U{:08x}", cp)
    }
}

/// namereplace: \N{NAME} when the code point has a Unicode name,
/// else the backslash form (surrogates have no name).
fn name_escape(cp: u32) -> String {
    if let Some(ch) = char::from_u32(cp) {
        if let Some(name) = unicode_names2::name(ch) {
            return format!("\\N{{{}}}", name);
        }
    }
    backslash_escape(cp)
}

/// The builtin error handlers (encode side). Returns None for unknown.
fn handler_known(errors: &str) -> bool {
    matches!(
        errors,
        "strict"
            | "ignore"
            | "replace"
            | "backslashreplace"
            | "xmlcharrefreplace"
            | "namereplace"
            | "surrogatepass"
            | "surrogateescape"
    )
}

fn unknown_handler(errors: &str) -> Flow {
    raise(
        "LookupError",
        format!("unknown error handler name '{}'", errors),
    )
}

/// One bad code point under the handler, as replacement BYTES in the
/// target encoding (utf-8/ascii/latin-1 byte form). `utf8_surr` = the
/// codec is utf-8 (surrogatepass emits WTF-8 bytes); for ascii/latin-1
/// surrogatepass is NOT a valid handler shape — CPython raises the
/// strict error for surrogates there (probed: ascii+surrogatepass on a
/// surrogate raises UnicodeEncodeError, not LookupError).
fn replace_bytes(cp: u32, errors: &str, codec: &str, orig: &[u8]) -> Result<Vec<u8>, Flow> {
    match errors {
        "ignore" => Ok(Vec::new()),
        "replace" => Ok(b"?".to_vec()),
        "backslashreplace" => Ok(backslash_escape(cp).into_bytes()),
        "xmlcharrefreplace" => Ok(format!("&#{};", cp).into_bytes()),
        "namereplace" => Ok(name_escape(cp).into_bytes()),
        "surrogatepass" => {
            if codec == "utf-8" {
                let mut t: Vec<u8> = Vec::new();
                wtf8::push_cp(&mut t, cp);
                Ok(t)
            } else {
                // ascii/latin-1: surrogatepass does not rescue surrogates.
                Err(strict_msg(
                    codec,
                    &[cp],
                    0,
                    1,
                    "surrogates not allowed",
                    orig,
                ))
            }
        }
        "surrogateescape" => {
            if (0xDC80..=0xDCFF).contains(&cp) {
                Ok(vec![(cp - 0xDC00) as u8])
            } else {
                Err(strict_msg(
                    codec,
                    &[cp],
                    0,
                    1,
                    "surrogates not allowed",
                    orig,
                ))
            }
        }
        _ => Err(unknown_handler(errors)),
    }
}

/// Build the exact strict message given the bad run. Issue #60: `orig` is
/// the FULL offending string, carried into the exception payload as
/// `.object` (CPython reports the whole object, not the bad run).
fn strict_msg(
    codec: &str,
    cps: &[u32],
    start: usize,
    end: usize,
    reason: &str,
    orig: &[u8],
) -> Flow {
    let msg = if end == start + 1 {
        format!(
            "'{}' codec can't encode character '{}' in position {}: {}",
            codec,
            msg_escape(cps[start]),
            start,
            reason
        )
    } else {
        format!(
            "'{}' codec can't encode characters in position {}-{}: {}",
            codec,
            start,
            end - 1,
            reason
        )
    };
    crate::exc_hier::unicode_error_flow(
        "UnicodeEncodeError",
        msg,
        codec,
        Value::Str(ap_obj::PyString::from_wtf8(orig.to_vec())),
        start as i64,
        end as i64,
        reason,
    )
}

/// Issue #60: structure-carrying decode error — `.object` is the whole
/// input bytes object, exactly like CPython.
fn decode_err(
    codec: &str,
    orig: &[u8],
    msg: String,
    start: usize,
    end: usize,
    reason: &str,
) -> Flow {
    crate::exc_hier::unicode_error_flow(
        "UnicodeDecodeError",
        msg,
        codec,
        Value::Bytes(Gc::new(orig.to_vec())),
        start as i64,
        end as i64,
        reason,
    )
}

/// Encode a WTF-8 str under utf-8/ascii/latin-1 with an error handler.
/// Returns the bytes. `codec` is the canonical lowercase name.
pub fn encode_bytes(s: &[u8], codec: &str, errors: &str) -> Result<Vec<u8>, Flow> {
    let cps = wtf8::code_points(s);
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < cps.len() {
        let cp = cps[i];
        let ok = match codec {
            "utf-8" => !wtf8::is_surrogate(cp),
            "ascii" => cp < 0x80,
            "latin-1" => cp <= 0xFF,
            _ => unreachable!("encode_bytes codec"),
        };
        if ok {
            match codec {
                "utf-8" => {
                    wtf8::push_cp(&mut out, cp);
                }
                _ => out.push(cp as u8),
            }
            i += 1;
            continue;
        }
        // Bad code point: find the consecutive bad run (CPython reports
        // the whole run in the strict message).
        let mut j = i + 1;
        while j < cps.len() {
            let bad = match codec {
                "utf-8" => wtf8::is_surrogate(cps[j]),
                "ascii" => cps[j] >= 0x80,
                "latin-1" => cps[j] > 0xFF,
                _ => false,
            };
            if !bad {
                break;
            }
            j += 1;
        }
        if errors == "strict" {
            let reason = match codec {
                "utf-8" => "surrogates not allowed",
                "ascii" => "ordinal not in range(128)",
                _ => "ordinal not in range(256)",
            };
            return Err(strict_msg(codec, &cps, i, j, reason, s));
        }
        if !handler_known(errors) {
            return Err(unknown_handler(errors));
        }
        // Per-code-point handler application (replace emits one '?' per
        // bad code point even inside a run — probed).
        for k in i..j {
            out.extend_from_slice(&replace_bytes(cps[k], errors, codec, s)?);
        }
        i = j;
    }
    Ok(out)
}

/// UTF-16/32 encode with surrogate handling. `bits` = 16 or 32,
/// `le` = byte order, `bom` = prepend the native-endian BOM.
/// Strict rejects ALL surrogates; surrogatepass emits raw units.
pub fn encode_utfn(
    s: &[u8],
    codec: &str,
    errors: &str,
    bits: u32,
    le: bool,
    bom: bool,
) -> Result<Vec<u8>, Flow> {
    let cps = wtf8::code_points(s);
    let mut out: Vec<u8> = Vec::new();
    if bom {
        // Native-endian BOM (probed: utf-16 -> FF FE on little-endian).
        if bits == 16 {
            out.extend_from_slice(if le { &[0xFF, 0xFE] } else { &[0xFE, 0xFF] });
        } else {
            out.extend_from_slice(if le {
                &[0xFF, 0xFE, 0x00, 0x00]
            } else {
                &[0x00, 0x00, 0xFE, 0xFF]
            });
        }
    }
    let push_unit = |out: &mut Vec<u8>, u: u32| {
        if bits == 16 {
            let b = (u as u16).to_le_bytes();
            if le {
                out.extend_from_slice(&b);
            } else {
                out.extend_from_slice(&[b[1], b[0]]);
            }
        } else {
            let b = u.to_le_bytes();
            if le {
                out.extend_from_slice(&b);
            } else {
                out.extend_from_slice(&[b[3], b[2], b[1], b[0]]);
            }
        }
    };
    let mut i = 0;
    while i < cps.len() {
        let cp = cps[i];
        if !wtf8::is_surrogate(cp) {
            if bits == 16 && cp > 0xFFFF {
                let v = cp - 0x10000;
                push_unit(&mut out, 0xD800 + (v >> 10));
                push_unit(&mut out, 0xDC00 + (v & 0x3FF));
            } else {
                push_unit(&mut out, cp);
            }
            i += 1;
            continue;
        }
        // Surrogate: strict raises (single cp; CPython reports the first
        // bad cp alone even in a run for utf-16/32 — probed 0-1 run gave
        // "character ... position 0" for utf-8 but utf-16 pairs raise at
        // the first; keep single-cp reporting here).
        if errors == "strict" {
            return Err(strict_msg(
                codec,
                &cps,
                i,
                i + 1,
                "surrogates not allowed",
                s,
            ));
        }
        if !handler_known(errors) {
            return Err(unknown_handler(errors));
        }
        match errors {
            "surrogatepass" => push_unit(&mut out, cp),
            "ignore" => {}
            "surrogateescape" => {
                // utf-16/32 surrogateescape does NOT rescue (probed).
                return Err(strict_msg(
                    codec,
                    &cps,
                    i,
                    i + 1,
                    "surrogates not allowed",
                    s,
                ));
            }
            _ => {
                // replace/backslashreplace/xmlcharrefreplace/namereplace:
                // the replacement TEXT is encoded in the target form.
                let text: Vec<u8> = match errors {
                    "replace" => b"?".to_vec(),
                    "backslashreplace" => backslash_escape(cp).into_bytes(),
                    "xmlcharrefreplace" => format!("&#{};", cp).into_bytes(),
                    "namereplace" => name_escape(cp).into_bytes(),
                    _ => unreachable!(),
                };
                // text is ASCII; encode each byte as a unit.
                for &b in &text {
                    push_unit(&mut out, b as u32);
                }
            }
        }
        i += 1;
    }
    Ok(out)
}

/// #124 (STDLIB-2) / #125 (STDLIB-3): Decode bytes under utf-8 with an
/// error handler, producing WTF-8.
///
/// CPython 3.14.7 reference-probed semantics (this leaf, `date -u`
/// 2026-12-01, all rows re-run live):
/// - Only ED **A0-BF** second bytes are surrogate territory. ED **80-9F**
///   is an ordinary valid 3-byte scalar (U+D000-U+D7FF) and decodes under
///   EVERY handler: `b"\xed\x80\x80".decode('utf-8') == '\ud000'`.
///   (The V016 engine rejected every 0xED lead — that generalization was
///   wrong; the old comment probed only ED A0 forms.)
/// - strict raises with CPython's exact message, singular ("byte 0xNN in
///   position N") or plural ("bytes in position N-M"), over the LONGEST
///   VALID PREFIX span: bad lead -> 1 byte "invalid start byte"; valid
///   lead + missing continuation -> "unexpected end of data" up to the
///   consumed prefix; lead + invalid 2nd byte (incl. ED A0-BF, which is
///   invalid for a scalar) -> 1 byte at the lead "invalid continuation
///   byte"; lead + good 2nd + bad/missing 3rd -> 2-byte span, etc.
///   Probed: b"\xed\x80\x30" -> 0-1 invalid continuation; b"\xed\xa0" ->
///   byte 0xed 0 invalid continuation (NOT unexpected end); b"\xe0\x80\x80"
///   -> byte 0xe0 0 (overlong 2nd byte); b"\xf0\x9f\x98" -> 0-2
///   unexpected end.
/// - surrogatepass ONLY rescues well-formed ED A0-BF 80-BF surrogate
///   sequences; every other malformed byte/span RAISES the strict-style
///   error (never U+FFFD — probed: b"\xff".decode('utf-8','surrogatepass')
///   raises invalid start byte; b"\xed\xa0\x41" raises byte-at-lead
///   invalid continuation even under surrogatepass).
/// - ignore/replace/backslashreplace/surrogateescape consume the whole
///   error span (one '?'/'\xed\x80'-pair per span, per-byte escapes /
///   U+DC80+byte mappings inside it); probed replace: b"\xed\x80\x41" ->
///   "\ufffda"-shape ONE replacement then 'A' (old per-byte skip gave two).
/// - xmlcharrefreplace / namereplace are ENCODE-ONLY: on decode errors
///   CPython raises TypeError "don't know how to handle
///   UnicodeDecodeError in error callback"; unknown names raise
///   LookupError only when an error actually occurs.
pub fn decode_utf8(b: &[u8], errors: &str) -> Result<Wtf8Bytes, Flow> {
    // Encode-only handlers: valid names, but any decode error becomes
    // TypeError (probed: xmlcharrefreplace/namereplace decode -> TypeError).
    let decode_reject = matches!(errors, "xmlcharrefreplace" | "namereplace");
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let x = b[i];
        if x < 0x80 {
            out.push(x);
            i += 1;
            continue;
        }
        // #124: for an ED lead, the scalar-VALID second-byte window is
        // 80-9F (U+D000-U+D7FF); A0-BF is surrogate territory that only
        // surrogatepass may rescue, so it stays OUT of the scalar range.
        let (second_lo, second_hi) = match x {
            0xED => (0x80u8, 0x9Fu8),
            0xE0 => (0xA0, 0xBF),
            0xF0 => (0x90, 0xBF),
            0xF4 => (0x80, 0x8F),
            _ => (0x80, 0xBF),
        };
        let in_range = |byte: u8| byte >= second_lo && byte <= second_hi;
        let is_cont = |byte: u8| byte >= 0x80 && byte <= 0xBF;
        // (cp, bytes consumed) when well-formed; otherwise (span, reason)
        // for CPython's error report — span = longest valid prefix.
        let decoded: Result<(u32, usize), (usize, &'static str)> = if x >= 0xC2 && x <= 0xF4 {
            let need = if x < 0xE0 {
                2
            } else if x < 0xF0 {
                3
            } else {
                4
            };
            if i + 1 >= b.len() {
                Err((1, "unexpected end of data"))
            } else if !in_range(b[i + 1]) {
                // bad/overlong/surrogate 2nd byte -> error at the lead
                Err((1, "invalid continuation byte"))
            } else if need >= 3 && i + 2 >= b.len() {
                Err((2, "unexpected end of data"))
            } else if need >= 3 && !is_cont(b[i + 2]) {
                Err((2, "invalid continuation byte"))
            } else if need == 4 && i + 3 >= b.len() {
                Err((3, "unexpected end of data"))
            } else if need == 4 && !is_cont(b[i + 3]) {
                Err((3, "invalid continuation byte"))
            } else {
                let cp = match need {
                    2 => ((x as u32 & 0x1F) << 6) | (b[i + 1] as u32 & 0x3F),
                    3 => {
                        ((x as u32 & 0x0F) << 12)
                            | ((b[i + 1] as u32 & 0x3F) << 6)
                            | (b[i + 2] as u32 & 0x3F)
                    }
                    _ => {
                        ((x as u32 & 0x07) << 18)
                            | ((b[i + 1] as u32 & 0x3F) << 12)
                            | ((b[i + 2] as u32 & 0x3F) << 6)
                            | (b[i + 3] as u32 & 0x3F)
                    }
                };
                // ED 80..9F decodes to U+D000-U+D7FF — a valid scalar.
                Ok((cp, need))
            }
        } else {
            // C0/C1 overlong leads, raw continuations, F5-FF: invalid start.
            Err((1, "invalid start byte"))
        };
        match decoded {
            Ok((cp, n)) => {
                wtf8::push_cp(&mut out, cp);
                i += n;
                continue;
            }
            Err((span, reason)) => {
                // surrogatepass: a well-formed ED A0-BF 80-BF sequence is
                // the ONE shape it rescues (kept as WTF-8 surrogate). The
                // scalar pass above rejected it (A0-BF is outside ED's
                // 80-9F scalar window), landing here.
                if errors == "surrogatepass"
                    && x == 0xED
                    && i + 2 < b.len()
                    && (0xA0..=0xBF).contains(&b[i + 1])
                    && (0x80..=0xBF).contains(&b[i + 2])
                {
                    let cp = ((x as u32 & 0x0F) << 12)
                        | ((b[i + 1] as u32 & 0x3F) << 6)
                        | (b[i + 2] as u32 & 0x3F);
                    wtf8::push_cp(&mut out, cp);
                    i += 3;
                    continue;
                }
                if errors == "strict" || errors == "surrogatepass" {
                    // #125: surrogatepass never FFFD-replaces — every
                    // non-rescued byte span raises the strict-style error
                    // (probed: b"\xff" surrogatepass -> invalid start byte;
                    // b"\xed\xa0\x41" surrogatepass -> byte-at-lead
                    // invalid continuation, span 1).
                    return Err(utf8_decode_err(b, i, span, reason));
                }
                if !handler_known(errors) {
                    return Err(unknown_handler(errors));
                }
                if decode_reject {
                    // #125: encode-only handler on a decode error.
                    return Err(raise(
                        "TypeError",
                        "don't know how to handle UnicodeDecodeError in error callback",
                    ));
                }
                match errors {
                    "ignore" => {}
                    "replace" => wtf8::push_cp(&mut out, 0xFFFD),
                    "backslashreplace" => {
                        for &x in &b[i..i + span] {
                            out.extend_from_slice(format!("\\x{:02x}", x).as_bytes());
                        }
                    }
                    "surrogateescape" => {
                        // Every byte in a utf-8 error span is >= 0x80
                        // (leads and continuations), so all are rescuable.
                        for &x in &b[i..i + span] {
                            wtf8::push_cp(&mut out, 0xDC00 + x as u32);
                        }
                    }
                    _ => {}
                }
                i += span;
            }
        }
    }
    Ok(Wtf8Bytes::from(out))
}

/// utf-8 strict-shaped decode error with CPython's singular/plural text.
fn utf8_decode_err(b: &[u8], start: usize, span: usize, reason: &str) -> Flow {
    let end = start + span;
    let msg = if span == 1 {
        format!(
            "'utf-8' codec can't decode byte 0x{:02x} in position {}: {}",
            b[start], start, reason
        )
    } else {
        format!(
            "'utf-8' codec can't decode bytes in position {}-{}: {}",
            start,
            end - 1,
            reason
        )
    };
    decode_err("utf-8", b, msg, start, end, reason)
}

/// Decode UTF-16 bytes (le/be) with surrogate handling. Strict combines
/// valid pairs, rejects lone surrogates ("unexpected end of data" when
/// a high surrogate lacks its low half, "illegal UTF-16 surrogate" when
/// the next unit is not a low half, "illegal encoding" for a lone low);
/// surrogatepass keeps lone units.
pub fn decode_utf16(b: &[u8], codec: &str, errors: &str, le: bool) -> Result<Wtf8Bytes, Flow> {
    decode_utf16_full(b, b, codec, errors, le, 0)
}

/// `pos_base`: add to every reported position (BOM bytes shift the
/// absolute positions — probed: FF FE BOM + truncated surrogate errors
/// at position 2-3, the ABSOLUTE offset). Kept as the body-only shape
/// for the pre-existing `_codecs` callers; #130: when `pos_base == 2`
/// the caller stripped exactly a UTF-16 BOM, so the original object is
/// reconstructed here (BOM prefix + body) and becomes UnicodeError
/// `.object` — the absolute span always indexes the full input, exactly
/// like CPython (probed obj=b'\xff\xfe\x00\xd8' start=2 end=4).
pub fn decode_utf16_off(
    b: &[u8],
    codec: &str,
    errors: &str,
    le: bool,
    pos_base: usize,
) -> Result<Wtf8Bytes, Flow> {
    if pos_base == 2 {
        let bom: &[u8] = if le { &[0xFF, 0xFE] } else { &[0xFE, 0xFF] };
        let orig = [bom, b].concat();
        return decode_utf16_full(b, &orig, codec, errors, le, pos_base);
    }
    decode_utf16_full(b, b, codec, errors, le, pos_base)
}

/// #130 body of the UTF-16 decoder: scans `body` (the BOM-stripped
/// input when `pos_base > 0`) but reports errors against `orig`, the
/// complete original bytes object, with absolute start/end — CPython's
/// `b'\xff\xfe\x00\xd8'.decode('utf-16')` carries
/// obj=b'\xff\xfe\x00\xd8' start=2 end=4 (probed 2026-12-01).
pub fn decode_utf16_full(
    body: &[u8],
    orig: &[u8],
    codec: &str,
    errors: &str,
    le: bool,
    pos_base: usize,
) -> Result<Wtf8Bytes, Flow> {
    let b = body;
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    let unit = |i: usize| -> u16 {
        if le {
            u16::from_le_bytes([b[i], b[i + 1]])
        } else {
            u16::from_be_bytes([b[i], b[i + 1]])
        }
    };
    let abs = |i: usize| i + pos_base;
    while i < b.len() {
        if i + 2 > b.len() {
            // Odd trailing byte: CPython reports it SINGULAR
            // ("byte 0xNN in position N: truncated data"), span 1
            // (probed BOM FF FE + 'x' -> 0x78 at 2, start2 end3).
            let truncated = |i: usize| {
                decode_err(
                    codec,
                    orig,
                    format!(
                        "'{}' codec can't decode byte 0x{:02x} in position {}: truncated data",
                        codec,
                        b[i],
                        abs(i)
                    ),
                    abs(i),
                    abs(i) + 1,
                    "truncated data",
                )
            };
            if errors == "strict" {
                return Err(truncated(i));
            }
            if let Some(f) = decode_handler_error(errors) {
                return Err(f);
            }
            match errors {
                "ignore" => {}
                "replace" => wtf8::push_cp(&mut out, 0xFFFD),
                "backslashreplace" => out.extend_from_slice(format!("\\x{:02x}", b[i]).as_bytes()),
                // #125: surrogateescape rescues ONLY bytes >= 0x80; an
                // unrescuable ASCII tail byte raises (probed:
                // b'AB\x00' -> truncated data at 2; b'AB\x80' -> U+DC80).
                "surrogateescape" => match utfn_escape_span(b, i, i + 1) {
                    UtfEscape::Original => return Err(truncated(i)),
                    UtfEscape::Resumed(ms, _) => {
                        for cp in ms {
                            wtf8::push_cp(&mut out, cp);
                        }
                    }
                },
                "surrogatepass" => return Err(truncated(i)),
                _ => {}
            }
            i += 1;
            continue;
        }
        let u = unit(i);
        if (0xD800..=0xDBFF).contains(&u) {
            // High surrogate: needs a low half.
            if i + 4 <= b.len() {
                let lo = unit(i + 2);
                if (0xDC00..=0xDFFF).contains(&lo) {
                    let cp = 0x10000 + (((u as u32) - 0xD800) << 10) + ((lo as u32) - 0xDC00);
                    wtf8::push_cp(&mut out, cp);
                    i += 4;
                    continue;
                }
            }
            // Lone high surrogate.
            if errors == "surrogatepass" {
                wtf8::push_cp(&mut out, u as u32);
                i += 2;
                continue;
            }
            // CPython splits the reason: a fully-present non-low next
            // unit -> "illegal UTF-16 surrogate" span 2 (probed
            // 00 d8 61 00 -> 0-1); running out of input -> "unexpected
            // end of data" spanning every remaining byte (probed
            // 00 d8 41 -> 0-2, end 3; 00 d8 -> 0-1).
            let (span, reason): (usize, &str) = if i + 4 <= b.len() {
                (2, "illegal UTF-16 surrogate")
            } else {
                (b.len() - i, "unexpected end of data")
            };
            let illegal = |i: usize| {
                decode_err(
                    codec,
                    orig,
                    format!(
                        "'{}' codec can't decode bytes in position {}-{}: {}",
                        codec,
                        abs(i),
                        abs(i) + span - 1,
                        reason
                    ),
                    abs(i),
                    abs(i) + span,
                    reason,
                )
            };
            if errors == "strict" {
                return Err(illegal(i));
            }
            if let Some(f) = decode_handler_error(errors) {
                return Err(f);
            }
            match errors {
                // #125: handlers consume the WHOLE error span (probed
                // 00 d8 41 replace -> ONE U+FFFD for the 3-byte
                // unexpected-end span; b'\x00\xd8a\x00' escape ->
                // ORIGINAL illegal UTF-16 surrogate raise because
                // nothing in the span is rescuable; b'\xff\xdb' escape
                // -> U+DCff U+DCdb markers, resume).
                "ignore" => {
                    i += span;
                    continue;
                }
                "replace" => {
                    wtf8::push_cp(&mut out, 0xFFFD);
                    i += span;
                    continue;
                }
                "backslashreplace" => {
                    for &x in &b[i..i + span] {
                        out.extend_from_slice(format!("\\x{:02x}", x).as_bytes());
                    }
                    i += span;
                    continue;
                }
                // Byte-wise rescue of the span's leading >= 0x80 bytes,
                // resume AT the first unrescuable ASCII byte (probed:
                // b'\xff\xdb' -> two markers; b'\x00\xd8a\x00' ->
                // nothing rescuable -> ORIGINAL illegal UTF-16
                // surrogate; b'\xd8\x41' BE -> marker for d8, restart
                // at byte 1 -> "byte 0x41 in position 1: truncated
                // data").
                "surrogateescape" => match utfn_escape_span(b, i, i + span) {
                    UtfEscape::Original => return Err(illegal(i)),
                    UtfEscape::Resumed(ms, k) => {
                        for cp in ms {
                            wtf8::push_cp(&mut out, cp);
                        }
                        i = k;
                        continue;
                    }
                },
                "surrogatepass" => return Err(illegal(i)),
                _ => {}
            }
            i += 2;
            continue;
        }
        if (0xDC00..=0xDFFF).contains(&u) {
            // Lone low surrogate: "illegal encoding" (probed both
            // endiannesses; span 2 even at end of input).
            if errors == "surrogatepass" {
                wtf8::push_cp(&mut out, u as u32);
                i += 2;
                continue;
            }
            let illegal = |i: usize| {
                decode_err(
                    codec,
                    orig,
                    format!(
                        "'{}' codec can't decode bytes in position {}-{}: illegal encoding",
                        codec,
                        abs(i),
                        abs(i) + 1
                    ),
                    abs(i),
                    abs(i) + 2,
                    "illegal encoding",
                )
            };
            if errors == "strict" {
                return Err(illegal(i));
            }
            if let Some(f) = decode_handler_error(errors) {
                return Err(f);
            }
            match errors {
                "ignore" => {
                    i += 2;
                    continue;
                }
                "replace" => {
                    wtf8::push_cp(&mut out, 0xFFFD);
                    i += 2;
                    continue;
                }
                "backslashreplace" => {
                    for &x in &b[i..i + 2] {
                        out.extend_from_slice(format!("\\x{:02x}", x).as_bytes());
                    }
                    i += 2;
                    continue;
                }
                // #125: byte-wise leading rescue + resume (probed:
                // b'\x80\xdc\x80\xdc' LE -> U+DC80 U+DCdc markers;
                // b'\x00\xdc\x00\xdc' -> ORIGINAL illegal encoding).
                "surrogateescape" => match utfn_escape_span(b, i, i + 2) {
                    UtfEscape::Original => return Err(illegal(i)),
                    UtfEscape::Resumed(ms, k) => {
                        for cp in ms {
                            wtf8::push_cp(&mut out, cp);
                        }
                        i = k;
                        continue;
                    }
                },
                "surrogatepass" => return Err(illegal(i)),
                _ => {}
            }
        }
        wtf8::push_cp(&mut out, u as u32);
        i += 2;
    }
    Ok(Wtf8Bytes::from(out))
}

/// #125 (STDLIB-3): classify a handler name on a DECODE error.
/// `None` = a real decode-capable handler the caller implements.
/// Encode-only handlers (xmlcharrefreplace / namereplace) are valid
/// names whose callback cannot handle UnicodeDecodeError -> TypeError
/// (probed under all three utf-n engines); anything else is the
/// LookupError raised only once an error actually occurs (probed).
fn decode_handler_error(errors: &str) -> Option<Flow> {
    match errors {
        "strict" | "ignore" | "replace" | "backslashreplace" | "surrogateescape"
        | "surrogatepass" => None,
        "xmlcharrefreplace" | "namereplace" => Some(raise(
            "TypeError",
            "don't know how to handle UnicodeDecodeError in error callback",
        )),
        _ => Some(unknown_handler(errors)),
    }
}

/// #125 (STDLIB-3): outcome of running surrogateescape over a UTF-16/32
/// error span [start, end).
enum UtfEscape {
    /// No byte in the span is rescuable (first byte < 0x80): CPython
    /// re-raises the ORIGINAL codec error (probed: b'\x00\xd8\x41\x00'
    /// utf-16-le -> the same "illegal UTF-16 surrogate" error, NOT
    /// markers and NOT truncated data).
    Original,
    /// The leading markers (U+DC00+byte for each rescuable >= 0x80 byte
    /// walked from the span start) plus the byte index to RESUME the
    /// unit walk at — the first unrescuable (< 0x80) byte, or `end`.
    /// (Probed: b'\xff\xdb' -> U+DCff U+DCdb; b'\xd8\x41' BE -> marker,
    /// resume 1 -> "byte 0x41 in position 1: truncated data";
    /// b'\xe0\x80\x80\x00' LE -> 3 markers, resume 3 -> "byte 0x00 in
    /// position 3: truncated data".)
    Resumed(Vec<u32>, usize),
}

/// Byte-wise leading rescue used by the UTF-16/32 surrogateescape arms
/// (shared with the utf-8 engine's all-lead-bytes-are-high case).
fn utfn_escape_span(b: &[u8], start: usize, end: usize) -> UtfEscape {
    let mut markers: Vec<u32> = Vec::new();
    let mut k = start;
    while k < end && b[k] >= 0x80 {
        markers.push(0xDC00 + b[k] as u32);
        k += 1;
    }
    if markers.is_empty() {
        UtfEscape::Original
    } else {
        UtfEscape::Resumed(markers, k)
    }
}

/// Decode UTF-32 bytes (le/be). Strict rejects surrogate code points
/// ("code point in surrogate code point range(0xd800, 0xe000)") and
/// out-of-range code points ("code point not in range(0x110000)");
/// surrogatepass keeps surrogates but still raises out-of-range.
/// #125/#130: handler matrix + `.object` = full original input with an
/// absolute span; `orig` may be passed (BOM route), `pos_base` shifts
/// the body-relative positions.
pub fn decode_utf32_full(
    body: &[u8],
    orig: &[u8],
    codec: &str,
    errors: &str,
    le: bool,
    pos_base: usize,
) -> Result<Wtf8Bytes, Flow> {
    let b = body;
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    let abs = |i: usize| i + pos_base;
    while i < b.len() {
        if i + 4 > b.len() {
            // Truncated tail: singular for 1 byte, plural for 2-3
            // (probed: b'\xff' -> "byte 0xff in position 0"; b'\x00\x00'
            // -> "bytes in position 0-1"; both "truncated data").
            let truncated = |i: usize| {
                let tail = b.len() - i;
                let msg = if tail == 1 {
                    format!(
                        "'{}' codec can't decode byte 0x{:02x} in position {}: truncated data",
                        codec,
                        b[i],
                        abs(i)
                    )
                } else {
                    format!(
                        "'{}' codec can't decode bytes in position {}-{}: truncated data",
                        codec,
                        abs(i),
                        abs(i) + tail - 1
                    )
                };
                decode_err(codec, orig, msg, abs(i), abs(i) + tail, "truncated data")
            };
            if errors == "strict" {
                return Err(truncated(i));
            }
            if let Some(f) = decode_handler_error(errors) {
                return Err(f);
            }
            match errors {
                "ignore" => {}
                "replace" => wtf8::push_cp(&mut out, 0xFFFD),
                "backslashreplace" => {
                    for &x in &b[i..] {
                        out.extend_from_slice(format!("\\x{:02x}", x).as_bytes());
                    }
                }
                // #125: byte-wise leading rescue + resume (probed:
                // b'\xff\x80' tail -> U+DCff U+DC80; b'\xff' ->
                // U+DCff; b'\x41' -> ORIGINAL truncated data;
                // b'\xff\x80\x00' -> markers, resume at 2 -> "byte
                // 0x00 in position 2: truncated data").
                "surrogateescape" => match utfn_escape_span(b, i, b.len()) {
                    UtfEscape::Original => return Err(truncated(i)),
                    UtfEscape::Resumed(ms, k) => {
                        for cp in ms {
                            wtf8::push_cp(&mut out, cp);
                        }
                        i = k;
                        continue;
                    }
                },
                "surrogatepass" => return Err(truncated(i)),
                _ => {}
            }
            break;
        }
        let cp = if le {
            u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
        } else {
            u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
        };
        let bad = cp > 0x10FFFF || wtf8::is_surrogate(cp);
        if !bad {
            wtf8::push_cp(&mut out, cp);
            i += 4;
            continue;
        }
        // #125: surrogatepass rescues surrogate code points only — an
        // out-of-range code point still raises (probed:
        // b'\x11\x00\x20\x00'.decode('utf-32-le','surrogatepass') ->
        // "code point not in range(0x110000)", span 0-3).
        if errors == "surrogatepass" && wtf8::is_surrogate(cp) {
            wtf8::push_cp(&mut out, cp);
            i += 4;
            continue;
        }
        let reason = if wtf8::is_surrogate(cp) {
            "code point in surrogate code point range(0xd800, 0xe000)"
        } else {
            "code point not in range(0x110000)"
        };
        let bad_cp_err = |i: usize| {
            decode_err(
                codec,
                orig,
                format!(
                    "'{}' codec can't decode bytes in position {}-{}: {}",
                    codec,
                    abs(i),
                    abs(i) + 3,
                    reason
                ),
                abs(i),
                abs(i) + 4,
                reason,
            )
        };
        if errors == "strict" {
            return Err(bad_cp_err(i));
        }
        if let Some(f) = decode_handler_error(errors) {
            return Err(f);
        }
        match errors {
            "ignore" => {}
            "replace" => wtf8::push_cp(&mut out, 0xFFFD),
            "backslashreplace" => {
                for &x in &b[i..i + 4] {
                    out.extend_from_slice(format!("\\x{:02x}", x).as_bytes());
                }
            }
            // #125: byte-wise leading rescue + resume (probed:
            // b'\xff\xff\xff\xff' -> four markers; b'\xc2\x00\x80\x00'
            // -> marker, resume 1 -> "bytes 1-3 truncated data";
            // b'\x80\x41\x41\x41\x41\x41\x41\x41' -> marker, resume 1
            // -> unaligned unit 1-4 -> "bytes 1-4 not in range";
            // b'\x00\xd8\x00\x00' -> ORIGINAL surrogate-range error).
            "surrogateescape" => match utfn_escape_span(b, i, i + 4) {
                UtfEscape::Original => return Err(bad_cp_err(i)),
                UtfEscape::Resumed(ms, k) => {
                    for cp in ms {
                        wtf8::push_cp(&mut out, cp);
                    }
                    i = k;
                    continue;
                }
            },
            "surrogatepass" => return Err(bad_cp_err(i)),
            _ => {}
        }
        i += 4;
    }
    Ok(Wtf8Bytes::from(out))
}

/// Compatibility wrapper: scans `b` with `b` itself as `.object` — the
/// pre-#130 shape kept for the `_codecs` call sites in
/// builtins_modules.rs (outside this leaf's ownership; they should be
/// migrated to `decode_utf32_full` with the full original input in a
/// follow-up so their BOM-path spans index the real object too).
pub fn decode_utf32(b: &[u8], codec: &str, errors: &str, le: bool) -> Result<Wtf8Bytes, Flow> {
    decode_utf32_full(b, b, codec, errors, le, 0)
}

/// _codecs marker tuple shape: (bytes, consumed_code_points).
pub fn enc_tuple(bytes: Vec<u8>, n: usize) -> Value {
    tuple(vec![Value::Bytes(Gc::new(bytes)), i(n as i64)])
}

/// _codecs marker tuple shape: (str, consumed_bytes).
pub fn dec_tuple(text: Wtf8Bytes, n: usize) -> Value {
    tuple(vec![
        Value::Str(ap_obj::value::PyString::from_wtf8(text.into_boxed())),
        i(n as i64),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B2/F1: expected WTF-8 payload from valid UTF-8 text.
    fn w(s: &str) -> Wtf8Bytes {
        Wtf8Bytes::from(s.as_bytes().to_vec())
    }

    /// gh #76: UnicodeEncodeError/UnicodeDecodeError args are CPython's
    /// structured 5-tuple (encoding, object, start, end, reason) since
    /// 005d9990 — the plain message is NOT args.first(). Read the
    /// structured fields (exact message carried at raise time, or
    /// reconstructed from the tuple), falling back to args.first() for
    /// the ordinary one-arg LookupError shape.
    fn fmsg(f: Flow) -> String {
        match f {
            Flow::Raise(e) => {
                if matches!(
                    e.class.as_str(),
                    "UnicodeEncodeError" | "UnicodeDecodeError"
                ) {
                    if let Some(u) = &e.unicode_error {
                        return u.message.clone();
                    }
                    if let Some(s) = crate::exc_hier::unicode_error_str(&e.class, &e.args) {
                        return s;
                    }
                }
                match e.args.first() {
                    Some(Value::Str(s)) => s.as_str().to_string(),
                    _ => String::new(),
                }
            }
            _ => String::new(),
        }
    }

    #[test]
    fn utf8_strict_surrogate_single() {
        let s = wtf8::from_code_points([0xD800]);
        let e = encode_bytes(&s, "utf-8", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-8' codec can't encode character '\\ud800' in position 0: surrogates not allowed"
        );
    }

    #[test]
    fn utf8_strict_surrogate_run() {
        let s = wtf8::from_code_points([0x61, 0xD800, 0xD801, 0x62]);
        let e = encode_bytes(&s, "utf-8", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-8' codec can't encode characters in position 1-2: surrogates not allowed"
        );
    }

    #[test]
    fn utf8_handlers() {
        let s = wtf8::from_code_points([0x78, 0xD800, 0x79]);
        assert_eq!(
            encode_bytes(&s, "utf-8", "ignore")
                .ok()
                .expect("expected ok"),
            b"xy"
        );
        assert_eq!(
            encode_bytes(&s, "utf-8", "replace")
                .ok()
                .expect("expected ok"),
            b"x?y"
        );
        assert_eq!(
            encode_bytes(&s, "utf-8", "backslashreplace")
                .ok()
                .expect("expected ok"),
            b"x\\ud800y"
        );
        assert_eq!(
            encode_bytes(&s, "utf-8", "xmlcharrefreplace")
                .ok()
                .expect("expected ok"),
            b"x&#55296;y"
        );
        assert_eq!(
            encode_bytes(&s, "utf-8", "surrogatepass")
                .ok()
                .expect("expected ok"),
            b"x\xed\xa0\x80y"
        );
    }

    #[test]
    fn surrogateescape_dc_only() {
        let s = wtf8::from_code_points([0xDC80]);
        assert_eq!(
            encode_bytes(&s, "utf-8", "surrogateescape")
                .ok()
                .expect("expected ok"),
            b"\x80"
        );
        let s2 = wtf8::from_code_points([0xD800]);
        assert!(encode_bytes(&s2, "utf-8", "surrogateescape").is_err());
        let s3 = wtf8::from_code_points([0xDC00]);
        assert!(encode_bytes(&s3, "utf-8", "surrogateescape").is_err());
    }

    #[test]
    fn unknown_handler_only_on_error() {
        assert!(encode_bytes("abc".as_bytes(), "utf-8", "bogus").is_ok());
        let s = wtf8::from_code_points([0xD800]);
        let e = encode_bytes(&s, "utf-8", "bogus")
            .err()
            .expect("expected error");
        assert_eq!(fmsg(e), "unknown error handler name 'bogus'");
    }

    #[test]
    fn ascii_latin1_messages() {
        let e = encode_bytes("\u{e9}".as_bytes(), "ascii", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'ascii' codec can't encode character '\\xe9' in position 0: ordinal not in range(128)"
        );
        let e = encode_bytes("a\u{e9}\u{ea}".as_bytes(), "ascii", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'ascii' codec can't encode characters in position 1-2: ordinal not in range(128)"
        );
        let e = encode_bytes("\u{1F600}".as_bytes(), "latin-1", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'latin-1' codec can't encode character '\\U0001f600' in position 0: ordinal not in range(256)"
        );
    }

    #[test]
    fn utf8_decode_strict_and_handlers() {
        assert_eq!(
            decode_utf8(b"\xc3\xa9", "strict")
                .ok()
                .expect("expected ok"),
            w("\u{e9}")
        );
        let e = decode_utf8(b"\xed\xa0\x80", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-8' codec can't decode byte 0xed in position 0: invalid continuation byte"
        );
        let e = decode_utf8(b"\xc3", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-8' codec can't decode byte 0xc3 in position 0: unexpected end of data"
        );
        assert_eq!(
            decode_utf8(b"\xed\xa0\x80", "surrogatepass")
                .ok()
                .expect("expected ok"),
            wtf8::from_code_points([0xD800])
        );
        assert_eq!(
            decode_utf8(b"\x80", "surrogateescape")
                .ok()
                .expect("expected ok"),
            wtf8::from_code_points([0xDC80])
        );
        assert_eq!(
            decode_utf8(b"\xff\xfe\xfd", "replace")
                .ok()
                .expect("expected ok"),
            w("\u{FFFD}\u{FFFD}\u{FFFD}")
        );
        assert_eq!(
            decode_utf8(b"\xff\xfe\xfd", "backslashreplace")
                .ok()
                .expect("expected ok"),
            w("\\xff\\xfe\\xfd")
        );
        assert_eq!(
            decode_utf8(b"\xed\xa0\x80", "ignore")
                .ok()
                .expect("expected ok"),
            w("")
        );
    }

    #[test]
    fn utf16_encode_strict_and_pass() {
        let s = wtf8::from_code_points([0xD800]);
        let e = encode_utfn(&s, "utf-16-le", "strict", 16, true, false)
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-16-le' codec can't encode character '\\ud800' in position 0: surrogates not allowed"
        );
        assert_eq!(
            encode_utfn(&s, "utf-16-le", "surrogatepass", 16, true, false)
                .ok()
                .expect("expected ok"),
            b"\x00\xd8"
        );
        // BOM form: native LE BOM + raw unit.
        assert_eq!(
            encode_utfn(&s, "utf-16", "surrogatepass", 16, true, true)
                .ok()
                .expect("expected ok"),
            b"\xff\xfe\x00\xd8"
        );
        // Astral -> surrogate pair units.
        let a = "\u{1F600}";
        assert_eq!(
            encode_utfn(a.as_bytes(), "utf-16", "surrogatepass", 16, true, true)
                .ok()
                .expect("expected ok"),
            b"\xff\xfe\x3d\xd8\x00\xde"
        );
    }

    #[test]
    fn utf16_decode_pairs_and_lone() {
        assert_eq!(
            decode_utf16(b"\x00\xd8\x00\xdc", "utf-16-le", "strict", true)
                .ok()
                .expect("expected ok"),
            w("\u{10000}")
        );
        assert_eq!(
            decode_utf16(b"\x00\xd8", "utf-16-le", "surrogatepass", true)
                .ok()
                .expect("expected ok"),
            wtf8::from_code_points([0xD800])
        );
        let e = decode_utf16(b"\x00\xd8", "utf-16-le", "strict", true)
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-16-le' codec can't decode bytes in position 0-1: unexpected end of data"
        );
    }

    /// gh #124 (STDLIB-2): ED 80-9F second bytes are valid scalars
    /// U+D000-U+D7FF, decoded under EVERY handler — only ED A0-BF is
    /// surrogate territory. CPython 3.14.7 reference-probed.
    #[test]
    fn utf8_ed_80_9f_is_valid_scalar() {
        for h in [
            "strict",
            "replace",
            "ignore",
            "surrogateescape",
            "backslashreplace",
            "surrogatepass",
        ] {
            assert_eq!(
                decode_utf8(b"\xed\x80\x80", h)
                    .ok()
                    .expect("ed8080 must decode"),
                wtf8::from_code_points([0xD000]),
                "handler {h}"
            );
            assert_eq!(
                decode_utf8(b"\xed\x9f\xbf", h)
                    .ok()
                    .expect("ed9fbf must decode"),
                wtf8::from_code_points([0xD7FF]),
                "handler {h}"
            );
        }
        // ED A0 stays surrogatepass-only:
        assert!(decode_utf8(b"\xed\xa0\x80", "strict").is_err());
        assert_eq!(
            decode_utf8(b"\xed\xa0\x80", "surrogatepass")
                .ok()
                .expect("expected ok"),
            wtf8::from_code_points([0xD800])
        );
        // Truncated valid ED 80-form reports the 2-byte prefix span
        // (probed: b"\xed\x80" -> "bytes in position 0-1: unexpected end
        // of data", plural).
        let e = decode_utf8(b"\xed\x80", "strict")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-8' codec can't decode bytes in position 0-1: unexpected end of data"
        );
    }

    /// gh #125 (STDLIB-3): surrogatepass RAISES on non-surrogate
    /// malformed input (never U+FFFD); surrogateescape only rescues
    /// bytes >= 0x80; encode-only handlers are TypeError on decode.
    #[test]
    fn decode_handler_error_semantics() {
        // utf-8 surrogatepass on plain bad byte: raise, not replace.
        let e = decode_utf8(b"\xff", "surrogatepass")
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-8' codec can't decode byte 0xff in position 0: invalid start byte"
        );
        // utf-16 odd tail under surrogatepass: raise truncated.
        assert!(decode_utf16(b"\x00", "utf-16-le", "surrogatepass", true).is_err());
        // utf-16 surrogateescape: unrescuable ASCII 00 raises (probed:
        // b"\x00\xd8" utf-16-le surrogateescape -> UnicodeDecodeError).
        let e = decode_utf16(b"\x00\xd8", "utf-16-le", "surrogateescape", true)
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-16-le' codec can't decode bytes in position 0-1: unexpected end of data"
        );
        // utf-16 surrogateescape on a mid lone-high with ASCII bytes:
        // the ORIGINAL illegal-surrogate error (probed).
        let e = decode_utf16(b"\x00\xd8a\x00", "utf-16-le", "surrogateescape", true)
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-16-le' codec can't decode bytes in position 0-1: illegal UTF-16 surrogate"
        );
        // Encode-only handlers rejected on every decode path.
        for (r, what) in [
            (decode_utf8(b"\xff", "xmlcharrefreplace"), "utf8"),
            (
                decode_utf16(b"\xff", "utf-16-le", "xmlcharrefreplace", true),
                "utf16",
            ),
            (
                decode_utf32(b"\x11\x00\x20\x00", "utf-32-le", "namereplace", true),
                "utf32",
            ),
        ] {
            match r
                .err()
                .unwrap_or_else(|| panic!("{what} must reject encode-only handler"))
            {
                Flow::Raise(ev) => {
                    assert_eq!(ev.class, "TypeError", "{what}");
                    assert_eq!(
                        fmsg(Flow::Raise(ev)),
                        "don't know how to handle UnicodeDecodeError in error callback"
                    );
                }
                _ => panic!("expected raise"),
            }
        }
        // utf-32 surrogatepass only keeps SURROGATES: out-of-range code
        // points still raise (probed: b"\x11\x00\x20\x00").
        let e = decode_utf32(b"\x11\x00\x20\x00", "utf-32-le", "surrogatepass", true)
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-32-le' codec can't decode bytes in position 0-3: code point not in range(0x110000)"
        );
    }

    /// gh #130 (STDLIB-8): UTF-16/32 BOM errors carry the FULL original
    /// bytes as `.object` with an absolute span, so `e.object[e.start:
    /// e.end]` recovers the offending bytes (CPython: obj=b'\xff\xfe\x00\
    /// xd8' start=2 end=4).
    #[test]
    fn bom_error_object_is_full_input() {
        let full = b"\xff\xfe\x00\xd8";
        let body = &full[2..];
        let ev = match decode_utf16_full(body, full, "utf-16-le", "strict", true, 2)
            .err()
            .expect("expected error")
        {
            Flow::Raise(ev) => ev,
            _ => panic!("expected raise"),
        };
        let uev = ev.unicode_error.as_ref().expect("structured payload");
        assert_eq!(uev.start, 2);
        assert_eq!(uev.end, 4);
        match &uev.object {
            Value::Bytes(g) => assert_eq!(g.as_slice(), &full[..]),
            other => panic!("unexpected .object {:?}", other),
        }
        // UTF-32 LE BOM route: surrogate cp at offset 4 -> absolute span,
        // object = full original input (probed 4-8 obj 8 bytes).
        let full32 = b"\xff\xfe\x00\x00\x00\xd8\x00\x00";
        let ev = match decode_utf32_full(&full32[4..], full32, "utf-32-le", "strict", true, 4)
            .err()
            .expect("expected error")
        {
            Flow::Raise(ev) => ev,
            _ => panic!("expected raise"),
        };
        let uev = ev.unicode_error.as_ref().expect("structured payload");
        assert_eq!((uev.start, uev.end), (4, 8));
        match &uev.object {
            Value::Bytes(g) => assert_eq!(g.as_slice(), &full32[..]),
            other => panic!("unexpected .object {:?}", other),
        }
    }

    #[test]
    fn utf32_surrogate_range_message() {
        let e = decode_utf32(b"\x00\xd8\x00\x00", "utf-32-le", "strict", true)
            .err()
            .expect("expected error");
        assert_eq!(
            fmsg(e),
            "'utf-32-le' codec can't decode bytes in position 0-3: code point in surrogate code point range(0xd800, 0xe000)"
        );
        assert_eq!(
            decode_utf32(b"\x00\xd8\x00\x00", "utf-32-le", "surrogatepass", true)
                .ok()
                .expect("expected ok"),
            wtf8::from_code_points([0xD800])
        );
    }
}
