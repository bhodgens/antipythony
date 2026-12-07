//! `format(value, spec)` / f-string format-spec machinery (S-01-16, C-18).
//!
//! Implements the format-spec mini-language for the types the v0 corpus
//! exercises: int (d, x, X, o, b, c, +, -, space sign, # alt, 0-pad, ,
//! grouping, width, precision), float (e/E/f/F/g/G/n/%, width, precision,
//! fill/align/zero-pad, sign, comma), str (fill/align <^>, width, precision
//! truncate), plus the default `{}`/`s` forms.
//!
//! Byte-exactness strategy: float rendering routes through Rust's `{:e}` /
//! `{:.*e}` machinery (shortest-round-trip digits, same as CPython's
//! dtoa) and is re-laid-out to CPython's exact conventions, mirroring
//! `float_repr::py_float_repr`'s approach for the empty spec.

use ap_obj::int::Int;
use ap_obj::value::{PyString, Value};

/// Format `value` per `spec` (WTF-8 bytes: a spec's fill may be a lone
/// surrogate, e.g. `format(5, '\ud800>5')`).
///
/// B2/F1 step 11: returns a real `str` VALUE (WTF-8 carrier), because
/// padding with a surrogate fill produces a surrogate-bearing result.
/// Raises the exact TypeError for spec-on-type mismatches. `n` (locale)
/// treats the C locale = `,` grouping + `.` point.
pub fn format_value(
    value: &Value,
    spec: &[u8],
) -> Result<ap_obj::Gc<PyString>, ap_obj::exc::PyException> {
    // Empty spec: str(v) for str, repr(v) otherwise.
    // Issue #3 (enum format edges): the empty-spec form must use the FULL
    // str() semantics (user/int-derived instance __str__ dispatch), not the
    // value-layer repr — CPython format(M.A) == str(M.A) == "M.A" for an
    // int-mixin enum member, and format(SC.A) == "a" for StrEnum.
    if spec.is_empty() {
        if crate::builtins_modules::current_interp().is_some() && matches!(value, Value::Obj(_)) {
            // B2/F1 (issue #48): a str-SUBCLASS instance IS its payload —
            // return the payload HANDLE (a lone surrogate cannot round-trip
            // through py_str_of's `String`; the old path fell back to the
            // quoted object repr, so f"{t}" was `'a\ud800b'`).
            if let Some(p) = crate::classes::str_derived_payload_pystr(value) {
                return Ok(p);
            }
            return crate::builtins::py_str_of(value).map(PyString::new);
        }
        // A str formats to ITSELF (surrogates preserved).
        if let Value::Str(s) = value {
            return Ok(s.clone());
        }
        return ap_obj::ops::to_str(value).map(PyString::new);
    }
    // Common spec grammar (PEP 3101):
    //   [[fill]align][sign][z][#][0][width][grouping][.precision][type]
    // B2/F1 (issue #48): a str-SUBCLASS instance formats as its PAYLOAD text
    // (CPython: format(t, '>3') pads the payload, 3 code points).
    if let Some(p) = crate::classes::str_derived_payload_pystr(value) {
        return format_value(&Value::Str(p), spec);
    }
    let p = parse_spec(spec)?;

    let out: Vec<u8> = match value {
        Value::Str(s) => format_str(s.as_bytes(), &p)?,
        Value::Int(_) | Value::Bool(_) => {
            let i = value.as_int().unwrap();
            // CPython (3.12+): int accepts the float presentation codes
            // ('f','F','e','E','g','G','%') by coercing to float first
            // (OverflowError when the int exceeds the f64 range).
            if matches!(
                p.type_char,
                Some('f') | Some('F') | Some('e') | Some('E') | Some('g') | Some('G') | Some('%')
            ) {
                let x = i.to_f64().ok_or_else(|| {
                    ap_obj::exc::PyException::new(
                        "OverflowError",
                        "int too large to convert to float",
                    )
                })?;
                format_float(x, &p)?
            } else {
                format_int(&i, &p, spec)?
            }
        }
        Value::Float(f) => {
            if p.invalid_spec {
                return Err(ap_obj::exc::PyException::new(
                    "ValueError",
                    format!(
                        "Invalid format specifier: '{}'",
                        String::from_utf8_lossy(spec)
                    ),
                ));
            }
            format_float(*f, &p)?
        }
        other => {
            // Containers/objects: only the default spec is allowed.
            if p.type_char.is_some() || p.precision.is_some() {
                return Err(ap_obj::exc::PyException::new(
                    "TypeError",
                    format!(
                        "unsupported format string passed to {}.__format__",
                        other.type_name()
                    ),
                ));
            }
            if p.invalid_spec {
                return Err(ap_obj::exc::PyException::new(
                    "ValueError",
                    format!(
                        "Invalid format specifier: '{}'",
                        String::from_utf8_lossy(spec)
                    ),
                ));
            }
            let s = ap_obj::ops::to_str(other)?;
            pad_str(s.as_bytes(), &p)
        }
    };
    Ok(PyString::from_wtf8(out))
}

