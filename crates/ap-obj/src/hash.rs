//! Python hashing, byte-exact where the spec pins it (S-01-35..S-01-39).
//!
//! - `hash(int)` = `v mod (2^61 - 1)`, negatives negated, `-1 → -2`
//!   (S-01-36; modulus 2305843009213693951).
//! - `hash(float)` = CPython's frexp/28-bit-lane folding of the mantissa
//!   into the same modulus (S-01-37); integral floats hash as their int,
//!   `hash(inf) == 314159`, `hash(-0.0) == 0`. NaN is UNSPECIFIED — we
//!   return a fixed constant (documented; never asserted by corpus).
//! - `hash(str)` / `hash(bytes)`: siphash13 with the zero seed key layout
//!   (PYTHONHASHSEED=0). Salted per process in CPython (S-01-38 UNSPECIFIED);
//!   pinning to 0 makes in-process and cross-process values deterministic.
//!   Empty string/bytes hash to 0 (CPython special case, seed-independent).
//! - `hash(bool)` = hash of the int value (S-01-35: hash(True) == 1).
//! - `hash(tuple)` = CPython 3.14's xxHash-based fold (PSF tupleobject.c
//!   transcription; probed byte-exact).
//! - `hash(frozenset)` = CPython's order-independent shuffle-bits XOR fold
//!   (PSF setobject.c transcription; probed byte-exact, S-01-26).
//! - `hash(list/dict/set)` raises `TypeError: unhashable type: '...'`
//!   (S-01-39).
//!
//! The non-salted choices are safe because C-26/S-01-25 make set iteration
//! order and string hash VALUES unobservable in conforming programs — the
//! invariant that survives is `a == b ⇒ hash(a) == hash(b)` (S-01-35).

use crate::exc::PyException;
use crate::int::{Gc, Int};
use crate::value::Value;
use num_bigint::BigUint;
use num_traits::ToPrimitive;

/// `sys.hash_info.modulus` = 2^61 - 1 (S-01-36).
pub const HASH_MODULUS: u64 = (1u64 << 61) - 1;
/// `sys.hash_info.inf` = 314159 (S-01-37).
pub const HASH_INF: i64 = 314159;
/// Our pinned value for NaN (UNSPECIFIED per S-01-37; never corpus-asserted).
pub const HASH_NAN: i64 = 0;

/// gh #392: a monotonically increasing token minted once per DISTINCT NaN
/// float object (thread_local counter; NaN floats are inline `f64`s in
/// `Value`, so there is no address to take — CPython's identity signal
/// comes from the object header, ours must come from this mint table).
///
/// The counter starts at 1 so the sentinel slot `None` stays "plain
/// value-equal NaN". Anchors are never compared ACROSS threads (every
/// mint/compare of a given float object happens on its creating thread —
/// the GIL v1 scheduler only moves whole Values through locks, not
/// half-minted state), so `Relaxed` ordering is sufficient: each thread
/// observes its own increments exactly, and the table is only READ under
/// the same thread's registry.
pub(crate) fn mint_nan_anchor() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
/// The 64-bit siphash13 zero-key layout: `PYTHONHASHSEED=0`.
const SIP_K0: u64 = 0;
const SIP_K1: u64 = 0;

