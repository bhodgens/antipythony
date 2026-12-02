use crate::builtins_modules::raise;

/// Append the UTF-16BE code unit(s) for `cp` (a lone surrogate is ONE unit,
/// an astral code point becomes a surrogate PAIR) — the RFC 2152 form.
fn push_utf16_units(cp: u32, units: &mut Vec<u16>) {
    if cp <= 0xFFFF {
        units.push(cp as u16);
    } else {
        let v = cp - 0x1_0000;
        units.push(0xD800 | (v >> 10) as u16);
        units.push(0xDC00 | (v & 0x3FF) as u16);
    }
}
/// UTF-7 (RFC 2152): the pure-Python wrapper path. Direct chars pass through;
/// '+' encodes as '+-'; other non-direct chars encode as a modified-base64
/// UTF-16BE run terminated by '-'. Direct set: alphanumerics plus
/// '(),./:?'. Optional direct (default NOT direct): space, \\t, \\r, \\n
/// (space is emitted literally, matching CPython's default set here).
pub fn utf_7_encode(text: &[u8], _errors: &str) -> Result<Vec<u8>, crate::Flow> {
    // B2/F1 step 11: drive the engine from CODE POINTS (a lone surrogate is
    // one code point; utf-7 strict rejects it with CPython's text).
    let cps = ap_obj::wtf8::code_points(text);
    let direct = |c: u32| -> bool {
        c < 0x80
            && ((c as u8).is_ascii_alphanumeric()
                || matches!(
                    c,
                    0x28 | 0x29
                        | 0x2C
                        | 0x2E
                        | 0x2F
                        | 0x3A
                        | 0x3F
                        | 0x20
                        | 0x09
                        | 0x0D
                        | 0x0A
                        | 0x27
                ))
    };
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < cps.len() {
        let c = cps[i];
        i += 1;
        if c == 0x2B {
            // '+' literal -> '+-'
            out.extend_from_slice(b"+-");
        } else if direct(c) {
            out.push(c as u8);
        } else {
            // modified-base64 run: accumulate consecutive non-direct chars as
            // UTF-16BE CODE UNITS. RFC 2152 encodes the UTF-16 form, so a
            // lone surrogate is ONE unit (`'\ud800'.encode('utf-7')` ->
            // b'+2AA-', CPython 3.14.7) and an astral char is a surrogate
            // PAIR (issue #48: the old arm rejected surrogates outright and
            // silently DROPPED astral units).
            let mut units: Vec<u16> = Vec::new();
            push_utf16_units(c, &mut units);
            while i < cps.len() {
                let nc = cps[i];
                if nc == 0x2B || direct(nc) {
                    break;
                }
                i += 1;
                push_utf16_units(nc, &mut units);
            }
            out.push(b'+');
            // UTF-16BE bytes -> base64 WITHOUT padding, '+' instead of '/'.
            // Issue #13 fix: accumulate LOW (acc = acc<<16 | unit), emit from
            // the TOP — the old `bits |= u << (16-nbits)` put the first unit
            // at bit 16+ and then shifted relative to nbits, emitting zeros
            // ('+AAA-' instead of '+Ti0-' for U+4E2D).
            let mut acc: u32 = 0;
            let mut nbits = 0u32;
            const ALPHA: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            for u in &units {
                acc = (acc << 16) | (*u as u32);
                nbits += 16;
                while nbits >= 6 {
                    nbits -= 6;
                    let sextet = (acc >> nbits) & 0x3F;
                    out.push(ALPHA[sextet as usize]);
                }
                acc &= (1 << nbits) - 1;
            }
            if nbits > 0 {
                let sextet = (acc << (6 - nbits)) & 0x3F;
                out.push(ALPHA[sextet as usize]);
            }
            // CPython ALWAYS terminates the shifted run with '-'
            // ('\ud800'.encode('utf-7') == b'+2AA-' — even at end of string).
            out.push(b'-');
        }
    }
    Ok(out)
}

