//! struct (04.01): minimal surface for pure-python third-party imports.
//!
//! six.py needs `struct.Struct(">B").pack(n)` at module scope (its `int2byte`).
//! `struct` itself was OUT-of-v1 (S-05 family); this shim serves exactly the
//! third-party import gate and FAILS LOUD (NotImplementedError naming the gap)
//! beyond the fixed-width scalar formats. Wire formats: big-endian default
//! (`>`/`!`/`@`/`=`), `<` little-endian; scalars b/B/h/H/i/I/l/L/q/Q/?/x.

use ap_obj::dict::PyDict;
use ap_obj::int::Gc;
use ap_obj::value::{PyString, Tuple, Value};

use crate::builtins_modules::{finish, marker, new_module, ns_const, raise, s};
/// gh #316: CPython 3.14.7 struct.__doc__ (byte-exact module docstring).
const STRUCT_DOC: &str = "Functions to convert between Python values and C structs.
Python bytes objects are used to hold the data representing the C struct.
The format string (explained below) describes the layout of data
in the C struct.

The optional first format char indicates byte order, size and alignment:
  @: native order, size & alignment (default)
  =: native order, std. size & alignment
  <: little-endian, std. size & alignment
  >: big-endian, std. size & alignment
  !: same as >

The remaining characters indicate types of args and must match exactly;
these can be preceded by a decimal repeat count:
  x: pad byte (no data); c: char; b: signed byte; B: unsigned byte;
  ?: _Bool; h: short; H: unsigned short; i: int; I: unsigned int;
  l: long; L: unsigned long; q: long long; Q: unsigned long long;
  f: float; d: double; e: half-float;
  F: float complex; D: double complex.
Special cases (preceding decimal count indicates length):
  s: byte string (array of char); p: Pascal string (with count byte).
Special cases (only available in native format):
  n: ssize_t; N: size_t;
  P: an integer type that is wide enough to hold a pointer.
Whitespace between formats is ignored.

The variable struct.error is an exception raised on errors.
";

pub(crate) fn build_struct(_i: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("struct");
    // gh #316 face: the C-module functions are builtin_function_or_method
    // faces (cfn markers); __all__ + __doc__ carry CPython's byte-exact
    // module identity surface.
    ns_const(&ns, "__doc__", s(STRUCT_DOC));
    let _ = ns.set(
        s("__all__"),
        Value::List(ap_obj::value::PyList::from_vec(vec![
            s("calcsize"),
            s("pack"),
            s("pack_into"),
            s("unpack"),
            s("unpack_from"),
            s("iter_unpack"),
            s("Struct"),
            s("error"),
        ])),
    );
    for n in [
        "pack",
        "unpack",
        "calcsize",
        "pack_into",
        "unpack_from",
        "iter_unpack",
    ] {
        crate::builtins_modules::cfn_ext(&ns, "struct", "_struct", n);
    }
    // gh #316: struct._clearcache (CPython 3.14 face) — accept-and-discard
    // (the v0 codecs have no internal cache to clear).
    crate::builtins_modules::cfn_ext(&ns, "struct", "_struct", "_clearcache");
    {
        let st = marker("struct.Struct");
        // gh #316 class face: __module__ == "_struct" (CPython), __qualname__
        // == "Struct"; type()/repr faces live in builtin_type/object.rs.
        if let Value::Obj(o) = &st {
            let _ = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(Value::Str(PyString::new("__module__")), s("_struct"));
        }
        let _ = ns.set(s("Struct"), st);
    }
    let _ = ns.set(
        s("error"),
        // gh #204 sibling: bind the EAGER-registered real exception class
        // payload (install_exception_classes mints it ⊂ Exception with
        // __module__ == "struct"). The old interned name-Type carried no
        // payload — calling struct.error(...) raised NameError 'error' and
        // except struct.error fell to dotted-name matching.
        crate::builtins_modules::current_interp()
            .and_then(|interp| crate::classes::exc_class_value(&interp, "struct.error"))
            .unwrap_or_else(|| crate::builtins_modules::interned_type_pub("struct.error")),
    );
    finish(m, ns)
}