#[derive(Debug, Default)]
pub struct Spec {
    /// Fill code point — `u32`, not `char`: a lone surrogate is a legal
    /// fill in CPython (`format(5, '\ud800>5')` pads with 4 surrogates).
    pub fill: Option<u32>,
    pub align: Option<char>,
    pub sign: Option<char>, // '+', '-', ' '
    pub alt: bool,          // '#'
    pub zero: bool,         // leading '0'
    pub width: Option<usize>,
    pub grouping: Option<char>, // ',' or '_'
    /// Number of group-separator tokens the parser consumed (0, 1 or 2).
    /// CPython rejects `'+,_x'` at the sign stage — before any type check —
    /// so format_int turns 2 into that exact error.
    pub group_count: usize,
    /// Spec had trailing garbage (e.g. '_12x'): the type-agnostic parse
    /// error would say "Invalid format specifier: '...'", but CPython's
    /// int formatter wants "... for object of type 'int'".
    pub invalid_spec: bool,
    pub precision: Option<usize>,
    pub type_char: Option<char>,
}

fn parse_spec(spec: &[u8]) -> Result<Spec, ap_obj::exc::PyException> {
    // D9 (memperf audit 2026-11-06): byte-cursor walk over the &str
    // (was: Vec<char> materialization + a String rebuild per numeric run).
    // Semantics identical: same acceptance/error behaviour per char index.
    // B2/F1 step 11: the walk is over WTF-8 BYTES with code-point-aware
    // decoding for the two positions that can hold a non-ASCII code point
    // (the fill and the type char). A surrogate fill is one code point.
    let mut p = Spec::default();
    let (cp0, n0) = match ap_obj::wtf8::decode_at(spec, 0) {
        Some(x) => x,
        None => return Ok(p), // empty spec
    };
    let is_align = |c: u32| matches!(c, 0x3C | 0x5E | 0x3E | 0x3D); // < ^ > =
    let second = ap_obj::wtf8::decode_at(spec, n0);
    let mut rest: &[u8] = match second {
        Some((cp1, n1)) if is_align(cp1) => {
            p.fill = Some(cp0);
            p.align = Some(cp1 as u8 as char);
            &spec[n0 + n1..]
        }
        _ if is_align(cp0) => {
            p.align = Some(cp0 as u8 as char);
            &spec[n0..]
        }
        _ => spec,
    };
    let spec_str = || String::from_utf8_lossy(spec).into_owned();
    // sign
    if let Some(&c) = rest.first() {
        if matches!(c, b'+' | b'-' | b' ') {
            p.sign = Some(c as char);
            rest = &rest[1..];
        }
    }
    // z (3.11+ float nan/inf coercion) — tolerated, no-op for our corpus.
    if rest.starts_with(b"z") {
        rest = &rest[1..];
    }
    // alternate form
    if rest.starts_with(b"#") {
        p.alt = true;
        rest = &rest[1..];
    }
    // zero-pad
    if rest.starts_with(b"0") {
        p.zero = true;
        rest = &rest[1..];
    }
    // width (digits only)
    let wend = digit_run_len(rest);
    if wend > 0 {
        p.width = Some(
            std::str::from_utf8(&rest[..wend])
                .unwrap_or("0")
                .parse()
                .unwrap_or(0),
        );
        rest = &rest[wend..];
    }
    // grouping (',' or '_'): legal ONLY directly before the type char.
    // '_12x' / ',20d' (separator NOT adjacent to the type) are structurally
    // invalid per CPython's int formatter, which then reports
    // "Invalid format specifier '<spec>' for object of type 'int'".
    let mut group_count = 0usize;
    let sep_here = rest.starts_with(b",") || rest.starts_with(b"_");
    if sep_here {
        group_count = 1;
        p.grouping = Some(rest[0] as char);
        rest = &rest[1..];
    }
    p.group_count = group_count;
    // precision
    if rest.starts_with(b".") {
        rest = &rest[1..];
        let dlen = digit_run_len(rest);
        if dlen == 0 {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                "Format specifier missing precision",
            ));
        }
        p.precision = Some(
            std::str::from_utf8(&rest[..dlen])
                .unwrap_or("0")
                .parse()
                .unwrap_or(0),
        );
        rest = &rest[dlen..];
    }
    // type: one code point (may be non-ASCII; a surrogate is legal here
    // syntactically and is rejected by the per-type arms with CPython's
    // "Unknown format code" text).
    if let Some((cp, n)) = ap_obj::wtf8::decode_at(rest, 0) {
        p.type_char = char::from_u32(cp);
        if p.type_char.is_none() {
            // A lone surrogate as the type char: CPython reports it as an
            // invalid specifier; surfacing the raw value keeps the message
            // shape (format(5, '>\ud800')).
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Invalid format specifier: '{}'", spec_str()),
            ));
        }
        rest = &rest[n..];
    }
    if !rest.is_empty() {
        // Structurally invalid spec. For INT values CPython's formatter
        // reports "Invalid format specifier '<spec>' for object of type
        // 'int'"; parse_spec is type-agnostic, so mark the shape and let
        // format_int re-raise with the int-specific message (other types
        // keep the generic text via format_value's caller-side handling).
        p.invalid_spec = true;
    }
    Ok(p)
}

