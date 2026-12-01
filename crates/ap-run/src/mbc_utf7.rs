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
/// end / non-base64 char); everything else passes through as ASCII.
pub fn utf_7_decode(b: &[u8], _errors: &str) -> Result<ap_obj::wtf8::Wtf8Bytes, crate::Flow> {
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] != b'+' {
            // direct byte (high bytes are an error in strict utf-7, but the
            // vendored codecs pass them through — documented v0 relaxation)
            push_ch(&mut out, b[i] as char);
            i += 1;
            continue;
        }
        i += 1;
        if i < b.len() && b[i] == b'-' {
            out.push(b'+');
            i += 1;
            continue;
        }
        // collect base64 sextets until '-'/non-base64/end
        let mut acc: u32 = 0;
        let mut nbits = 0u32;
        let mut units: Vec<u16> = Vec::new();
        while i < b.len() && b[i] != b'-' {
            let c = b[i] as char;
            let v = match c {
                'A'..='Z' => c as u32 - 'A' as u32,
                'a'..='z' => c as u32 - 'a' as u32 + 26,
                '0'..='9' => c as u32 - '0' as u32 + 52,
                '+' => 62,
                '/' => 63,
                _ => break,
            };
            acc = (acc << 6) | v;
            nbits += 6;
            if nbits >= 16 {
                units.push(((acc >> (nbits - 16)) & 0xFFFF) as u16);
                nbits -= 16;
                acc &= (1 << nbits) - 1;
            }
            i += 1;
        }
        if i < b.len() && b[i] == b'-' {
            i += 1;
        }
        let units16: Vec<u16> = units;
        // UTF-16BE units -> chars (surrogate pairs included)
        let mut k = 0usize;
        let mut buf: Vec<u16> = Vec::new();
        while k < units16.len() {
            let u = units16[k];
            if (0xD800..0xDC00).contains(&u) && k + 1 < units16.len() {
                // high surrogate
                let lo = units16[k + 1];
                if (0xDC00..0xE000).contains(&lo) {
                    let cp = 0x10000 + (((u as u32) - 0xD800) << 10) + (lo as u32 - 0xDC00);
                    buf.clear();
                    if let Some(ch) = char::from_u32(cp) {
                        push_ch(&mut out, ch);
                    }
                    k += 2;
                    continue;
                }
            }
            // B2/F1 (issue #48): a lone surrogate unit is a legal utf-7
            // payload (`b'+2AA-'` -> '\ud800', CPython 3.14.7) — emit the
            // CODE POINT, not a `char` (which cannot hold one).
            ap_obj::wtf8::push_cp(&mut out, u as u32);
            k += 1;
        }
    }
    Ok(ap_obj::wtf8::Wtf8Bytes::from(out))
}

/// Append one scalar's WTF-8 bytes (B2/F1: the decoder's buffer is bytes,
/// never a `str`).
fn push_ch(out: &mut Vec<u8>, ch: char) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
}