/// Entry from call_native("struct", ...) AND from the module markers.
pub(crate) fn call_struct(name: &str, args: &[Value]) -> Option<crate::builtins_modules::BResult> {
    // gh #316: _clearcache takes no args and clears nothing in the v0
    // engine — handle before the fmt-arg coercion.
    if name.rsplit('.').next() == Some("_clearcache") {
        return Some(Ok(Value::None));
    }
    // Module-level functions take fmt first; instance methods carry the
    // Opaque self (attrs `<fmt>`) first.
    let (fmt, rest): (String, &[Value]) = match args.first() {
        Some(Value::Obj(o)) if o.name == "struct.Struct" => {
            let f = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&s("<fmt>"))
                .and_then(|v| match v {
                    Value::Str(x) => Some(x.as_str().to_string()),
                    _ => None,
                });
            match f {
                Some(f) => (f, &args[1..]),
                None => return None,
            }
        }
        Some(Value::Str(f)) => (f.as_str().to_string(), &args[1..]),
        // T1-d (zipfile): formats are bytes literals (b"<4s4H2LH").
        Some(Value::Bytes(b)) => match std::str::from_utf8(b) {
            Ok(fs) => (fs.to_string(), &args[1..]),
            Err(_) => return None,
        },
        // Issue #4 (umbrella): a non-format first arg is CPython's
        // TypeError (the old None fall-through surfaced as a bogus
        // "struct.calcsize is not defined" NameError).
        other => {
            let tn = other
                .map(|v| v.type_name().to_string())
                .unwrap_or_else(|| "NoneType".to_string());
            return Some(Err(raise(
                "TypeError",
                format!("Struct() argument 1 must be a str or bytes object, not {tn}"),
            )));
        }
    };
    let name = name.rsplit('.').next().unwrap_or(name); // Struct.<op> markers
    if !matches!(
        name,
        "calcsize" | "pack" | "unpack" | "pack_into" | "unpack_from" | "iter_unpack"
    ) {
        // gh #316: _clearcache is accept-and-discard (no internal format
        // cache in the v0 engine).
        if name == "_clearcache" {
            return Some(Ok(Value::None));
        }
        return None;
    }
    let r: crate::builtins_modules::BResult = (|| -> crate::builtins_modules::BResult {
        match name {
            "calcsize" => calcsize(&fmt),
            "pack" => pack(&fmt, rest),
            "unpack" => unpack(&fmt, rest),
            // s036: pack_into(fmt, buffer, offset, *vals) — pack then write
            // at offset (buffer must be a bytearray-sized list-backed obj).
            "pack_into" => {
                let buf = rest
                    .first()
                    .ok_or_else(|| raise("TypeError", "pack_into needs a buffer"))?;
                // 02.08 (s036) fix: layout is pack_into(fmt, buf, offset,
                // *vals) — offset is rest[1] (the old rest[2] read the
                // FIRST VALUE as the offset and pushed 258 zero bytes).
                let off = match rest.get(1) {
                    Some(Value::Int(n)) => n.to_i64().unwrap_or(0).max(0) as usize,
                    _ => 0,
                };
                let vals: Vec<Value> = rest.iter().skip(2).cloned().collect();
                let packed = pack_bytes(&fmt, &vals)?;
                // 02.08 gap (s036): bytearray IS the CPython-required
                // pack_into target. Mutate in place via the D1
                // bytearray_mutate helper (clone-modify-set for aliased
                // buffers — byte-identical either way).
                if matches!(buf, Value::Obj(bo)
                    if bo.kind == ap_obj::ObjKind::Opaque && bo.name == "bytearray")
                {
                    let packed2 = packed.clone();
                    return crate::builtins_modules::bytearray_mutate_pub(buf, |data| {
                        while data.len() < off + packed2.len() {
                            data.push(0);
                        }
                        data[off..off + packed2.len()].copy_from_slice(&packed2);
                        Ok(())
                    })
                    .map(|_| Value::None);
                }
                if let Value::Obj(bo) = buf {
                    if let Some(Value::List(l)) = bo
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&s("<data>"))
                    {
                        while l.len() < off + packed.len() {
                            l.append(Value::Int(ap_obj::Int::from_i64(0)));
                        }
                        for (k, b) in packed.iter().enumerate() {
                            l.set_at(off + k, Value::Int(ap_obj::Int::from_i64(*b as i64)));
                        }
                        return Ok(Value::None);
                    }
                }
                Err(raise("TypeError", "pack_into buffer must be a bytearray"))
            }
            // s036: unpack_from(fmt, buffer, offset=0)
            "unpack_from" => {
                let buf = rest
                    .first()
                    .ok_or_else(|| raise("TypeError", "unpack_from needs a buffer"))?;
                // 02.08 (s036): rest excludes fmt — offset is rest[1]
                // (the old rest[2] read the first value past the offset).
                let off = match rest.get(1) {
                    Some(Value::Int(n)) => n.to_i64().unwrap_or(0).max(0) as usize,
                    _ => 0,
                };
                let data = buffer_bytes(buf)?;
                // 02.08 gap re-verify (issue #19): CPython unpack_from
                // accepts any buffer with AT LEAST struct.size bytes past
                // the offset — the old call passed the whole tail to
                // unpack() (== check) so bytearray(8) with "<I" raised
                // 'unpack requires a buffer of 4 bytes'. Slice to exactly
                // the struct size (extra data beyond the first record is
                // CPython-ignored by unpack_from).
                let size = match calcsize(&fmt)? {
                    Value::Int(n) => n.to_i64().unwrap_or(0).max(0) as usize,
                    _ => 0,
                };
                let sub = &data[off.min(data.len())..];
                if sub.len() < size {
                    return Err(raise(
                        "struct.error",
                        format!("unpack_from requires a buffer of at least {size} bytes"),
                    ));
                }
                unpack_bytes(&fmt, &sub[..size])
            }
            // s036: iter_unpack(fmt, buffer) — repeated unpack over the whole
            // buffer; size must divide evenly.
            "iter_unpack" => {
                // 02.08 (s036): rest excludes fmt — buffer is rest.first().
                let buf = rest
                    .first()
                    .ok_or_else(|| raise("TypeError", "iter_unpack needs a buffer"))?;
                let data = buffer_bytes(buf)?;
                let size = match calcsize(&fmt)? {
                    Value::Int(n) => n.to_i64().unwrap_or(0).max(0) as usize,
                    _ => 0,
                };
                if size == 0 {
                    return Err(raise("struct.error", "iter_unpack: size is 0"));
                }
                if data.len() % size != 0 {
                    return Err(raise(
                        "struct.error",
                        "iter_unpack: length must be a multiple of the struct size",
                    ));
                }
                let mut out: Vec<Value> = Vec::new();
                for chunk in data.chunks(size) {
                    out.push(unpack_bytes(&fmt, chunk)?);
                }
                Ok(Value::List(ap_obj::value::PyList::from_vec(out)))
            }
            _ => unreachable!(),
        }
    })();
    Some(r)
}

