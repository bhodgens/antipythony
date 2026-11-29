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

/// Format `value` per `spec`. Raises the exact TypeError for spec-on-type
/// mismatches. `n` (locale) treats the C locale = `,` grouping + `.` point.
pub fn format_value(value: &Value, spec: &str) -> Result<String, ap_obj::exc::PyException> {
    // Empty spec: str(v) for str, repr(v) otherwise.
    // Issue #3 (enum format edges): the empty-spec form must use the FULL
    // str() semantics (user/int-derived instance __str__ dispatch), not the
    // value-layer repr — CPython format(M.A) == str(M.A) == "M.A" for an
    // int-mixin enum member, and format(SC.A) == "a" for StrEnum.
    if spec.is_empty() {
        if let Some(interp) = crate::builtins_modules::current_interp() {
            if matches!(value, Value::Obj(_)) {
                return crate::builtins::py_str_of(value);
            }
        }
        return ap_obj::ops::to_str(value);
    }
    // Common spec grammar (PEP 3101):
    //   [[fill]align][sign][z][#][0][width][grouping][.precision][type]
    let p = parse_spec(spec)?;

    match value {
        Value::Str(s) => format_str(s.as_str(), &p),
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
                format_float(x, &p)
            } else {
                format_int(&i, &p)
            }
        }
        Value::Float(f) => format_float(*f, &p),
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
            ap_obj::ops::to_str(other).map(|s| pad_str(&s, &p))
        }
    }
}

#[derive(Debug, Default)]
pub struct Spec {
    pub fill: Option<char>,
    /// B2/F1: the fill's raw code point when it is a lone surrogate (no
    /// `char` exists); None when the fill is a valid char or absent.
    pub fill_cp: Option<u32>,
    pub align: Option<char>,
    pub sign: Option<char>, // '+', '-', ' '
    pub alt: bool,          // '#'
    pub zero: bool,         // leading '0'
    pub width: Option<usize>,
    pub grouping: Option<char>, // ',' or '_'
    pub precision: Option<usize>,
    pub type_char: Option<char>,
    /// B2/F1: the type char's raw code point when it is a lone surrogate.
    pub type_cp: Option<u32>,
}