/// UTF-7 decode: '+' introduces a modified-base64 run terminated by '-' (or
/// end / non-base64 char); everything else passes through as ASCII. Mirrors
/// CPython's `PyUnicode_DecodeUTF7Stateful` (Objects/unicodeobject.c):
///
/// * a high byte outside a shift is `'unexpected special character'`;
/// * a high byte that terminates an EMPTY shift (`b"+\x80"`) is
///   `'ill-formed sequence'`, one that terminates a run of < 1 unit is
///   `'partial character in shift sequence'`, and one that terminates a
///   complete run is an ordinary special byte after the units are flushed;
/// * a run left open at EOF is `'unterminated shift sequence'` unless it
///   decoded at least one unit, left no whole unused sextet / non-zero
///   remainder, and did not end on a dangling high surrogate.
///
/// Raises carry `.encoding == 'utf7'` (the C-level name CPython reports) and
/// the FULL input as `.object`.
fn utf7_err(b: &[u8], start: usize, end: usize, reason: &str) -> crate::Flow {
    super::decode_err_raw("utf7", b, start, end, reason)
}

/// How a modified-base64 run ended, in CPython's terms.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RunEnd {
    /// A whole unused sextet remains ('partial character in shift sequence').
    Partial,
    /// Only sub-sextet non-zero padding remains ('non-zero padding bits ...').
    PaddingBad,
    /// No base64 content at all ('ill-formed sequence').
    Empty,
    /// Whole UTF-16 units, zero padding — terminated normally.
    Clean,
}

/// Append the code points for a UTF-16BE unit run (surrogate pairs folded, a
/// lone surrogate emitted as its own code point).
fn emit_units(out: &mut Vec<u8>, units: &[u16]) {
    emit_units_trimmed(out, units, false)
}

/// `drop_dangling_high`: CPython buffers a pending high surrogate until the
/// next unit arrives; when the run ends in an ERROR that buffer is discarded
/// (`b"+2AA\x80"` -> just U+FFFD), while a clean terminator flushes it
/// (`b"+2AA-"` -> '\ud800').
fn emit_units_trimmed(out: &mut Vec<u8>, units: &[u16], drop_dangling_high: bool) {
    let end = if drop_dangling_high
        && matches!(units.last(), Some(&u) if (0xD800..0xDC00).contains(&u))
    {
        units.len() - 1
    } else {
        units.len()
    };
    let mut k = 0usize;
    while k < end {
        let u = units[k];
        if (0xD800..0xDC00).contains(&u) && k + 1 < end {
            let lo = units[k + 1];
            if (0xDC00..0xE000).contains(&lo) {
                let cp = 0x10000 + (((u as u32) - 0xD800) << 10) + (lo as u32 - 0xDC00);
                if let Some(ch) = char::from_u32(cp) {
                    push_ch(out, ch);
                }
                k += 2;
                continue;
            }
        }
        // B2/F1 (issue #48): a lone surrogate unit is a legal utf-7 payload
        // (`b'+2AA-'` -> '\ud800', CPython 3.14.7) — emit the CODE POINT.
        ap_obj::wtf8::push_cp(out, u as u32);
        k += 1;
    }
}

/// Apply a non-strict handler to one reported span. Returns false when the
/// handler does not recover (strict / unimplemented), so the caller raises.
/// `backslashreplace` is CPython's per-byte `\xNN` rendering of the span.
fn span_action(
    out: &mut Vec<u8>,
    handler: super::DecHandler,
    bs: bool,
    b: &[u8],
    start: usize,
    end: usize,
) -> bool {
    if bs {
        for byte in &b[start..end] {
            out.extend_from_slice(format!("\\x{:02x}", byte).as_bytes());
        }
        return true;
    }
    match handler {
        super::DecHandler::Replace => {
            ap_obj::wtf8::push_cp(out, 0xFFFD);
            true
        }
        super::DecHandler::Ignore => true,
        _ => false,
    }
}