/// Pack to raw bytes (shared by pack + pack_into).
type BResultV<T> = Result<T, crate::Flow>;
fn pack_bytes(fmt: &str, vals: &[Value]) -> BResultV<Vec<u8>> {
    match pack(fmt, vals)? {
        Value::Bytes(b) => Ok(b.iter().cloned().collect()),
        _ => Err(raise("SystemError", "pack produced non-bytes")),
    }
}

/// Bytes of a bytes-like buffer argument (bytes/bytearray).
fn buffer_bytes(buf: &Value) -> BResultV<Vec<u8>> {
    match buf {
        Value::Bytes(b) => Ok(b.iter().cloned().collect()),
        Value::Obj(o) => {
            // 02.08 (s036): bytearray payloads live under <data> as
            // Value::Bytes (Bytes-backed ctor); legacy list-backed
            // shape still supported.
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            match attrs.get(&s("<data>")) {
                Some(Value::Bytes(b)) => Ok(b.as_ref().clone()),
                Some(Value::List(l)) => {
                    let mut out = Vec::new();
                    for it in l.items().iter() {
                        if let Value::Int(n) = it {
                            out.push(n.to_i64().unwrap_or(0) as u8);
                        }
                    }
                    Ok(out)
                }
                _ => Err(raise("TypeError", "expected a bytes-like object")),
            }
        }
        _ => Err(raise("TypeError", "expected a bytes-like object")),
    }
}