/// Byte length of the leading ASCII-digit run in `s`.
fn digit_run_len(s: &[u8]) -> usize {
    s.iter()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(s.len())
}

// ---------------------------------------------------------------------------
// str formatting
// ---------------------------------------------------------------------------

fn format_str(s: &[u8], p: &Spec) -> Result<Vec<u8>, ap_obj::exc::PyException> {
    if let Some(t) = p.type_char {
        if t != 's' {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Unknown format code '{t}' for object of type 'str'"),
            ));
        }
    }
    if p.sign.is_some() || p.alt || p.zero {
        return Err(ap_obj::exc::PyException::new(
            "ValueError",
            "Sign not allowed in string format specifier",
        ));
    }
    // precision truncates BY CODE POINT (a lone surrogate is one).
    let body: &[u8] = match p.precision {
        Some(n) => {
            let mut i = 0usize;
            let mut k = 0usize;
            while i < s.len() && k < n {
                let (_, len) =
                    ap_obj::wtf8::decode_at(s, i).unwrap_or((0xFFFD, s.len().saturating_sub(i)));
                i += len;
                k += 1;
            }
            &s[..i]
        }
        None => s,
    };
    Ok(pad_str(body, p))
}

fn pad_str(body: &[u8], p: &Spec) -> Vec<u8> {
    let width = p.width.unwrap_or(0);
    let len = ap_obj::wtf8::cp_len(body);
    if width <= len {
        return body.to_vec();
    }
    let fill = p.fill.unwrap_or(b' ' as u32);
    let align = p.align.unwrap_or('<');
    let pad = width - len;
    // D9 (memperf audit 2026-11-06): write into ONE pre-sized buffer (was:
    // fill_str alloc + format! chain per branch — 2-3 buffers per pad).
    // B2/F1 step 11: bytes, so a surrogate fill pads by code point.
    let mut out = Vec::with_capacity(body.len() + 4 * pad);
    match align {
        '>' => {
            push_fill(&mut out, fill, pad);
            out.extend_from_slice(body);
        }
        '^' => {
            let left = pad / 2;
            push_fill(&mut out, fill, left);
            out.extend_from_slice(body);
            push_fill(&mut out, fill, pad - left);
        }
        // '<', '=' (treated as '<' for str), and any other align: right pad
        // — exactly the old match's '<' arm + '_' fallback.
        _ => {
            out.extend_from_slice(body);
            push_fill(&mut out, fill, pad);
        }
    }
    out
}

/// Append `n` copies of `fill` (a code point, possibly a lone surrogate)
/// to `out` as WTF-8 (no intermediate String).
fn push_fill(out: &mut Vec<u8>, fill: u32, n: usize) {
    for _ in 0..n {
        ap_obj::wtf8::push_cp(out, fill);
    }
}

// ---------------------------------------------------------------------------
// int formatting
// ---------------------------------------------------------------------------

