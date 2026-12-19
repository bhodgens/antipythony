//! gh #483 (stretch-ladder sl-array2): the native `array` module face.
//!
//! CPython 3.14.7 oracle truth pinned in .scratch/arr/truth.md (probes
//! 1-8). Model: Opaque("array.array") with the RAW C buffer under "<data>"
//! (a Gc<Vec<u8>>, the bytearray posture) + "<tc>" (typecode str) +
//! "<isz>" (itemsize i64). Element count = data.len()/itemsize.
//!
//! The class identity (array.ArrayType IS array.array,
//! repr <class 'array.array'>, type(x).__name__ == "array",
//! __module__ == "array") rides the struct.Struct class_ref precedent
//! (gh #316): ONE TypeObject payload minted lazily, parked on every
//! instance via class_ref so type()/isinstance resolve through
//! classes::type_of's Opaque+class_ref arm.
//!
//! Buffer interop rides the existing buffers.rs memoryview model:
//! memoryview(arr) mints an element-counted view (format = the typecode,
//! itemsize = C width) — the T4/anyio floor needs `import array` +
//! array('i') + array('i', list) + bytes(arr).

use ap_obj::dict::PyDict;
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyList, PyString, Tuple, Value};

use crate::builtins_modules::{new_module, ns_const, raise, s, BResult};
use crate::Flow;

/// gh #483: CPython 3.14.7 array.__doc__ (byte-exact, probe5).
/// gh #483: CPython 3.14.7 array module __doc__ (byte-exact, oracle-dumped).
pub const ARRAY_DOC: &str = "This module defines an object type which can efficiently represent\nan array of basic values: characters, integers, floating-point\nnumbers.  Arrays are sequence types and behave very much like lists,\nexcept that the type of objects stored in them is constrained.\n";
/// gh #483: CPython 3.14.7 array.array class __doc__ (byte-exact, oracle-dumped).
pub const ARRAY_CLASS_DOC: &str = "array(typecode [, initializer]) -> array\n\nReturn a new array whose items are restricted by typecode, and\ninitialized from the optional initializer value, which must be a list,\nstring or iterable over elements of the appropriate type.\n\nArrays represent basic values and behave very much like lists, except\nthe type of objects stored in them is constrained. The type is specified\nat object creation time by using a type code, which is a single character.\nThe following type codes are defined:\n\n    Type code   C Type             Minimum size in bytes\n    'b'         signed integer     1\n    'B'         unsigned integer   1\n    'u'         Unicode character  2 (see note)\n    'h'         signed integer     2\n    'H'         unsigned integer   2\n    'i'         signed integer     2\n    'I'         unsigned integer   2\n    'l'         signed integer     4\n    'L'         unsigned integer   4\n    'q'         signed integer     8 (see note)\n    'Q'         unsigned integer   8 (see note)\n    'f'         floating-point     4\n    'd'         floating-point     8\n\nNOTE: The 'u' typecode corresponds to Python's unicode character. On\nnarrow builds this is 2-bytes on wide builds this is 4-bytes.\n\nNOTE: The 'q' and 'Q' type codes are only available if the platform\nC compiler used to build Python supports 'long long', or, on Windows,\n'__int64'.\n\nMethods:\n\nappend() -- append a new item to the end of the array\nbuffer_info() -- return information giving the current memory info\nbyteswap() -- byteswap all the items of the array\ncount() -- return number of occurrences of an object\nextend() -- extend array by appending multiple elements from an iterable\nfromfile() -- read items from a file object\nfromlist() -- append items from the list\nfrombytes() -- append items from the string\nindex() -- return index of first occurrence of an object\ninsert() -- insert a new item into the array at a provided position\npop() -- remove and return item (default last)\nremove() -- remove first occurrence of an object\nreverse() -- reverse the order of the items in the array\ntofile() -- write all items to a file object\ntolist() -- return the array converted to an ordinary list\ntobytes() -- return the array converted to a string\n\nAttributes:\n\ntypecode -- the typecode character used to create the array\nitemsize -- the length in bytes of one array item\n";

pub const ARRAY_TYPECODES: &str = "bBuwhHiIlLqQfd";

/// Opaque payload name (tp_name dialect — error texts say 'array.array').
pub const ARR_NAME: &str = "array.array";

/// C widths on this platform (arm64 macOS, truth.md itemsize matrix).
pub fn itemsize_of(tc: char) -> Option<i64> {
    match tc {
        'b' | 'B' => Some(1),
        'u' | 'w' => Some(4),
        'h' | 'H' => Some(2),
        'i' | 'I' => Some(4),
        'l' | 'L' => Some(8),
        'q' | 'Q' => Some(8),
        'f' => Some(4),
        'd' => Some(8),
        _ => None,
    }
}

pub fn is_float_tc(tc: char) -> bool {
    tc == 'f' || tc == 'd'
}
pub fn is_unicode_tc(tc: char) -> bool {
    tc == 'u' || tc == 'w'
}

/// The memoryview format char per typecode (probe5: 'i'/'d'/'B'; 'u'
/// exports format 'w' — live re-probe).
pub fn mv_format_of(tc: char) -> String {
    match tc {
        'b' => "b".into(),
        'B' => "B".into(),
        'u' | 'w' => "w".into(),
        'h' => "h".into(),
        'H' => "H".into(),
        'i' => "i".into(),
        'I' => "I".into(),
        'l' => "l".into(),
        'L' => "L".into(),
        'q' => "q".into(),
        'Q' => "Q".into(),
        'f' => "f".into(),
        'd' => "d".into(),
        _ => "B".into(),
    }
}

// ---------------------------------------------------------------------------
// State accessors
// ---------------------------------------------------------------------------

pub struct ArrState {
    pub tc: char,
    pub itemsize: i64,
    pub data: Gc<Vec<u8>>,
}

impl ArrState {
    pub fn n(&self) -> usize {
        if self.itemsize <= 0 {
            0
        } else {
            self.data.len() / self.itemsize as usize
        }
    }
}

/// Read the array state (Err raise for non-arrays).
pub fn arr_state(v: &Value) -> Result<ArrState, Flow> {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == ARR_NAME => {
            let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let tc = match a.get(&s("<tc>")) {
                Some(Value::Str(x)) => x.as_str().chars().next().unwrap_or('?'),
                _ => return Err(raise("SystemError", "array without typecode")),
            };
            let itemsize = match a.get(&s("<isz>")) {
                Some(Value::Int(i)) => i.to_i64().unwrap_or(0),
                _ => return Err(raise("SystemError", "array without itemsize")),
            };
            let data = match a.get(&s("<data>")) {
                Some(Value::Bytes(b)) => b.clone(),
                _ => return Err(raise("SystemError", "array without buffer")),
            };
            Ok(ArrState { tc, itemsize, data })
        }
        other => Err(raise(
            "TypeError",
            format!("expected array, not {}", type_name_of(other)),
        )),
    }
}

/// Is this value an array.array instance?
pub fn is_array(v: &Value) -> bool {
    matches!(v, Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == ARR_NAME)
}

/// In-place mutation over the <data> buffer (unique fast path, alias
/// fallback — the bytearray_mutate posture).
pub fn arr_mutate<F>(v: &Value, f: F) -> Result<(), Flow>
where
    F: FnOnce(&mut Vec<u8>) -> Result<(), Flow>,
{
    let o = match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == ARR_NAME => o,
        _ => return Err(raise("SystemError", "array_mutate on non-array")),
    };
    let buf = match o
        .attrs
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&s("<data>"))
    {
        Some(Value::Bytes(b)) => b.clone(),
        _ => return Err(raise("SystemError", "array without buffer")),
    };
    let mut b = buf;
    match Gc::get_mut(&mut b) {
        Some(data) => f(data),
        None => {
            let mut data = b.as_ref().clone();
            f(&mut data)?;
            let _ = o
                .attrs
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .set(s("<data>"), Value::Bytes(Gc::new(data)));
            Ok(())
        }
    }
}