/// Unpack to a tuple Value from raw bytes (shared by unpack/unpack_from/
/// iter_unpack).
fn unpack_bytes(fmt: &str, data: &[u8]) -> BResultV<Value> {
    unpack(fmt, &[Value::Bytes(Gc::new(data.to_vec()))])
}

fn strip_order(fmt: &str) -> (&str, bool) {
    // Second element = STANDARD size mode (CPython: '<', '=', '>' and '!'
    // switch every code to its STANDARD size — calcsize("<l") == 4 while
    // calcsize("l"/"@l") == 8 on LP64; gh #335 wave.py struct.pack('<L4s…')
    // died on the 8-byte native 'L').
    if let Some(rest) = fmt.strip_prefix('<') {
        (rest, true)
    } else if fmt.starts_with('=') || fmt.starts_with('>') || fmt.starts_with('!') {
        (fmt.trim_start_matches(['=', '>', '!']), true)
    } else {
        (fmt.trim_start_matches('@'), false)
    }
}

/// gh #500: BYTE ORDER of a format prefix — '<'/'=' little (native LE on
/// this host), '>'/'!' big, no prefix/'@' native (LE here). Kept SEPARATE
/// from strip_order: its second element is the standard-SIZE flag, which
/// unpack/pack were wrongly consuming as a little-endian switch (every
/// big-endian read came back bytes-reversed — zoneinfo's TZif ">6l" header
/// parsed 1 as 16777216 and the v2 seek landed mid-file).
fn fmt_is_little(fmt: &str) -> bool {
    !fmt.starts_with('>') && !fmt.starts_with('!')
}

fn calcsize(fmt: &str) -> crate::builtins_modules::BResult {
    let (f, std_size) = strip_order(fmt);
    let mut total = 0usize;
    let mut chars = f.chars().peekable();
    loop {
        // Repeat count precedes the format char (s036: ">2h").
        let mut count_str = String::new();
        while let Some(d) = chars.peek() {
            if d.is_ascii_digit() {
                count_str.push(chars.next().unwrap());
            } else {
                break;
            }
        }
        let Some(c) = chars.next() else {
            break;
        };
        let count: usize = if count_str.is_empty() {
            1
        } else {
            match count_str.parse() {
                Ok(n) => n,
                Err(_) => {
                    return Err(raise(
                        "struct.error",
                        format!("bad repeat count in format {fmt:?}"),
                    ))
                }
            }
        };
        let unit = match c {
            'x' | 'b' | 'B' | 'c' | '?' => 1usize,
            'h' | 'H' => 2,
            // gh #344 (host-truth fix): on darwin/arm64 (LP64) `long` is 8
            // bytes NATIVE (no prefix or '@') — the CPython oracle pins
            // calcsize("l"/"L") == 8 and the vendored ctypes
            // _check_size(c_long) asserts against it. STANDARD byte-order
            // prefixes ('<'/'='/'>'/'!') use the 4-byte standard size
            // (gh #335: wave.py struct.pack('<L4s…')).
            'l' | 'L' => {
                if std_size {
                    4
                } else {
                    8
                }
            }
            'i' | 'I' | 'f' => 4,
            'q' | 'Q' | 'd' | 'n' | 'N' => 8,
            // gh #344: the ctypes complex codes (ctypes.c_double_complex's
            // _check_size asserts calcsize("D") == 16 vs the CPython oracle).
            'D' => 16,
            'F' => 8,
            'G' => 32,
            // T1-d (zipfile): 's' (bytes) and 'p' (pascal string) count
            // toward the size with their repeat count.
            's' | 'p' => 1, // repeat count in `count` handles the size
            'P' => 8,
            _ => {
                // Issue #4 (umbrella): CPython raises struct.error with the
                // exact wording (the v0-shim NotImplementedError text was a
                // Class-X residual).
                let _ = c;
                return Err(raise("struct.error", "bad char in struct format"));
            }
        };
        total += unit * count;
    }
    Ok(Value::Int(ap_obj::Int::from_i64(total as i64)))
}