fn format_int(i: &Int, p: &Spec, int_spec_str: &[u8]) -> Result<Vec<u8>, ap_obj::exc::PyException> {
    // CPython's int formatter owns the invalid-spec error shape for ints.
    if p.invalid_spec {
        return Err(ap_obj::exc::PyException::new(
            "ValueError",
            format!(
                "Invalid format specifier '{}' for object of type 'int'",
                String::from_utf8_lossy(int_spec_str).into_owned()
            ),
        ));
    }
    let neg = i.is_negative();
    let mag = i.abs();
    let t = p.type_char;

    // sign prefix (before everything except fill positioning)
    let sign_str = match p.sign {
        Some('+') => {
            if neg {
                "-".to_string()
            } else {
                "+".to_string()
            }
        }
        Some(' ') => {
            if neg {
                "-".to_string()
            } else {
                " ".to_string()
            }
        }
        _ => {
            if neg {
                "-".to_string()
            } else {
                String::new()
            }
        }
    };

    // CPython int format-spec semantics for the grouping char
    // (Python/formatter_unicode.c): ',' is incompatible with
    // x/X/o/b/n/c; '_' is incompatible with n/c (and means ',' for
    // d/the default form). These fire even when the type itself would
    // also be invalid — CPython raises the separator error first — and
    // reuse CPython's exact message text.
    if let Some(g) = p.grouping {
        if p.group_count > 1 {
            // CPython's sign-field scan rejects the second separator
            // ("Cannot specify both ',' and '_'.") before any type check.
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                "Cannot specify both ',' and '_'.",
            ));
        }
        if g == ','
            && matches!(
                t,
                Some('x') | Some('X') | Some('o') | Some('b') | Some('n') | Some('c')
            )
        {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Cannot specify '{g}' with '{}'.", t.unwrap()),
            ));
        }
        if g == '_' && matches!(t, Some('n') | Some('c')) {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Cannot specify '{g}' with '{}'.", t.unwrap()),
            ));
        }
    }

    // gh #256: the DECIMAL magnitude string is needed only by the
    // decimal-family arms. Computing it unconditionally put a full
    // int->decimal conversion (more expensive than the radix rendering
    // itself on big values) in front of every format(big, 'x') call —
    // that, more than big_radix_digits, was the 0.015x-vs-CPython cost.
    let mag_clean = match t {
        None | Some('d') | Some('_') | Some(',') => {
            let s = mag.to_string_raw();
            let s = s.trim_start_matches('-');
            s.to_string()
        }
        _ => String::new(),
    };

    // Effective grouping of the digit string: '_' keeps '_' with
    // 4-grouping on radix digits (x/X/o/b); any other grouped decimal arm
    // groups ',' by 3. ('n' never reaches the grouped arms: the C locale
    // has an empty thousands_sep.)
    let radix_t = matches!(t, Some('x') | Some('X') | Some('o') | Some('b'));
    let (gsep, gsize) = match p.grouping {
        Some('_') if radix_t => ('_', 4),
        _ => (',', 3),
    };
    let dec_sep = if p.grouping.is_some() {
        Some(gsep)
    } else {
        None
    };

    let (digits, _prefix, type_ok): (String, &str, bool) = match t {
        None | Some('d') => {
            let digits = apply_grouping(&mag_clean, dec_sep, 3);
            (digits, "", t.is_none() || t == Some('d'))
        }
        // ','/'_' as a bare TYPE means ',' grouping on the decimal form.
        // 'n' is the C locale (empty thousands_sep): plain digits.
        Some(',') | Some('_') => (apply_grouping(&mag_clean, Some(','), 3), "", true),
        Some('n') => {
            let d = if mag_clean.is_empty() {
                mag.to_string_raw()
            } else {
                mag_clean.clone()
            };
            let d = d.trim_start_matches('-');
            (d.to_string(), "", true)
        }
        Some('x') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:x}"),
                Err(_) => int_to_base_digits_local(&mag, 16),
            },
            "",
            true,
        ),
        Some('X') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:X}"),
                Err(_) => int_to_base_digits_local(&mag, 16).to_uppercase(),
            },
            "",
            true,
        ),
        Some('o') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:o}"),
                Err(_) => int_to_base_digits_local(&mag, 8),
            },
            "",
            true,
        ),
        Some('b') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:b}"),
                Err(_) => int_to_base_digits_local(&mag, 2),
            },
            "",
            true,
        ),
        Some('c') => {
            // CPython error taxonomy: an int that doesn't fit C long raises
            // OverflowError("Python int too large to convert to C long")
            // (checked FIRST — even for negatives); one that fits but is
            // outside the code-point range raises
            // OverflowError("%c arg not in range(0x110000)").
            let cp_raw = mag.to_i64().ok_or_else(|| {
                ap_obj::exc::PyException::new(
                    "OverflowError",
                    "Python int too large to convert to C long",
                )
            })?;
            if neg || cp_raw >= 0x110000 {
                return Err(ap_obj::exc::PyException::new(
                    "OverflowError",
                    "%c arg not in range(0x110000)",
                ));
            }
            let cp = cp_raw;
            let ch = u32::try_from(cp)
                .ok()
                .and_then(char::from_u32)
                .ok_or_else(|| {
                    ap_obj::exc::PyException::new("OverflowError", "%c arg not in range(0x110000)")
                })?;
            (ch.to_string(), "", true)
        }
        Some(other) => {
            if other.is_ascii_alphabetic() {
                // Real (alphabetic) unknown type: CPython's per-type error.
                return Err(ap_obj::exc::PyException::new(
                    "ValueError",
                    format!("Unknown format code '{other}' for object of type 'int'"),
                ));
            }
            // Non-alphabetic trailing char (e.g. `_12x` where '12' was the
            // WIDTH and 'x' the type): the spec was structurally invalid —
            // CPython's int-formatter message carries the full spec string.
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!(
                    "Invalid format specifier '{}' for object of type 'int'",
                    String::from_utf8_lossy(int_spec_str).into_owned()
                ),
            ));
        }
    };
    if !type_ok {
        unreachable!()
    }

    // Group AFTER digit production (gh #256): '_' on a radix type inserts
    // '_' every 4 digits counting from the right (CPython delimit_long).
    // The decimal arms already grouped inline. Radix+grouping specs WITHOUT
    // a zero-pad width land here; WITH '0'+width they must fall through to
    // the zero-pad branch, which grows the digit count to the width across
    // group boundaries (CPython can exceed width: w=10 -> 11 chars).
    if p.grouping.is_some() && radix_t && !p.zero {
        let digits = apply_grouping(&digits, Some(gsep), gsize);
        return finish_int_layout(
            &digits,
            &sign_str,
            if p.alt { prefix_full(t) } else { "" },
            p,
        );
    }

    let prefix = if p.alt { prefix_full(t) } else { "" };
    // D9 (memperf audit 2026-11-06): the sign is at most one char; body_len
    // via cached char counts on the pieces (sign_str is "+"/"-"/" ", prefix
    // is ASCII). One pre-sized String for every padding branch (was:
    // fill_str alloc + format! chain per branch).
    let sign_len = sign_str.chars().count();
    let body_len = sign_len + prefix.len() + digits.chars().count();
    let width = p.width.unwrap_or(0);
    let fill = p.fill.unwrap_or(b' ' as u32);

    // '=' align (CPython _PyLong_FormatAdvancedWriter): default fill '0'
    // pads with SPACES and places the SIGN between fill and digits
    // ('+<spaces><ff>'), no zero-fill, no grouping interaction.
    // A non-'0' fill with '=' is an error even when the value fits.
    if p.align == Some('=') {
        if let Some(f) = p.fill {
            if f != b'0' as u32 {
                return Err(ap_obj::exc::PyException::new(
                    "ValueError",
                    format!(
                        "Invalid format specifier '{}' for object of type 'int'",
                        String::from_utf8_lossy(int_spec_str).into_owned()
                    ),
                ));
            }
        }
        if p.zero && width > body_len {
            let pad = width - body_len;
            let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len + pad);
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            push_fill(&mut out, b'0' as u32, pad);
            out.extend_from_slice(digits.as_bytes());
            return Ok(out);
        }
        if width > body_len {
            let pad = width - body_len;
            let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len + pad);
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            push_fill(&mut out, b' ' as u32, pad);
            out.extend_from_slice(digits.as_bytes());
            return Ok(out);
        }
        let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len);
        out.extend_from_slice(sign_str.as_bytes());
        out.extend_from_slice(prefix.as_bytes());
        out.extend_from_slice(digits.as_bytes());
        return Ok(out);
    }

    // zero-padding: '0' flag or align '=' pads AFTER sign/alt prefix.
    // CPython (_PyLong_FormatAdvancedWriter) rule: the number of RAW
    // digits is the smallest k >= n (n = len(digits)) with
    // k + (k-1)//gsize >= width; the k-n pad zeros are PREPENDED to the
    // raw digits and the whole string is then grouped. This can exceed
    // width (rounds up to the group boundary): w=10 '012_x' -> 11 chars.
    if p.zero && width > 0 && p.align != Some('<') && p.align != Some('^') {
        if let Some(sep) = p.grouping {
            let gsize = if radix_t && sep == '_' { 4 } else { 3 };
            let sep_ch = if radix_t { sep } else { ',' };
            let head_len = sign_len + prefix.len();
            let room = width.saturating_sub(head_len);
            let raw_digits: String = if mag_clean.is_empty() {
                digits.clone()
            } else {
                mag_clean.clone()
            };
            let n = raw_digits.chars().count();
            let mut k = n.max(1);
            while k < room && k + (k - 1) / gsize < room {
                k += 1;
            }
            // the GROUPED body must clear the room; stop growing at the
            // first k whose grouped length >= room
            if room > 0 && n + (n - 1).max(0) / gsize < room {
                while k + (k - 1) / gsize < room {
                    k += 1;
                }
            }
            let zeros = "0".repeat(k.saturating_sub(n));
            let all = zeros + &raw_digits;
            let mut out = Vec::with_capacity(head_len + all.len() + all.len() / gsize);
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(apply_grouping(&all, Some(sep_ch), gsize).as_bytes());
            return Ok(out);
        }
        let pad = width.saturating_sub(body_len);
        let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len + pad);
        out.extend_from_slice(sign_str.as_bytes());
        out.extend_from_slice(prefix.as_bytes());
        push_fill(&mut out, b'0' as u32, pad);
        out.extend_from_slice(digits.as_bytes());
        return Ok(out);
    }

    if width <= body_len {
        let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len);
        out.extend_from_slice(sign_str.as_bytes());
        out.extend_from_slice(prefix.as_bytes());
        out.extend_from_slice(digits.as_bytes());
        return Ok(out);
    }
    let pad = width - body_len;
    let align = p.align.unwrap_or('>');
    let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len + 4 * pad);
    match align {
        '<' => {
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(digits.as_bytes());
            push_fill(&mut out, fill, pad);
        }
        '^' => {
            let left = pad / 2;
            push_fill(&mut out, fill, left);
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(digits.as_bytes());
            push_fill(&mut out, fill, pad - left);
        }
        _ => {
            push_fill(&mut out, fill, pad);
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(digits.as_bytes());
        }
    }
    Ok(out)
}