/// Mint an array value from (typecode, raw bytes).
pub fn make_array(tc: char, data: Vec<u8>) -> Value {
    let isz = itemsize_of(tc).unwrap_or(1);
    let o = ap_obj::PyObject::new(ap_obj::ObjKind::Opaque, ARR_NAME);
    {
        let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = a.set(s("<tc>"), s(&tc.to_string()));
        let _ = a.set(s("<isz>"), Value::Int(Int::from_i64(isz)));
        let _ = a.set(s("<data>"), Value::Bytes(Gc::new(data)));
    }
    attach_class_ref(&o);
    // repr_text stays UNSET: default_repr has a lazy array.array arm that
    // renders from live attrs (mutations reflect without repr refresh).
    Value::Obj(o)
}

/// Park the shared array.array TypeObject on a fresh instance (the
/// struct.Struct class_ref precedent, gh #316): type(x)/isinstance
/// resolve through classes::type_of's Opaque+class_ref arm.
fn attach_class_ref(o: &Gc<ap_obj::PyObject>) {
    let interp = match crate::builtins_modules::current_interp() {
        Some(i) => i,
        None => return,
    };
    let ty = array_type_payload(&interp);
    *(o.class_ref.write().unwrap_or_else(|p| p.into_inner())) = Some(ty);
}

/// gh #483: the ONE process-global TypeRef behind the class value. A
/// thread_local cache diverged per-thread (two Value::Obj shells, so
/// `A('i').__class__ is A` was False); a process-global payload plus the
/// interp type-table registration keeps identity stable across threads
/// and interpreters.
static ARRAY_TY: std::sync::OnceLock<std::sync::Arc<ap_obj::classes::TypeRef>> =
    std::sync::OnceLock::new();

/// The one TypeObject payload behind the class value. Name "array" so
/// type(x).__name__ == "array"; qualname "array.array".
pub fn array_type_payload(
    interp: &crate::frame::Interpreter,
) -> std::sync::Arc<ap_obj::classes::TypeRef> {
    ARRAY_TY
        .get_or_init(|| {
            let t = ap_obj::classes::TypeObject::create(
                "array".to_string(),
                "array".to_string(),
                vec![crate::classes::object_class(interp)],
                PyDict::new(),
                ap_obj::classes::TypeFlags::default(),
                None,
            )
            .expect("array class mro");
            let _ = t.dict.set(s("__module__"), s("array"));
            let _ = t.dict.set(s("__qualname__"), s("array"));
            // gh #483: the class carries CPython's full arraytype_doc
            // (re-probe11: A.__doc__ starts "array(typecode [, initializer]").
            let _ = t.dict.set(s("__doc__"), s(ARRAY_CLASS_DOC));
            t
        })
        .clone()
}

/// The stable class VALUE, registered in the interp's interned-type table
/// so interned_type("array.array") answers the SAME object everywhere
/// (the time.struct_time gh #371 posture: the table entry IS the class
/// value, repr pre-stamped).
pub fn array_class_value(interp: &crate::frame::Interpreter) -> Value {
    if let Some(t) = interp
        .type_objects
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get("array.array")
        .cloned()
    {
        // Only accept the registered CLASS VALUE (UserClass payload). A
        // stale Type-kind wrapper minted by the generic Opaque intern route
        // must NOT shadow identity — replace it below.
        if matches!(&t, Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass) {
            return t;
        }
    }
    let ty = array_type_payload(interp);
    let cv = ap_obj::classes::make_class_value(ty);
    if let Value::Obj(cvo) = &cv {
        let mut rep = cvo.repr_text.lock().unwrap_or_else(|p| p.into_inner());
        if rep.is_none() {
            *rep = Some("<class 'array.array'>".to_string());
        }
    }
    interp
        .type_objects
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert("array.array".to_string(), cv.clone());
    cv
}

/// gh #483: is this value THE array.array class payload? Pointer identity
/// against the process-global TypeRef (name collisions with user classes
/// called "array" are impossible this way).
pub fn is_array_class(v: &Value) -> bool {
    match v {
        Value::Obj(o) if o.kind == ap_obj::ObjKind::UserClass => o
            .class_ref
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .map(|t| ARRAY_TY.get().is_some_and(|g| std::sync::Arc::ptr_eq(g, t)))
            .unwrap_or(false),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Module face
// ---------------------------------------------------------------------------

pub(crate) fn build_array(_i: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("array");
    ns_const(&ns, "__doc__", s(ARRAY_DOC));
    let _ = ns.set(s("typecodes"), s(ARRAY_TYPECODES));
    if let Some(interp) = crate::builtins_modules::current_interp() {
        // gh #483: pre-register the class VALUE in the interned-type table
        // under BOTH keys (bare "array" and dotted "array.array") so every
        // generic interned_type route hits the same object — the identity
        // `type(x) is array.array` and `isinstance` probes depend on it.
        let cls = array_class_value(&interp);
        let mut tos = interp
            .type_objects
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if !matches!(tos.get("array"), Some(Value::Obj(o)) if o.kind == ap_obj::ObjKind::UserClass)
        {
            tos.insert("array".to_string(), cls.clone());
        }
        drop(tos);
        let _ = ns.set(s("array"), cls.clone());
        let _ = ns.set(s("ArrayType"), cls);
    }
    crate::builtins_modules::finish(m, ns)
}

// ---------------------------------------------------------------------------
// Value <-> element conversion
// ---------------------------------------------------------------------------

/// tp_name dialect for error texts: array instances report 'array.array'
/// (probe4: "'array.array' object cannot be interpreted as an integer").
pub fn type_name_of(v: &Value) -> String {
    if let Value::Obj(o) = v {
        if o.kind == ap_obj::ObjKind::Opaque && o.name == ARR_NAME {
            return ARR_NAME.to_string();
        }
        if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" {
            return "memoryview".to_string();
        }
        // Exception-name classes etc. keep their names; generic Opaque
        // reports 'object' (probe6: "'object' object cannot be interpreted
        // as an integer" for object()).
    }
    v.type_name().to_string()
}

/// Coerce ONE value into the typecode's C representation, appending bytes.
/// Error texts per probes 2/4/5/6/8 + the live re-probe (L -1 -> unsigned
/// int text, I 2**100 -> C unsigned long, Q 2**64 -> int too big).
pub fn coerce_into(tc: char, v: &Value, out: &mut Vec<u8>) -> Result<(), Flow> {
    if is_unicode_tc(tc) {
        let ch = match v {
            Value::Str(sv) => {
                let cps: Vec<u32> = sv.code_points();
                if cps.len() != 1 {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "array item must be a unicode character, not a string of length {}",
                            cps.len()
                        ),
                    ));
                }
                cps[0]
            }
            other => {
                return Err(raise(
                    "TypeError",
                    format!(
                        "array item must be a unicode character, not {}",
                        type_name_of(other)
                    ),
                ))
            }
        };
        out.extend_from_slice(&ch.to_le_bytes());
        return Ok(());
    }
    if is_float_tc(tc) {
        let f = match v {
            Value::Float(x) => *x,
            Value::Bool(b) => *b as i64 as f64,
            Value::Int(i) => match i.to_f64() {
                Some(x) => x,
                None => return Err(raise("OverflowError", "int too large to convert to float")),
            },
            other => {
                return Err(raise(
                    "TypeError",
                    format!("must be real number, not {}", type_name_of(other)),
                ))
            }
        };
        if tc == 'f' {
            out.extend_from_slice(&(f as f32).to_le_bytes());
        } else {
            out.extend_from_slice(&f.to_le_bytes());
        }
        return Ok(());
    }
    // Integer typecodes: bool is accepted as int (truth.md line 44).
    let i = match v {
        Value::Int(n) => n.clone(),
        Value::Bool(b) => Int::from_i64(*b as i64),
        other => {
            return Err(raise(
                "TypeError",
                format!(
                    "'{}' object cannot be interpreted as an integer",
                    type_name_of(other)
                ),
            ))
        }
    };
    push_int_le(tc, &i, out)
}