fn scalar_width(c: char, std_size: bool) -> Option<usize> {
    match c {
        'b' | 'B' | '?' | 'c' => Some(1usize),
        'h' | 'H' => Some(2),
        // gh #344: LP64 darwin/arm64 — long is 8 (CPython oracle calcsize).
        // gh #335: '<'/'='/'>'/'!' switch to STANDARD sizes — 'l'/'L' are 4.
        'l' | 'L' => {
            if std_size {
                Some(4)
            } else {
                Some(8)
            }
        }
        'i' | 'I' | 'f' => Some(4),
        'q' | 'Q' | 'd' | 'n' | 'N' => Some(8),
        _ => None,
    }
}

fn pack(fmt: &str, vals: &[Value]) -> crate::builtins_modules::BResult {
    let (f, std_size) = strip_order(fmt);
    // gh #500: byte ORDER is a prefix property, NOT the std-size flag.
    let little = fmt_is_little(fmt);
    let mut out: Vec<u8> = Vec::new();
    let mut vi = 0usize;
    let mut chars = f.chars().peekable();
    loop {
        // Repeat count precedes the format char (s036: ">2h").
        let mut count_str = String::new();
        while let Some(d) = chars.clone().next() {
            if d.is_ascii_digit() {
                count_str.push(chars.next().unwrap());
            } else {
                break;
            }
        }
        let Some(c) = chars.next() else {
            break;
        };
        let count: usize = if count_str.is_empty() {
            1
        } else {
            count_str.parse().unwrap_or(1)
        };
        // gh #325: 's' (bytes) / 'p' (pascal string) consume ONE value for
        // the whole repeat count (the count IS the field size) — they must
        // NOT sit inside the per-repeat loop below, which would consume
        // `count` arguments (zipfile's len(filename) int landed in the
        // 's' slot: TypeError "required argument is not a bytes-like").
        if c == 's' || c == 'p' {
            let payload: Vec<u8> = match vals.get(vi) {
                Some(Value::Bytes(b)) => b.iter().cloned().collect(),
                Some(Value::Str(st)) => st.as_str().bytes().collect(),
                None => Vec::new(),
                Some(other) => {
                    let tn = other.type_name().to_string();
                    return Err(raise(
                        "TypeError",
                        format!("required argument is not a bytes-like object: got {tn}"),
                    ));
                }
            };
            vi += 1;
            if c == 's' {
                // CPython: pad with NUL on the right, truncate on the right
                // ("4s" of b'PK' -> b'PK\0\0'; "4s" of b'abcde' -> b'abcd').
                let mut field = payload;
                field.resize(count, 0);
                out.extend_from_slice(&field[..count]);
            } else {
                // 'p': first byte stores the length (min(count-1, len)),
                // then that many payload bytes, then pad with NUL.
                let n = count.saturating_sub(1).min(payload.len());
                let mut field = vec![n as u8];
                field.extend_from_slice(&payload[..n]);
                field.resize(count, 0);
                out.extend_from_slice(&field);
            }
            continue;
        }
        for _ in 0..count {
            match c {
                'x' => out.push(0),
                // 'd'/'f' pack FLOATS as their IEEE-754 bit patterns (gh
                // #257 item 11 companion: the old arm treated them as
                // integers, so pack('>d', 1.0) raised struct.error).
                'd' | 'f' => {
                    let fv: f64 = match vals.get(vi) {
                        Some(Value::Float(x)) => *x,
                        Some(Value::Int(x)) => ap_obj::ops::int_to_f64_exact(x).unwrap_or(0.0),
                        Some(Value::Bool(b)) => f64::from(*b),
                        other => {
                            let tn = other
                                .map(|v| v.type_name().to_string())
                                .unwrap_or_else(|| "NoneType".to_string());
                            return Err(raise(
                                "TypeError",
                                format!("required argument is not a float: {tn}"),
                            ));
                        }
                    };
                    vi += 1;
                    let bytes: Vec<u8> = if c == 'd' {
                        fv.to_be_bytes().to_vec()
                    } else {
                        (fv as f32).to_be_bytes().to_vec()
                    };
                    if little {
                        let mut rev = bytes;
                        rev.reverse();
                        out.extend_from_slice(&rev);
                    } else {
                        out.extend_from_slice(&bytes);
                    }
                }
                _ => {
                    let width = match scalar_width(c, std_size) {
                        Some(w) => w,
                        None => {
                            // Issue #4 (umbrella): CPython wording.
                            return Err(raise("struct.error", "bad char in struct format"));
                        }
                    };
                    let n: i128 = match vals.get(vi) {
                        Some(Value::Int(x)) => x.to_i64().map(|v| v as i128).unwrap_or(0),
                        Some(Value::Bool(b)) => *b as i64 as i128,
                        other => {
                            // Issue #4 (umbrella): CPython wording (struct.error,
                            // not TypeError).
                            let _ = other;
                            return Err(raise(
                                "struct.error",
                                "required argument is not an integer",
                            ));
                        }
                    };
                    vi += 1;
                    // 02.08 (s036): CPython-exact range checks — struct.error
                    // "requires 0 <= number <= 2**k-1" for unsigned formats,
                    // "-2**(k-1) <= number <= 2**(k-1)-1" for signed.
                    // (lo, hi, hi_override): Q's 2**64-1 exceeds i128's
                    // displayable shift chain — hi_override carries the
                    // CPython-exact decimal for the message; the RANGE
                    // test uses hi (n <= 2**64-1 fits i128's 2**127).
                    let (lo, hi, hi_override): (i128, i128, Option<&str>) = match c {
                        'b' => (-(1i128 << 7), (1i128 << 7) - 1, None),
                        'B' => (0, (1i128 << 8) - 1, None),
                        'h' => (-(1i128 << 15), (1i128 << 15) - 1, None),
                        'H' => (0, (1i128 << 16) - 1, None),
                        'i' | 'l' => (-(1i128 << 31), (1i128 << 31) - 1, None),
                        'I' | 'L' => (0, (1i128 << 32) - 1, None),
                        'q' | 'n' | 'N' => (-(1i128 << 63), (1i128 << 63) - 1, None),
                        'Q' => (0, (1i128 << 64) - 1, Some("18446744073709551615")),
                        _ => (i128::MIN, i128::MAX, None),
                    };
                    if !(lo..=hi).contains(&n) {
                        let hi_s = hi_override
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| hi.to_string());
                        let what = if lo == 0 {
                            format!("'{}' format requires 0 <= number <= {hi_s}", c)
                        } else {
                            format!("'{}' format requires {lo} <= number <= {hi_s}", c)
                        };
                        return Err(raise("struct.error", what));
                    }
                    let be = n.to_be_bytes();
                    let field = &be[16 - width.min(16)..];
                    if little {
                        let mut rev = field.to_vec();
                        rev.reverse();
                        out.extend_from_slice(&rev);
                    } else {
                        out.extend_from_slice(field);
                    }
                }
            }
        }
    }
    Ok(Value::Bytes(Gc::new(out)))
}