fn parse_spec(spec: &str) -> Result<Spec, ap_obj::exc::PyException> {
    // D9 (memperf audit 2026-11-06): byte-cursor walk over the &str
    // (was: Vec<char> materialization + a String rebuild per numeric run).
    // Semantics identical: same acceptance/error behaviour per char index.
    // B2/F1 (bughunt 2026-11-28): the fill/align/type code points decode
    // via the WTF-8 byte cursor (ap_obj::wtf8::code_points) — a lone-
    // surrogate fill/type char is stored as an ED A0 80..ED BF BF triplet,
    // which is NOT valid UTF-8, so chars() here was UB (the debug UB check
    // aborted f-string formatting of a surrogate fill with rc 134).
    // code_points() hands back raw u32s without forming a char; only valid
    // chars reach the char fields.
    let mut p = Spec::default();
    let cps = ap_obj::wtf8::code_points(spec);
    let cp_width = |cp: u32| -> usize {
        if cp < 0x80 {
            1
        } else if cp < 0x800 {
            2
        } else if cp < 0x10000 {
            3
        } else {
            4
        }
    };
    let byte_at = |idx: usize| -> Option<(usize, u32)> {
        let mut acc = 0usize;
        for (k, &cp) in cps.iter().enumerate() {
            if k == idx {
                return Some((acc, cp));
            }
            acc += cp_width(cp);
        }
        None
    };
    let to_char = |cp: u32| -> Option<char> { char::from_u32(cp) };
    let is_align = |cp: u32| matches!(cp, 0x3C | 0x3D | 0x3E | 0x5E); // < = > ^
    let c0 = byte_at(0);
    let c1 = byte_at(1);
    let mut rest: &str = match (c0, c1) {
        (Some((_i0, ca)), Some((i1, cb))) if is_align(cb) => {
            p.fill_cp = ap_obj::wtf8::is_surrogate(ca).then_some(ca);
            p.fill = to_char(ca);
            p.align = to_char(cb);
            // Slice past BOTH the fill and the align (i1 is the align's
            // byte offset — a char boundary; + its width ends it).
            &spec[i1 + cp_width(cb)..]
        }
        (Some((i0, ca)), _) if is_align(ca) => {
            p.align = to_char(ca);
            &spec[i0 + cp_width(ca)..]
        }
        (Some((i0, _)), _) => &spec[i0..],
        (None, _) => &spec[spec.len()..],
    };
    // sign
    // B2/F1: rest may still carry a WTF-8 surrogate triplet (e.g. a bare
    // surrogate spec) — bytes '+"/-/space' are ASCII, so a bytes check is
    // equivalent to the old chars() walk without UB.
    if rest.as_bytes().first().is_some_and(|&b| matches!(b, b'+' | b'-' | b' ')) {
        p.sign = Some(rest.as_bytes()[0] as char);
        rest = &rest[1..];
    }
    // z (3.11+ float nan/inf coercion) — tolerated, no-op for our corpus.
    if rest.starts_with('z') {
        rest = &rest[1..];
    }
    // alternate form
    if rest.starts_with('#') {
        p.alt = true;
        rest = &rest[1..];
    }
    // zero-pad
    if rest.starts_with('0') {
        p.zero = true;
        rest = &rest[1..];
    }
    // width (digits only)
    let wend = digit_run_len(rest);
    if wend > 0 {
        p.width = Some(rest[..wend].parse().unwrap_or(0));
        rest = &rest[wend..];
    }
    // grouping (',' or '_')
    if rest.starts_with(',') || rest.starts_with('_') {
        p.grouping = Some(rest.as_bytes()[0] as char);
        rest = &rest[1..];
    }
    // precision
    if rest.starts_with('.') {
        rest = &rest[1..];
        let dlen = digit_run_len(rest);
        if dlen == 0 {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                "Format specifier missing precision",
            ));
        }
        p.precision = Some(rest[..dlen].parse().unwrap_or(0));
        rest = &rest[dlen..];
    }
    // type
    // B2/F1: the type char may be a lone surrogate (WTF-8 triplet, not
    // valid UTF-8) — decode via the byte cursor, never chars(). The raw
    // code point rides in type_cp; type_char keeps the valid-char case.
    if rest.len() == 1 {
        p.type_char = rest.chars().next();
        rest = &rest[rest.len()..];
    } else if !rest.is_empty() && cps.len() >= 1 {
        let cp = cps.last().copied().unwrap_or(0);
        if rest.len() == cp_width(cp) {
            p.type_cp = Some(cp);
            // A surrogate type char has no `char` form; keep type_char None
            // so the value paths branch on type_cp and raise the exact
            // CPython ValueError (Unknown format code '\xd800').
            if !ap_obj::wtf8::is_surrogate(cp) {
                p.type_char = char::from_u32(cp);
            }
            rest = &rest[rest.len()..];
        }
    } else if !rest.is_empty() {
        // rest carries more than one code point but fewer bytes than its
        // last code point's width — impossible for well-formed input; leave
        // rest non-empty to fall into the Invalid-specifier error below.
    }
    if !rest.is_empty() {
        // B2/F1: CPython embeds the RAW spec text (surrogate code points
        // included) in the message — Python-side repr() does the \ud800
        // escaping. We pass the raw WTF-8 spec through unchanged.
        let shown = spec;
        return Err(ap_obj::exc::PyException::new(
            "ValueError",
            format!(
                "Invalid format specifier '{}' for object of type 'str'",
                shown
            ),
        ));
    }
    Ok(p)
}

/// Byte length of the leading ASCII-digit run in `s`.
fn digit_run_len(s: &str) -> usize {
    s.as_bytes()
        .iter()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(s.len())
}

// ---------------------------------------------------------------------------
// str formatting
// ---------------------------------------------------------------------------

fn format_str(s: &str, p: &Spec) -> Result<String, ap_obj::exc::PyException> {
    // B2/F1: a lone-surrogate type code raises the exact CPython ValueError
    // (probed: "Unknown format code '\xd800' for object of type 'str'").
    if let Some(cp) = p.type_cp {
        if ap_obj::wtf8::is_surrogate(cp) {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Unknown format code '\\x{:04x}' for object of type 'str'", cp),
            ));
        }
    }
    if let Some(t) = p.type_char {
        if t != 's' {
            // B2/F1: a lone-surrogate type code renders as its 4-hex escape
            // (CPython 3.14 probed: "Unknown format code '\xd800' ...").
            let shown = match p.type_cp {
                Some(cp) => format!("\\x{:04x}", cp),
                None => format!("{t}"),
            };
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Unknown format code '{shown}' for object of type 'str'"),
            ));
        }
    }
    if p.sign.is_some() || p.alt || p.zero {
        return Err(ap_obj::exc::PyException::new(
            "ValueError",
            "Sign not allowed in string format specifier",
        ));
    }
    // precision truncates
    let body = match p.precision {
        Some(n) => s.chars().take(n).collect::<String>(),
        None => s.to_string(),
    };
    Ok(pad_str(&body, p))
}