/// Python `hash()` for any v1 value. `Err` for unhashable types (list, dict,
/// set) with the exact S-01-39 text.
pub fn py_hash(v: &Value) -> Result<i64, PyException> {
    match v {
        Value::None => Ok(crate::NONE_HASH),
        Value::Bool(b) => Ok(if *b { 1 } else { 0 }),
        Value::Int(i) => hash_int(i),
        Value::Float(f) => Ok(hash_f64(*f)),
        // gh #674 pn19: complex hashes as CPython's combine —
        // hash(real) + imag * 1_000_003 mod 2^61-1 (pyhash.c
        // _Py_HashPointer-free formula; hash(3+4j) == 3 + 4*1000003).
        Value::Obj(o) if o.kind == crate::object::ObjKind::Opaque && o.name == "complex" => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let r = attrs.get(&crate::value::Value::Str(crate::PyString::new("real")));
            let i = attrs.get(&crate::value::Value::Str(crate::PyString::new("imag")));
            if let (Some(crate::value::Value::Float(re)), Some(crate::value::Value::Float(im))) =
                (r, i)
            {
                let hr = hash_f64(re) as i128;
                let hi = hash_f64(im) as i128;
                let combined = (hr + hi * 1_000_003).rem_euclid(HASH_MODULUS as i128);
                let h = combined as i64;
                Ok(if h == -1 { -2 } else { h })
            } else {
                // Malformed pair: fall through to identity (unreachable via
                // make_complex_value, which always parks both floats).
                py_hash(&Value::Obj(o.clone()))
            }
        }
        Value::Str(sv) => Ok(sv.py_hash()),
        Value::Bytes(b) => Ok(hash_bytes(b)),
        Value::Tuple(t) => {
            let lanes: Vec<i64> = t.iter().map(py_hash).collect::<Result<Vec<_>, _>>()?;
            Ok(hash_tuple_lanes(lanes, t.len()))
        }
        Value::List(_) => Err(PyException::unhashable("list")),
        Value::Dict(_) => Err(PyException::unhashable("dict")),
        Value::Set(_) => Err(PyException::unhashable("set")),
        Value::Frozen(s) => {
            // CPython's frozenset hash: order-independent shuffle-bits fold
            // (setobject.c transcription; already probed byte-exact in the
            // 02.01 differential suite).
            let hashes = s.element_hashes()?;
            Ok(hash_frozenset_lanes(&hashes))
        }
        Value::Ellipsis => Ok(crate::ELLIPSIS_HASH),
        // Generic objects hash by identity (default object.__hash__):
        // pointer-based, process-lifetime stable, never -1.
        // Exception: weakref tokens hash BY TARGET (CPython ref semantics —
        // refs to the same object dedupe in sets/dicts; WeakSet/WKD keys).
        Value::Obj(o) => {
            // gh #493 (shared root 491/493/484/485): union markers hash by
            // their member set — CPython types.UnionType.__hash__ is
            // hash(frozenset(__args__)), so equal unions hash EQUAL across
            // every construction face and arm order (the frozenset fold is
            // order-independent by construction). Members are the
            // canonicalized arms (None already normalized to NoneType at
            // construction; legacy bare-None arms hash as None, matching
            // the NoneType value's hash slot in the eq layer).
            if (o.kind == crate::object::ObjKind::Namespace && o.name == "_Union")
                || (o.kind == crate::object::ObjKind::Opaque && o.name == "__union__")
            {
                let members = o
                    .slice_parts
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                let lanes = members
                    .iter()
                    .map(|m| match m {
                        Value::None => Ok(crate::NONE_HASH),
                        other => py_hash(other),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(hash_frozenset_lanes(&lanes));
            }
            // gh #223: select.kevent is UNHASHABLE in CPython (mutable
            // fields, __hash__ = None).
            if o.kind == crate::object::ObjKind::Opaque && o.name == "select.kevent" {
                return Err(PyException::unhashable("select.kevent"));
            }
            // A-4 item 1: bytearray is UNHASHABLE in CPython (mutable buffer)
            // — hash(bytearray(b'a')) raises TypeError exactly like list/dict.
            if o.kind == crate::object::ObjKind::Opaque
                && o.name == "bytearray"
                && crate::dict::bytearray_data(o).is_some()
            {
                return Err(PyException::unhashable("bytearray"));
            }
            // gh #483: array.array is UNHASHABLE (CPython 3.14.7 probe:
            // TypeError: unhashable type: 'array.array').
            if o.kind == crate::object::ObjKind::Opaque
                && o.name == "array.array"
                && crate::dict::array_view(o).is_some()
            {
                return Err(PyException::unhashable("array.array"));
            }
            // Plan 10 S2: memoryview hashes BY CONTENT when read-only
            // (hash(mv) == hash(bytes) per CPython buffer semantics);
            // writable views raise ValueError "cannot hash writable
            // memoryview object" (CPython dialect).
            if o.kind == crate::object::ObjKind::Opaque && o.name == "memoryview" {
                let (writable, ndim, format) = {
                    let ab = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let writable = !matches!(ab.get_str("<readonly>"), Some(Value::Bool(true)));
                    // --- sl-460 (gh #460) --- the N-D face: CPython
                    // restricts hashing to byte formats (1-D); an N-D or
                    // non-byte-format view raises the pinned ValueError.
                    let ndim = ab
                        .get_str("<ndim>")
                        .and_then(|v| v.as_int())
                        .and_then(|v| v.to_i64())
                        .unwrap_or(1);
                    let format = match ab.get_str("<format>") {
                        Some(Value::Str(x)) => x.as_str().to_string(),
                        _ => "B".to_string(),
                    };
                    (writable, ndim, format)
                };
                if writable {
                    return Err(crate::exc::PyException {
                        class: "ValueError",
                        message: "cannot hash writable memoryview object".to_string(),
                        tb_frames: Vec::new(),
                    });
                }
                if ndim > 1 || !matches!(format.as_str(), "B" | "b" | "c") {
                    return Err(crate::exc::PyException {
                        class: "ValueError",
                        message: "memoryview: hashing is restricted to formats 'B', 'b' or 'c'"
                            .to_string(),
                        tb_frames: Vec::new(),
                    });
                }
                if let Some(d) = crate::dict::memoryview_bytes(o) {
                    return Ok(hash_bytes(&d));
                }
            }
            if let Some(t) = crate::value::weakref_target_addr(o) {
                return Ok(hash_i64(t as i64));
            }
            // W111: int-payload instances (IntEnum members built through the
            // int.__new__(cls, v) derived-instance shape) hash by PAYLOAD —
            // CPython: hash(member) == hash(int value); dict keys keyed by
            // the numeric value (http.client.responses[200]).
            if o.kind == crate::object::ObjKind::UserInstance {
                if std::env::var_os("APX_HASHDBG").is_some() {
                    eprintln!("[HASHDBG] py_hash user-instance {}", o.name);
                }
                // Issue #172: clone the attrs dict HANDLE under the attrs
                // guard, release it, THEN probe. The generic `.get()` can
                // guard-release-replay its probe, whose values_eq payload
                // arms re-lock this instance's attrs — holding the guard
                // across get() self-deadlocks a self-keyed instance dict
                // (`d = c.__dict__; d[c] = 0; hash(c)` / any re-hash).
                // With the guard down, `get`'s own replay is lock-safe.
                let attrs = {
                    let a = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    a.clone()
                }; // attrs guard released here
                if let Some(crate::Value::Int(n)) =
                    attrs.get(&crate::Value::Str(crate::PyString::new("__ap_int__")))
                {
                    return hash_int(&n);
                }
                // 02.08 (s024 StrEnum): members whose class MRO contains
                // "StrEnum" hash by their _value_ (str.__hash__ via the str
                // base) — hash(SC.A) == hash("a"). Str-derived wrappers ALSO
                // park __ap_str__ (str.__new__(cls, v) path).
                // 02.08 deadlock fix: the chained `.get(..).or_else(|| re-lock)`
                // held the first attrs guard across the or_else re-lock —
                // self-deadlock on ANY instance without _value_ (every plain
                // user instance hashed → hang). Sequence the two probes so
                // each guard drops before the next lock.
                let str_payload = attrs
                    .get(&crate::Value::Str(crate::PyString::new("_value_")))
                    .or_else(|| attrs.get(&crate::Value::Str(crate::PyString::new("__ap_str__"))));
                if let Some(crate::Value::Str(s)) = str_payload {
                    return Ok(s.py_hash());
                }
                // gh #537: bytearray-DERIVED instances are UNHASHABLE
                // (CPython: bytearray.__hash__ is None, inherited through
                // the MRO — hash(BA(b'a')) raises "unhashable type: 'BA'"
                // with the subclass name). Sits BEFORE the bytes-payload
                // arm (the payload probe alone would hash it).
                if attrs
                    .get(&crate::Value::Str(crate::PyString::new("__ap_bytes__")))
                    .is_some()
                {
                    let ba_derived = o
                        .class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|t| {
                            t.mro
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .iter()
                                .any(|m| m.name == "bytearray")
                        })
                        .unwrap_or(false);
                    if ba_derived {
                        let tname = o
                            .class_ref
                            .read()
                            .unwrap_or_else(|p| p.into_inner())
                            .as_ref()
                            .map(|t| t.name.clone())
                            .unwrap_or_else(|| "bytearray".to_string());
                        return Err(PyException::unhashable(&tname));
                    }
                }
                // gh #249: bytes-derived instances hash as their bytes
                // payload (CPython: bytes.__hash__ of the C layout) —
                // B(b'k') is a dict key equal to b'k'.
                if let Some(crate::Value::Bytes(b)) =
                    attrs.get(&crate::Value::Str(crate::PyString::new("__ap_bytes__")))
                {
                    return Ok(hash_bytes(b.as_ref()));
                }
                // gh #312 (IntEnum semantics): members whose _value_ is
                // NUMERIC (IntEnum/IntFlag) hash by that payload — CPython:
                // hash(member) == hash(int value). The str probe above only
                // served the StrEnum band; int-valued members fell through
                // to the identity hash (hash(SIGTERM) != hash(15)).
                // gh #569 family 7 correction: CPython 3.14 hashes a member
                // by its MIXIN (__hash__ = int.__hash__ only when the MRO
                // has an int base). A PLAIN Enum member (no int base) keeps
                // object.__hash__ = IDENTITY even when _value_ is an int —
                // hash(Plain.A) != hash(_value_) there. Gate the payload arm
                // on the class MRO carrying an int base.
                if let Some(crate::Value::Int(n)) =
                    attrs.get(&crate::Value::Str(crate::PyString::new("_value_")))
                {
                    let int_mixin = o
                        .class_ref
                        .read()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(|t| {
                            t.mro
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .iter()
                                .any(|m| m.name == "int")
                        })
                        .unwrap_or(false);
                    if int_mixin {
                        return hash_int(&n.clone());
                    }
                }
            }
            // gh #456: PEP 585 aliases hash structurally (CPython
            // GenericAlias.__hash__ combines origin+args) — equal aliases
            // must share a hash so dict/set keying behaves. Rides the
            // tuple hash of (origin, args): CPython uses the same
            // (origin, args) tuple digest.
            if o.kind == crate::object::ObjKind::Namespace
                && (o.name == "GenericAlias" || o.name == "_GenericAlias")
            {
                let pair_v = {
                    let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let origin = attrs.get(&crate::Value::Str(crate::PyString::new("__origin__")));
                    let args = attrs.get(&crate::Value::Str(crate::PyString::new("__args__")));
                    match (origin, args) {
                        (Some(xo), Some(xa)) => {
                            Some(crate::Value::Tuple(Gc::new(crate::value::Tuple(vec![
                                xo.clone(),
                                xa.clone(),
                            ]))))
                        }
                        _ => None,
                    }
                };
                if let Some(pv) = pair_v {
                    return py_hash(&pv);
                }
            }
            // gh #655 (R4): the USER __hash__ consult — the container-keying
            // face must answer the product __hash__ slot (special_lookup
            // tristate, the same shape builtin hash() runs), not the
            // identity fallthrough below. hash(obj) already dispatched the
            // user override; dict/set keying (PyDict::hash_key →
            // PyDict::hash_of → py_hash, PySet::add/contains) bypassed it,
            // so two equal-but-distinct frozen-eq dataclass instances never
            // collided (c28 RED: {F(1), F(1)} stayed len 2). The dispatch
            // lives in ap-run (special_lookup + call_value); ap-obj stays
            // interpreter-free via the runtime-installed hook (the
            // DICT_USER_EQ_HOOK / install_user_eq_hook pattern). None =
            // no product route (or the hook isn't installed in this embed):
            // the identity terminal below keeps every pre-#655 answer
            // byte-identical.
            if let Some(hook) = crate::dict::USER_HASH_HOOK.get() {
                if o.kind == crate::object::ObjKind::UserInstance {
                    // The Arc-handle clone keeps object IDENTITY — the user
                    // __hash__ body may read __dict__/fields of the subject.
                    match hook(&crate::Value::Obj(o.clone())) {
                        // The unhashable face (None-slot __hash__ / __eq__
                        // without __hash__) rides out verbatim — CPython's
                        // dict insert raises it at the same point.
                        Some(Err(e)) => return Err(e),
                        Some(Ok(h)) => {
                            return Ok(if h == -1 { -2 } else { h });
                        }
                        // No product __hash__ face: identity hash.
                        None => {}
                    }
                }
            }
            let h = crate::value::addr_of(o) as i64;
            Ok(if h == -1 { -2 } else { h })
        }
    }
}