fn unpack(fmt: &str, vals: &[Value]) -> crate::builtins_modules::BResult {
    let (f, std_size) = strip_order(fmt);
    // gh #500: byte ORDER is a prefix property, NOT the std-size flag.
    let little = fmt_is_little(fmt);
    let expect = match calcsize(fmt)? {
        Value::Int(x) => x.to_i64().unwrap_or(0) as usize,
        _ => 0,
    };
    let data: Vec<u8> = match vals.first() {
        Some(Value::Bytes(b)) => b.iter().cloned().collect(),
        Some(Value::Str(st)) => st.as_str().bytes().collect(),
        other => {
            // Issue #4 (umbrella): CPython wording.
            let tn = other
                .map(|v| v.type_name().to_string())
                .unwrap_or_else(|| "NoneType".to_string());
            return Err(raise(
                "TypeError",
                format!("a bytes-like object is required, not '{tn}'"),
            ));
        }
    };
    if data.len() != expect {
        return Err(raise(
            "struct.error",
            format!("unpack requires a buffer of {expect} bytes"),
        ));
    }
    let mut out: Vec<Value> = Vec::new();
    let mut off = 0usize;
    let mut chars = f.chars().peekable();
    loop {
        // Repeat count precedes the format char (s036: ">2h").
        let mut count_str = String::new();
        while let Some(d) = chars.clone().next() {
            if d.is_ascii_digit() {
                count_str.push(chars.next().unwrap());
            } else {
                break;
            }
        }
        let Some(c) = chars.next() else {
            break;
        };
        let count: usize = if count_str.is_empty() {
            1
        } else {
            count_str.parse().unwrap_or(1)
        };
        // gh #325: 's' unpacks `count` bytes verbatim; 'p' reads the
        // length byte then that many payload bytes (padded to count-1).
        // ONE value per format spec — handled OUTSIDE the per-count loop
        // (the repeat count is the byte width, not a repeat).
        if c == 's' || c == 'p' {
            if off + count > data.len() {
                return Err(raise("struct.error", "unpack buffer too short"));
            }
            let field = &data[off..off + count];
            off += count;
            let v: Value = if c == 's' {
                Value::Bytes(Gc::new(field.to_vec()))
            } else {
                // 'p': first byte is the length prefix.
                let n = field.first().copied().unwrap_or(0) as usize;
                let n = n.min(count.saturating_sub(1));
                Value::Bytes(Gc::new(field[1..1 + n].to_vec()))
            };
            out.push(v);
            continue;
        }
        for _ in 0..count {
            if c == 'x' {
                off += 1;
                continue;
            }
            let width = match scalar_width(c, std_size) {
                Some(w) => w,
                None => {
                    // Issue #4 (umbrella): CPython wording.
                    return Err(raise("struct.error", "bad char in struct format"));
                }
            };
            if off + width > data.len() {
                return Err(raise("struct.error", "unpack buffer too short"));
            }
            let field = &data[off..off + width];
            off += width;
            let mut be = [0u8; 16];
            if little {
                let mut rev = field.to_vec();
                rev.reverse();
                be[16 - width..].copy_from_slice(&rev);
            } else {
                be[16 - width..].copy_from_slice(field);
            }
            let v = i128::from_be_bytes(be);
            let v = match width {
                1 if matches!(c, 'b') => v as i8 as i128,
                2 if matches!(c, 'h') => v as i16 as i128,
                4 if matches!(c, 'i' | 'l') => v as i32 as i128,
                8 if matches!(c, 'q' | 'n') => v as i64 as i128,
                _ => v,
            };
            // 'd'/'f' unpack to FLOATS, not the bit pattern reinterpreted as
            // an integer (gh #257 item 11: unpack('>d') gave the i128 bit
            // pattern as an int, repr 4607182418800017408 not 1.0).
            if matches!(c, 'd' | 'f') {
                let bits = v as u64;
                let fv = if c == 'd' {
                    f64::from_bits(bits)
                } else {
                    f32::from_bits(bits as u32) as f64
                };
                out.push(Value::Float(fv));
                continue;
            }
            out.push(int_from_i128(v));
        }
    }
    Ok(Value::Tuple(Gc::new(Tuple(out))))
}