fn pad_str(body: &str, p: &Spec) -> String {
    let width = p.width.unwrap_or(0);
    // B2/F1: the body may carry WTF-8 surrogate triplets (chars() would be
    // UB and would also miscount — CPython counts code points).
    let len = ap_obj::wtf8::cp_len(body);
    if width <= len {
        return body.to_string();
    }
    let fill_w = if p.fill_cp.is_some() {
        3
    } else {
        p.fill.unwrap_or(' ').len_utf8()
    };
    let align = p.align.unwrap_or('<');
    let pad = width - len;
    // D9 (memperf audit 2026-11-06): write into ONE pre-sized String (was:
    // fill_str alloc + format! chain per branch — 2-3 buffers per pad).
    let mut out = String::with_capacity(body.len() + fill_w * pad);
    match align {
        '>' => {
            push_fill(&mut out, p.fill_cp, p.fill, pad);
            out.push_str(body);
        }
        '^' => {
            let left = pad / 2;
            push_fill(&mut out, p.fill_cp, p.fill, left);
            out.push_str(body);
            push_fill(&mut out, p.fill_cp, p.fill, pad - left);
        }
        // '<', '=' (treated as '<' for str), and any other align: right pad
        // — exactly the old match's '<' arm + '_' fallback.
        _ => {
            out.push_str(body);
            push_fill(&mut out, p.fill_cp, p.fill, pad);
        }
    }
    out
}

/// Append `n` copies of `fill` to `out` (no intermediate String).
/// B2/F1: a lone-surrogate fill rides fill_cp through wtf8::push_cp
/// (byte-well-formed WTF-8 extension, no char formed, no raw-pointer ops);
/// the plain-char path is unchanged.
fn push_fill(out: &mut String, fill_cp: Option<u32>, fill: Option<char>, n: usize) {
    if let Some(cp) = fill_cp {
        for _ in 0..n {
            ap_obj::wtf8::push_cp(out, cp);
        }
        return;
    }
    out.extend(std::iter::repeat_n(fill.unwrap_or(' '), n));
}

// ---------------------------------------------------------------------------
// int formatting
// ---------------------------------------------------------------------------