/// C-cast a Python int into the typecode's C width (LE bytes) with the
/// exact CPython 3.14.7 overflow dialects (probes 5/6/8, re-verified live
/// 2026-12-18 against /opt/homebrew/bin/python3.14).
fn push_int_le(tc: char, i: &Int, out: &mut Vec<u8>) -> Result<(), Flow> {
    match i.to_i64() {
        Some(x) => push_int_i64(tc, x, out),
        None => {
            // Outside i64: CPython 3.14.7 dialects, LIVE-PROBED matrix
            // (probe10/probe13): positive magnitudes that still fit u64
            // route through push_unsigned_width; everything else answers
            // per-typecode (b/B/h/H/i/l -> C long; q -> int too big;
            // I/L -> C unsigned long pos / negative-value-to-unsigned int
            // neg; Q -> int too big pos / negative-int-to-unsigned neg).
            let neg = i.is_negative();
            let digits = i.to_string_raw();
            if !neg && fits_u64(&digits) {
                return push_unsigned_width(tc, &digits, out);
            }
            let msg: &str = match tc {
                'b' | 'B' | 'h' | 'H' | 'i' | 'l' => "Python int too large to convert to C long",
                'q' => "int too big to convert",
                'I' | 'L' => {
                    if neg {
                        "can't convert negative value to unsigned int"
                    } else {
                        "Python int too large to convert to C unsigned long"
                    }
                }
                'Q' => {
                    if neg {
                        "can't convert negative int to unsigned"
                    } else {
                        "int too big to convert"
                    }
                }
                _ => "int too big to convert",
            };
            return Err(raise("OverflowError", msg));
        }
    }
}

fn fits_u64(digits: &str) -> bool {
    digits.trim_start_matches('-').parse::<u64>().is_ok()
}

fn push_unsigned_width(tc: char, digits: &str, out: &mut Vec<u8>) -> Result<(), Flow> {
    // u64 magnitude beyond i64::MAX (to_i64() == None, positive). Live-
    // probed texts (probe13): b/h/i 2**63 -> "C long" (the signed long
    // gate fires BEFORE the short-cascade — b 65536 answers the short
    // text, b 2**63 the long text); B/H 2**63 -> their OWN width texts;
    // I -> "unsigned int is greater than maximum"; L/Q accept; q ->
    // "int too big to convert".
    let u: u64 = digits.parse().unwrap_or(u64::MAX);
    match tc {
        // probe10/13: B 2**63 and H 2**63 answer the C-long text (the
        // long gate precedes their own width bands); only I has its own
        // text in this band, L/Q accept.
        'b' | 'B' | 'h' | 'H' | 'i' | 'l' => Err(raise(
            "OverflowError",
            "Python int too large to convert to C long",
        )),
        'q' => Err(raise("OverflowError", "int too big to convert")),
        'I' => Err(raise(
            "OverflowError",
            "unsigned int is greater than maximum",
        )),
        'L' | 'Q' => {
            out.extend_from_slice(&u.to_le_bytes());
            Ok(())
        }
        _ => Err(raise(
            "OverflowError",
            "Python int too large to convert to C long",
        )),
    }
}

fn push_int_i64(tc: char, x: i64, out: &mut Vec<u8>) -> Result<(), Flow> {
    // CPython 3.14.7 arrayass_subscr/array_append overflow cascade, LIVE-
    // PROBED (probe13): each code's fit-check falls through to the WIDER
    // signed/unsigned slot's text — b 256 -> signed char; b 65536 ->
    // signed short; h/i overshoot -> short/integer texts; H 65536 ->
    // "unsigned short", H 2**31 -> "signed integer"; I negatives ->
    // "can't convert negative value to unsigned int".
    match tc {
        'b' => {
            if x > 127 {
                if x > i16::MAX as i64 {
                    return Err(raise(
                        "OverflowError",
                        "signed short integer is greater than maximum",
                    ));
                }
                return Err(raise(
                    "OverflowError",
                    "signed char is greater than maximum",
                ));
            }
            if x < -128 {
                if x < i16::MIN as i64 {
                    return Err(raise(
                        "OverflowError",
                        "signed short integer is less than minimum",
                    ));
                }
                return Err(raise("OverflowError", "signed char is less than minimum"));
            }
            out.extend_from_slice(&(x as i8).to_le_bytes());
            Ok(())
        }
        'B' => {
            if x > 255 {
                return Err(raise(
                    "OverflowError",
                    "unsigned byte integer is greater than maximum",
                ));
            }
            if x < 0 {
                return Err(raise(
                    "OverflowError",
                    "unsigned byte integer is less than minimum",
                ));
            }
            out.push(x as u8);
            Ok(())
        }
        'h' => {
            if x > i16::MAX as i64 {
                return Err(raise(
                    "OverflowError",
                    "signed short integer is greater than maximum",
                ));
            }
            if x < i16::MIN as i64 {
                return Err(raise(
                    "OverflowError",
                    "signed short integer is less than minimum",
                ));
            }
            out.extend_from_slice(&(x as i16).to_le_bytes());
            Ok(())
        }
        'H' => {
            if x > u16::MAX as i64 {
                if x > i32::MAX as i64 {
                    return Err(raise(
                        "OverflowError",
                        "signed integer is greater than maximum",
                    ));
                }
                return Err(raise(
                    "OverflowError",
                    "unsigned short is greater than maximum",
                ));
            }
            if x < 0 {
                if x < i32::MIN as i64 {
                    return Err(raise(
                        "OverflowError",
                        "signed integer is less than minimum",
                    ));
                }
                return Err(raise(
                    "OverflowError",
                    "unsigned short is less than minimum",
                ));
            }
            out.extend_from_slice(&(x as u16).to_le_bytes());
            Ok(())
        }
        'i' => {
            if x > i32::MAX as i64 {
                return Err(raise(
                    "OverflowError",
                    "signed integer is greater than maximum",
                ));
            }
            if x < i32::MIN as i64 {
                return Err(raise(
                    "OverflowError",
                    "signed integer is less than minimum",
                ));
            }
            out.extend_from_slice(&(x as i32).to_le_bytes());
            Ok(())
        }
        'I' => {
            if x < 0 {
                return Err(raise(
                    "OverflowError",
                    "can't convert negative value to unsigned int",
                ));
            }
            if (x as u64) > u32::MAX as u64 {
                return Err(raise(
                    "OverflowError",
                    "unsigned int is greater than maximum",
                ));
            }
            out.extend_from_slice(&(x as u32).to_le_bytes());
            Ok(())
        }
        'l' => {
            // 64-bit C long on arm64 macOS: every i64 fits.
            out.extend_from_slice(&x.to_le_bytes());
            Ok(())
        }
        'L' => {
            if x < 0 {
                // re-probe: A('L').append(-1) -> "can't convert negative
                // value to unsigned int" (CPython names C int, not long).
                return Err(raise(
                    "OverflowError",
                    "can't convert negative value to unsigned int",
                ));
            }
            out.extend_from_slice(&(x as u64).to_le_bytes());
            Ok(())
        }
        'q' => {
            out.extend_from_slice(&x.to_le_bytes());
            Ok(())
        }
        'Q' => {
            if x < 0 {
                return Err(raise(
                    "OverflowError",
                    "can't convert negative int to unsigned",
                ));
            }
            out.extend_from_slice(&(x as u64).to_le_bytes());
            Ok(())
        }
        _ => {
            out.extend_from_slice(&x.to_le_bytes());
            Ok(())
        }
    }
}