fn int_from_i128(v: i128) -> Value {
    match i64::try_from(v) {
        Ok(x) => Value::Int(ap_obj::Int::from_i64(x)),
        Err(_) => Value::Int(ap_obj::Int::from_big(big_from_i128(v))),
    }
}

fn big_from_i128(v: i128) -> num_bigint::BigInt {
    num_bigint::BigInt::from(v)
}

// Marker factory: struct.Struct(fmt) returns the Opaque carrying <fmt>;
// built in builtins_modules (needs its `marker` helper) — see call arm
// "struct" => structmod::struct_ctor.
pub(crate) fn struct_ctor(args: &[Value]) -> Option<crate::builtins_modules::BResult> {
    let fmt = match args.first() {
        Some(Value::Str(f)) => f.as_str().to_string(),
        Some(other) => {
            return Some(Err(raise(
                "TypeError",
                format!(
                    "Struct() argument must be a bytes-like object, not {}",
                    other.type_name()
                ),
            )))
        }
        None => {
            return Some(Err(raise(
                "TypeError",
                "Struct() missing required argument 'format'",
            )))
        }
    };
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, "struct.Struct");
    {
        let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(s("<fmt>"), Value::Str(PyString::new(fmt.clone())));
        // gh #316 (Struct class face): park a REAL "Struct" TypeRef on the
        // instance (class_ref) — type(st)/st.__class__/type_of consult it
        // the same way stream Opaques do (CPython: type(Struct('<iH')) is
        // _struct.Struct, __name__ "Struct", __module__ "_struct").
        if let Some(interp) = crate::builtins_modules::current_interp() {
            thread_local! {
                static STRUCT_TY: std::cell::RefCell<Option<std::sync::Arc<ap_obj::classes::TypeObject>>> =
                    const { std::cell::RefCell::new(None) };
            }
            let ty = STRUCT_TY.with(|c| {
                let mut b = c.borrow_mut();
                if b.is_none() {
                    let t = ap_obj::classes::TypeObject::create(
                        "Struct".to_string(),
                        "Struct".to_string(),
                        vec![crate::classes::object_class(&interp)],
                        PyDict::new(),
                        ap_obj::classes::TypeFlags::default(),
                        None,
                    )
                    .expect("Struct class mro");
                    let _ = t.dict.set(
                        Value::Str(PyString::new("__module__")),
                        Value::Str(PyString::new("_struct")),
                    );
                    // CPython reprs the class <class '_struct.Struct'> —
                    // mint the class VALUE now (set-once back-pointer) and
                    // park the repr on it.
                    let cv = ap_obj::classes::make_class_value(t.clone());
                    if let Value::Obj(cvo) = &cv {
                        *cvo.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
                            Some("<class '_struct.Struct'>".to_string());
                    }
                    *b = Some(t);
                }
                b.clone().unwrap()
            });
            *(o.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(ty);
        }
        // CPython-exact repr `Struct('<iH>')` — park it on the instance so
        // the default object repr never leaks.
        let fmt_disp = fmt
            .chars()
            .flat_map(|c| {
                // CPython reprs the format via Python str repr (single
                // quotes; escape backslash and quote).
                match c {
                    '\\' => vec!['\\', '\\'],
                    '\'' => vec!['\\', '\''],
                    other => vec![other],
                }
            })
            .collect::<String>();
        *o.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
            Some(format!("Struct('{fmt_disp}')"));
    }
    Some(Ok(Value::Obj(o)))
}