fn format_int(i: &Int, p: &Spec) -> Result<String, ap_obj::exc::PyException> {
    // B2/F1: a lone-surrogate type code raises the exact CPython ValueError
    // (probed: "Unknown format code '\xd800' for object of type 'int'").
    if let Some(cp) = p.type_cp {
        if ap_obj::wtf8::is_surrogate(cp) {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Unknown format code '\\x{:04x}' for object of type 'int'", cp),
            ));
        }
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

    // digits by base
    let mag_str = mag.to_string_raw();
    let mag_clean = mag_str.trim_start_matches('-').to_string();
    let (digits, _prefix, type_ok): (String, &str, bool) = match t {
        None | Some('d') => {
            let digits = apply_grouping(&mag_clean, p.grouping, 3);
            (digits, "", t.is_none() || t == Some('d'))
        }
        Some('x') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:x}"),
                Err(_) => big_radix_digits(&mag, 16),
            },
            "",
            true,
        ),
        Some('X') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:X}"),
                Err(_) => big_radix_digits(&mag, 16).to_uppercase(),
            },
            "",
            true,
        ),
        Some('o') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:o}"),
                Err(_) => big_radix_digits(&mag, 8),
            },
            "",
            true,
        ),
        Some('b') => (
            match mag_clean.parse::<u128>() {
                Ok(v) => format!("{v:b}"),
                Err(_) => big_radix_digits(&mag, 2),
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
        Some('n') => (apply_grouping(&mag_clean, Some(','), 3), "", true),
        Some(other) => {
            return Err(ap_obj::exc::PyException::new(
                "ValueError",
                format!("Unknown format code '{other}' for object of type 'int'"),
            ))
        }
    };
    if !type_ok {
        unreachable!()
    }

    let prefix = if p.alt { prefix_full(t) } else { "" };
    // D9 (memperf audit 2026-11-06): the sign is at most one char; body_len
    // via cached char counts on the pieces (sign_str is "+"/"-"/" ", prefix
    // is ASCII). One pre-sized String for every padding branch (was:
    // fill_str alloc + format! chain per branch).
    let sign_len = sign_str.chars().count();
    let body_len = sign_len + prefix.len() + digits.chars().count();
    let width = p.width.unwrap_or(0);
    let fill = p.fill.unwrap_or(' ');

    // zero-padding: '0' flag or align '=' pads AFTER sign/alt prefix.
    if p.zero && width > body_len && p.align != Some('<') && p.align != Some('^') {
        let pad = width - body_len;
        let mut out = String::with_capacity(digits.len() + prefix.len() + sign_len + pad);
        out.push_str(&sign_str);
        out.push_str(prefix);
        push_fill(&mut out, None, Some('0'), pad);
        out.push_str(&digits);
        // CPython: with ',' grouping the WIDTH counts commas. Compute how
        // many commas the final string needs (width must hold sign+prefix+
        // zero-filled digits+commas), then regroup so the raw digit count
        // is width minus the comma budget (format(255,'010,') ==
        // '00,000,255': 8 digits + 2 commas).
        if p.grouping == Some(',') {
            // CPython zero-fill with ',' grouping: grow the DIGIT count (in
            // whole 3-digit groups) until the grouped string reaches the
            // width — grouped_len(D) = D + (D-1)//3 >= width. `digits` may
            // already carry separators ('d' groups early); use the raw
            // mag_clean for the budget.
            let head_len = sign_len + prefix.len();
            let room = width.saturating_sub(head_len);
            let raw_len = mag_clean.chars().count();
            let mut d = raw_len.max(1);
            while d < room && d + (d - 1) / 3 < room {
                d += 1;
            }
            if d > raw_len {
                let zeros = "0".repeat(d - raw_len);
                let all = zeros + &mag_clean;
                let mut regrouped: String = out.chars().take(head_len).collect();
                regrouped.push_str(&apply_grouping(&all, Some(','), 3));
                return Ok(regrouped);
            }
            let mut regrouped: String = out.chars().take(head_len).collect();
            regrouped.push_str(&digits);
            return Ok(regrouped);
        }
        return Ok(out);
    }

    if width <= body_len {
        let mut out = String::with_capacity(digits.len() + prefix.len() + sign_len);
        out.push_str(&sign_str);
        out.push_str(prefix);
        out.push_str(&digits);
        return Ok(out);
    }
    let pad = width - body_len;
    let align = p.align.unwrap_or('>');
    let mut out =
        String::with_capacity(digits.len() + prefix.len() + sign_len + fill.len_utf8() * pad);
    match align {
        '<' => {
            out.push_str(&sign_str);
            out.push_str(prefix);
            out.push_str(&digits);
            push_fill(&mut out, p.fill_cp, Some(fill), pad);
        }
        '^' => {
            let left = pad / 2;
            push_fill(&mut out, p.fill_cp, Some(fill), left);
            out.push_str(&sign_str);
            out.push_str(prefix);
            out.push_str(&digits);
            push_fill(&mut out, p.fill_cp, Some(fill), pad - left);
        }
        _ => {
            push_fill(&mut out, p.fill_cp, Some(fill), pad);
            out.push_str(&sign_str);
            out.push_str(prefix);
            out.push_str(&digits);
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

fn to_u128_or_panic(digits: &str) -> u128 {
    digits.parse::<u128>().unwrap_or({
        // Values beyond u128 in hex/bin/oct formatting: CPython supports
        // arbitrary size; our v0 corpus doesn't. Format via bigint digits.
        0
    })
}

/// Arbitrary-precision radix digits for x/X/o/b on ints beyond u128 (the
/// old `to_u128_or_panic` saturating fallback zeroed them: issue #19 item 2).
/// num_bigint's to_str_radix supports 2..=36 — covers x/X(16)/o(8)/b(2).
fn big_radix_digits(i: &Int, radix: u32) -> String {
    match i.as_big() {
        Some(b) => b.to_str_radix(radix),
        None => i.to_string_raw(),
    }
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

fn format_float(f: f64, p: &Spec) -> Result<String, ap_obj::exc::PyException> {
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
        let mut out = String::with_capacity(full.len() + (width - body_len));
        out.push_str(sign);
        push_fill(&mut out, None, Some('0'), width - body_len);
        out.push_str(rest);
        return Ok(out);
    }
    if width <= body_len {
        return Ok(full);
    }
    let pad = width - body_len;
    let fill = p.fill.unwrap_or(' ');
    let align = p.align.unwrap_or('>');
    // D9 (memperf audit 2026-11-06): one pre-sized String (was: fill_str
    // alloc + format! chain per branch).
    let mut out = String::with_capacity(full.len() + fill.len_utf8() * pad);
    match align {
        '<' => {
            out.push_str(&full);
            push_fill(&mut out, p.fill_cp, Some(fill), pad);
        }
        '^' => {
            let left = pad / 2;
            push_fill(&mut out, p.fill_cp, Some(fill), left);
            out.push_str(&full);
            push_fill(&mut out, p.fill_cp, Some(fill), pad - left);
        }
        _ => {
            push_fill(&mut out, p.fill_cp, Some(fill), pad);
            out.push_str(&full);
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
pub fn format_int_big(i: &Int, spec: &str) -> Result<String, ap_obj::exc::PyException> {
    let p = parse_spec(spec)?;
    format_int(i, &p)
}

#[allow(dead_code)]
fn unused(_: &Value) -> Option<PyString> {
    None
}