/// Decode one LE element into a Python value (getitem/tolist/iteration).
pub fn decode_element(tc: char, bytes: &[u8]) -> Value {
    let le = |n: usize| -> u64 {
        let mut v: u64 = 0;
        for k in 0..n.min(8) {
            v |= (bytes.get(k).copied().unwrap_or(0) as u64) << (8 * k);
        }
        v
    };
    match tc {
        'b' => Value::Int(Int::from_i64(le(1) as u8 as i8 as i64)),
        'B' => Value::Int(Int::from_i64(le(1) as i64)),
        'h' => Value::Int(Int::from_i64(le(2) as u16 as i16 as i64)),
        'H' => Value::Int(Int::from_i64(le(2) as i64)),
        'i' => Value::Int(Int::from_i64(le(4) as u32 as i32 as i64)),
        'I' => Value::Int(Int::from_i64(le(4) as i64)),
        'l' => {
            let raw = le(8);
            Value::Int(Int::from_i64(raw as i64))
        }
        'L' => {
            let raw = le(8);
            if raw <= i64::MAX as u64 {
                Value::Int(Int::from_i64(raw as i64))
            } else {
                Value::Int(Int::from_big(num_bigint::BigInt::from(raw)))
            }
        }
        'q' => {
            let raw = le(8);
            Value::Int(Int::from_i64(raw as i64))
        }
        'Q' => {
            let raw = le(8);
            if raw <= i64::MAX as u64 {
                Value::Int(Int::from_i64(raw as i64))
            } else {
                Value::Int(Int::from_big(num_bigint::BigInt::from(raw)))
            }
        }
        'f' => {
            let mut b4 = [0u8; 4];
            b4[..].copy_from_slice(&bytes[..4]);
            Value::Float(f32::from_le_bytes(b4) as f64)
        }
        'd' => {
            let mut b8 = [0u8; 8];
            b8.copy_from_slice(&bytes[..8]);
            Value::Float(f64::from_le_bytes(b8))
        }
        'u' | 'w' => {
            let mut b4 = [0u8; 4];
            b4[..].copy_from_slice(&bytes[..4.min(bytes.len())]);
            let cp = u32::from_le_bytes(b4);
            match char::from_u32(cp) {
                Some(c) => s(&c.to_string()),
                None => {
                    // Lone surrogate: WTF-8 escape the way PyString does —
                    // encode via the 3-byte CESU form.
                    let mut v = Vec::with_capacity(3);
                    v.push(0xED);
                    v.push(0x80 | (((cp >> 6) & 0xF) as u8));
                    v.push(0x80 | (cp & 0x3F) as u8);
                    Value::Str(PyString::from_wtf8(v))
                }
            }
        }
        _ => Value::None,
    }
}

/// The array repr (truth.md byte-exact texts).
pub fn array_repr_of(tc: char, data: &[u8], isz: i64) -> String {
    let n = if isz <= 0 {
        0
    } else {
        data.len() / isz as usize
    };
    if is_unicode_tc(tc) {
        if n == 0 {
            return format!("array('{tc}')");
        }
        let mut out = String::new();
        for k in 0..n {
            let off = k * isz as usize;
            let mut b4 = [0u8; 4];
            b4.copy_from_slice(&data[off..off + 4]);
            out.push(char::from_u32(u32::from_le_bytes(b4)).unwrap_or('\u{FFFD}'));
        }
        return format!(
            "array('{tc}', {})",
            ap_obj::str_repr::str_repr(out.as_bytes())
        );
    }
    if n == 0 {
        return format!("array('{tc}')");
    }
    let mut parts = Vec::with_capacity(n);
    for k in 0..n {
        let off = k * isz as usize;
        let v = decode_element(tc, &data[off..off + isz as usize]);
        parts.push(match &v {
            Value::Float(f) => ap_obj::py_float_repr(*f),
            Value::Int(i) => i.to_string_raw(),
            other => ap_obj::ops::repr(other).unwrap_or_default(),
        });
    }
    format!("array('{tc}', [{}])", parts.join(", "))
}

// ---------------------------------------------------------------------------
// The ctor
// ---------------------------------------------------------------------------

pub fn array_ctor(args: &[Value], _kwargs: &[(String, Value)]) -> BResult {
    // Order per truth.md lines 26-35 (probe2/probe4 verified):
    // 1. arity, 2. typecode shape, 3. str-initializer guard (fires BEFORE
    //    the bad-typecode ValueError: A('x','y') -> cannot-use-str),
    //    4. bad typecode ValueError, 5. initializer consumption.
    let tc_v = match args.first() {
        Some(v) => v.clone(),
        None => {
            return Err(raise(
                "TypeError",
                "array() takes at least 1 argument (0 given)",
            ))
        }
    };
    let tc_str = match &tc_v {
        Value::Str(sv) => {
            let cps: Vec<u32> = sv.code_points();
            if cps.len() != 1 {
                return Err(raise(
                    "TypeError",
                    format!(
                        "array() argument 1 must be a unicode character, not a string of length {}",
                        cps.len()
                    ),
                ));
            }
            char::from_u32(cps[0]).unwrap_or('\u{0}')
        }
        other => {
            let tn = if matches!(other, Value::None) {
                "None".to_string()
            } else {
                type_name_of(other)
            };
            return Err(raise(
                "TypeError",
                format!("array() argument 1 must be a unicode character, not {}", tn),
            ));
        }
    };
    let init = args.get(1);
    if matches!(init, Some(Value::Str(_))) && !is_unicode_tc(tc_str) {
        return Err(raise(
            "TypeError",
            format!("cannot use a str to initialize an array with typecode '{tc_str}'"),
        ));
    }
    let isz = match itemsize_of(tc_str) {
        Some(n) => n,
        None => {
            return Err(raise(
                "ValueError",
                "bad typecode (must be b, B, u, w, h, H, i, I, l, L, q, Q, f or d)",
            ))
        }
    };
    let mut data: Vec<u8> = Vec::new();
    match init {
        None => {}
        Some(Value::Bytes(b)) => {
            if b.len() % isz as usize != 0 {
                return Err(raise(
                    "ValueError",
                    "bytes length not a multiple of item size",
                ));
            }
            data.extend_from_slice(b.as_ref());
        }
        Some(Value::Str(sv)) => {
            // 'u'/'w' from str: each codepoint one element (truth line 35).
            for cp in sv.code_points() {
                data.extend_from_slice(&cp.to_le_bytes());
            }
        }
        Some(other @ Value::Obj(o))
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "bytearray" =>
        {
            // bytes-like: the RAW buffer (CPython array(bytes-like)).
            let b = crate::builtins_modules::bytearray_state(other)?;
            if b.len() % isz as usize != 0 {
                return Err(raise(
                    "ValueError",
                    "bytes length not a multiple of item size",
                ));
            }
            data.extend_from_slice(&b);
        }
        Some(other @ Value::Obj(o))
            if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" =>
        {
            // bytes-like window: RAW buffer decoded per the TARGET itemsize
            // (probe6: A('i',memoryview(b'\x01\x00\x00\x00\x02...')) ->
            // raw-buffer elements, per-BYTE view semantics NOT used).
            // gh #483 re-probe (probe12, live 3.14.7): a memoryview
            // initializer is consumed as its DECODED ELEMENTS per the
            // view's own format — A('i', mv(bytes)) yields the view's
            // byte ELEMENTS coerced in (8 bytes -> 8 int elements for
            // 'i'), and a format-'i' view yields its ints. The raw-buffer
            // route only applies to bytes/bytearray (arms above).
            let st = crate::buffers::mv_state(other)?;
            if st.released {
                return Err(raise("ValueError", crate::buffers::RELEASED_MSG));
            }
            let visz = st.itemsize.max(1) as usize;
            let fmt_tc = st.format.chars().next().unwrap_or('B');
            let start = st.start.max(0) as usize;
            let end = (start + st.len.max(0) as usize * visz).min(st.data.len());
            let bytes = &st.data[start..end];
            let elems: Vec<Value> = (0..bytes.len() / visz)
                .map(|k| decode_element(fmt_tc, &bytes[k * visz..(k + 1) * visz]))
                .collect();
            for item in elems {
                coerce_into(tc_str, &item, &mut data)?;
            }
        }
        Some(other) => {
            let drained = drain_iterable(other)?;
            for item in drained {
                coerce_into(tc_str, &item, &mut data)?;
            }
        }
    }
    Ok(make_array(tc_str, data))
}