/// `hash(int)` (S-01-36): `v mod (2^61-1)`, sign preserved, `-1 → -2`.
pub fn hash_int(v: &Int) -> Result<i64, PyException> {
    match v.to_i64() {
        Some(x) => Ok(hash_i64(x)),
        None => {
            let b = v.as_big().ok_or_else(|| PyException::unhashable("int"))?;
            let mag = b.magnitude();
            let m = biguint_mod_hashmod(mag);
            let mut h = m as i64;
            if v.is_negative() {
                h = -h;
            }
            Ok(if h == -1 { -2 } else { h })
        }
    }
}

/// i64 fast path: same modulus arithmetic on non-negative residue.
///
/// Issue #66: |x| < p needs no division — x mod p IS x (and CPython's
/// long_hash returns the value itself for small ints; only -1 remaps).
/// The u64 `%` (20-30 cycles) was paid on EVERY int dict probe/insert in
/// the P09 profile (hash_int delegates here for every Smi).
pub fn hash_i64(x: i64) -> i64 {
    // p = HASH_MODULUS = 2^61 - 1 (fits in i64).
    const P: i64 = 0x1fff_ffff_ffff_ffff;
    if x > -P && x < P {
        return if x == -1 { -2 } else { x };
    }
    let m = (x.unsigned_abs() % HASH_MODULUS) as i64;
    let h = if x < 0 { -m } else { m };
    if h == -1 {
        -2
    } else {
        h
    }
}