pub(crate) fn struct_attr(obj: &Value, name: &str) -> Option<Value> {
    if let Value::Obj(o) = obj {
        if o.kind == ap_obj::ObjKind::Opaque && o.name == "struct.Struct" {
            let mname = match name {
                "pack" | "unpack" | "pack_into" | "unpack_from" => {
                    format!("struct.{name}")
                }
                "format" => {
                    let fmt = o
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&s("<fmt>"));
                    return Some(fmt.unwrap_or(Value::None));
                }
                "size" => {
                    // s036: Struct(fmt).size = calcsize(fmt).
                    let sz = o
                        .attrs
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get(&s("<fmt>"))
                        .and_then(|v| match v {
                            Value::Str(x) => Some(x.as_str().to_string()),
                            _ => None,
                        })
                        .map(|f| calcsize(&f))
                        .and_then(|r| r.ok())
                        .unwrap_or(Value::Int(ap_obj::Int::from_i64(0)));
                    return Some(sz);
                }
                "iter_unpack" => {
                    let bm = ap_obj::PyObject::with_self(
                        ap_obj::ObjKind::BoundMethod,
                        "struct.Struct.iter_unpack",
                        obj.clone(),
                    );
                    return Some(Value::Obj(bm));
                }
                "calcsize" => {
                    return Some(crate::builtins_modules::marker("struct.Struct.calcsize"))
                }
                _ => return None,
            };
            let bm = ap_obj::PyObject::with_self(ap_obj::ObjKind::BoundMethod, mname, obj.clone());
            return Some(Value::Obj(bm));
        }
    }
    None
}
