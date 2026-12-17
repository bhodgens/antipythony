//! CPython-exact `repr(str)` and `repr(bytes)` (S-01-42/43).
//!
//! Quote selection: single quotes by default; switch to double quotes iff
//! the value contains `'` and does NOT contain `"`; both present → single
//! quotes with the inner `'` escaped (probed: `repr("it's")` → `"it's"`).
//! Escapes: `\t \n \r` always; `\\` doubled; other control chars below 0x20
//! and 0x7f as `\xNN` lowercase; printable non-ASCII passes through (UTF-8
//! output assumption — `ascii()` escapes them, and is 02.08 surface).

/// `repr(str)`, byte-exact (S-01-42).
///
/// B2/F1: takes the string's BYTES (not `&str`) so a WTF-8 lone-surrogate
/// payload renders as `\ud800` — a lone surrogate can never be a `str`.
/// Surrogate-free input produces byte-identical output to the old
/// `&str`-taking version (`from_utf8` is checked; the char loop is the
/// same one).
pub fn str_repr(s: impl AsRef<[u8]>) -> String {
    let b = s.as_ref();
    let len = b.len();
    let (quote, needs_escape_apostrophe) = if b.contains(&b'\'') && !b.contains(&b'"') {
        ('"', false)
    } else {
        ('\'', true)
    };
    let mut out = String::with_capacity(len + 2);
    out.push(quote);
    // V016: iterate CODE POINTS — a WTF-8 surrogate must render as
    // \ud800 (CPython escapes the Cs category), not as raw bytes.
    let cps: Vec<u32> = if crate::wtf8::has_surrogates_bytes(b) {
        crate::wtf8::code_points(b)
    } else {
        // Checked: no surrogate bytes => well-formed UTF-8.
        match std::str::from_utf8(b) {
            Ok(s) => s.chars().map(|c| c as u32).collect(),
            Err(_) => crate::wtf8::code_points(b),
        }
    };
    for cp in cps {
        let c = char::from_u32(cp);
        match c {
            Some('\\') => out.push_str("\\\\"),
            Some('\n') => out.push_str("\\n"),
            Some('\r') => out.push_str("\\r"),
            Some('\t') => out.push_str("\\t"),
            Some('\'') if needs_escape_apostrophe => out.push_str("\\'"),
            Some('"') if quote == '"' => out.push_str("\\\""),
            Some(c) if (c as u32) < 0x20 || (0x7f..=0x9f).contains(&(c as u32)) => {
                // CPython repr escapes Cc control chars: C0 (< 0x20), DEL,
                // and the C1 range 0x80-0x9f (e.g. repr('\x8a') -> '\x8a').
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            Some(c) if (c as u32) != 0x20 && is_zs_space(c as u32) => {
                // Zs separators OTHER than ASCII space (U+00A0, U+1680,
                // U+2000-200A, U+202F, U+205F, U+3000) are NOT printable
                // per unicodedata.is_printable — CPython repr escapes them
                // (gh #186 pin hit: repr('\u3000') == '\\u3000').
                let cp = c as u32;
                if cp < 0x100 {
                    out.push_str(&format!("\\x{:02x}", cp));
                } else {
                    out.push_str(&format!("\\u{:04x}", cp));
                }
            }
            Some(c) if is_cf_format(c as u32) => {
                // Cf format chars (U+00AD SOFT HYPHEN, U+200B..U+200F,
                // U+202A..U+202E, ...) are NOT printable per
                // unicodedata.is_printable — CPython repr escapes them.
                let cp = c as u32;
                if cp < 0x100 {
                    out.push_str(&format!("\\x{:02x}", cp));
                } else {
                    out.push_str(&format!("\\u{:04x}", cp));
                }
            }
            Some('\u{2028}') | Some('\u{2029}') => {
                // LINE SEPARATOR / PARAGRAPH SEPARATOR are Zl/Zp — NOT
                // printable per unicodedata.is_printable, so CPython repr
                // escapes them ('\u2028' / '\u2029').
                out.push_str(&format!("\\u{:04x}", c.unwrap() as u32));
            }
            Some(c) => out.push(c),
            None => {
                // Lone surrogate (Cs): CPython repr escapes it \ud800.
                out.push_str(&format!("\\u{:04x}", cp));
            }
        }
    }
    out.push(quote);
    out
}

/// The Zs (space separator) code points OTHER than ASCII space — CPython's
/// _PyUnicode_IsPrintable treats exactly these as non-printable separators.
fn is_zs_space(cp: u32) -> bool {
    matches!(
        cp,
        0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
    )
}

/// `repr(bytes)`, byte-exact (S-01-43): `b'…'` with the same quote rule and
/// `\xNN` escaping for all non-printable / non-ASCII bytes.
pub fn bytes_repr(b: &[u8]) -> String {
    let has_apostrophe = b.contains(&b'\'');
    let has_quote = b.contains(&b'"');
    let (quote, escape_apostrophe) = if has_apostrophe && !has_quote {
        (b'"', false)
    } else {
        (b'\'', true)
    };
    let mut out = String::with_capacity(b.len() + 3);
    out.push('b');
    out.push(quote as char);
    for &byte in b {
        match byte {
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            b'\'' if escape_apostrophe => out.push_str("\\'"),
            b'"' if quote == b'"' => out.push_str("\\\""),
            0x20..=0x7e => out.push(byte as char),
            other => out.push_str(&format!("\\x{other:02x}")),
        }
    }
    out.push(quote as char);
    out
}

use crate::exc::PyException;
use crate::int::{Gc, Int};
use crate::value::Value;

// gh #429 shared-local helpers for the bytes-% layer: ap-obj keeps its own
// copies (ops.rs's are private fns) — same shapes, no cross-module churn.
fn is_bytearray(o: &crate::object::PyObject) -> bool {
    o.kind == crate::object::ObjKind::Opaque && o.name == "bytearray"
}

fn bytearray_buf(o: &crate::object::PyObject) -> Vec<u8> {
    crate::dict::bytearray_data(o)
        .map(|b| b.as_ref().clone())
        .unwrap_or_default()
}

/// The bytes payload of a bytearray Opaque / memoryview Opaque (None for
/// others). memoryview rides dict::memoryview_bytes (release/start/len
/// aware); bytearray rides the <data> attr via bytearray_buf.
fn bytearray_like_buf(o: &crate::object::PyObject) -> Option<Vec<u8>> {
    if o.kind == crate::object::ObjKind::Opaque && o.name == "memoryview" {
        return crate::dict::memoryview_bytes(o).map(|b| b.as_ref().clone());
    }
    None
}

/// 02.04a fix pass: printf-style `%` formatting (`fmt % args`) — the surface
/// _py_warnings and much of the stdlib rely on. Supports the common
/// conversions (%s %r %d %i %u %f %F %e %E %g %G %x %X %o %c %%) with the
/// `%-09.3f` flag/width/precision vocabulary. Mapping-key %(name)s is
/// supported when `args` is a single dict (02.04: argparse's action __str__).
///
/// `bytes_mode` (gh #429, PEP 461) is the ONE formatter both `str % args`
/// and `bytes % args` route through where the shapes match: the spec
/// grammar (flags/width/precision/length-mods/mapping keys/arg counting)
/// is identical, only the per-conversion VALUE rendering differs.
///   - false (str): `%s`/`%r`/`%c` render text (str()/repr()/code point);
///     the result is a str.
///   - true (bytes): `%s`/`%r`/`%b` render BYTES-LIKE values (bytes,
///     bytearray, memoryview, `__bytes__`-protocol objects; `%r` falls
///     back to repr-encoding); `%c` renders a 0..=255 byte; the result is
///     bytes. Trailing-`%` raises "incomplete format" on BOTH sides
///     (CPython's str and bytes formatters share this error).
/// str-mode entry point (the historical signature): `str % args`. See
/// [`percent_format_mode`] for the shared spec grammar.
pub fn percent_format(fmt: &[u8], args: &[Value]) -> Result<Value, PyException> {
    percent_format_mode(fmt, args, false, false)
}

/// gh #429 probed: non-finite floats render as words — "nan"/"inf"/"-inf"
/// (CPython's formatfloat), cased by the conversion ('F'/'E'/'G' uppercase),
/// honoring the '+'/' ' flags. None = finite, keep the numeric path.
fn nonfinite_body(f: f64, conv: char, plus: bool, space: bool) -> Option<Vec<u8>> {
    if !f.is_nan() && !f.is_infinite() {
        return None;
    }
    let word: &[u8] = if f.is_nan() {
        b"nan".as_slice()
    } else if f > 0.0 {
        b"inf".as_slice()
    } else {
        b"-inf".as_slice()
    };
    let mut body: Vec<u8> = Vec::new();
    if f > 0.0 {
        if plus {
            body.push(b'+');
        } else if space {
            body.push(b' ');
        }
    }
    body.extend_from_slice(word);
    if conv.is_ascii_uppercase() {
        body.make_ascii_uppercase();
    }
    Some(body)
}

/// gh #429: the type name an ERROR TEXT must carry — a Value::Obj reports its
/// own `name` (the class name for UserInstance, "bytearray"/"memoryview" for
/// the Opaque models); `type_name()`'s static fallback would say "object".
fn fmt_type_name(v: &Value) -> String {
    match v {
        Value::Obj(o) => o.name.clone(),
        other => other.type_name().to_string(),
    }
}

/// gh #429 (PEP 461) entry point: `bytes % args` / `bytearray % args` —
/// the shared spec grammar with the bytes conversion semantics. See
/// [`percent_format_mode`].
pub fn bytes_percent_format(fmt: &[u8], args: &[Value]) -> Result<Value, PyException> {
    percent_format_mode(fmt, args, true, false)
}

/// gh #429 variant carrying the RHS-tuple fact (see the mapping note in
/// [`percent_format_mode`]): `bytes % tuple` unpacks to positional args,
/// where `%(key)s` must raise "format requires a mapping".
pub fn bytes_percent_format_tuple(fmt: &[u8], args: &[Value]) -> Result<Value, PyException> {
    percent_format_mode(fmt, args, true, true)
}

pub fn percent_format_mode(
    fmt: &[u8],
    args: &[Value],
    bytes_mode: bool,
    rhs_was_tuple: bool,
) -> Result<Value, PyException> {
    use crate::value::Value;
    // Mapping form: fmt % dict — %(key)s pulls named values. gh #429: the
    // RHS must be a BARE dict — a dict wrapped in a 1-tuple is NOT a
    // mapping (CPython: b'%(k)s' % ({b'k': b'v'},) is "format requires a
    // mapping"); the caller passes that fact through `rhs_was_tuple` because
    // the tuple has already been unpacked into `args` by the binop layer.
    let mapping: Option<crate::dict::PyDict> = if rhs_was_tuple {
        None
    } else {
        match args {
            [Value::Dict(d)] => Some((**d).clone()),
            _ => None,
        }
    };
    // gh #419: CPython fetches arguments LAZILY per conversion — a
    // conversion whose positional slot is exhausted raises
    // "TypeError: not enough arguments for format string" at THAT point
    // ("%(a)s-%(b)d" % {...} keyed form and `%%` consume nothing; probed
    // 3.14.7: "%d %d" % ("x",) still reports the per-conversion TYPE error
    // because the first fetch succeeds — so no upfront count).
    // Helper below: `fetch_arg`.
    // B2/F1 (issue #48): the output is WTF-8 BYTES — a `%s`/`%c` argument or
    // the format string itself may carry a lone surrogate, which no `str`
    // (and therefore no `String`) can hold.
    let mut out: Vec<u8> = Vec::new();
    let mut arg_i = 0usize;
    // gh #419: the lazy positional fetch — exhausted slots raise CPython's
    // exact "not enough arguments for format string" TypeError (the mapping
    // form never reaches here: keyed fetches pull from the dict).
    let mut fetch_arg = |arg_i: &mut usize| -> Result<Value, PyException> {
        if *arg_i >= args.len() {
            return Err(PyException::new(
                "TypeError",
                "not enough arguments for format string",
            ));
        }
        let a = args[*arg_i].clone();
        *arg_i += 1;
        Ok(a)
    };
    let cps: Vec<u32> = crate::wtf8::code_points(fmt);
    let mut chars = cps.iter().copied().peekable();
    while let Some(c) = chars.next() {
        if c != b'%' as u32 {
            crate::wtf8::push_cp(&mut out, c);
            continue;
        }
        // gh #429: a trailing lone '%' (or one with flags/width but no conv
        // char) is ValueError "incomplete format" — CPython's str and bytes
        // formatters share this error text, and index-scan order means the
        // flags/width consumed before the EOF also collapse here.
        if chars.peek().is_none() {
            return Err(PyException::new("ValueError", "incomplete format"));
        }
        // %%
        if chars.peek() == Some(&(b'%' as u32)) {
            chars.next();
            out.push(b'%');
            continue;
        }
        // flags
        let mut left_align = false;
        let mut plus = false;
        let mut space = false;
        let mut zero_pad = false;
        let mut alt = false;
        // Mapping-key form: CPython's grammar puts `%(name)` FIRST, before
        // flags/width/precision (`%(k)-8.2f` is legal). Parse the key here,
        // then fall through to the shared spec machinery; the keyed value
        // becomes the conversion argument.
        let mut mapping_key: Option<String> = None;
        if chars.peek() == Some(&(b'(' as u32)) {
            chars.next();
            let mut key = String::new();
            for ch in chars.by_ref() {
                if ch == ')' as u32 {
                    break;
                }
                key.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
            }
            if mapping.is_none() {
                return Err(PyException::new("TypeError", "format requires a mapping"));
            }
            mapping_key = Some(key);
        }
        loop {
            match chars.peek().copied() {
                Some(c) if c == b'-' as u32 => {
                    left_align = true;
                    chars.next();
                }
                Some(c) if c == b'+' as u32 => {
                    plus = true;
                    chars.next();
                }
                Some(c) if c == b' ' as u32 => {
                    space = true;
                    chars.next();
                }
                Some(c) if c == b'0' as u32 => {
                    zero_pad = true;
                    chars.next();
                }
                Some(c) if c == b'#' as u32 => {
                    alt = true;
                    chars.next();
                }
                _ => break,
            }
        }
        // width — literal digits or `*` (next arg / keyed value; negative
        // flips to left-align per CPython).
        let mut width: Option<usize> = None;
        if chars.peek() == Some(&(b'*' as u32)) {
            chars.next();
            let wv = if let Some(key) = &mapping_key {
                let d = mapping.as_ref().expect("mapping checked at key parse");
                match d.get(&Value::Str(crate::PyString::new(key.clone()))) {
                    Some(v) => v,
                    None => return Err(PyException::new("KeyError", key.clone())),
                }
            } else {
                let a = fetch_arg(&mut arg_i)?;
                a
            };
            // CPython checks the * argument's type before the conversion.
            let w = match &wv {
                Value::Bool(b) => i64::from(*b),
                Value::Int(n) => match n.to_i64() {
                    Some(x) => x,
                    // gh #429 probed: an int too large for a C ssize_t
                    // raises OverflowError "Python int too large to convert
                    // to C ssize_t" (not the "* wants int" TypeError).
                    None => {
                        return Err(PyException::new(
                            "OverflowError",
                            "Python int too large to convert to C ssize_t",
                        ))
                    }
                },
                _ => return Err(PyException::new("TypeError", "* wants int")),
            };
            if w < 0 {
                left_align = true;
                width = Some((-w) as usize);
            } else {
                width = Some(w as usize);
            }
        } else {
            while let Some(d) = chars
                .peek()
                .and_then(|c| char::from_u32(*c))
                .and_then(|ch| ch.to_digit(10))
            {
                width = Some(width.unwrap_or(0) * 10 + d as usize);
                chars.next();
            }
        }
        // precision
        let mut precision: Option<usize> = None;
        if chars.peek() == Some(&(b'.' as u32)) {
            chars.next();
            // T5-R1 (timeit.format_time): `.*` — dynamic precision from the
            // next arg / keyed value (negative = per CPython a missing
            // precision for the consumed arg; the value is taken abs and 0
            // means "no precision", matching CPython's %.0f-style handling
            // of a 0 star for s/r but explicit 0 for numeric convs).
            if chars.peek() == Some(&(b'*' as u32)) {
                chars.next();
                let pv = if let Some(key) = &mapping_key {
                    let d = mapping.as_ref().expect("mapping checked at key parse");
                    match d.get(&Value::Str(crate::PyString::new(key.clone()))) {
                        Some(v) => v,
                        None => return Err(PyException::new("KeyError", key.clone())),
                    }
                } else {
                    let a = fetch_arg(&mut arg_i)?;
                    a
                };
                let p = match &pv {
                    Value::Bool(b) => i64::from(*b),
                    Value::Int(n) => match n.to_i64() {
                        Some(x) => x,
                        // gh #429: same ssize_t OverflowError as the width star.
                        None => {
                            return Err(PyException::new(
                                "OverflowError",
                                "Python int too large to convert to C ssize_t",
                            ))
                        }
                    },
                    _ => return Err(PyException::new("TypeError", "* wants int")),
                };
                if p < 0 {
                    // CPython: a negative * precision behaves as precision 0
                    // ('%.*f' % (-1, 1.23456) == '1'; '%.*s' % (-2, ...) == '').
                    precision = Some(0);
                } else {
                    precision = Some(p as usize);
                }
            } else {
                let mut p = 0usize;
                while let Some(d) = chars
                    .peek()
                    .and_then(|c| char::from_u32(*c))
                    .and_then(|ch| ch.to_digit(10))
                {
                    p = p * 10 + d as usize;
                    chars.next();
                }
                precision = Some(p);
            }
        }
        // length modifiers (h/l/L) — accepted and ignored
        while matches!(
            chars.peek().copied(),
            Some(c) if c == b'h' as u32 || c == b'l' as u32 || c == b'L' as u32
        ) {
            chars.next();
        }
        // gh #419 (byte-exact band): a `%` at end-of-format is CPython's
        // "ValueError: incomplete format" — NOT a literal `%` render
        // (probed 3.14.7: "%" % () and "%" % (1,) both raise).
        let conv_cp = match chars.next() {
            Some(cp) => cp,
            None => return Err(PyException::new("ValueError", "incomplete format")),
        };
        let conv = char::from_u32(conv_cp).unwrap_or('\u{FFFD}');
        // gh #429 ordering discipline (probed): CPython checks ARG AVAILABILITY
        // before CONV VALIDITY — b'%y' % () is "not enough arguments", while
        // b'%y' % (a,) is "unsupported format character". Fetch-then-validate
        // reproduces both without special cases.
        let fetched: Option<Value> = if let Some(key) = &mapping_key {
            let d = mapping.as_ref().expect("mapping checked at key parse");
            if bytes_mode {
                // gh #429: the bytes mapping form keys with BYTES (probed:
                // b'%(k)s' % {'k': b'v'} is KeyError b'k' — a str key miss).
                d.get(&Value::Bytes(Gc::new(key.clone().into_bytes())))
            } else {
                d.get(&Value::Str(crate::PyString::new(key.clone())))
            }
        } else {
        };
        let rendered: Vec<u8> = match conv {
            's' if bytes_mode => {
                // gh #429 (PEP 461): %s/%b render a BYTES-LIKE value — bytes,
                // bytearray, memoryview, or an object implementing __bytes__
                // (whose result must be EXACT bytes; bytearray/memoryview/str
                // returns raise "__bytes__ returned non-bytes (type X)").
                let raw = match bytes_like_bytes(&arg)? {
                    Some(b) => b,
                    None => {
                        return Err(PyException::new(
                            "TypeError",
                            format!(
                                "%b requires a bytes-like object, or an object that implements __bytes__, not '{}'",
                                fmt_type_name(&arg)
                            ),
                        ))
                    }
                };
                match precision {
                    Some(p) => truncate_cps(&raw, p).to_vec(),
                    None => raw,
                }
            }
            'b' if bytes_mode => {
                // PEP 461: %b is the bytes-native alias of the bytes-mode %s
                // (same protocol, same error taxonomy — probed identical).
                let raw = match bytes_like_bytes(&arg)? {
                    Some(b) => b,
                    None => {
                        return Err(PyException::new(
                            "TypeError",
                            format!(
                                "%b requires a bytes-like object, or an object that implements __bytes__, not '{}'",
                                fmt_type_name(&arg)
                            ),
                        ))
                    }
                };
                match precision {
                    Some(p) => truncate_cps(&raw, p).to_vec(),
                    None => raw,
                }
            }
            's' => {
                // B2/F1: a str argument contributes its BYTES (a lone
                // surrogate is one code point; `as_str()` is the fence).
                let mut s: Vec<u8> = match &arg {
                    Value::Str(x) => x.as_bytes().to_vec(),
                    other => crate::ops::to_str(other)?.into_bytes(),
                };
                if let Some(p) = precision {
                    s = truncate_cps(&s, p).to_vec();
                }
                s
            }
            'r' if bytes_mode => {
                // gh #429: %r in bytes mode renders repr() (ASCII-safe —
                // repr() output is ASCII by construction), precision counts
                // code points of the repr.
                let s = crate::ops::repr(&arg)?;
                match precision {
                    Some(p) => truncate_cps(s.as_bytes(), p).to_vec(),
                    None => s.into_bytes(),
                }
            }
            'r' => {
                let s = crate::ops::repr(&arg)?;
                match precision {
                    Some(p) => truncate_cps(s.as_bytes(), p).to_vec(),
                    None => s.into_bytes(),
                }
            }
            'd' | 'i' | 'u' => {
                let (neg, digits_raw) = big_int_of(&arg)?;
                let digits = match precision {
                    Some(p) if digits_raw.len() < p => {
                        format!("{}{}", "0".repeat(p - digits_raw.len()), digits_raw)
                    }
                    _ => digits_raw,
                };
                let sign = if neg {
                    "-"
                } else if plus {
                    "+"
                } else if space {
                    " "
                } else {
                    ""
                };
                format!("{}{}", sign, digits).into_bytes()
            }
            'f' | 'F' => {
                let f = float_of(&arg)?;
                // gh #429 probed: CPython renders non-finite floats lowercase
                // (b'%f' % NAN is b'nan', inf is b'inf'/'-inf') — Rust's
                // "NaN"/"inf" casing differs on NaN only; normalize both.
                if f.is_nan() {
                    let mut s = vec![b'n', b'a', b'n'];
                    if conv == 'F' {
                        s = s.iter().map(|c| c.to_ascii_uppercase()).collect();
                    }
                    let sign = if plus {
                        "+"
                    } else if space {
                        " "
                    } else {
                        ""
                    };
                    s.splice(0..0, sign.bytes());
                    s
                } else if f.is_infinite() {
                    let mut s = if f < 0.0 {
                        b"-inf".to_vec()
                    } else {
                        b"inf".to_vec()
                    };
                    if f > 0.0 && plus {
                        s.insert(0, b'+');
                    }
                    if f > 0.0 && space {
                        s.insert(0, b' ');
                    }
                    if conv == 'F' {
                        s = s.iter().map(|c| c.to_ascii_uppercase()).collect();
                    }
                    s
                } else {
                    let p = precision.unwrap_or(6);
                    let s = format!("{:.*}", p, f);
                    let sign = if f < 0.0 || (f == 0.0 && f.is_sign_negative()) {
                        "-"
                    } else if plus {
                        "+"
                    } else if space {
                        " "
                    } else {
                        ""
                    };
                    let body = s.trim_start_matches('-').to_string();
                    let conv_ch = if conv == 'F' { 'F' } else { 'f' };
                    format!("{}{}{}", sign, body, /*placeholder*/ "")
                        .replace('e', &conv_ch.to_string())
                        .into_bytes()
                }
            }
            'e' | 'E' => {
                let f = float_of(&arg)?;
                if let Some(body) = nonfinite_body(f, conv, plus, space) {
                    body
                } else {
                    let p = precision.unwrap_or(6);
                    let s = format!("{:.*e}", p, f);
                    let s = fix_exp_notation(&s);
                    let s = if conv == 'E' { s.to_uppercase() } else { s };
                    if f < 0.0 || (f == 0.0 && f.is_sign_negative()) {
                        format!("-{}", s.trim_start_matches('-')).into_bytes()
                    } else if plus {
                        format!("+{}", s).into_bytes()
                    } else {
                        s.into_bytes()
                    }
                }
            }
            'g' | 'G' => {
                let f = float_of(&arg)?;
                if let Some(body) = nonfinite_body(f, conv, plus, space) {
                    body
                } else {
                    let p = precision.unwrap_or(6).max(1);
                    let s = format!("{:.*e}", p - 1, f);
                    let s = fix_exp_notation(&s);
                    let s = trim_g_trailing(f, &s, p);
                    let s = if conv == 'G' { s.to_uppercase() } else { s };
                    if f < 0.0 || (f == 0.0 && f.is_sign_negative()) {
                        format!("-{}", s.trim_start_matches('-')).into_bytes()
                    } else if plus {
                        format!("+{}", s).into_bytes()
                    } else {
                        s.into_bytes()
                    }
                }
            }
            'x' | 'X' => {
                // gh #347: route through the BIGINT path like %d — the old
                // int_of() i64 cast raised OverflowError ("int too large
                // to convert to C long") for any int >= 2^64, breaking
                // UUID.__str__/hex ("%032x" % self.int) for every
                // 128-bit namespace UUID. CPython's %-formatting widens
                // arbitrary-precision ints: %x on negatives formats the
                // magnitude with a leading '-' sign (two's complement is
                // C's %x, never Python's).
                //
                // gh #429: %x/%X/%o accept INTEGERS only — a float raises
                // "%x format: an integer is required, not float" (probed;
                // int(x) is NOT attempted), str raises the same shape.
                // bool is an int (b'%x' % True == b'1').
                if bytes_mode && !matches!(&arg, Value::Int(_) | Value::Bool(_)) {
                    return Err(PyException::new(
                        "TypeError",
                        format!(
                            "%{} format: an integer is required, not {}",
                            conv,
                            fmt_type_name(&arg)
                        ),
                    ));
                }
                let neg = match &arg {
                    Value::Int(i) => i.is_negative(),
                    Value::Bool(b) => false,
                    other => int_of(other)? < 0,
                };
                let mag_digits = match &arg {
                    Value::Int(i) => {
                        let mag = i.abs();
                        match mag.as_big() {
                            Some(b) => b.to_str_radix(16),
                            None => {
                                let dec = mag.to_string_raw();
                                let d = dec.trim_start_matches('-');
                                match d.parse::<u128>() {
                                    Ok(v) => format!("{v:x}"),
                                    Err(_) => d.to_string(),
                                }
                            }
                        }
                    }
                    other => format!("{:x}", int_of(other)?.unsigned_abs()),
                };
                let mut s = if conv == 'x' {
                    mag_digits
                } else {
                    mag_digits.to_uppercase()
                };
                if let Some(p) = precision {
                    if s.len() < p {
                        s = format!("{}{}", "0".repeat(p - s.len()), s);
                    }
                }
                let sign = if neg {
                    "-"
                } else if plus {
                    "+"
                } else if space {
                    " "
                } else {
                    ""
                };
                let prefix = if alt {
                    if conv == 'x' {
                        "0x"
                    } else {
                        "0X"
                    }
                } else {
                    ""
                };
                format!("{}{}{}", sign, prefix, s).into_bytes()
            }
            'o' => {
                // gh #347: bigint routing like %x/%d — the old i64 cast
                // raised OverflowError for ints >= 2^64 (CPython widens).
                // gh #429: the same bytes-mode integers-only gate as %x.
                if bytes_mode && !matches!(&arg, Value::Int(_) | Value::Bool(_)) {
                    return Err(PyException::new(
                        "TypeError",
                        format!(
                            "%o format: an integer is required, not {}",
                            fmt_type_name(&arg)
                        ),
                    ));
                }
                let neg = match &arg {
                    Value::Int(i) => i.is_negative(),
                    Value::Bool(b) => false,
                    other => int_of(other)? < 0,
                };
                let mag_digits = match &arg {
                    Value::Int(i) => {
                        let mag = i.abs();
                        match mag.as_big() {
                            Some(b) => b.to_str_radix(8),
                            None => {
                                let dec = mag.to_string_raw();
                                let d = dec.trim_start_matches('-');
                                match d.parse::<u128>() {
                                    Ok(v) => format!("{v:o}"),
                                    Err(_) => d.to_string(),
                                }
                            }
                        }
                    }
                    other => format!("{:o}", int_of(other)?.unsigned_abs()),
                };
                let mut s = mag_digits;
                if let Some(p) = precision {
                    if s.len() < p {
                        s = format!("{}{}", "0".repeat(p - s.len()), s);
                    }
                }
                let sign = if neg {
                    "-"
                } else if plus {
                    "+"
                } else if space {
                    " "
                } else {
                    ""
                };
                let prefix = if alt { "0o" } else { "" };
                format!("{}{}{}", sign, prefix, s).into_bytes()
            }
            'c' if bytes_mode => {
                // gh #429 (PEP 461): %c accepts an int in range(256) or a
                // length-1 bytes-like. Errors (probed): out-of-range int →
                // OverflowError "%c arg not in range(256)"; anything else →
                // TypeError "%c requires an integer in range(256) or a single
                // byte, not X" (bytes-like named by LENGTH).
                if matches!(&arg, Value::Int(_) | Value::Bool(_)) {
                    let n = match &arg {
                        Value::Int(i) => i.to_i64(),
                        Value::Bool(_) => {
                            let t = arg.is_truthy();
                            Some(if t { 1i64 } else { 0 })
                        }
                        _ => unreachable!("arm matched"),
                    };
                    match n {
                        Some(v) if (0..=255).contains(&v) => vec![v as u8],
                        _ => {
                            return Err(PyException::new(
                                "OverflowError",
                                "%c arg not in range(256)",
                            ))
                        }
                    }
                } else {
                    // gh #429 probed: %c's bytes-like acceptance is bytes /
                    // bytearray ONLY (length-1) — a memoryview arg TypeErrors
                    // ("not memoryview"). The payload markers carry the
                    // flavor: "__ap_mv_payload__" (memoryview) is rejected.
                    if matches!(&arg, Value::Obj(o) if o.name == "__ap_mv_payload__") {
                        return Err(PyException::new(
                            "TypeError",
                            "%c requires an integer in range(256) or a single byte, not memoryview",
                        ));
                    }
                    match bytes_like_bytes(&arg)? {
                        Some(b) if b.len() == 1 => vec![b[0]],
                        Some(b) => {
                            return Err(PyException::new(
                                "TypeError",
                                format!(
                                    "%c requires an integer in range(256) or a single byte, not a bytes object of length {}",
                                    b.len()
                                ),
                            ))
                        }
                        None => {
                            return Err(PyException::new(
                                "TypeError",
                                format!(
                                    "%c requires an integer in range(256) or a single byte, not {}",
                                    fmt_type_name(&arg)
                                ),
                            ))
                        }
                    }
                }
            }
            'c' => match &arg {
                Value::Str(x) => {
                    // B2/F1: `%c` takes ONE code point — a lone surrogate
                    // counts as one (CPython: '\ud800' % () style is legal).
                    let cps = x.code_points();
                    match cps.as_slice() {
                        [cp] => {
                            let mut b = Vec::with_capacity(3);
                            crate::wtf8::push_cp(&mut b, *cp);
                            b
                        }
                        _ => return Err(PyException::new("TypeError", "%c requires int or char")),
                    }
                }
                other => {
                    let n = int_of(other)?;
                    let cp = clamp_i64_to_u32(n);
                    // Surrogates are VALID `%c` arguments in CPython
                    // (0xD800 <= cp <= 0xDFFF => a lone surrogate).
                    if cp > 0x10FFFF {
                        return Err(PyException::new(
                            "OverflowError",
                            "%c arg not in range(0x110000)",
                        ));
                    }
                    let mut b = Vec::with_capacity(4);
                    crate::wtf8::push_cp(&mut b, cp);
                    b
                }
            },
            '%' => vec![b'%'],
            other => {
                let idx = cps.len() - 1 - chars.clone().count();
                return Err(PyException::new(
                    "ValueError",
                    format!(
                        "unsupported format character '{}' (0x{:x}) at index {}",
                        other, other as u32, idx
                    ),
                ));
            }
        };
        // width padding (width counts CODE POINTS — a lone surrogate is one)
        let padded: Vec<u8> = match width {
            Some(w) if crate::wtf8::cp_len(&rendered) < w => {
                let pad_n = w - crate::wtf8::cp_len(&rendered);
                if left_align {
                    let mut b = rendered.clone();
                    b.extend(std::iter::repeat(b' ').take(pad_n));
                    b
                } else if zero_pad
                    && matches!(
                        conv,
                        'd' | 'i' | 'u' | 'f' | 'F' | 'e' | 'E' | 'g' | 'G' | 'x' | 'X' | 'o'
                    )
                {
                    // zero-padding goes after the sign AND the 0x/0X/0o
                    // alternate prefix (gh #429 probed: b'%#010x' % 255 is
                    // b'0x000000ff' — the prefix leads the zeros).
                    let mut b: Vec<u8> = Vec::with_capacity(rendered.len() + pad_n);
                    let mut rest = &rendered[..];
                    if matches!(rest.first(), Some(b'-') | Some(b'+') | Some(b' ')) {
                        b.push(rest[0]);
                        rest = &rest[1..];
                    }
                    if alt
                        && rest.len() >= 2
                        && rest[0] == b'0'
                        && (rest[1] == b'x' || rest[1] == b'X' || rest[1] == b'o')
                    {
                        b.extend_from_slice(&rest[..2]);
                        rest = &rest[2..];
                    }
                    b.extend(std::iter::repeat(b'0').take(pad_n));
                    b.extend_from_slice(rest);
                    b
                } else {
                    let mut b: Vec<u8> = Vec::with_capacity(rendered.len() + pad_n);
                    b.extend(std::iter::repeat(b' ').take(pad_n));
                    b.extend_from_slice(&rendered);
                    b
                }
            }
            _ => rendered,
        };
        out.extend_from_slice(&padded);
    }
    // Mapping form consumes the dict as a whole (arg_i stays 0).
    if mapping.is_none() && arg_i < args.len() {
        // gh #429: the tail is per-side ("...during bytes formatting" in
        // bytes mode — probed byte-exact).
        let tail = if bytes_mode {
            "not all arguments converted during bytes formatting"
        } else {
            "not all arguments converted during string formatting"
        };
        return Err(PyException::new("TypeError", tail));
    }
    if bytes_mode {
        // gh #429 (PEP 461): the bytes-mode result is bytes — the rendered
        // body is already a byte buffer (repr/%c/%d bodies are ASCII; %s/%b
        // bodies are the arg's raw bytes; literal text copied through).
        return Ok(Value::Bytes(Gc::new(out)));
    }
    // B2/F1: `from_wtf8` re-classifies surrogate-free payloads into the
    // Ascii/Unicode arms, so every existing consumer path is unchanged.
    Ok(Value::Str(crate::PyString::from_wtf8(out)))
}
/// B2/F1 (issue #48): the first `n` CODE POINTS of a WTF-8 payload.
///
/// `str::chars().take(n)` cannot be used: a lone surrogate is one code point
/// spread over three bytes, and a `char` can never hold it. ASCII and valid
/// UTF-8 keep the exact `char_indices` boundary; a surrogate payload walks
/// the WTF-8 decoder.
fn truncate_cps(b: &[u8], n: usize) -> &[u8] {
    if let Ok(s) = std::str::from_utf8(b) {
        return match s.char_indices().nth(n) {
            Some((i, _)) => &b[..i],
            None => b,
        };
    }
    let mut i = 0usize;
    let mut k = 0usize;
    while k < n {
        match crate::wtf8::decode_at(b, i) {
            Some((_, len)) => {
                i += len;
                k += 1;
            }
            None => return b,
        }
    }
    &b[..i]
}

fn fix_exp_notation(s: &str) -> String {
    // Rust: 1e3 → CPython: 1e+03
    if let Some(pos) = s.find(['e', 'E']) {
        let (mantissa, exp) = s.split_at(pos);
        let exp = &exp[1..];
        let (sign, digits) = match exp.strip_prefix('-') {
            Some(d) => ("-", d),
            None => ("+", exp.strip_prefix('+').unwrap_or(exp)),
        };
        let digits = if digits.len() < 2 {
            format!("0{}", digits)
        } else {
            digits.to_string()
        };
        format!("{}e{}{}", mantissa, sign, digits)
    } else {
        s.to_string()
    }
}

fn trim_g_trailing(f: f64, s: &str, precision: usize) -> String {
    // %g drops trailing zeros and switches to exponent when exp < -4 or >= p
    let keep_exp = {
        let exp = if f == 0.0 {
            0
        } else {
            f.abs().log10().floor() as i32
        };
        exp < -4 || exp >= precision as i32
    };
    if keep_exp {
        // CPython %g in exponent form: strip trailing zeros from the
        // mantissa (keep at least one digit), keep the exponent as-is.
        if let Some((mant, exp)) = s.split_once(['e', 'E']) {
            let t = if mant.contains('.') {
                mant.trim_end_matches('0').trim_end_matches('.')
            } else {
                mant
            };
            let t = if t.is_empty() { "0" } else { t };
            return format!("{}e{}", t, exp);
        }
        return s.to_string();
    }
    if s.contains(['e', 'E']) {
        // convert exponent form back to decimal for small ranges
        let f2: f64 = s.parse().unwrap_or(f);
        return format!("{}", f2);
    }
    if s.contains('.') {
        let t = s.trim_end_matches('0').trim_end_matches('.');
        t.to_string()
    } else {
        s.to_string()
    }
}

fn int_of(v: &Value) -> Result<i64, PyException> {
    match v {
        Value::Int(i) => i
            .to_i64()
            .ok_or_else(|| PyException::new("OverflowError", "int too large to convert to C long")),
        Value::Bool(b) => Ok(if *b { 1 } else { 0 }),
        Value::Float(f) => Ok(*f as i64),
        // gh #338 deep band: an int-SUBCLASS instance (the vendored
        // AddressFamily/SocketKind IntEnum mints carry the payload under
        // __ap_int__) formats through its payload — CPython's %d calls
        // int(x) which unwraps the subclass. %d on a plain non-number
        // object still TypeErrors ("a real number is required").
        Value::Obj(o) => {
            let stored = {
                let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                match a.get(&Value::Str(crate::PyString::new("__ap_int__"))) {
                    Some(v) => v.clone(),
                    None => Value::None,
                }
            };
            match stored {
                Value::Int(n) => n.to_i64().ok_or_else(|| {
                    PyException::new("OverflowError", "int too large to convert to C long")
                }),
                _ => Err(PyException::new(
                    "TypeError",
                    format!(
                        "%d format: a real number is required, not {}",
                        v.type_name()
                    ),
                )),
            }
        }
        other => Err(PyException::new(
            "TypeError",
            format!(
                "%d format: a real number is required, not {}",
                other.type_name()
            ),
        )),
    }
}

/// Arbitrary-precision int view for %x/%X/%o/%d (CPython formats Python ints
/// of ANY size — gh #322: "%032x" % uuid.int raised OverflowError because the
/// i64 path rejected 128-bit values). Returns (negative, magnitude decimal
/// string).
fn big_int_of(v: &Value) -> Result<(bool, String), PyException> {
    match v {
        Value::Int(i) => {
            let neg = i.is_negative();
            let mag = match i.as_big() {
                Some(b) => {
                    let s = b.to_string();
                    match s.strip_prefix('-') {
                        Some(m) => m.to_string(),
                        None => s,
                    }
                }
                None => {
                    let n = i.to_i64().unwrap_or(0);
                    n.unsigned_abs().to_string()
                }
            };
            Ok((neg, mag))
        }
        // gh #338 deep band: an int-SUBCLASS instance (the vendored
        // AddressFamily/SocketKind IntEnum members carry their numeric
        // payload under __ap_int__) formats through the payload — CPython's
        // %d/%x/%o call int(x), which unwraps the subclass.
        Value::Obj(o) => {
            let stored = {
                let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                match a.get(&Value::Str(crate::PyString::new("__ap_int__"))) {
                    Some(v) => v.clone(),
                    None => Value::None,
                }
            };
            match stored {
                Value::Int(n) => {
                    let neg = n.is_negative();
                    let mag = match n.as_big() {
                        Some(b) => b.to_string(),
                        None => n.to_i64().unwrap_or(0).unsigned_abs().to_string(),
                    };
                    Ok((neg, mag))
                }
                _ => Err(PyException::new(
                    "TypeError",
                    format!(
                        "%d format: a real number is required, not {}",
                        v.type_name()
                    ),
                )),
            }
        }
        Value::Bool(b) => Ok((false, if *b { "1" } else { "0" }.to_string())),
        Value::Float(f) => Ok((*f < 0.0, (*f as i64).unsigned_abs().to_string())),
        other => Err(PyException::new(
            "TypeError",
            format!(
                "%d format: a real number is required, not {}",
                other.type_name()
            ),
        )),
    }
}

fn clamp_i64_to_u32(n: i64) -> u32 {
    if n < 0 {
        0
    } else {
        (n as u64).min(0x10FFFF) as u32
    }
}

fn float_of(v: &Value) -> Result<f64, PyException> {
    // gh #429 probed (CPython 3.14.7, Objects/bytesobject.c get_float via
    // PyNumber_Float): a str arg raises "float argument required, not str";
    // an int TOO BIG for a float ALSO collapses to TypeError "float argument
    // required, not int" (the conversion failure is re-reported by the
    // %-formatter with the argument-required text). Both sides of the
    // shared formatter (str % and bytes %) use CPython's shared
    // formatfloat code, so the text is identical for str %.
    match v {
        Value::Float(f) => Ok(*f),
        Value::Int(i) => i.to_i64().map(|n| n as f64).ok_or_else(|| {
            PyException::new(
                "TypeError",
                format!("float argument required, not {}", v.type_name()),
            )
        }),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        other => Err(PyException::new(
            "TypeError",
            format!("float argument required, not {}", other.type_name()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{bytes_repr, str_repr};

    #[test]
    fn str_quote_selection() {
        // All probed against python3.14 3.14.7.
        assert_eq!(str_repr("it's"), "\"it's\"");
        assert_eq!(str_repr("say \"hi\""), "'say \"hi\"'");
        assert_eq!(str_repr("both ' and \""), "'both \\' and \"'");
        assert_eq!(str_repr(""), "''");
        assert_eq!(str_repr("café 中"), "'café 中'");
        assert_eq!(str_repr("\u{1F600}"), "'😀'");
    }

    #[test]
    fn str_escapes() {
        assert_eq!(str_repr("\t\n\x00\x07\r"), "'\\t\\n\\x00\\x07\\r'");
        assert_eq!(str_repr("\\"), "'\\\\'");
        assert_eq!(str_repr("\x7f"), "'\\x7f'");
        assert_eq!(str_repr("a\x1b[0m"), "'a\\x1b[0m'");
        assert_eq!(str_repr("\n'"), "\"\\n'\"");
        assert_eq!(str_repr("\"'"), "'\"\\''");
    }

    #[test]
    fn bytes_repr_cases() {
        assert_eq!(bytes_repr(b"caf\xc3\xa9"), "b'caf\\xc3\\xa9'");
        assert_eq!(bytes_repr(b"\x00abc'\"\\"), "b'\\x00abc\\'\"\\\\'");
        assert_eq!(bytes_repr(b"Hi"), "b'Hi'");
        assert_eq!(bytes_repr(b"a\x7f"), "b'a\\x7f'");
    }
}

/// Cf (format) code points — NOT printable per unicodedata.is_printable
/// (UCD 16.0.0 set; repr escapes them like CPython).
fn is_cf_format(cp: u32) -> bool {
    matches!(
        cp,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

// ===========================================================================
// gh #429: bytes %-formatting (PEP 461) — `b"fmt" % args`, byte-exact vs
// CPython 3.14 (all behaviors below probed against /opt/homebrew
// python3.14 3.14.7).
//
// CPython's `bytes.__mod__` (Objects/bytesobject.c, formatobj →
// _PyBytes_FormatEx): the conversion set is %b %s(=%b) %r %a %d %i %u %x %X
// %o %c %% — %b/%s accept a bytes-like (bytes / bytearray / memoryview /
// the gh #249 __ap_bytes__ payload) or an object with __bytes__; %d/%i/%u
// accept __index__-able ints (error band '%x format: an integer is required,
// not str'-shaped, from the gh #322/%x big-int path widened to bytes);
// %r/%a are str/repr-rendered then ASCII-encoded (surrogates → \ud800
// escapes); %c takes int 0..256 or a single byte. Width/precision/flags
// ride the SAME machinery as str's % (percent_format): mapping keys
// %(name)s with bytes keys (a str key raises KeyError b'k'), lazy
// per-conversion fetch (gh #419), * width/precision, and the trailing-arg
// check reports 'not all arguments converted during bytes formatting'.
// ===========================================================================

/// PEP 461 `bytes.__mod__`. `bytes_like_of` carries the __bytes__-dunder
/// dispatch (Option return => the interpreter hook is installed; Err =>
/// CPython's exact TypeError band).
pub fn bytes_percent_format(fmt: &[u8], args: &[Value]) -> Result<Value, PyException> {
    // Mapping form: the KEY is bytes ('%(k)s' % {b'k': ...}); CPython
    // KeyError-s a str key as b'k' (the repr band of the missing bytes key).
    let mapping: Option<crate::dict::PyDict> = match args {
        [Value::Dict(d)] => Some((**d).clone()),
        _ => None,
    };
    let mut out: Vec<u8> = Vec::new();
    let mut arg_i = 0usize;
    // gh #419 lazy fetch — bytes' exhausted-slot band differs from str's
    // ONLY in the trailing-args check (below); the not-enough text is the
    // shared CPython formula (probed: b'%b' % () -> TypeError 'not enough
    // arguments for format string').
    let mut fetch_arg = |arg_i: &mut usize| -> Result<Value, PyException> {
        if *arg_i >= args.len() {
            return Err(PyException::new(
                "TypeError",
                "not enough arguments for format string",
            ));
        }
        let a = args[*arg_i].clone();
        *arg_i += 1;
        Ok(a)
    };
    let mut chars = fmt.iter().copied().peekable();
    while let Some(c) = chars.next() {
        if c != b'%' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&b'%') {
            chars.next();
            out.push(b'%');
            continue;
        }
        let mut left_align = false;
        let mut plus = false;
        let mut space = false;
        let mut zero_pad = false;
        let mut alt = false;
        // Mapping-key form FIRST (CPython's grammar: %(key) before flags).
        let mut mapping_key: Option<Vec<u8>> = None;
        if chars.peek() == Some(&b'(') {
            chars.next();
            let mut key = Vec::new();
            // An unterminated %(name — CPython ValueError 'incomplete format key'.
            let mut closed = false;
            for ch in chars.by_ref() {
                if ch == b')' {
                    closed = true;
                    break;
                }
                key.push(ch);
            }
            if !closed {
                return Err(PyException::new("ValueError", "incomplete format key"));
            }
            if mapping.is_none() {
                return Err(PyException::new("TypeError", "format requires a mapping"));
            }
            mapping_key = Some(key);
        }
        loop {
            match chars.peek().copied() {
                Some(b'-') => {
                    left_align = true;
                    chars.next();
                }
                Some(b'+') => {
                    plus = true;
                    chars.next();
                }
                Some(b' ') => {
                    space = true;
                    chars.next();
                }
                Some(b'0') => {
                    zero_pad = true;
                    chars.next();
                }
                Some(b'#') => {
                    alt = true;
                    chars.next();
                }
                _ => break,
            }
        }
        // width: literal digits or `*` (next arg / keyed value).
        let mut width: Option<usize> = None;
        if chars.peek() == Some(&b'*') {
            chars.next();
            let wv = if let Some(key) = &mapping_key {
                let d = mapping.as_ref().expect("mapping checked at key parse");
                match d.get(&Value::Bytes(Gc::new(key.clone()))) {
                    Some(v) => v,
                    None => {
                        return Err(PyException::new("KeyError", bytes_repr(key)));
                    }
                }
            } else {
                fetch_arg(&mut arg_i)?
            };
            let w = match &wv {
                Value::Bool(b) => i64::from(*b),
                Value::Int(n) => match n.to_i64() {
                    Some(x) => x,
                    None => return Err(PyException::new("TypeError", "* wants int")),
                },
                _ => return Err(PyException::new("TypeError", "* wants int")),
            };
            if w < 0 {
                left_align = true;
                width = Some((-w) as usize);
            } else {
                width = Some(w as usize);
            }
        } else {
            while let Some(d) = chars.peek().and_then(|b| (*b as char).to_digit(10)) {
                width = Some(width.unwrap_or(0) * 10 + d as usize);
                chars.next();
            }
        }
        // precision: literal digits or `*`.
        let mut precision: Option<usize> = None;
        if chars.peek() == Some(&b'.') {
            chars.next();
            if chars.peek() == Some(&b'*') {
                chars.next();
                let pv = if let Some(key) = &mapping_key {
                    let d = mapping.as_ref().expect("mapping checked at key parse");
                    match d.get(&Value::Bytes(Gc::new(key.clone()))) {
                        Some(v) => v,
                        None => {
                            return Err(PyException::new("KeyError", bytes_repr(key)));
                        }
                    }
                } else {
                    fetch_arg(&mut arg_i)?
                };
                let p = match &pv {
                    Value::Bool(b) => i64::from(*b),
                    Value::Int(n) => match n.to_i64() {
                        Some(x) => x,
                        None => return Err(PyException::new("TypeError", "* wants int")),
                    },
                    _ => return Err(PyException::new("TypeError", "* wants int")),
                };
                if p < 0 {
                    precision = Some(0);
                } else {
                    precision = Some(p as usize);
                }
            } else {
                let mut p = 0usize;
                while let Some(d) = chars.peek().and_then(|b| (*b as char).to_digit(10)) {
                    p = p * 10 + d as usize;
                    chars.next();
                }
                precision = Some(p);
            }
        }
        // length modifiers (h/l/L) accepted and ignored (shared grammar).
        while matches!(chars.peek().copied(), Some(b'h') | Some(b'l') | Some(b'L')) {
            chars.next();
        }
        let conv = match chars.next() {
            Some(c) => c,
            None => return Err(PyException::new("ValueError", "incomplete format")),
        };
        let arg = if let Some(key) = &mapping_key {
            let d = mapping.as_ref().expect("mapping checked at key parse");
            match d.get(&Value::Bytes(Gc::new(key.clone()))) {
                Some(v) => v,
                None => return Err(PyException::new("KeyError", bytes_repr(key))),
            }
        } else {
            fetch_arg(&mut arg_i)?
        };
        let rendered: Vec<u8> = match conv {
            b'b' | b's' => {
                let mut b = bytes_like_of(&arg)?;
                // CPython %b precision truncates to the first p BYTES
                // (probed 3.14.7: b'%.2b' % b'hello' -> b'he').
                if let Some(p) = precision {
                    b.truncate(p);
                }
                b
            }
            b'r' | b'a' => {
                let s = bytes_repr_arg(&arg, conv as char)?;
                match precision {
                    Some(p) => truncate_cps(s.as_bytes(), p).to_vec(),
                    None => s.into_bytes(),
                }
            }
            b'd' | b'i' | b'u' => {
                let (neg, digits_raw) = bytes_int_of(&arg, conv as char)?;
                let digits = match precision {
                    Some(p) if digits_raw.len() < p => {
                        format!("{}{}", "0".repeat(p - digits_raw.len()), digits_raw)
                    }
                    _ => digits_raw,
                };
                let sign = if neg {
                    "-"
                } else if plus {
                    "+"
                } else if space {
                    " "
                } else {
                    ""
                };
                format!("{}{}", sign, digits).into_bytes()
            }
            b'x' | b'X' | b'o' => {
                let (neg, mag) = bytes_int_radix_mag(&arg, conv as char)?;
                let mut s = if conv == b'x' {
                    mag
                } else if conv == b'X' {
                    mag.to_uppercase()
                } else {
                    mag
                };
                if let Some(p) = precision {
                    if s.len() < p {
                        s = format!("{}{}", "0".repeat(p - s.len()), s);
                    }
                }
                let sign = if neg {
                    "-"
                } else if plus {
                    "+"
                } else {
                    ""
                };
                let prefix = match (conv, alt) {
                    (b'x', true) => "0x",
                    (b'X', true) => "0X",
                    (b'o', true) => "0o",
                    _ => "",
                };
                format!("{}{}{}", sign, prefix, s).into_bytes()
            }
            b'c' => match &arg {
                Value::Int(n) => {
                    let v = n
                        .to_i64()
                        .ok_or_else(|| PyException::new("OverflowError", "%c arg not in range(256)"))?;
                    if !(0..=255).contains(&v) {
                        return Err(PyException::new(
                            "OverflowError",
                            "%c arg not in range(256)",
                        ));
                    }
                    vec![v as u8]
                }
                Value::Bool(b) => vec![u8::from(*b)],
                Value::Bytes(b) => match b.as_ref()[..] {
                    [one] => vec![one],
                    _ => {
                        return Err(PyException::new(
                            "TypeError",
                            format!(
                                "%c requires an integer in range(256) or a single byte, not a bytes object of length {}",
                                b.len()
                            ),
                        ))
                    }
                },
                Value::Obj(o) if is_bytearray(o) => match bytearray_buf(o).as_slice() {
                    [one] => vec![*one],
                    buf => {
                        let n = buf.len();
                        return Err(PyException::new(
                            "TypeError",
                            format!(
                                "%c requires an integer in range(256) or a single byte, not a bytearray object of length {}",
                                n
                            ),
                        ));
                    }
                },
                Value::Obj(o)
                    if o.kind == crate::object::ObjKind::Opaque && o.name == "memoryview" =>
                {
                    match bytearray_like_buf(o).unwrap_or_default().as_slice() {
                        [one] => vec![*one],
                        buf => {
                            let n = buf.len();
                            return Err(PyException::new(
                                "TypeError",
                                format!(
                                    "%c requires an integer in range(256) or a single byte, not a memoryview object of length {}",
                                    n
                                ),
                            ));
                        }
                    }
                }
                other => {
                    return Err(PyException::new(
                        "TypeError",
                        format!(
                            "%c requires an integer in range(256) or a single byte, not {}",
                            other.type_name()
                        ),
                    ))
                }
            },
            b'%' => vec![b'%'],
            other => {
                // CPython: index of the conversion char in the FORMAT bytes.
                let idx = fmt.len() - 1 - chars.len();
                return Err(PyException::new(
                    "ValueError",
                    format!(
                        "unsupported format character '{}' (0x{:x}) at index {}",
                        other as char, other, idx
                    ),
                ));
            }
        };
        // Width padding: bytes-formatting counts BYTES (no code-point
        // arithmetic — the payload is raw bytes end to end).
        let padded: Vec<u8> = match width {
            Some(w) if rendered.len() < w => {
                let pad_n = w - rendered.len();
                if left_align {
                    let mut b = rendered.clone();
                    b.extend(std::iter::repeat(b' ').take(pad_n));
                    b
                } else if zero_pad
                    && matches!(
                        conv,
                        b'b' | b's' | b'r' | b'a' | b'd' | b'i' | b'u' | b'x' | b'X' | b'o'
                    )
                {
                    let mut b: Vec<u8> = Vec::with_capacity(rendered.len() + pad_n);
                    if matches!(rendered.first(), Some(b'-') | Some(b'+')) {
                        b.push(rendered[0]);
                        b.extend(std::iter::repeat(b'0').take(pad_n));
                        b.extend_from_slice(&rendered[1..]);
                    } else if alt
                        && (conv == b'x' || conv == b'X' || conv == b'o')
                        && rendered.len() >= 2
                    {
                        // %#08x -> 0x0000ff: prefix, then the zero fill,
                        // then the digits (probed CPython shape).
                        b.extend_from_slice(&rendered[..2]);
                        b.extend(std::iter::repeat(b'0').take(pad_n));
                        b.extend_from_slice(&rendered[2..]);
                    } else {
                        b.extend(std::iter::repeat(b'0').take(pad_n));
                        b.extend_from_slice(&rendered);
                    }
                    b
                } else {
                    let mut b: Vec<u8> = Vec::with_capacity(rendered.len() + pad_n);
                    b.extend(std::iter::repeat(b' ').take(pad_n));
                    b.extend_from_slice(&rendered);
                    b
                }
            }
            _ => rendered,
        };
        out.extend_from_slice(&padded);
    }
    // Mapping form consumes the dict as a whole (arg_i stays 0).
    if mapping.is_none() && arg_i < args.len() {
        return Err(PyException::new(
            "TypeError",
            "not all arguments converted during bytes formatting",
        ));
    }
    Ok(Value::Bytes(Gc::new(out)))
}

// ---------------------------------------------------------------------------
// Interpreter hooks (gc_gate seam pattern): ap-run installs these at entry.
// With none installed (pure value-layer tests), user-class dunder dispatch
// is inert — builtins still format.
// ---------------------------------------------------------------------------

/// Resolve a bytes-like payload: Ok(Some(bytes)) when the VALUE is one,
/// Ok(None) when it definitively is not, Err(TypeError) for the
/// dunder-dispatch band (__bytes__ present / wrong return / iterable
/// fallback) — the hook lets ap-run consult the class MRO (ap-obj cannot:
/// classes lives in ap-run).
pub(crate) static BYTES_LIKE_HOOK: std::sync::OnceLock<
    fn(&Value) -> Result<Option<Vec<u8>>, PyException>,
> = std::sync::OnceLock::new();

pub fn set_bytes_like_hook(f: fn(&Value) -> Result<Option<Vec<u8>>, PyException>) {
    let _ = BYTES_LIKE_HOOK.set(f);
}

/// ASCII-encode a repr result (PEP 461 %a / encode for %r) — installed by
/// ap-run (the real ascii() lives in builtins.rs). None when no hook: the
/// value-layer fallback treats the repr as ASCII-clean.
pub(crate) static ASCII_REPR_HOOK: std::sync::OnceLock<fn(&Value) -> Result<String, PyException>> =
    std::sync::OnceLock::new();

pub fn set_ascii_repr_hook(f: fn(&Value) -> Result<String, PyException>) {
    let _ = ASCII_REPR_HOOK.set(f);
}

/// The __index__ dispatch for %d/%x/%o — an instance with __index__
/// formats through it; Err carries CPython's '%x format: an integer is
/// required, not str' band for non-indexable arguments.
pub(crate) static INDEX_HOOK: std::sync::OnceLock<fn(&Value, char) -> Result<Int, PyException>> =
    std::sync::OnceLock::new();

pub fn set_index_hook(f: fn(&Value, char) -> Result<Int, PyException>) {
    let _ = INDEX_HOOK.set(f);
}

/// %b/%s bytes-like resolution (builtins first — bytes/bytearray/memoryview
/// / bytes-derived payloads — then the installed __bytes__ dispatch).
fn bytes_like_of(v: &Value) -> Result<Vec<u8>, PyException> {
    match v {
        Value::Bytes(b) => Ok(b.as_ref().clone()),
        Value::Obj(o) if is_bytearray(o) => Ok(bytearray_buf(o)),
        Value::Obj(o)
            if o.kind == crate::object::ObjKind::Opaque && o.name == "memoryview" =>
        {
            match bytearray_like_buf(o) {
                Some(b) => Ok(b),
                None => Err(PyException::new(
                    "TypeError",
                    "%b requires a bytes-like object, or an object that implements __bytes__, not 'memoryview'",
                )),
            }
        }
        other => {
            // CPython's %b band names the RECEIVER's CLASS (probed 3.14.7:
            // "... not 'Plain'" for a dunder-less instance).
            let tn = match v {
                Value::Obj(o) => o.name.clone(),
                _ => v.type_name().to_string(),
            };
            match BYTES_LIKE_HOOK.get() {
                Some(f) => match f(other)? {
                    Some(b) => Ok(b),
                    None => Err(PyException::new(
                        "TypeError",
                        format!(
                            "%b requires a bytes-like object, or an object that implements __bytes__, not '{}'",
                            tn
                        ),
                    )),
                },
                None => Err(PyException::new(
                    "TypeError",
                    format!(
                        "%b requires a bytes-like object, or an object that implements __bytes__, not '{}'",
                        tn
                    ),
                )),
            }
        }
    }
}

/// %d/%i/%u: CPython's %d band calls the int()-family conversion (a float
/// truncates — probed 3.14.7: b'%d' % 1.5 -> b'1'; big floats too) and
/// other types land in the '%d format: a real number is required, not X'
/// band. __index__-able instances ride the hook; big ints keep full
/// precision (gh #322 band: no C-long clamp).
fn bytes_int_of(v: &Value, conv: char) -> Result<(bool, String), PyException> {
    let n = match v {
        Value::Int(i) => i.clone(),
        Value::Bool(b) => Int::from_i64(i64::from(*b)),
        // CPython %d/%i/%u on a non-int calls int()-family conversion: a
        // FLOAT truncates (probed 3.14.7: b'%d' % 1.5 -> b'1'), anything
        // else lands in the real-number band.
        Value::Float(f) => Int::from_i64(*f as i64),
        other => match INDEX_HOOK.get() {
            Some(f) => match f(other, conv) {
                Ok(n) => n,
                Err(e) => {
                    // The hook's miss text is the %x-shaped 'an integer is
                    // required' band; %d re-maps to the real-number text.
                    return Err(PyException::new(
                        e.class.clone(),
                        format!(
                            "%{} format: a real number is required, not {}",
                            conv,
                            match other {
                                Value::Obj(o) => o.name.clone(),
                                _ => other.type_name().to_string(),
                            }
                        ),
                    ));
                }
            },
            None => {
                return Err(PyException::new(
                    "TypeError",
                    format!(
                        "%{} format: a real number is required, not {}",
                        conv,
                        other.type_name()
                    ),
                ))
            }
        },
    };
    let neg = n.is_negative();
    let mag = match n.as_big() {
        Some(b) => {
            let s = b.to_string();
            match s.strip_prefix('-') {
                Some(m) => m.to_string(),
                None => s,
            }
        }
        None => n.to_i64().unwrap_or(0).unsigned_abs().to_string(),
    };
    Ok((neg, mag))
}

/// %x/%X/%o: magnitude in the target radix (same big-int band as %d).
fn bytes_int_radix_mag(v: &Value, conv: char) -> Result<(bool, String), PyException> {
    let n = match v {
        Value::Int(i) => i.clone(),
        Value::Bool(b) => Int::from_i64(i64::from(*b)),
        other => match INDEX_HOOK.get() {
            Some(f) => f(other, conv)?,
            None => {
                return Err(PyException::new(
                    "TypeError",
                    format!(
                        "%{} format: an integer is required, not {}",
                        conv,
                        other.type_name()
                    ),
                ))
            }
        },
    };
    let neg = n.is_negative();
    let mag = match n.abs().as_big() {
        Some(b) => b.to_str_radix(if conv == 'o' { 8 } else { 16 }),
        None => {
            let d = n.to_i64().unwrap_or(0).unsigned_abs();
            if conv == 'o' {
                format!("{d:o}")
            } else {
                format!("{d:x}")
            }
        }
    };
    Ok((neg, mag))
}

/// %r: repr — %a routes through the installed ascii() hook when present
/// (CPython %a IS ascii(obj)); the value-layer fallback uses plain repr.
fn bytes_repr_arg(v: &Value, conv: char) -> Result<String, PyException> {
    if conv == 'a' {
        if let Some(f) = ASCII_REPR_HOOK.get() {
            return f(v);
        }
    }
    crate::ops::repr(v)
}