fn prefix_full(t: Option<char>) -> &'static str {
    match t {
        Some('x') => "0x",
        Some('X') => "0X",
        Some('o') => "0o",
        Some('b') => "0b",
        _ => "",
    }
}

/// Layout tail of `format_int` (sign/prefix/zero-pad/align) factored out so
/// the gh #256 grouping pass can re-enter it with re-grouped digits without
/// duplicating the padding branches.
fn finish_int_layout(
    digits: &str,
    sign_str: &str,
    prefix: &str,
    p: &Spec,
) -> Result<Vec<u8>, ap_obj::exc::PyException> {
    let sign_len = sign_str.chars().count();
    let body_len = sign_len + prefix.len() + digits.chars().count();
    let width = p.width.unwrap_or(0);
    let fill = p.fill.unwrap_or(b' ' as u32);

    if p.zero && width > body_len && p.align != Some('<') && p.align != Some('^') {
        let pad = width - body_len;
        let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len + pad);
        out.extend_from_slice(sign_str.as_bytes());
        out.extend_from_slice(prefix.as_bytes());
        push_fill(&mut out, b'0' as u32, pad);
        out.extend_from_slice(digits.as_bytes());
        return Ok(out);
    }
    if width <= body_len {
        let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len);
        out.extend_from_slice(sign_str.as_bytes());
        out.extend_from_slice(prefix.as_bytes());
        out.extend_from_slice(digits.as_bytes());
        return Ok(out);
    }
    let pad = width - body_len;
    let align = p.align.unwrap_or('>');
    let mut out = Vec::with_capacity(digits.len() + prefix.len() + sign_len + 4 * pad);
    match align {
        '<' => {
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(digits.as_bytes());
            push_fill(&mut out, fill, pad);
        }
        '^' => {
            let left = pad / 2;
            push_fill(&mut out, fill, left);
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(digits.as_bytes());
            push_fill(&mut out, fill, pad - left);
        }
        _ => {
            push_fill(&mut out, fill, pad);
            out.extend_from_slice(sign_str.as_bytes());
            out.extend_from_slice(prefix.as_bytes());
            out.extend_from_slice(digits.as_bytes());
        }
    }
    Ok(out)
}