/// Reduce a bigint magnitude modulo 2^61-1. The modulus is prime and < 2^61,
/// so plain BigUint modulo works and is exact.
fn biguint_mod_hashmod(mag: &BigUint) -> u64 {
    let modulus = num_bigint::BigUint::from(HASH_MODULUS);
    (mag % &modulus).to_u64().unwrap_or(0)
}

/// `hash(float)` (S-01-37): CPython's `_Py_HashDouble` (pyhash.c 3.14.0).
/// Integral values hash as their int; the mantissa is folded 28 bits at a
/// time into the 61-bit modulus; exponent rotation at the end.
pub fn hash_f64(v: f64) -> i64 {
    if !v.is_finite() {
        if v.is_infinite() {
            return if v > 0.0 { HASH_INF } else { -HASH_INF };
        }
        return HASH_NAN;
    }
    // Integral values hash as their exact int value, whatever the magnitude
    // (S-01-37: `hash(2.0) == 2`; `hash(2**53 + 0.0)` == 9007199254740992).
    let truncated = v.trunc();
    if truncated == v && v.abs() < 9.007_199_254_740_992e15 * 8.0 {
        // |v| < 2^56: exact i64 view exists for the integral part up to 2^63.
        if let Some(i) = truncated.to_i64() {
            return hash_i64(i);
        }
    }
    // General case: 28-bit-lane fold (CPython pyhash.c _Py_HashDouble).
    let (mut m, mut e) = frexp(v);
    let sign: i64 = if m < 0.0 {
        m = -m;
        -1
    } else {
        1
    };
    let mut x: u64 = 0;
    while m != 0.0 {
        x = ((x << 28) & HASH_MODULUS) | (x >> (61 - 28));
        m *= 268_435_456.0; // 2^28
        e -= 28;
        let y = m as u64; // integer part
        m -= y as f64;
        x += y;
        if x >= HASH_MODULUS {
            x -= HASH_MODULUS;
        }
    }
    // fold the exponent in: e mod 61 (negative-aware, C-style)
    let e = if e >= 0 {
        (e % 61) as u32
    } else {
        (61 - 1 - ((-1 - e) % 61)) as u32
    };
    x = ((x << e) & HASH_MODULUS) | (x >> (61 - e));
    let h = (x as i64).wrapping_mul(sign);
    if h == -1 {
        -2
    } else {
        h
    }
}