pub fn utf_7_decode(b: &[u8], errors: &str) -> Result<ap_obj::wtf8::Wtf8Bytes, crate::Flow> {
    let handler = super::dec_handler_of(errors);
    let bs = errors == "backslashreplace";
    let mut out: Vec<u8> = Vec::new();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if b[i] != b'+' {
            if b[i] >= 0x80 {
                // gh #86: utf-7 direct content is 7-bit. The legacy arm
                // emitted U+0080..U+00FF; CPython raises
                // 'unexpected special character' over the byte's own span.
                if !span_action(&mut out, handler, bs, b, i, i + 1) {
                    return Err(utf7_err(b, i, i + 1, "unexpected special character"));
                }
                i += 1;
                continue;
            }
            push_ch(&mut out, b[i] as char);
            i += 1;
            continue;
        }
        let shift_start = i;
        i += 1;
        if i >= n {
            // A bare '+' at EOF decodes to nothing (CPython).
            continue;
        }
        if b[i] == b'-' {
            out.push(b'+');
            i += 1;
            continue;
        }
        // collect base64 sextets until '-'/non-base64/end
        let mut acc: u32 = 0;
        let mut nbits = 0u32;
        let mut units: Vec<u16> = Vec::new();
        while i < n {
            let c = b[i];
            let v = match c {
                b'A'..=b'Z' => (c - b'A') as u32,
                b'a'..=b'z' => (c - b'a') as u32 + 26,
                b'0'..=b'9' => (c - b'0') as u32 + 52,
                b'+' => 62,
                b'/' => 63,
                _ => break,
            };
            acc = (acc << 6) | v;
            nbits += 6;
            while nbits >= 16 {
                units.push(((acc >> (nbits - 16)) & 0xFFFF) as u16);
                nbits -= 16;
                if nbits == 0 {
                    acc = 0;
                } else {
                    acc &= (1u32 << nbits) - 1;
                }
            }
            i += 1;
        }
        // A run is "clean" when it produced a unit and left nothing that a
        // CPython terminator check rejects: a whole unused sextet (>= 6 bits)
        // is 'partial character in shift sequence', a smaller non-zero
        // remainder is 'non-zero padding bits in shift sequence'.
        let run_state = if nbits >= 6 {
            RunEnd::Partial
        } else if acc != 0 {
            RunEnd::PaddingBad
        } else if units.is_empty() {
            RunEnd::Empty
        } else {
            RunEnd::Clean
        };
        if i >= n {
            let dangling_high = matches!(units.last(), Some(&u) if (0xD800..0xDC00).contains(&u));
            if matches!(run_state, RunEnd::Clean) && !dangling_high {
                emit_units(&mut out, &units);
            } else {
                emit_units_trimmed(&mut out, &units, true);
                if !span_action(&mut out, handler, bs, b, shift_start, n) {
                    return Err(utf7_err(b, shift_start, n, "unterminated shift sequence"));
                }
            }
            continue;
        }
        if b[i] >= 0x80 {
            // high byte terminating the shift
            let (reason, span) = match run_state {
                RunEnd::Clean => ("unexpected special character", (i, i + 1)),
                RunEnd::Empty => ("ill-formed sequence", (shift_start, i + 1)),
                RunEnd::Partial => ("partial character in shift sequence", (shift_start, i + 1)),
                RunEnd::PaddingBad => (
                    "non-zero padding bits in shift sequence",
                    (shift_start, i + 1),
                ),
            };
            // a clean run is flushed first; an errored run drops a pending
            // high surrogate, exactly like CPython's abandoned pair buffer.
            emit_units_trimmed(&mut out, &units, true);
            if !span_action(&mut out, handler, bs, b, span.0, span.1) {
                return Err(utf7_err(b, span.0, span.1, reason));
            }
            i += 1;
            continue;
        }
        if b[i] == b'-' {
            if matches!(run_state, RunEnd::Clean) {
                emit_units(&mut out, &units);
            } else {
                let reason = match run_state {
                    RunEnd::Partial => "partial character in shift sequence",
                    RunEnd::PaddingBad => "non-zero padding bits in shift sequence",
                    _ => "ill-formed sequence",
                };
                emit_units_trimmed(&mut out, &units, true);
                if !span_action(&mut out, handler, bs, b, shift_start, i + 1) {
                    return Err(utf7_err(b, shift_start, i + 1, reason));
                }
            }
            i += 1;
            continue;
        }
        // other ASCII terminator: the shift ends and the byte is re-processed
        emit_units(&mut out, &units);
    }
    Ok(ap_obj::wtf8::Wtf8Bytes::from(out))
}

/// Append one scalar's WTF-8 bytes (B2/F1: the decoder's buffer is bytes,
/// never a `str`).
fn push_ch(out: &mut Vec<u8>, ch: char) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
}