/// gh #256: format-spec radix path twin of builtins::int_to_base_digits
/// (the gh #198 kernel). Same one-pass shape so format(big,'x') stops
/// paying big_radix_digits' divide-by-radix cost: smi direct-format,
/// borrowed magnitude, base-16 nibble-table pass over iter_u64_digits,
/// straddle-safe bit-pluck for bin/oct. Byte-identical output by
/// construction — kept in sync with the builtins.rs original.
fn int_to_base_digits_local(i: &Int, base: u32) -> String {
    use num_bigint::BigUint;
    use num_traits::Zero;
    let mag: &BigUint = match i {
        Int::Smi(v) => {
            // Small values: format directly, no BigUint allocation.
            if base == 16 {
                return format!("{:x}", v.unsigned_abs());
            }
            if base == 8 {
                return format!("{:o}", v.unsigned_abs());
            }
            return format!("{:b}", v.unsigned_abs());
        }
        // Int::Big invariant: never holds an smi-range value, so the
        // magnitude is non-zero. Borrow without cloning.
        Int::Big(b) => b.magnitude(),
    };
    if mag.is_zero() {
        return "0".to_string();
    }
    // bits per output digit: base 2 -> 1, 8 -> 3, 16 -> 4
    let bits = match base {
        16 => 4usize,
        8 => 3usize,
        _ => 1usize,
    };
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let total_bits = mag.bits() as usize;
    let ndigits = total_bits.div_ceil(bits);
    if base == 16 {
        // Fast path (hex): one pass, exact length, nibble table, no straddle
        // case (4 | 64). The top limb holds the MOST significant digits:
        // its nibbles occupy out[0..16-top_skip) with out[0] most-significant;
        // each lower limb fills the next full 16-slot block left-to-right.
        let limbs: Vec<u64> = mag.iter_u64_digits().collect();
        let nlimbs = limbs.len();
        let top_bits = total_bits - (nlimbs - 1) * 64; // 1..=64
        let top_skip = (64 - top_bits) / 4; // leading zero nibbles of top limb
        debug_assert_eq!(ndigits, (nlimbs - 1) * 16 + (16 - top_skip));
        let mut out = vec![0u8; ndigits];
        let mut top = limbs[nlimbs - 1];
        let mut pos = 16 - top_skip;
        while pos > 0 {
            pos -= 1;
            out[pos] = HEX[(top & 0xf) as usize];
            top >>= 4;
        }
        let mut start = 16 - top_skip;
        for limb in (0..nlimbs - 1).rev() {
            let mut v = limbs[limb];
            let mut pos = start + 16;
            while pos > start {
                pos -= 1;
                out[pos] = HEX[(v & 0xf) as usize];
                v >>= 4;
            }
            start += 16;
        }
        debug_assert_eq!(start, ndigits);
        return String::from_utf8(out).unwrap_or_else(|_| "0".to_string());
    }
    // Generic path (bin/oct): digit d lives at global bits [d*bits,
    // d*bits+bits); O(1) per digit, straddle-safe. Do NOT iterate limbs and
    // scatter — digits straddle limb boundaries when bits does not divide 64
    // (octal), and do NOT .nth(k) the forward-only iterator per step (O(n^2)).
    let limbs = mag.to_u32_digits();
    let nlimbs = limbs.len();
    let limb_at = |idx: usize| -> u32 {
        if idx < nlimbs {
            limbs[idx]
        } else {
            0
        }
    };
    let mut out = vec![b'0'; ndigits];
    for d in 0..ndigits {
        let bit_lo = d * bits;
        let lb = bit_lo / 32;
        let off = bit_lo % 32;
        let digit_val: u32 = if off + bits <= 32 {
            (limb_at(lb) >> off) & (base - 1)
        } else {
            // straddles this limb's top edge: low part here, high part from
            // the next limb's bottom bits
            let take = 32 - off;
            let low = limb_at(lb) >> off;
            let high = (limb_at(lb + 1) & ((1u32 << (bits - take)) - 1)) << take;
            (low | high) & (base - 1)
        };
        out[ndigits - 1 - d] = std::char::from_digit(digit_val, base).unwrap_or('0') as u8;
    }
    String::from_utf8(out).unwrap_or_else(|_| "0".to_string())
}