/// C `frexp`: (mantissa in [0.5, 1), exponent). Rust has this in libm as
/// `f64::frexp` under std? It's not stable std — hand-roll it.
fn frexp(v: f64) -> (f64, i32) {
    if v == 0.0 {
        return (v, 0);
    }
    let bits = v.to_bits();
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    if raw_exp == 0 {
        // subnormal: scale up by 2^52 and recompute
        let scaled = v * (1u64 << 52) as f64;
        let (m, e) = frexp(scaled);
        return (m, e - 52);
    }
    let m = f64::from_bits((bits & !(0x7ffu64 << 52)) | (1022u64 << 52));
    (m, raw_exp - 1022)
}

/// `hash(str)` / `hash(bytes)`: siphash13 with zero keys; empty input -> 0
/// (CPython `_Py_HashBytes` special case, seed-independent — probed).
pub fn hash_bytes(data: &[u8]) -> i64 {
    if data.is_empty() {
        return 0;
    }
    let r = siphash13(SIP_K0, SIP_K1, data);
    r as i64
}

/// CPython 3.14 tuple hash (tupleobject.c): xxHash64-style fold.
/// Probed byte-exact: `hash((1,2)) == -3550055125485641917`.
pub fn hash_tuple_lanes(lanes: impl IntoIterator<Item = i64>, len: usize) -> i64 {
    const P1: u64 = 11_400_714_785_074_694_791;
    const P2: u64 = 14_029_467_366_897_019_727;
    const P5: u64 = 2_870_177_450_012_600_261;
    let mut acc: u64 = P5;
    for lane in lanes {
        acc = acc.wrapping_add((lane as u64).wrapping_mul(P2));
        acc = acc.rotate_left(31);
        acc = acc.wrapping_mul(P1);
    }
    // add input length, mangled to keep hash(())'s historical value
    acc = acc.wrapping_add(len as u64 ^ (P5 ^ 3527539));
    if acc == u64::MAX {
        acc = 1_546_275_796;
    }
    acc as i64
}