/// Drain an iterable for the ctor/extend band. bytes-like (memoryview,
/// array) feed the RAW buffer decoded per itemsize (probe3:
/// A('i',memoryview(A('i',[7,8]))) -> [7, 8]; truth line 83).
fn drain_iterable(v: &Value) -> Result<Vec<Value>, Flow> {
    match v {
        Value::List(l) => return Ok(l.items().to_vec()),
        Value::Tuple(t) => return Ok(t.0.to_vec()),
        _ => {}
    }
    if is_array(v) {
        let st = arr_state(v)?;
        return Ok(element_values(&st));
    }
    if let Value::Obj(o) = v {
        if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" {
            let st = crate::buffers::mv_state(v)?;
            if st.released {
                return Err(raise("ValueError", crate::buffers::RELEASED_MSG));
            }
            let isz = st.itemsize.max(1) as usize;
            let start = st.start.max(0) as usize;
            let end = (start + st.len.max(0) as usize * isz).min(st.data.len());
            let bytes = &st.data[start..end];
            if bytes.len() % isz != 0 {
                return Err(raise(
                    "ValueError",
                    "bytes length not a multiple of item size",
                ));
            }
            let tc = st.format.chars().next().unwrap_or('B');
            return Ok((0..bytes.len() / isz)
                .map(|k| decode_element(tc, &bytes[k * isz..(k + 1) * isz]))
                .collect());
        }
    }
    // Generic iterables (range, iter, generators, str for int bands is
    // pre-rejected in the ctor): engine-level collect.
    match crate::builtins::iterable_of(v) {
        Ok(it) => crate::iter::collect_result(&it),
        Err(_) => Err(raise(
            "TypeError",
            format!("'{}' object is not iterable", type_name_of(v)),
        )),
    }
}

/// Element values of an array state (eq/cmp/tolist).
pub fn element_values(st: &ArrState) -> Vec<Value> {
    let isz = st.itemsize.max(1) as usize;
    (0..st.n())
        .map(|k| decode_element(st.tc, &st.data[k * isz..(k + 1) * isz]))
        .collect()
}

// ---------------------------------------------------------------------------
// Method dispatch (call_native "array" arm; receiver rides args[0])
// ---------------------------------------------------------------------------