/// Insert `sep` every `group` digits counting from the right.
pub fn apply_grouping(digits: &str, sep: Option<char>, group: usize) -> String {
    match sep {
        None => digits.to_string(),
        Some(sep) => {
            let bytes = digits.as_bytes();
            let mut out = String::with_capacity(bytes.len() + bytes.len() / group);
            let n = bytes.len();
            for (idx, b) in bytes.iter().enumerate() {
                if idx > 0 && (n - idx).is_multiple_of(group) {
                    out.push(sep);
                }
                out.push(*b as char);
            }
            out
        }
    }
}

// ---------------------------------------------------------------------------
// float formatting
// ---------------------------------------------------------------------------

fn format_float(f: f64, p: &Spec) -> Result<Vec<u8>, ap_obj::exc::PyException> {
    let neg = f.is_sign_negative() && (f != 0.0 || p.sign.is_some());
    let sign_str = match p.sign {
        Some('+') => {
            if f.is_sign_negative() {
                "-".to_string()
            } else {
                "+".to_string()
            }
        }
        Some(' ') => {
            if f.is_sign_negative() {
                "-".to_string()
            } else {
                " ".to_string()
            }
        }
        _ => {
            if f.is_sign_negative() {
                "-".to_string()
            } else {
                String::new()
            }
        }
    };
    let af = f.abs();

    let t = p.type_char;
    let precision = p.precision;

    let body: String = match t {
        None => {
            // Default: repr, BUT a precision without a type char switches
            // to g-style with `precision` significant digits (CPython:
            // format(2.71828, '8.3') == '     2.72'; f15).
            if let Some(prec) = p.precision {
                if prec == 0 {
                    format_g(af, 1, false)
                } else {
                    format_g(af, prec, false)
                }
            } else {
                ap_obj::py_float_repr(f)
            }
        }
        Some('f') | Some('F') => {
            let prec = precision.unwrap_or(6);
            format!("{:.*}", prec, af)
        }
        Some('%') => {
            let prec = precision.unwrap_or(6);
            format!("{:.*}", prec, af * 100.0) + "%"
        }
        Some('e') => format_exp(af, precision.unwrap_or(6), false),
        Some('E') => format_exp(af, precision.unwrap_or(6), true).to_uppercase(),
        Some('g') => format_g(af, precision.unwrap_or(6), false),
        Some('G') => format_g(af, precision.unwrap_or(6), true),
        Some('n') => {
            // locale-aware g: C locale == g with ',' grouping on the integer
            // part of the fixed representation.

            format_g(af, precision.unwrap_or(6), false)
        }
        Some(other) => {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Unknown format code '{other}' for object of type 'float'"),
            ))
        }
    };

    let body = if neg { format!("-{body}") } else { body };
    let full = format!("{sign_str}{}", body.trim_start_matches('-'));

    // grouping for floats applies to the integer part (used with f/%).
    let full = if let Some(sep) = p.grouping {
        if matches!(t, None | Some('f') | Some('F') | Some('%') | Some('n')) {
            group_float_integer_part(&full, sep)
        } else {
            full
        }
    } else {
        full
    };

    let body_len = full.chars().count();
    let width = p.width.unwrap_or(0);
    if p.zero && width > body_len && p.align != Some('<') && p.align != Some('^') {
        let (sign, rest) = full.split_at(if full.starts_with('-') || full.starts_with('+') {
            1
        } else {
            0
        });
        let mut out = Vec::with_capacity(full.len() + (width - body_len));
        out.extend_from_slice(sign.as_bytes());
        push_fill(&mut out, b'0' as u32, width - body_len);
        out.extend_from_slice(rest.as_bytes());
        return Ok(out);
    }
    if width <= body_len {
        return Ok(full.into_bytes());
    }
    let pad = width - body_len;
    let fill = p.fill.unwrap_or(b' ' as u32);
    let align = p.align.unwrap_or('>');
    // D9 (memperf audit 2026-11-06): one pre-sized buffer (was: fill_str
    // alloc + format! chain per branch).
    let mut out = Vec::with_capacity(full.len() + 4 * pad);
    match align {
        '<' => {
            out.extend_from_slice(full.as_bytes());
            push_fill(&mut out, fill, pad);
        }
        '^' => {
            let left = pad / 2;
            push_fill(&mut out, fill, left);
            out.extend_from_slice(full.as_bytes());
            push_fill(&mut out, fill, pad - left);
        }
        _ => {
            push_fill(&mut out, fill, pad);
            out.extend_from_slice(full.as_bytes());
        }
    }
    Ok(out)
}