/// CPython 3.14 frozenset hash (setobject.c): order-independent shuffle-bit
/// XOR fold. Probed byte-exact: `hash(frozenset({1,2})) == -1826646154956904602`.
pub fn hash_frozenset_lanes(elem_hashes: &[i64]) -> i64 {
    fn shuffle_bits(h: u64) -> u64 {
        ((h ^ 89869747) ^ (h << 16)).wrapping_mul(3644798167)
    }
    let mut hash: u64 = 0;
    for &eh in elem_hashes {
        hash ^= shuffle_bits(eh as u64);
    }
    // factor in the entry count
    hash ^= ((elem_hashes.len() as u64) + 1).wrapping_mul(1927868237);
    // disperse nested-frozenset patterns
    hash ^= (hash >> 11) ^ (hash >> 25);
    hash = hash.wrapping_mul(69069).wrapping_add(907133923);
    if hash == u64::MAX {
        hash = 590_923_713;
    }
    hash as i64
}

/// siphash13 (CPython `Python/pyhash.c` 3.14.0, PSF license — byte-exact
/// transcription; verified against live 3.14 with seed 0 and seed 1 keys).
pub fn siphash13(k0: u64, k1: u64, data: &[u8]) -> u64 {
    fn rot(v: u64, c: u32) -> u64 {
        v.rotate_left(c)
    }
    #[inline]
    fn single_round(v0: &mut u64, v1: &mut u64, v2: &mut u64, v3: &mut u64) {
        // HALF_ROUND(v0,v1,v2,v3,13,16)
        *v0 = v0.wrapping_add(*v1);
        *v2 = v2.wrapping_add(*v3);
        *v1 = rot(*v1, 13) ^ *v0;
        *v3 = rot(*v3, 16) ^ *v2;
        *v0 = rot(*v0, 32);
        // HALF_ROUND(v2,v1,v0,v3,17,21)
        *v2 = v2.wrapping_add(*v1);
        *v0 = v0.wrapping_add(*v3);
        *v1 = rot(*v1, 17) ^ *v2;
        *v3 = rot(*v3, 21) ^ *v0;
        *v2 = rot(*v2, 32);
    }
    let b = (data.len() as u64) << 56;
    let mut v0 = k0 ^ 0x736f_6d65_7073_6575;
    let mut v1 = k1 ^ 0x646f_7261_6e64_6f6d;
    let mut v2 = k0 ^ 0x6c79_6765_6e65_7261;
    let mut v3 = k1 ^ 0x7465_6462_7974_6573;
    let mut chunks = data.chunks_exact(8);
    for chunk in &mut chunks {
        let mut mi = [0u8; 8];
        mi.copy_from_slice(chunk);
        let mi = u64::from_le_bytes(mi);
        v3 ^= mi;
        single_round(&mut v0, &mut v1, &mut v2, &mut v3);
        v0 ^= mi;
    }
    let mut tail = b;
    for (i, &byte) in chunks.remainder().iter().enumerate() {
        tail |= (byte as u64) << (8 * i);
    }
    v3 ^= tail;
    single_round(&mut v0, &mut v1, &mut v2, &mut v3);
    v0 ^= tail;
    v2 ^= 0xff;
    single_round(&mut v0, &mut v1, &mut v2, &mut v3);
    single_round(&mut v0, &mut v1, &mut v2, &mut v3);
    single_round(&mut v0, &mut v1, &mut v2, &mut v3);
    (v0 ^ v1) ^ (v2 ^ v3)
}

// Keep the Gc import used even if the bigint arm changes shape later.
#[allow(unused)]
fn _gc_marker(_: &Gc<num_bigint::BigInt>) {}