pub fn call_array(fname: &str, args: &[Value], _kwargs: &[(String, Value)]) -> Option<BResult> {
    // fname arrives dotted ("array.append" or the bare method tail from
    // call_builtin_dotted) — normalize.
    let m = fname.rsplit('.').next().unwrap_or(fname);
    let recv = args.first()?;
    let st = match arr_state(recv) {
        Ok(s) => s,
        Err(f) => return Some(Err(f)),
    };
    let tc = st.tc;
    let isz = st.itemsize.max(1) as usize;
    let rest = &args[1..];
    let res: BResult = (|| -> BResult {
        match m {
            "append" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                let mut extra: Vec<u8> = Vec::with_capacity(isz);
                coerce_into(tc, &v, &mut extra)?;
                arr_mutate(recv, |d| {
                    d.extend_from_slice(&extra);
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "extend" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                if is_array(&v) {
                    let os = arr_state(&v)?;
                    if os.tc != tc {
                        return Err(raise(
                            "TypeError",
                            "can only extend with array of same kind",
                        ));
                    }
                    let add = os.data.as_ref().clone();
                    arr_mutate(recv, |d| {
                        d.extend_from_slice(&add);
                        Ok(())
                    })?;
                    return Ok(Value::None);
                }
                let mut add: Vec<u8> = Vec::new();
                match &v {
                    Value::Str(sv) => {
                        // int bands: per-char "'str' object cannot be
                        // interpreted as an integer" (truth line 54); u/w
                        // bands iterate chars; f/d bands: "must be real
                        // number, not str".
                        if is_unicode_tc(tc) {
                            for cp in sv.code_points() {
                                let one = char::from_u32(cp)
                                    .map(|c| c.to_string())
                                    .unwrap_or_default();
                                coerce_into(tc, &s(&one), &mut add)?;
                            }
                        } else if is_float_tc(tc) {
                            let _ = sv;
                            return Err(raise("TypeError", "must be real number, not str"));
                        } else {
                            let _ = sv;
                            return Err(raise("TypeError", int_interp_text(&v, false)));
                        }
                    }
                    other => {
                        let drained = drain_iterable(other)?;
                        for item in drained {
                            coerce_into(tc, &item, &mut add)?;
                        }
                    }
                }
                arr_mutate(recv, |d| {
                    d.extend_from_slice(&add);
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "insert" => {
                let idx = coerce_index(rest.first())?;
                let v = rest.get(1).cloned().unwrap_or(Value::None);
                let mut item: Vec<u8> = Vec::with_capacity(isz);
                coerce_into(tc, &v, &mut item)?;
                let n = st.n() as i64;
                let mut pos = if idx < 0 {
                    (n + idx).max(0)
                } else {
                    idx.min(n)
                };
                pos = pos.min(n);
                arr_mutate(recv, |d| {
                    let off = pos as usize * isz;
                    d.splice(off..off, item.iter().copied());
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "pop" => {
                let n = st.n() as i64;
                if n == 0 {
                    return Err(raise("IndexError", "pop from empty array"));
                }
                let idx = match rest.first() {
                    None => n - 1,
                    Some(v) => {
                        let i = coerce_index(Some(v))?;
                        if i < -n || i >= n {
                            return Err(raise("IndexError", "pop index out of range"));
                        }
                        if i < 0 {
                            n + i
                        } else {
                            i
                        }
                    }
                };
                let off = idx as usize * isz;
                let elem = st.data[off..off + isz].to_vec();
                arr_mutate(recv, |d| {
                    d.drain(off..off + isz);
                    Ok(())
                })?;
                Ok(decode_element(tc, &elem))
            }
            "remove" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                match find_eq(&st, &v) {
                    None => Err(raise("ValueError", "array.remove(x): x not in array")),
                    Some(k) => {
                        let off = k * isz;
                        arr_mutate(recv, |d| {
                            d.drain(off..off + isz);
                            Ok(())
                        })?;
                        Ok(Value::None)
                    }
                }
            }
            "index" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                let n = st.n() as i64;
                let lo = rest
                    .get(1)
                    .and_then(|x| x.as_int())
                    .and_then(|i| i.to_i64());
                let hi = rest
                    .get(2)
                    .and_then(|x| x.as_int())
                    .and_then(|i| i.to_i64());
                let mut lo = lo.unwrap_or(0);
                let mut hi = hi.unwrap_or(n);
                if lo < 0 {
                    lo = (n + lo).max(0);
                }
                if hi < 0 {
                    hi = (n + hi).max(0);
                }
                let lo = lo.clamp(0, n);
                let hi = hi.clamp(0, n);
                // CPython searches the [lo, hi) WINDOW (probe11:
                // h.index(5,1) == 2 on [5,1,5,2,5] — a global-first
                // search-then-filter would miss it).
                let found = (lo as usize..hi as usize).find(|k| find_eq_at(&st, *k, &v));
                match found {
                    Some(k) => Ok(Value::Int(Int::from_i64(k as i64))),
                    None => Err(raise("ValueError", "array.index(x): x not in array")),
                }
            }
            "count" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                let n = st.n();
                let c = (0..n).filter(|k| find_eq_at(&st, *k, &v)).count();
                Ok(Value::Int(Int::from_i64(c as i64)))
            }
            "reverse" => {
                arr_mutate(recv, |d| {
                    let n = d.len() / isz;
                    let mut items: Vec<Vec<u8>> =
                        (0..n).map(|k| d[k * isz..(k + 1) * isz].to_vec()).collect();
                    items.reverse();
                    d.clear();
                    for it in items {
                        d.extend_from_slice(&it);
                    }
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "clear" => {
                arr_mutate(recv, |d| {
                    d.clear();
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "tobytes" => Ok(Value::Bytes(Gc::new(st.data.as_ref().clone()))),
            "frombytes" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                let b = buffer_of(&v).ok_or_else(|| {
                    raise(
                        "TypeError",
                        format!(
                            "a bytes-like object is required, not '{}'",
                            type_name_of(&v)
                        ),
                    )
                })?;
                if b.len() % isz != 0 {
                    return Err(raise(
                        "ValueError",
                        "bytes length not a multiple of item size",
                    ));
                }
                arr_mutate(recv, |d| {
                    d.extend_from_slice(&b);
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "fromlist" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                let items = match &v {
                    Value::List(l) => l.items().to_vec(),
                    _ => return Err(raise("TypeError", "arg must be list")),
                };
                let mut add: Vec<u8> = Vec::new();
                for item in items {
                    coerce_into(tc, &item, &mut add)?;
                }
                arr_mutate(recv, |d| {
                    d.extend_from_slice(&add);
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "tolist" => Ok(Value::List(PyList::from_vec(element_values(&st)))),
            "buffer_info" => {
                let n = st.n();
                // Synthetic stable nonzero handle (truth.md deviation row;
                // pins mask the address, len is exact).
                let addr = if n == 0 {
                    0
                } else {
                    Gc::as_ptr(&st.data) as usize
                };
                Ok(Value::Tuple(Gc::new(Tuple(vec![
                    Value::Int(Int::from_i64(addr as i64)),
                    Value::Int(Int::from_i64(n as i64)),
                ]))))
            }
            "byteswap" => {
                arr_mutate(recv, |d| {
                    for chunk in d.chunks_mut(isz) {
                        if isz == 2 {
                            chunk.swap(0, 1);
                        } else if isz == 4 {
                            chunk.swap(0, 3);
                            chunk.swap(1, 2);
                        } else if isz == 8 {
                            chunk.reverse();
                        }
                    }
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "tounicode" => {
                // probe4: A('u','ab').tounicode() -> 'ab'. Non-unicode
                // typecodes lack the attr entirely (AttributeError).
                if !is_unicode_tc(tc) {
                    // probe9 (live): the METHOD EXISTS on every array (it
                    // rides the tp_methods table); the non-unicode call
                    // raises the ValueError text, not AttributeError.
                    return Err(raise(
                        "ValueError",
                        "tounicode() may only be called on unicode type arrays ('u' or 'w')",
                    ));
                }
                let n = st.n();
                let mut out = String::new();
                for k in 0..n {
                    let mut b4 = [0u8; 4];
                    b4.copy_from_slice(&st.data[k * isz..k * isz + 4]);
                    out.push(char::from_u32(u32::from_le_bytes(b4)).unwrap_or('\u{FFFD}'));
                }
                Ok(s(&out))
            }
            "fromunicode" => {
                if !is_unicode_tc(tc) {
                    return Err(raise(
                        "ValueError",
                        "fromunicode() may only be called on unicode type arrays ('u' or 'w')",
                    ));
                }
                let v = rest.first().cloned().unwrap_or(Value::None);
                match &v {
                    Value::Str(sv) => {
                        let mut add: Vec<u8> = Vec::new();
                        for cp in sv.code_points() {
                            add.extend_from_slice(&cp.to_le_bytes());
                        }
                        arr_mutate(recv, |d| {
                            d.extend_from_slice(&add);
                            Ok(())
                        })?;
                    }
                    other => {
                        return Err(raise(
                            "TypeError",
                            format!(
                                "array item must be a unicode character, not {}",
                                type_name_of(other)
                            ),
                        ))
                    }
                }
                Ok(Value::None)
            }
            // gh #483: tofile/write and fromfile/read ride the file
            // object's public methods (probe6/7: BytesIO round-trip; a
            // short read raises the bytes-misalign ValueError).
            "tofile" => {
                let f = rest
                    .first()
                    .cloned()
                    .ok_or_else(|| raise("TypeError", "tofile() argument is required"))?;
                let bytes = Value::Bytes(Gc::new(st.data.as_ref().clone()));
                crate::builtins::call_method_pub(&f, "write", &[bytes])?;
                Ok(Value::None)
            }
            "fromfile" => {
                let f = rest
                    .first()
                    .cloned()
                    .ok_or_else(|| raise("TypeError", "fromfile() argument is required"))?;
                let count = rest
                    .get(1)
                    .and_then(|v| v.as_int())
                    .and_then(|i| i.to_i64())
                    .ok_or_else(|| {
                        raise("TypeError", "fromfile() argument 2 must be int, not str")
                    })?;
                if count < 0 {
                    return Err(raise("ValueError", "negative counts are not supported"));
                }
                let want = count.max(0) as usize * isz;
                let got = crate::builtins::call_method_pub(
                    &f,
                    "read",
                    &[Value::Int(Int::from_i64(want as i64))],
                )?;
                let b = match &got {
                    Value::Bytes(bb) => bb.as_ref().clone(),
                    Value::Str(sv) => sv.as_str().as_bytes().to_vec(),
                    other => {
                        return Err(raise(
                            "TypeError",
                            format!("read() returned non-bytes ({})", type_name_of(other)),
                        ))
                    }
                };
                if b.len() % isz != 0 {
                    return Err(raise(
                        "ValueError",
                        "bytes length not a multiple of item size",
                    ));
                }
                arr_mutate(recv, |d| {
                    d.extend_from_slice(&b);
                    Ok(())
                })?;
                Ok(Value::None)
            }
            "__len__" => Ok(Value::Int(Int::from_i64(st.n() as i64))),
            "__getitem__" => {
                let k = rest.first().cloned().unwrap_or(Value::None);
                arr_getitem(recv, &st, &k)
            }
            "__setitem__" => {
                let k = rest.first().cloned().unwrap_or(Value::None);
                let v = rest.get(1).cloned().unwrap_or(Value::None);
                arr_setitem(recv, &st, &k, &v).map(|()| Value::None)
            }
            "__delitem__" => {
                let k = rest.first().cloned().unwrap_or(Value::None);
                arr_delitem(recv, &st, &k).map(|()| Value::None)
            }
            "__contains__" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                Ok(Value::Bool(find_eq(&st, &v).is_some()))
            }
            "__repr__" => Ok(s(&array_repr_of(tc, &st.data, st.itemsize))),
            "__bool__" => Ok(Value::Bool(st.n() != 0)),
            "__reduce__" => Err(raise("TypeError", "cannot pickle 'array' object")),
            "__iadd__" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                if is_array(&v) {
                    let os = arr_state(&v)?;
                    if os.tc != tc {
                        return Err(raise(
                            "TypeError",
                            "can only extend with array of same kind",
                        ));
                    }
                    let add = os.data.as_ref().clone();
                    arr_mutate(recv, |d| {
                        d.extend_from_slice(&add);
                        Ok(())
                    })?;
                    return Ok(recv.clone());
                }
                Err(raise(
                    "TypeError",
                    format!(
                        "can only extend array with array (not \"{}\")",
                        type_name_of(&v)
                    ),
                ))
            }
            "__imul__" => {
                let v = rest.first().cloned().unwrap_or(Value::None);
                // CPython array __imul__ coerces the count via
                // __index__ (probe11: y *= 2.5 -> "'float' object cannot
                // be interpreted as an integer", NOT the * op's
                // multiply-sequence text); non-Int values route there.
                let k = match &v {
                    Value::Int(i) => match i.to_i64() {
                        Some(x) => x,
                        None => {
                            return Err(raise(
                                "IndexError",
                                "cannot fit 'int' into an index-sized integer",
                            ))
                        }
                    },
                    Value::Bool(b) => *b as i64,
                    other => return Err(raise("TypeError", int_interp_text(other, false))),
                };
                let rep = repeat_bytes(st.data.as_ref(), k.max(0));
                arr_mutate(recv, |d| {
                    *d = rep;
                    Ok(())
                })?;
                Ok(recv.clone())
            }
            _ => Err(raise(
                "AttributeError",
                format!("'array.array' object has no attribute '{m}'"),
            )),
        }
    })();
    Some(res)
}

fn repeat_bytes(data: &[u8], k: i64) -> Vec<u8> {
    if k <= 0 || data.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(data.len() * k as usize);
    for _ in 0..k {
        out.extend_from_slice(data);
    }
    out
}

pub fn buffer_of(v: &Value) -> Option<Vec<u8>> {
    match v {
        Value::Bytes(b) => Some(b.as_ref().clone()),
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "bytearray" => {
            crate::builtins_modules::bytearray_state(v).ok()
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::Opaque && o.name == "memoryview" => {
            let st = crate::buffers::mv_state(v).ok()?;
            if st.released {
                return None;
            }
            let isz = st.itemsize.max(1) as usize;
            let start = st.start.max(0) as usize;
            let end = (start + st.len.max(0) as usize * isz).min(st.data.len());
            Some(st.data[start..end].to_vec())
        }
        _ if is_array(v) => arr_state(v).ok().map(|st| st.data.as_ref().clone()),
        _ => None,
    }
}

fn coerce_index(v: Option<&Value>) -> Result<i64, Flow> {
    let v = v.ok_or_else(|| raise("TypeError", "insert() requires an index"))?;
    v.as_int()
        .and_then(|i| i.to_i64())
        .ok_or_else(|| raise("TypeError", int_interp_text(v, false)))
}

/// The "'T' object cannot be interpreted as an integer" dialect (float/
/// str/bool variants share it).
fn int_interp_text(v: &Value, _float: bool) -> String {
    format!(
        "'{}' object cannot be interpreted as an integer",
        type_name_of(v)
    )
}

/// Find the first element equal to x (coercion-tolerant). Non-comparable
/// x never matches (probe4: index('x') -> ValueError not-in, no raise).
fn find_eq(st: &ArrState, x: &Value) -> Option<usize> {
    (0..st.n()).find(|k| find_eq_at(st, *k, x))
}

fn find_eq_at(st: &ArrState, k: usize, x: &Value) -> bool {
    let isz = st.itemsize.max(1) as usize;
    let e = decode_element(st.tc, &st.data[k * isz..(k + 1) * isz]);
    ap_obj::dict::values_eq(&e, x)
}

// ---------------------------------------------------------------------------
// Protocol ops (getitem/setitem/delitem/concat) shared with the
// methods.rs / builtins.rs hook arms.
// ---------------------------------------------------------------------------

pub fn arr_getitem(recv: &Value, st: &ArrState, key: &Value) -> BResult {
    let isz = st.itemsize.max(1) as usize;
    let n = st.n() as i64;
    match key {
        Value::Int(_) | Value::Bool(_) => {
            // gh #483: an index beyond the machine index range raises the
            // CPython IndexError (probe11: a[2**70] -> cannot fit), not a
            // silent wrap.
            let i = match key.as_int().and_then(|x| x.to_i64()) {
                Some(x) => x,
                None => {
                    return Err(raise(
                        "IndexError",
                        "cannot fit 'int' into an index-sized integer",
                    ))
                }
            };
            let k = if i < 0 { n + i } else { i };
            if k < 0 || k >= n {
                return Err(raise("IndexError", "array index out of range"));
            }
            let off = k as usize * isz;
            Ok(decode_element(st.tc, &st.data[off..off + isz]))
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::SliceObj => {
            let parts = slice_of(o);
            let (lo, hi, step) = slice_window(&parts, n);
            let mut out = Vec::new();
            if step > 0 {
                let mut k = lo;
                while k < hi {
                    out.extend_from_slice(&st.data[k as usize * isz..(k as usize + 1) * isz]);
                    k += step;
                }
            } else {
                let mut k = hi - 1;
                while k > lo - 1 && k >= 0 {
                    out.extend_from_slice(&st.data[k as usize * isz..(k as usize + 1) * isz]);
                    k += step;
                }
            }
            Ok(make_array(st.tc, out))
        }
        _ => Err(raise("TypeError", "array indices must be integers")),
    }
}

pub fn arr_setitem(recv: &Value, st: &ArrState, key: &Value, v: &Value) -> Result<(), Flow> {
    let isz = st.itemsize.max(1) as usize;
    let n = st.n() as i64;
    match key {
        Value::Int(_) | Value::Bool(_) => {
            let i = key.as_int().and_then(|x| x.to_i64()).unwrap_or(0);
            let k = if i < 0 { n + i } else { i };
            if k < 0 || k >= n {
                return Err(raise("IndexError", "array index out of range"));
            }
            let mut item: Vec<u8> = Vec::with_capacity(isz);
            coerce_into(st.tc, v, &mut item)?;
            let off = k as usize * isz;
            arr_mutate(recv, |d| {
                d.splice(off..off + isz, item.iter().copied());
                Ok(())
            })
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::SliceObj => {
            // RHS must be an array (probe4: list -> 'can only assign array
            // (not "list") to array slice'; other-kind array -> bad arg).
            if !is_array(v) {
                return Err(raise(
                    "TypeError",
                    format!(
                        "can only assign array (not \"{}\") to array slice",
                        type_name_of(v)
                    ),
                ));
            }
            let rhs = arr_state(v)?;
            if rhs.tc != st.tc {
                return Err(raise(
                    "TypeError",
                    "bad argument type for built-in operation",
                ));
            }
            let parts = slice_of(o);
            let (lo, hi, step) = slice_window(&parts, n);
            if step != 1 {
                return Err(raise(
                    "ValueError",
                    "attempt to assign sequence of size incompatible to extended slice",
                ));
            }
            let add = rhs.data.as_ref().clone();
            arr_mutate(recv, |d| {
                d.splice(
                    (lo as usize * isz)..(hi as usize * isz),
                    add.iter().copied(),
                );
                Ok(())
            })
        }
        _ => Err(raise("TypeError", "array indices must be integers")),
    }
}

pub fn arr_delitem(recv: &Value, st: &ArrState, key: &Value) -> Result<(), Flow> {
    let isz = st.itemsize.max(1) as usize;
    let n = st.n() as i64;
    match key {
        Value::Int(_) | Value::Bool(_) => {
            let i = key.as_int().and_then(|x| x.to_i64()).unwrap_or(0);
            let k = if i < 0 { n + i } else { i };
            if k < 0 || k >= n {
                return Err(raise("IndexError", "array index out of range"));
            }
            let off = k as usize * isz;
            arr_mutate(recv, |d| {
                d.drain(off..off + isz);
                Ok(())
            })
        }
        Value::Obj(o) if o.kind == ap_obj::ObjKind::SliceObj => {
            let parts = slice_of(o);
            let (lo, hi, step) = slice_window(&parts, n);
            if step == 1 {
                arr_mutate(recv, |d| {
                    d.drain((lo as usize * isz)..(hi as usize * isz));
                    Ok(())
                })
            } else {
                let mut idxs: Vec<usize> = Vec::new();
                if step > 0 {
                    let mut k = lo;
                    while k < hi {
                        idxs.push(k as usize);
                        k += step;
                    }
                } else {
                    let mut k = hi - 1;
                    while k > lo - 1 && k >= 0 {
                        idxs.push(k as usize);
                        k += step;
                    }
                }
                idxs.sort_unstable();
                arr_mutate(recv, |d| {
                    for &i in idxs.iter().rev() {
                        d.drain(i * isz..(i + 1) * isz);
                    }
                    Ok(())
                })
            }
        }
        _ => Err(raise("TypeError", "array indices must be integers")),
    }
}

fn slice_of(o: &Gc<ap_obj::PyObject>) -> Vec<Value> {
    o.slice_parts
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

/// (lo, hi, step) clamped for step>0 (iterate lo..hi); step<0 returns
/// (lo=stop, hi=start) span for reverse iteration.
fn slice_window(parts: &[Value], n: i64) -> (i64, i64, i64) {
    let g = |i: usize, dflt: i64| -> i64 {
        parts
            .get(i)
            .map(|v| match v {
                Value::None => dflt,
                other => other.as_int().and_then(|x| x.to_i64()).unwrap_or(dflt),
            })
            .unwrap_or(dflt)
    };
    let raw_step = {
        let s = g(2, 1);
        if s == 0 {
            1
        } else {
            s
        }
    };
    let has_stop = parts
        .get(1)
        .map(|v| !matches!(v, Value::None))
        .unwrap_or(false);
    if raw_step > 0 {
        let mut lo = g(0, 0);
        let mut hi = g(1, n);
        if lo < 0 {
            lo = (n + lo).max(0);
        }
        if hi < 0 {
            hi = (n + hi).max(0);
        }
        (lo.min(n), hi.min(n), raw_step)
    } else {
        // Reverse: iterate k from start-1 down while k > stop.
        let start = {
            let s = g(0, n - 1);
            if s < 0 {
                (n + s).max(-1)
            } else {
                s.min(n - 1).max(-1)
            }
        };
        let stop = if has_stop {
            let s = g(1, -1);
            if s < 0 {
                (n + s).max(-1)
            } else {
                s
            }
        } else {
            -1
        };
        // Return (lo=stop+1, hi=start+1) so the caller iterates hi-1..lo.
        (stop + 1, start + 1, raw_step)
    }
}

// ---------------------------------------------------------------------------
// Differential-facing helpers (the ap-obj hooks cannot reach ap_run, so
// ap-obj reads the state via dict.rs::array_view; these stay here for the
// method-side equality and the pins).
// ---------------------------------------------------------------------------

pub fn array_eq_pub(a: &Value, b: &Value) -> Option<bool> {
    if !(is_array(a) && is_array(b)) {
        return None;
    }
    let sa = arr_state(a).ok()?;
    let sb = arr_state(b).ok()?;
    let ea = element_values(&sa);
    let eb = element_values(&sb);
    Some(
        ea.len() == eb.len()
            && ea
                .iter()
                .zip(eb.iter())
                .all(|(x, y)| ap_obj::dict::values_eq(x, y)),
    )
}

pub fn array_cmp_pub(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    if !(is_array(a) && is_array(b)) {
        return None;
    }
    let sa = arr_state(a).ok()?;
    let sb = arr_state(b).ok()?;
    let ea = element_values(&sa);
    let eb = element_values(&sb);
    let n = ea.len().min(eb.len());
    for k in 0..n {
        match cmp_pair(&ea[k], &eb[k]) {
            Some(std::cmp::Ordering::Equal) => continue,
            Some(o) => return Some(o),
            None => return None,
        }
    }
    Some(ea.len().cmp(&eb.len()))
}

fn cmp_pair(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp_int(y)),
        (Value::Int(x), Value::Float(yf)) => x
            .to_i64()
            .map(|xi| xi as f64)
            .and_then(|xf| xf.partial_cmp(yf)),
        (Value::Float(xf), Value::Int(y)) => y
            .to_i64()
            .map(|yi| yi as f64)
            .and_then(|yf| xf.partial_cmp(&yf)),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y),
        (Value::Str(x), Value::Str(y)) => Some(x.code_points().cmp(&y.code_points())),
        _ => None,
    }
}

pub fn array_add_pub(a: &Value, b: &Value) -> Option<Result<Value, Flow>> {
    let sa = is_array(a);
    let sb = is_array(b);
    if sa && sb {
        let sa = match arr_state(a) {
            Ok(s) => s,
            Err(f) => return Some(Err(f)),
        };
        let sb = match arr_state(b) {
            Ok(s) => s,
            Err(f) => return Some(Err(f)),
        };
        if sa.tc != sb.tc {
            return Some(Err(raise(
                "TypeError",
                "bad argument type for built-in operation",
            )));
        }
        let mut d = sa.data.as_ref().clone();
        d.extend_from_slice(&sb.data);
        return Some(Ok(make_array(sa.tc, d)));
    }
    if !sa && !sb {
        return None;
    }
    // array + non-array (left side array): the can-only-append dialect.
    // non-array + array: None -> the generic engine unsupported-operand
    // error matches CPython ("unsupported operand type(s) for +: 'int'
    // and 'array.array'" once the type_name override is in place).
    if sa {
        return Some(Err(raise(
            "TypeError",
            format!(
                "can only append array (not \"{}\") to array",
                type_name_of(b)
            ),
        )));
    }
    None
}

pub fn array_mul_pub(a: &Value, b: &Value) -> Option<Result<Value, Flow>> {
    let (arr, mult) = if is_array(a) {
        (a, b)
    } else if is_array(b) {
        (b, a)
    } else {
        return None;
    };
    let st = match arr_state(arr) {
        Ok(s) => s,
        Err(f) => return Some(Err(f)),
    };
    match mult.as_int().and_then(|x| x.to_i64()) {
        Some(k) => Some(Ok(make_array(
            st.tc,
            repeat_bytes(st.data.as_ref(), k.max(0)),
        ))),
        None => Some(Err(raise(
            "TypeError",
            format!(
                "can't multiply sequence by non-int of type '{}'",
                type_name_of(mult)
            ),
        ))),
    }
}

// ---------------------------------------------------------------------------
// Attribute surface (native_attr "array.array" arm) — methods bind as
// dotted bound markers, .typecode/.itemsize are plain values (the
// memoryview_attr posture).
// ---------------------------------------------------------------------------

pub const ARRAY_METHODS: &[&str] = &[
    "append",
    "buffer_info",
    "byteswap",
    "clear",
    "count",
    "extend",
    "frombytes",
    "fromfile",
    "fromlist",
    "index",
    "insert",
    "pop",
    "remove",
    "reverse",
    "tobytes",
    "tofile",
    "tolist",
    "tounicode",
    "fromunicode",
];

/// gh #483: CPython 3.14 dir(array.array instance) (probe3 byte-exact).
pub const ARRAY_INSTANCE_DIR: &[&str] = &[
    "__add__",
    "__buffer__",
    "__class__",
    "__class_getitem__",
    "__contains__",
    "__copy__",
    "__deepcopy__",
    "__delattr__",
    "__delitem__",
    "__dir__",
    "__doc__",
    "__eq__",
    "__format__",
    "__ge__",
    "__getattribute__",
    "__getitem__",
    "__getstate__",
    "__gt__",
    "__hash__",
    "__iadd__",
    "__imul__",
    "__init__",
    "__init_subclass__",
    "__iter__",
    "__le__",
    "__len__",
    "__lt__",
    "__module__",
    "__mul__",
    "__ne__",
    "__new__",
    "__reduce__",
    "__reduce_ex__",
    "__release_buffer__",
    "__repr__",
    "__rmul__",
    "__setattr__",
    "__setitem__",
    "__sizeof__",
    "__str__",
    "__subclasshook__",
    "append",
    "buffer_info",
    "byteswap",
    "clear",
    "count",
    "extend",
    "frombytes",
    "fromfile",
    "fromlist",
    "fromunicode",
    "index",
    "insert",
    "itemsize",
    "pop",
    "remove",
    "reverse",
    "tobytes",
    "tofile",
    "tolist",
    "tounicode",
    "typecode",
];

pub fn array_attr(obj: &Value, name: &str) -> Option<Value> {
    let st = arr_state(obj).ok()?;
    match name {
        "typecode" => return Some(s(&st.tc.to_string())),
        "itemsize" => return Some(Value::Int(Int::from_i64(st.itemsize))),
        _ => {}
    }
    let mname = if ARRAY_METHODS.contains(&name)
        || matches!(
            name,
            "__len__"
                | "__getitem__"
                | "__setitem__"
                | "__delitem__"
                | "__iter__"
                | "__contains__"
                | "__repr__"
                | "__bool__"
                | "__reduce__"
                | "__iadd__"
                | "__imul__"
        ) {
        format!("array.{name}")
    } else {
        return None;
    };
    let bm = ap_obj::PyObject::with_self(ap_obj::ObjKind::BoundMethod, mname.clone(), obj.clone());
    *bm.func.lock().unwrap_or_else(|p| p.into_inner()) =
        Some(crate::builtins_modules::marker(&mname));
    Some(Value::Obj(bm))
}