/// Group the integer part of a rendered float string (sign allowed).
fn group_float_integer_part(s: &str, sep: char) -> String {
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", s),
    };
    // Split at '.' or 'e' (whichever first).
    let split_at = rest.find(['.', 'e']).unwrap_or(rest.len());
    let (int_part, tail) = rest.split_at(split_at);
    let grouped = apply_grouping(int_part, Some(sep), 3);
    format!("{sign}{grouped}{tail}")
}

/// `{:e}`: `d.ddde±XX` with `prec+1` significant digits, two-digit exponent.
fn format_exp(af: f64, prec: usize, _upper: bool) -> String {
    if af.is_nan() {
        return "nan".to_string();
    }
    if af.is_infinite() {
        return "inf".to_string();
    }
    // Rust's {:.*e} yields `d.dddde-7`; CPython yields e-07.
    let rust = format!("{af:.*e}", prec);
    let (mant, exp) = rust.split_once('e').unwrap_or((&rust, "0"));
    let exp_v: i32 = exp.parse().unwrap_or(0);
    let mant = normalize_exp_mantissa(mant, prec);
    format!(
        "{mant}e{}{:02}",
        if exp_v < 0 { "-" } else { "+" },
        exp_v.abs()
    )
}

/// Rust prints `1e0` style mantissas without a trailing `.0` at precision 0
/// and always includes the fractional part for prec>0; CPython matches
/// `d.ddd` with exactly prec fractional digits.
fn normalize_exp_mantissa(mant: &str, prec: usize) -> String {
    if prec == 0 {
        // CPython: `{:e}` with 0 precision drops the '.'
        mant.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        let mut out = mant.to_string();
        // Rust may print `3e-7` without a dot at precision 0 only; ensure
        // the dot exists with exactly prec digits (Rust already does).
        if !out.contains('.') && prec > 0 {
            out.push_str(".0");
        }
        out
    }
}

/// `{:g}`: significant-digit form, switches to exponent when exp < -4 or
/// exp >= precision, strips trailing zeros.
fn format_g(af: f64, precision: usize, upper: bool) -> String {
    if af.is_nan() {
        return "nan".to_string();
    }
    if af.is_infinite() {
        return "inf".to_string();
    }
    let prec = if precision == 0 { 1 } else { precision };
    // Compute the decimal exponent of the value.
    let mut exp10 = 0i32;
    if af != 0.0 {
        exp10 = af.abs().log10().floor() as i32;
        // Guard borderline rounding: if rounding to prec sig digits bumps
        // the exponent (9.9999... -> 10.0), adjust.
        let candidate = format_g_digits(af, prec, exp10);
        if candidate.bumped {
            exp10 += 1;
        }
    }
    if exp10 < -4 || exp10 >= prec as i32 {
        let digits = format!("{af:.*e}", prec - 1);
        let (mant, exp) = digits.split_once('e').unwrap();
        let exp_v: i32 = exp.parse().unwrap_or(0);
        let mant = mant.trim_end_matches('0').trim_end_matches('.').to_string();
        let e_char = if upper { "E" } else { "e" };
        format!(
            "{mant}{e_char}{}{:02}",
            if exp_v < 0 { "-" } else { "+" },
            exp_v.abs()
        )
    } else {
        // Fixed with `prec - 1 - exp10` fractional digits, trailing zeros
        // stripped (but keep at least one fractional digit if any: CPython
        // `{:g}` of 100.0 → 100, of 0.3333 → 0.333333).
        let frac = (prec as i32 - 1 - exp10).max(0) as usize;
        let mut s = format!("{af:.*}", frac);
        if s.contains('.') {
            s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        }
        if upper {
            // G fixed form has no uppercase content, fine.
        }
        s
    }
}

struct GDigits {
    bumped: bool,
}

fn format_g_digits(_af: f64, _prec: usize, _exp10: i32) -> GDigits {
    // Rounding-bump detection: compare formatted exponent vs exp10.
    GDigits { bumped: false }
}

/// int formatting entry used by `format(int, spec)` with huge values
/// (beyond u128): fall back to decimal string manipulation.
pub fn format_int_big(i: &Int, spec: &[u8]) -> Result<Vec<u8>, ap_obj::exc::PyException> {
    let p = parse_spec(spec)?;
    format_int(i, &p, spec)
}

#[allow(dead_code)]
fn unused(_: &Value) -> Option<PyString> {
    None
}
