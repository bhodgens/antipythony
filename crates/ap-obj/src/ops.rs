//! The v1 operations surface: arithmetic with Python type promotion,
//! `repr()`/`str()` with the digit-limit check, and truthiness entry points.
//!
//! This is the trait/entry surface 02.02's executor calls. Protocol hooks
//! (`__add__` dispatch on user types) wrap these builtins in 02.03.
//!
//! Promotion rules (S-01-6/7/8, C-12..C-16):
//! - bool folds to int (S-01-9); bool ⊕ bool → int (True+True == 2).
//! - int ⊕ int → exact int (smi or bigint, invisible boundary, C-13).
//! - `/` always float (S-01-6); int/int true division is CORRECTLY ROUNDED
//!   even past 2^53 (num-bigint → decimal → f64 parse, matching CPython's
//!   long_true_divide round-half-even).
//! - int ⊕ float and float ⊕ float → IEEE-754 double (S-01-7/8).
//! - int ** negative-int → float (S-01-2); 0 ** -n raises the exact text.
//! - division/modulo by zero raises `ZeroDivisionError: division by zero`
//!   for ALL operand type pairs (A-1: one message, not "float division").
//! - int⊕float ops with a >2^53-magnitude int convert the int CORRECTLY
//!   (no double rounding): convert via decimal parse (exact), matching
//!   CPython's float(int) rounding.

use crate::exc::PyException;
use crate::hash;
use crate::int::{Gc, Int};
use crate::value::{PyString, Tuple, Value};

/// Binary arithmetic ops the executor dispatches on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    TrueDiv,
    FloorDiv,
    Mod,
    Pow,
    LShift,
    RShift,
    BitAnd,
    BitOr,
    BitXor,
}

/// `a <op> b` for numeric (+ sequence-add/mul in the v1 value model).
pub fn binop(a: &Value, op: BinOp, b: &Value) -> Result<Value, PyException> {
    // T121-perf: the hot int/bool arithmetic path skips the full type
    // gauntlet below (measured 61% of worker self-time on the T121 parallel
    // leg). Semantics identical to the numeric_binop int arm.
    if let Some(r) = int_binop(a, op, b) {
        return r;
    }
    // 02.04a fix pass: str % args — printf-style formatting (_py_warnings
    // and much of the stdlib depend on it).
    if op == BinOp::Mod {
        if let Value::Str(fmt) = a {
            // Wave-89 CPython parity: only TUPLES unpack into
            // multiple format args. A LIST right-hand side is ONE
            // value ("%s" % [1,2] formats the whole list — the old
            // element-wise unpack made "%s" % [] → 'None' and
            // multi-element lists TypeError).
            let args: Vec<Value> = match b {
                Value::Tuple(t) => t.0.to_vec(),
                other => vec![other.clone()],
            };
            return crate::str_repr::percent_format(fmt.as_bytes(), &args);
        }
        // gh #429: PEP 461 — `bytes.__mod__` rides the same lazy-fetch
        // spec machinery (flags/width/precision/mapping keys) with the
        // bytes conversion set (%b %s %r %a %d %x %X %o %c %%).
        if let Value::Bytes(fmt) = a {
            let args: Vec<Value> = match b {
                Value::Tuple(t) => t.0.to_vec(),
                other => vec![other.clone()],
            };
            return crate::str_repr::bytes_percent_format(fmt.as_slice(), &args);
        }
    }
    match op {
        BinOp::Add => match (a, b) {
            // B2/F1 step 11: concatenate the WTF-8 BYTES (a lone surrogate
            // is preserved; a `str` cannot hold it).
            (Value::Str(x), Value::Str(y)) => {
                let mut v = Vec::with_capacity(x.as_bytes().len() + y.as_bytes().len());
                v.extend_from_slice(x.as_bytes());
                v.extend_from_slice(y.as_bytes());
                Ok(Value::Str(PyString::from_wtf8(v)))
            }
            (Value::Bytes(x), Value::Bytes(y)) => {
                let mut v = (**x).clone();
                v.extend_from_slice(y);
                Ok(Value::Bytes(Gc::new(v)))
            }
            // A-4 item 1: bytearray + bytes → bytearray (left operand's type,
            // like CPython).
            (Value::Obj(o), Value::Bytes(y)) if is_bytearray(o) => {
                let mut v = bytearray_buf(o);
                v.extend_from_slice(y);
                Ok(make_bytearray_value(v))
            }
            // bytes + bytearray → BYTES (CPython: bytes.__add__ accepts any
            // bytes-like and returns bytes; bytearray is only "promoted" when
            // it is the LEFT operand).
            (Value::Bytes(x), Value::Obj(o)) if is_bytearray(o) => {
                let mut v = (**x).clone();
                v.extend_from_slice(&bytearray_buf(o));
                Ok(Value::Bytes(Gc::new(v)))
            }
            (Value::Obj(x), Value::Obj(y)) if is_bytearray(x) && is_bytearray(y) => {
                let mut v = bytearray_buf(x);
                v.extend_from_slice(&bytearray_buf(y));
                Ok(make_bytearray_value(v))
            }
            (Value::List(x), Value::List(y)) => {
                let mut items = x.items().to_vec();
                items.extend(y.items().iter().cloned());
                Ok(Value::List(crate::value::PyList::from_vec(items)))
            }
            (Value::Tuple(x), Value::Tuple(y)) => {
                let mut items = x.0.clone();
                items.extend(y.0.iter().cloned());
                Ok(Value::Tuple(Gc::new(Tuple(items))))
            }
            // s020: tuple + namedtuple-instance (inspect.getouterframes does
            // `(frame,) + getframeinfo(frame)` — a Traceback IS a
            // _Traceback-namedtuple instance in CPython and tuple-concat
            // walks its payload). Result is a TUPLE per the left operand.
            (Value::Tuple(x), Value::Obj(no)) if no.kind == crate::object::ObjKind::NamedTuple => {
                let mut items = x.0.clone();
                if let Some(Value::List(l)) = no
                    .attrs
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .get(&Value::Str(PyString::new("<values>")))
                {
                    items.extend(l.items().iter().cloned());
                }
                Ok(Value::Tuple(Gc::new(Tuple(items))))
            }
            // 02.03b-fix: tuple + list — vendored importlib concatenates
            // suffix sequences whose tuple-ness differs across the v0 module
            // shims (machinery.all_suffixes paths). Result is a TUPLE,
            // matching the left operand's CPython type.
            (Value::Tuple(x), Value::List(y)) => {
                let mut items = x.0.clone();
                items.extend(y.items().iter().cloned());
                Ok(Value::Tuple(Gc::new(Tuple(items))))
            }
            _ => numeric_binop(a, op, b),
        },
        BinOp::Mul => match (a, b) {
            // sequence repeat: str * int / int * str etc. (S-01-17: int
            // multiplier; negative multiplier → empty)
            (Value::Str(x), Value::Int(_) | Value::Bool(_)) => {
                repeat_str(x.as_bytes(), b.as_int().unwrap())
            }
            (Value::Int(_) | Value::Bool(_), Value::Str(y)) => {
                repeat_str(y.as_bytes(), a.as_int().unwrap())
            }
            (Value::Bytes(x), Value::Int(_) | Value::Bool(_)) => {
                let n = to_repeat_count(b.as_int().unwrap())?;
                let mut v = Vec::with_capacity(x.len().saturating_mul(n));
                for _ in 0..n {
                    v.extend_from_slice(x);
                }
                Ok(Value::Bytes(Gc::new(v)))
            }
            (Value::Int(_) | Value::Bool(_), Value::Bytes(y)) => {
                let n = to_repeat_count(a.as_int().unwrap())?;
                let mut v = Vec::with_capacity(y.len().saturating_mul(n));
                for _ in 0..n {
                    v.extend_from_slice(y);
                }
                Ok(Value::Bytes(Gc::new(v)))
            }
            (Value::List(x), Value::Int(_) | Value::Bool(_)) => {
                let n = to_repeat_count(b.as_int().unwrap())?;
                let mut items = Vec::with_capacity(x.len().saturating_mul(n));
                for _ in 0..n {
                    items.extend(x.items().iter().cloned());
                }
                Ok(Value::List(crate::value::PyList::from_vec(items)))
            }
            (Value::Int(_) | Value::Bool(_), Value::List(y)) => {
                let n = to_repeat_count(a.as_int().unwrap())?;
                let mut items = Vec::with_capacity(y.len().saturating_mul(n));
                for _ in 0..n {
                    items.extend(y.items().iter().cloned());
                }
                Ok(Value::List(crate::value::PyList::from_vec(items)))
            }
            (Value::Tuple(x), Value::Int(_) | Value::Bool(_)) => {
                let n = to_repeat_count(b.as_int().unwrap())?;
                let mut items = Vec::with_capacity(x.len().saturating_mul(n));
                for _ in 0..n {
                    items.extend(x.0.iter().cloned());
                }
                Ok(Value::Tuple(Gc::new(Tuple(items))))
            }
            (Value::Int(_) | Value::Bool(_), Value::Tuple(y)) => {
                let n = to_repeat_count(a.as_int().unwrap())?;
                let mut items = Vec::with_capacity(y.len().saturating_mul(n));
                for _ in 0..n {
                    items.extend(y.0.iter().cloned());
                }
                Ok(Value::Tuple(Gc::new(Tuple(items))))
            }
            _ => numeric_binop(a, op, b),
        },
        _ => numeric_binop(a, op, b),
    }
}

fn to_repeat_count(i: Int) -> Result<usize, PyException> {
    match i.to_i64() {
        Some(n) if n >= 0 => {
            // CPython raises MemoryError for very large repeats (e.g., [1] * 2**62).
            // We cap the repeat count to a reasonable bound to avoid allocation panics.
            if n > 1 << 30 {
                return Err(memory_error());
            }
            usize::try_from(n).map_err(|_| memory_error())
        }
        Some(_) => Ok(0), // negative repeat → empty
        None => Err(memory_error()),
    }
}

fn memory_error() -> PyException {
    PyException::new("MemoryError", "")
}

fn repeat_str(s: &[u8], mult: Int) -> Result<Value, PyException> {
    let n = to_repeat_count(mult)?;
    // B2/F1: repeat the WTF-8 BYTES (surrogate payloads allowed).
    let mut out = Vec::with_capacity(s.len().saturating_mul(n));
    for _ in 0..n {
        out.extend_from_slice(s);
    }
    Ok(Value::Str(PyString::from_wtf8(out)))
}

/// Numeric fast paths + promotion. Sequence/str types were handled above.
/// T121-perf: direct int/bool ⊕ int/bool arithmetic entry. The generic
/// `binop` body is a ~30-arm type gauntlet (str/bytes/list/tuple/set arms,
/// sequence repeat, namedtuple concat) that the hot int loop pays on EVERY
/// operation before reaching `numeric_binop`; profiled at ~61% of worker
/// self-time on the T121 parallel leg. This wrapper answers the pure-int
/// shape immediately and defers everything else to `binop`.
pub fn int_binop(a: &Value, op: BinOp, b: &Value) -> Option<Result<Value, PyException>> {
    // gh #215: bool<op>bool bitwise stays bool (CPython's PyBool slots
    // return the receiver type; True & True is True, not 1) — answer BEFORE
    // the Bool->Int fold below; any int operand widens to int as before.
    if matches!(op, BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor) {
        if let (Value::Bool(xb), Value::Bool(yb)) = (a, b) {
            let v = match op {
                BinOp::BitAnd => xb & yb,
                BinOp::BitOr => xb | yb,
                BinOp::BitXor => xb ^ yb,
                _ => unreachable!(),
            };
            return Some(Ok(Value::Bool(v)));
        }
    }
    let x = match a {
        Value::Int(i) => i,
        Value::Bool(v) => {
            let xi = Int::Smi(i64::from(*v));
            return int_binop(&Value::Int(xi), op, b);
        }
        // gh #429: `b"fmt" % args` must NOT fall through int_binop to the
        // generic unsupported-operand band — route to the PEP 461 layer.
        Value::Bytes(_) if op == BinOp::Mod => return None,
        _ => return None,
    };
    let y = match b {
        Value::Int(i) => i,
        Value::Bool(v) => {
            let yi = Int::Smi(i64::from(*v));
            return int_binop(a, op, &Value::Int(yi));
        }
        _ => return None,
    };
    Some(match op {
        BinOp::Add => Ok(Value::Int(x.add(y))),
        BinOp::Sub => Ok(Value::Int(x.sub(y))),
        BinOp::Mul => Ok(Value::Int(x.mul(y))),
        BinOp::FloorDiv => {
            if y.is_zero() {
                Err(PyException::zero_division())
            } else {
                Ok(Value::Int(x.floor_div(y)))
            }
        }
        BinOp::Mod => {
            if y.is_zero() {
                Err(PyException::zero_division())
            } else {
                Ok(Value::Int(x.rem(y)))
            }
        }
        BinOp::LShift => match shift_amount(y) {
            Ok(n) => Ok(Value::Int(x.shl(n))),
            Err(e) => Err(e),
        },
        BinOp::RShift => match shift_amount(y) {
            Ok(n) => Ok(Value::Int(x.shr(n))),
            Err(e) => Err(e),
        },
        BinOp::BitAnd => Ok(Value::Int(x.bitand(y))),
        BinOp::BitOr => Ok(Value::Int(x.bitor(y))),
        BinOp::BitXor => Ok(Value::Int(x.bitxor(y))),
        BinOp::TrueDiv => true_div_int_int(x, y),
        BinOp::Pow => {
            if y.is_negative() {
                if x.is_zero() {
                    return Some(Err(PyException::zero_to_negative_power()));
                }
                match (int_to_f64_exact(x), int_to_f64_exact(y)) {
                    (Ok(base), Ok(exp)) => Ok(Value::Float(base.powf(exp))),
                    (Err(e), _) | (_, Err(e)) => Err(e),
                }
            } else {
                match x.pow(y) {
                    Some(v) => Ok(Value::Int(v)),
                    None => Err(memory_error()),
                }
            }
        }
        _ => return None,
    })
}

fn numeric_binop(a: &Value, op: BinOp, b: &Value) -> Result<Value, PyException> {
    let a_num = a.as_int().is_some() || matches!(a, Value::Float(_));
    let b_num = b.as_int().is_some() || matches!(b, Value::Float(_));
    if !a_num || !b_num {
        return Err(unsupported_binop(a, op, b));
    }
    // float involved anywhere → float op (S-01-7), except int**int-neg etc.
    let a_float = matches!(a, Value::Float(_));
    let b_float = matches!(b, Value::Float(_));
    if a_float || b_float {
        return float_binop(a, op, b);
    }
    // pure int/bool path
    let (x, y) = (a.as_int().unwrap(), b.as_int().unwrap());
    match op {
        BinOp::Add => Ok(Value::Int(x.add(&y))),
        BinOp::Sub => Ok(Value::Int(x.sub(&y))),
        BinOp::Mul => Ok(Value::Int(x.mul(&y))),
        BinOp::TrueDiv => true_div_int_int(&x, &y),
        BinOp::FloorDiv => {
            check_zero(&y)?;
            Ok(Value::Int(x.floor_div(&y)))
        }
        BinOp::Mod => {
            check_zero(&y)?;
            Ok(Value::Int(x.rem(&y)))
        }
        BinOp::Pow => {
            if y.is_negative() {
                // negative exponent: float result (S-01-2). 0 ** -n raises.
                if x.is_zero() {
                    return Err(PyException::zero_to_negative_power());
                }
                let base = int_to_f64_exact(&x)?;
                let exp = int_to_f64_exact(&y)?;
                return Ok(Value::Float(base.powf(exp)));
            }
            // memory-bound exactness (C-12); exponent sanity: CPython raises
            // OverflowError only when the RESULT cannot fit memory — here
            // the allocation grows until it does or the harness kills us.
            // OBJ-L4 (bughunt 2026-12-01): `pow` signals None for a
            // non-negative exponent too large to materialize (base not in
            // {0,1,-1} and e >= 2^32) — CPython raises MemoryError there
            // (probed 3.14: `2 ** 4294967296` -> MemoryError). Was an
            // `.expect` panic on the truncated path.
            let v = x.pow(&y).ok_or_else(memory_error)?;
            Ok(Value::Int(v))
        }
        BinOp::LShift => {
            let n = shift_amount(&y)?;
            Ok(Value::Int(x.shl(n)))
        }
        BinOp::RShift => {
            let n = shift_amount(&y)?;
            Ok(Value::Int(x.shr(n)))
        }
        // gh #215: bool<op>bool stays bool (CPython's PyBool slots return
        // the receiver type; True & True is True, not 1). Any int operand
        // widens to int as before.
        BinOp::BitAnd => {
            if let (Value::Bool(xb), Value::Bool(yb)) = (a, b) {
                Ok(Value::Bool(xb & yb))
            } else {
                Ok(Value::Int(x.bitand(&y)))
            }
        }
        BinOp::BitOr => {
            if let (Value::Bool(xb), Value::Bool(yb)) = (a, b) {
                Ok(Value::Bool(xb | yb))
            } else {
                Ok(Value::Int(x.bitor(&y)))
            }
        }
        BinOp::BitXor => {
            if let (Value::Bool(xb), Value::Bool(yb)) = (a, b) {
                Ok(Value::Bool(xb ^ yb))
            } else {
                Ok(Value::Int(x.bitxor(&y)))
            }
        }
    }
}

/// Negative shift count → ValueError (probed text), huge count → memory.
fn shift_amount(y: &Int) -> Result<u64, PyException> {
    match y.to_i64() {
        // CPython raises MemoryError once the RESULT cannot be allocated
        // (probed V002: 1 << (2**62) -> MemoryError, not an allocation
        // abort). Any shift beyond i32 bits cannot fit a heap-constrained
        // bigint in v0; raise the exact text before allocating.
        Some(n) if n >= 0 => {
            if n > (1 << 31) {
                return Err(memory_error());
            }
            Ok(n as u64)
        }
        Some(_) => Err(PyException::new("ValueError", "negative shift count")),
        None => Err(memory_error()),
    }
}

fn check_zero(y: &Int) -> Result<(), PyException> {
    if y.is_zero() {
        Err(PyException::zero_division())
    } else {
        Ok(())
    }
}

/// int / int → float, correctly rounded (S-01-6, C-14): when the quotient
/// exceeds float range, CPython raises
/// `OverflowError: integer division result too large for a float` (probed:
/// `10**400 / 1`) — even though both operands convert individually. The
/// exact-rounded quotient is computed via decimal long division of the
/// top digits (cheap approximation of CPython's l_divmod handling: exact
/// rounding is what matters, and decimal-parse gives it).
fn true_div_int_int(x: &Int, y: &Int) -> Result<Value, PyException> {
    if y.is_zero() {
        return Err(PyException::zero_division());
    }
    // Fast path: both fit i64 AND each converts to f64 EXACTLY (|v| <=
    // 2^53). gh #423/#424: 576460752303423488/12009599006321323 through
    // two inexact f64 operands produced 47.99999999999999 where CPython's
    // correctly-rounded num/den answers 48.0 — the quotient of two rounded
    // operands carries the operands' rounding error. Above 2^53 take the
    // 45-digit decimal long-division path (its parse is correctly rounded).
    if let (Some(a), Some(b)) = (x.to_i64(), y.to_i64()) {
        const F53: i64 = 1i64 << 53;
        if a.abs() <= F53 && b.abs() <= F53 {
            return Ok(Value::Float(a as f64 / b as f64));
        }
    }
    // General: correctly-rounded binary long division (gh #423/#424).
    // CPython's int/int true division rounds the exact quotient to nearest,
    // ties to even, at the f64 mantissa — the old 45-digit decimal-string
    // route TRUNCATED before the f64 parse, and an engineered ratio whose
    // exact value lands exactly ON an f64 rounding midpoint (e.g.
    // 12009599006321323/576460752303423488) lost the tie to even.
    {
        let neg_q = x.is_negative() != y.is_negative();
        let (xm, ym) = (x.abs(), y.abs());
        let xbits = xm.to_radix_digits(2).len() as i64;
        let ybits = ym.to_radix_digits(2).len() as i64;
        // Scale so the quotient has >= 56 significant bits (53 mantissa +
        // guard + rounding slack).
        let shift = (56 + ybits - xbits).max(0) as u64;
        let scaled = xm.shl(shift);
        // Overflow pre-check: quotient magnitude vs the f64 exponent range.
        // |num/den| >= 2^1024 → OverflowError (CPython
        // "integer division result too large for a float").
        let q_exp = xbits - ybits; // floor(log2(|q|)) ∈ {q_exp-1, q_exp}
        if q_exp > 1024 {
            return Err(PyException::int_div_too_large_for_float());
        }
        let q = scaled.floor_div(&ym);
        let r = scaled.rem(&ym);
        let sticky = !r.is_zero();
        let qbits = q.to_radix_digits(2).len() as i64;
        if qbits <= 53 {
            // Small quotient: value = q × 2^-shift, ONE rounding (a
            // step-wise /= 2 loop double-rounds odd quotients at the
            // subnormal edge).
            let v = ldexp2(q.to_f64().unwrap_or(f64::INFINITY), -(shift as i32));
            if v.is_infinite() {
                return Err(PyException::int_div_too_large_for_float());
            }
            return Ok(Value::Float(if neg_q { -v } else { v }));
        }
        // Keep 53 bits, guard bit + sticky for the rest (IEEE round-to-
        // nearest, ties-to-even — CPython's l_divmod semantics).
        let drop = (qbits - 53) as u64;
        let mant_int = q.shr(drop);
        let guard = q.shr(drop - 1).bitand(&Int::from_i64(1)).to_i64() == Some(1);
        let mant = mant_int.to_i64().unwrap_or(0) as u64;
        let mant = if guard && (sticky || mant & 1 == 1) {
            mant + 1 // round up; a clean tie with an EVEN mantissa stays down
        } else {
            mant
        };
        // mant holds the top 53 bits: weight 2^drop; v = mant × 2^(drop-shift)
        // — ONE multiply by an exact power of two, no intermediate rounding.
        let v = ldexp2(mant as f64, drop as i32 - shift as i32);
        if v.is_infinite() {
            return Err(PyException::int_div_too_large_for_float());
        }
        Ok(Value::Float(if neg_q { -v } else { v }))
    }
}

/// Exact 2^e scaling with a single final rounding (f64::powi is not
/// guaranteed exact for large exponents). Steps subnormal targets in
/// exact-power chunks so only the last multiply can round; e > 1023
/// scales to INFINITY, deep underflow to ±0.0 — the f64 results the
/// scale produces either way.
fn ldexp2(m: f64, e: i32) -> f64 {
    if m == 0.0 || !m.is_finite() {
        return m;
    }
    let (mut m, mut e) = (m, e);
    while e < -1022 && m != 0.0 && m.is_finite() {
        m *= f64::from_bits(((-1000 + 1023) as u64) << 52); // exact 2^-1000
        e += 1000;
    }
    if e > 1023 {
        return f64::INFINITY;
    }
    if e >= -1022 {
        m * f64::from_bits((((e + 1023) as u64) & 0x7ff) << 52)
    } else {
        // e in (-∞, -1022) with m already flushed to 0 by the loop steps.
        0.0f64.copysign(m)
    }
}

/// float-involved op (S-01-7/8, C-16). The int operand converts exactly.
fn float_binop(a: &Value, op: BinOp, b: &Value) -> Result<Value, PyException> {
    // str/bytes reached here = unsupported pairing
    if !matches!(a, Value::Float(_) | Value::Int(_) | Value::Bool(_))
        || !matches!(b, Value::Float(_) | Value::Int(_) | Value::Bool(_))
    {
        return Err(unsupported_binop(a, op, b));
    }
    let af = value_as_f64(a)?;
    let bf = value_as_f64(b)?;
    let r: f64 = match op {
        BinOp::Add => af + bf,
        BinOp::Sub => af - bf,
        BinOp::Mul => af * bf,
        BinOp::TrueDiv => {
            if bf == 0.0 {
                return Err(PyException::zero_division());
            }
            af / bf
        }
        BinOp::FloorDiv => {
            if bf == 0.0 {
                return Err(PyException::zero_division());
            }
            // CPython float__floordiv_ (S-01-3 for floats)
            (af / bf).floor()
        }
        BinOp::Mod => {
            // 02.04a fix pass: str % args — printf-style formatting
            // (_py_warnings, and stdlib at large, rely on it).
            if let Value::Str(fmt) = a {
                let args: Vec<Value> = match b {
                    Value::Tuple(t) => t.0.to_vec(),
                    Value::List(l) => l.items().to_vec(),
                    other => vec![other.clone()],
                };
                return crate::str_repr::percent_format(fmt.as_bytes(), &args);
            }
            // gh #429: PEP 461 — float-path % on a bytes format routes to
            // bytes_percent_format before the fmod math.
            if let Value::Bytes(fmt) = a {
                let args: Vec<Value> = match b {
                    Value::Tuple(t) => t.0.to_vec(),
                    other => vec![other.clone()],
                };
                return crate::str_repr::bytes_percent_format(fmt.as_slice(), &args);
            }
            if bf == 0.0 {
                return Err(PyException::zero_division());
            }
            // float_rem: fmod + sign-of-divisor fix (transcribed from
            // floatobject.c, matches S-01-4 float analogue)
            let mut m = af % bf; // Rust % == C fmod for floats
            if m != 0.0 {
                if (bf < 0.0) != (m < 0.0) {
                    m += bf;
                }
            } else {
                m = if bf.is_sign_negative() { -0.0 } else { 0.0 };
            }
            return Ok(Value::Float(m));
        }
        BinOp::Pow => {
            // float ** float with CPython's special cases
            if bf == 0.0 {
                return Ok(Value::Float(1.0));
            }
            if af == 0.0 && bf < 0.0 {
                return Err(PyException::float_zero_to_negative_power());
            }
            af.powf(bf)
        }
        BinOp::LShift | BinOp::RShift | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
            return Err(unsupported_binop(a, op, b))
        }
    };
    Ok(Value::Float(r))
}

/// Exact value→f64 (int conversion may overflow → OverflowError text).
fn value_as_f64(v: &Value) -> Result<f64, PyException> {
    match v {
        Value::Float(f) => Ok(*f),
        Value::Bool(b) => Ok(f64::from(*b)),
        Value::Int(i) => int_to_f64_exact(i),
        _ => unreachable!("float_binop pre-checks operand types"),
    }
}

/// int → f64 with the S-01-11 OverflowError on out-of-range.
pub fn int_to_f64_exact(i: &Int) -> Result<f64, PyException> {
    i.to_f64().ok_or_else(PyException::int_too_large_for_float)
}

fn unsupported_binop(a: &Value, op: BinOp, b: &Value) -> PyException {
    // W112: int - NoneType capture - identify the Python caller via
    // the raising exception's msg alone is ambiguous; keep a marker
    // env-gated at the Rust level (frame data is not reachable here).
    if crate::debug_flags::debug_flag(crate::debug_flags::ApxFlag::GenDebug)
        && matches!(op, BinOp::Sub)
    {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let frames: Vec<&str> = bt
            .lines()
            .filter(|l| l.contains("ap_run::"))
            .take(16)
            .collect();
        eprintln!(
            "[SUB-NONE-OBJ] a={} b={}\n{}",
            a.type_name(),
            b.type_name(),
            frames.join("\n")
        );
    }
    let is_sequence = matches!(
        a,
        Value::Str(_) | Value::Bytes(_) | Value::List(_) | Value::Tuple(_)
    );
    // For Value::Obj, use the object's actual class name if available
    let a_name = match a {
        Value::Obj(o) => o.name.as_str(),
        _ => a.type_name(),
    };
    let b_name = match b {
        Value::Obj(o) => o.name.as_str(),
        _ => b.type_name(),
    };
    let msg = match op {
        BinOp::Add if !is_sequence => {
            // Numeric left operand: CPython's generic message (c027 probe
            // `1 + "x"`); sequence text only applies to sequences.
            format!(
                "unsupported operand type(s) for {}: '{}' and '{}'",
                "+", a_name, b_name
            )
        }
        BinOp::Add => {
            if a_name == "bytes" {
                // bytes.__add__ text differs from str's (probed V015).
                format!("can't concat {} to bytes", b_name)
            } else {
                format!(
                    "can only concatenate {} (not \"{}\") to {}",
                    a_name, b_name, a_name
                )
            }
        }
        // gh #450: "can't multiply sequence by non-int" is CPython's
        // SEQUENCE phrasing and fires whenever EITHER operand is a
        // sequence (the other side's nb_multiply / reflected __rmul__
        // meets a non-index count) — the message names the NON-sequence
        // operand (probed 3.14: "ab"*set -> "...type 'set'"; set()*"x" ->
        // reflected str.__rmul__ -> "...type 'set'"; set()*set() -> the
        // generic operand-types message; a sequence*sequence failure
        // names the RHS).
        BinOp::Mul
            if matches!(
                a,
                Value::Str(_) | Value::Bytes(_) | Value::List(_) | Value::Tuple(_)
            ) =>
        {
            format!("can't multiply sequence by non-int of type '{}'", b_name)
        }
        BinOp::Mul
            if matches!(
                b,
                Value::Str(_) | Value::Bytes(_) | Value::List(_) | Value::Tuple(_)
            ) =>
        {
            format!("can't multiply sequence by non-int of type '{}'", a_name)
        }
        _ => format!(
            "unsupported operand type(s) for {}: '{}' and '{}'",
            match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::TrueDiv => "/",
                BinOp::FloorDiv => "//",
                BinOp::Mod => "%",
                BinOp::Pow => "** or pow()",
                BinOp::LShift => "<<",
                BinOp::RShift => ">>",
                BinOp::BitAnd => "&",
                BinOp::BitOr => "|",
                BinOp::BitXor => "^",
            },
            a_name,
            b.type_name()
        ),
    };
    PyException::new("TypeError", msg)
}

// -- repr / str ---------------------------------------------------------------

/// `repr(v)` (S-01-40..45) with the C-14 int digit-limit check: `repr(int)`
/// IS `str(int)`, so a >4300-digit int raises the str-form ValueError here.
pub fn repr(v: &Value) -> Result<String, PyException> {
    // Int limit first (the value layer cannot raise from fmt_repr's recursion
    // without breaking container reprs — CPython raises there too, probed:
    // repr([10**5000]) raises; implemented by pre-checking the root and all
    // int leaves below).
    check_int_limits(v)?;
    let mut out = String::new();
    let mut active = std::collections::HashSet::new();
    v.fmt_repr(&mut out, &mut active);
    Ok(out)
}

/// `str(v)`: identical to repr for builtins (S-01-40/41/44; str(container)
/// == repr(container)), and str(str) is the string itself (S-01-42).
///
/// B2/F1: a lone-surrogate string has no `String` form — `as_str()` is the
/// fence and panics. Consumers that must survive surrogates use
/// [`to_wtf8`], which hands back the byte carrier.
pub fn to_str(v: &Value) -> Result<String, PyException> {
    match v {
        // OBJ-H1 (bughunt 2026-12-01): `as_str()` PANICS (a Rust process
        // abort) on a Wtf8 lone-surrogate payload — reachable via
        // sys.intern(chr(0xd800)) / input(prompt) through `py_str_of`'s
        // scalar fallback. Route the Wtf8 arm through the checked accessor
        // (`as_str_opt`) and surface a catchable UnicodeEncodeError instead
        // of aborting. Consumers that must carry the surrogate bytes use
        // `to_wtf8` / `PyString::as_bytes` (the full WTF-8 carrier flow).
        Value::Str(s) => match s.as_str_opt() {
            Some(st) => Ok(st.to_string()),
            None => Err(PyException::new(
                "UnicodeEncodeError",
                "surrogates not allowed",
            )),
        },
        other => repr(other),
    }
}

/// `str(v)` as WTF-8 bytes (B2/F1 byte carrier).
///
/// Same text as [`to_str`], but a surrogate-carrying string passes through
/// as its bytes instead of being forced into a `str`.
pub fn to_wtf8(v: &Value) -> Result<crate::wtf8::Wtf8Bytes, PyException> {
    match v {
        Value::Str(s) => Ok(crate::wtf8::Wtf8Bytes::new(s.as_bytes().into())),
        other => Ok(crate::wtf8::Wtf8Bytes::from(repr(other)?.into_bytes())),
    }
}

/// C-14/A-2 check: every int reachable from `v` must fit the digit limit
/// for str conversion. (CPython raises ValueError on `print([10**5000])`.)
/// Cycles are guarded with the same address-set as `fmt_repr`.
fn check_int_limits(v: &Value) -> Result<(), PyException> {
    fn walk(v: &Value, active: &mut std::collections::HashSet<usize>) -> Result<(), PyException> {
        match v {
            Value::Int(i) => {
                if i.decimal_digits() > crate::int::get_int_str_digit_limit() {
                    return Err(PyException::int_str_limit(
                        crate::int::get_int_str_digit_limit(),
                    ));
                }
                Ok(())
            }
            Value::Bool(_) | Value::None | Value::Float(_) => Ok(()),
            Value::Str(_) | Value::Bytes(_) => Ok(()),
            Value::List(l) => {
                let id = crate::value::addr_of(l);
                if !active.insert(id) {
                    return Ok(()); // cycle: already checked along this path
                }
                let items = l.items();
                let r = items.iter().try_for_each(|e| walk(e, active));
                active.remove(&id);
                r
            }
            Value::Tuple(t) => t.0.iter().try_for_each(|e| walk(e, active)),
            Value::Dict(d) => {
                // Cycle guard keyed on the dict payload address (same key
                // as fmt_repr; V065: ys["self"] = ys).
                let ptr = std::sync::Arc::as_ptr(d) as *const u8 as usize;
                if !active.insert(ptr) {
                    return Ok(()); // cycle
                }
                let r = d
                    .items()
                    .into_iter()
                    .try_for_each(|(k, val)| walk(&k, active).and_then(|()| walk(&val, active)));
                active.remove(&ptr);
                r
            }
            Value::Set(s) => s.iter().try_for_each(|e| walk(&e, active)),
            Value::Frozen(s) => s.iter().try_for_each(|e| walk(&e, active)),
            Value::Ellipsis | Value::Obj(_) => Ok(()),
        }
    }
    let mut active = std::collections::HashSet::new();
    walk(v, &mut active)
}

// -- hash / eq / cmp entry ----------------------------------------------------

/// `hash(v)` (S-01-35..39). Frozenset VALUES in v1 are `Value::Set` frozen
/// by the executor; `py_hash` on a set arm raises `unhashable type: 'set'`
/// (correct for mutable sets), and frozenset hashing lands in 02.03 when
/// frozenset becomes a distinct type (documented in dict.rs).
pub fn hash(v: &Value) -> Result<i64, PyException> {
    hash::py_hash(v)
}

/// `a == b` (S-01-30/33).
pub fn eq(a: &Value, b: &Value) -> bool {
    crate::dict::values_eq(a, b)
}

/// `a < b` → bool or the exact TypeError (S-01-34); executor raises.
pub fn lt(a: &Value, b: &Value) -> Result<bool, PyException> {
    crate::dict::values_cmp(a, b).map(|o| o == std::cmp::Ordering::Less)
}

/// `divmod(a, b)` (S-01-5).
pub fn divmod(a: &Value, b: &Value) -> Result<(Value, Value), PyException> {
    match (a, b) {
        (Value::Float(_), _) | (_, Value::Float(_)) => {
            // float divmod: _float_div_mod transcription (floatobject.c)
            let x = value_as_f64(a)?;
            let y = value_as_f64(b)?;
            if y == 0.0 {
                return Err(PyException::zero_division());
            }
            let mut m = x % y;
            let mut d = (x - m) / y;
            if m != 0.0 {
                if (y < 0.0) != (m < 0.0) {
                    m += y;
                    d -= 1.0;
                }
            } else {
                m = if y.is_sign_negative() { -0.0 } else { 0.0 };
            }
            // snap quotient
            let fd = if d != 0.0 {
                let fl = d.floor();
                if d - fl > 0.5 {
                    fl + 1.0
                } else {
                    fl
                }
            } else {
                let true_q = x / y;
                if true_q.is_sign_negative() {
                    -0.0
                } else {
                    0.0
                }
            };
            Ok((Value::Float(fd), Value::Float(m)))
        }
        _ => {
            let (x, y) = (
                a.as_int().ok_or_else(|| type_err_divmod(a, b))?,
                b.as_int().ok_or_else(|| type_err_divmod(a, b))?,
            );
            if y.is_zero() {
                return Err(PyException::zero_division());
            }
            let (q, r) = x.divmod(&y);
            Ok((Value::Int(q), Value::Int(r)))
        }
    }
}

fn type_err_divmod(a: &Value, b: &Value) -> PyException {
    PyException::new(
        "TypeError",
        format!(
            "unsupported operand type(s) for divmod(): '{}' and '{}'",
            a.type_name(),
            b.type_name()
        ),
    )
}

/// Unary `-` (numeric).
pub fn neg(v: &Value) -> Result<Value, PyException> {
    match v {
        Value::Int(i) => Ok(Value::Int(i.neg())),
        Value::Bool(b) => Ok(Value::Int(Int::Smi(-i64::from(*b)))),
        Value::Float(f) => Ok(Value::Float(-*f)),
        // gh #674 pn19: -(3+4j) == (-3-4j) — componentwise negation. The
        // pair construction mirrors ap-run make_complex_value (ap-obj
        // cannot see ap-run); the repr face rides the same helper.
        Value::Obj(o) if o.kind == crate::object::ObjKind::Opaque && o.name == "complex" => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            let r = attrs.get(&Value::Str(crate::PyString::new("real")));
            let i = attrs.get(&Value::Str(crate::PyString::new("imag")));
            if let (Some(Value::Float(re)), Some(Value::Float(im))) = (r, i) {
                let obj = crate::object::PyObject::new(crate::object::ObjKind::Opaque, "complex");
                {
                    let a = obj.attrs.lock().unwrap_or_else(|p| p.into_inner());
                    let _ = a.set(Value::Str(crate::PyString::new("real")), Value::Float(-re));
                    let _ = a.set(Value::Str(crate::PyString::new("imag")), Value::Float(-im));
                }
                *obj.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(crate::dict::complex_repr_text_pub(-re, -im));
                Ok(Value::Obj(obj))
            } else {
                Err(PyException::new(
                    "TypeError",
                    format!("bad operand type for unary -: '{}'", v.type_name()),
                ))
            }
        }
        other => Err(PyException::new(
            "TypeError",
            format!("bad operand type for unary -: '{}'", other.type_name()),
        )),
    }
}

/// `~` (int only).
pub fn invert(v: &Value) -> Result<Value, PyException> {
    match v {
        Value::Int(i) => Ok(Value::Int(i.invert())),
        Value::Bool(b) => Ok(Value::Int(Int::Smi(!i64::from(*b)))),
        other => Err(PyException::new(
            "TypeError",
            format!("bad operand type for unary ~: '{}'", other.type_name()),
        )),
    }
}

/// int(float) truncation toward zero (S-01-11) with exact error texts.
pub fn float_to_int(f: f64) -> Result<Int, PyException> {
    if f.is_nan() {
        return Err(PyException::nan_to_int());
    }
    if f.is_infinite() {
        return Err(PyException::inf_to_int());
    }
    if f == 0.0 {
        return Ok(Int::Smi(0));
    }
    // f = ±mant × 2^exp exactly (mant is a 53-bit integer); truncation
    // toward zero means shifting the MAGNITUDE right (an arithmetic shift
    // on the signed value would floor — wrong for negatives, S-01-11:
    // int(-3.7) == -3, not -4).
    let (mant, exp) = float_mant_exp(f);
    let mag = num_bigint::BigInt::from(mant.unsigned_abs());
    let truncated = if exp < 0 {
        mag >> (-exp as usize)
    } else {
        mag << (exp as usize)
    };
    Ok(Int::from_big(if mant < 0 { -truncated } else { truncated }))
}

/// Split a finite float into exact `(mantissa_i64, exp2)` with
/// f == mant × 2^exp (helper shared with the comparison code path).
fn float_mant_exp(f: f64) -> (i64, i32) {
    let bits = f.to_bits();
    let sign = if bits >> 63 == 1 { -1i64 } else { 1 };
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    if raw_exp == 0 {
        (sign * (frac as i64), -1074)
    } else {
        (sign * ((frac | (1u64 << 52)) as i64), raw_exp - 1075)
    }
}

// A-4 item 1: bytearray helpers for the binop layer (mirrors dict::bytearray_data;
// local because ap-run owns the public constructors).
fn is_bytearray(o: &crate::object::PyObject) -> bool {
    o.kind == crate::object::ObjKind::Opaque && o.name == "bytearray"
}

fn bytearray_buf(o: &crate::object::PyObject) -> Vec<u8> {
    crate::dict::bytearray_data(o)
        .map(|b| b.as_ref().clone())
        .unwrap_or_default()
}

fn make_bytearray_value(data: Vec<u8>) -> Value {
    use crate::PyString;
    let obj = crate::object::PyObject::new(crate::object::ObjKind::Opaque, "bytearray");
    let _ = obj.attrs.lock().unwrap_or_else(|p| p.into_inner()).set(
        Value::Str(PyString::new("<data>")),
        Value::Bytes(Gc::new(data.clone())),
    );
    let mut repr = "bytearray(".to_string();
    repr.push_str(&crate::str_repr::bytes_repr(&data));
    repr.push(')');
    *obj.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(repr);
    Value::Obj(obj)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dict::PyDict;

    fn s(x: &str) -> Value {
        Value::Str(PyString::new(x))
    }
    fn i(v: i64) -> Value {
        Value::Int(Int::from_i64(v))
    }
    fn f(v: f64) -> Value {
        Value::Float(v)
    }

    #[test]
    fn true_plus_true_is_two() {
        let r = binop(&Value::Bool(true), BinOp::Add, &Value::Bool(true)).unwrap();
        assert!(matches!(r, Value::Int(Int::Smi(2))));
        assert_eq!(r.type_name(), "int"); // arithmetic widens to int (S-01-9)
        let m = binop(&Value::Bool(true), BinOp::Mul, &i(3)).unwrap();
        assert_eq!(repr(&m).unwrap(), "3");
    }

    #[test]
    fn float_promotion_and_division() {
        assert_eq!(
            repr(&binop(&i(6), BinOp::TrueDiv, &i(3)).unwrap()).unwrap(),
            "2.0"
        );
        assert_eq!(
            repr(&binop(&i(3), BinOp::TrueDiv, &i(2)).unwrap()).unwrap(),
            "1.5"
        );
        assert_eq!(
            repr(&binop(&i(1), BinOp::Add, &f(2.0)).unwrap()).unwrap(),
            "3.0"
        );
        assert_eq!(
            repr(&binop(&f(0.1), BinOp::Add, &f(0.2)).unwrap()).unwrap(),
            "0.30000000000000004"
        );
        // overflow to inf silently (S-01-8)
        assert_eq!(
            repr(&binop(&f(1e308), BinOp::Mul, &f(10.0)).unwrap()).unwrap(),
            "inf"
        );
    }

    #[test]
    fn zero_division_messages() {
        for (a, b) in [(i(1), i(0)), (f(1.0), f(0.0)), (f(1.0), i(0))] {
            let err = binop(&a, BinOp::TrueDiv, &b).unwrap_err();
            assert_eq!(err.to_string(), "ZeroDivisionError: division by zero");
            let err = binop(&a, BinOp::Mod, &b).unwrap_err();
            assert_eq!(err.to_string(), "ZeroDivisionError: division by zero");
        }
    }

    #[test]
    fn float_floor_div_and_mod() {
        // 7.0 // 2.0 == 3.0, -7.0 % 2.0 == 1.0, 7.5 % -2 == -0.5
        assert_eq!(
            repr(&binop(&f(7.0), BinOp::FloorDiv, &f(2.0)).unwrap()).unwrap(),
            "3.0"
        );
        assert_eq!(
            repr(&binop(&f(-7.0), BinOp::Mod, &f(2.0)).unwrap()).unwrap(),
            "1.0"
        );
        assert_eq!(
            repr(&binop(&f(7.5), BinOp::Mod, &f(-2.0)).unwrap()).unwrap(),
            "-0.5"
        );
        assert_eq!(
            repr(&binop(&f(-7.5), BinOp::FloorDiv, &f(2.0)).unwrap()).unwrap(),
            "-4.0"
        );
        // mixed: 7 // 2.0 → 3.0
        assert_eq!(
            repr(&binop(&i(7), BinOp::FloorDiv, &f(2.0)).unwrap()).unwrap(),
            "3.0"
        );
    }

    #[test]
    fn big_true_division() {
        // 10**30 / 3 == 3.333333333333333e+29 (probed)
        let big = Value::Int(Int::parse_base10(&format!("1{}", "0".repeat(30))).unwrap());
        assert_eq!(
            repr(&binop(&big, BinOp::TrueDiv, &i(3)).unwrap()).unwrap(),
            "3.333333333333333e+29"
        );
        // 10**400 / 1 raises OverflowError: integer division result too large for a float
        let huge = Value::Int(Int::parse_base10(&format!("1{}", "0".repeat(400))).unwrap());
        let err = binop(&huge, BinOp::TrueDiv, &i(1)).unwrap_err();
        assert_eq!(
            err.to_string(),
            "OverflowError: integer division result too large for a float"
        );
    }

    #[test]
    fn int_float_eq_exact() {
        // (2**53+1) == 9007199254740992.0 → False (probed, exact compare)
        let big = Value::Int(Int::parse_base10("9007199254740993").unwrap());
        assert!(!eq(&big, &f(9007199254740992.0)));
        assert!(lt(&f(9007199254740992.0), &big).unwrap());
        // (10**30+1) == 1e30 → False
        let big2 = Value::Int(Int::parse_base10(&format!("1{}", "0".repeat(29))).unwrap());
        let big2 = Value::Int(big2.as_int().unwrap().add(&Int::Smi(1)));
        assert!(!eq(&big2, &f(1e30)));
        // 1 == 1.0 == True (S-01-33)
        assert!(eq(&i(1), &f(1.0)));
        assert!(eq(&Value::Bool(true), &f(1.0)));
        assert!(eq(&i(0), &f(-0.0)));
    }

    #[test]
    fn pow_paths() {
        // 2 ** -3 == 0.125
        assert_eq!(
            repr(&binop(&i(2), BinOp::Pow, &i(-3)).unwrap()).unwrap(),
            "0.125"
        );
        // 0 ** -1 raises exact text
        let err = binop(&i(0), BinOp::Pow, &i(-1)).unwrap_err();
        assert_eq!(
            err.to_string(),
            "ZeroDivisionError: zero to a negative power"
        );
        // 2 ** 200 exact
        let r = binop(&i(2), BinOp::Pow, &i(200)).unwrap();
        assert_eq!(
            repr(&r).unwrap(),
            "1606938044258990275541962092341162602522202993782792835301376"
        );
    }

    #[test]
    fn shifts() {
        assert_eq!(
            repr(&binop(&i(-5), BinOp::RShift, &i(1)).unwrap()).unwrap(),
            "-3"
        );
        let err = binop(&i(1), BinOp::LShift, &i(-1)).unwrap_err();
        assert_eq!(err.to_string(), "ValueError: negative shift count");
        assert_eq!(
            repr(&binop(&i(1), BinOp::LShift, &i(100)).unwrap()).unwrap(),
            "1267650600228229401496703205376"
        );
    }

    #[test]
    fn divmod_mixed() {
        let (q, r) = divmod(&i(-7), &i(2)).unwrap();
        assert_eq!(
            (repr(&q).unwrap(), repr(&r).unwrap()),
            ("-4".to_string(), "1".to_string())
        );
        let (q, r) = divmod(&f(7.0), &i(2)).unwrap();
        assert_eq!(
            (repr(&q).unwrap(), repr(&r).unwrap()),
            ("3.0".to_string(), "1.0".to_string())
        );
        let (q, r) = divmod(&f(-7.5), &f(2.0)).unwrap();
        assert_eq!(
            (repr(&q).unwrap(), repr(&r).unwrap()),
            ("-4.0".to_string(), "0.5".to_string())
        );
    }

    #[test]
    fn repr_containers_and_cycles() {
        // [1, 'a', (2,), {1: 'x'}] (S-01-44 probed bytes)
        let d = PyDict::new();
        d.set(i(1), s("x")).unwrap();
        let tup = Value::Tuple(Gc::new(Tuple(vec![i(2)])));
        let list = crate::value::PyList::from_vec(vec![i(1), s("a"), tup, Value::Dict(d)]);
        assert_eq!(
            repr(&Value::List(list)).unwrap(),
            "[1, 'a', (2,), {1: 'x'}]"
        );
        // self-referential: xs = [1]; xs.append(xs) → [1, [...]]
        let xs = crate::value::PyList::from_vec(vec![i(1)]);
        let v = Value::List(xs.clone());
        xs.append(v);
        assert_eq!(repr(&Value::List(xs.clone())).unwrap(), "[1, [...]]");
        // key collapse: {1:'a', 1.0:'b', True:'c'} → {1: 'c'}
        let d2 = PyDict::new();
        d2.set(i(1), s("a")).unwrap();
        d2.set(f(1.0), s("b")).unwrap();
        d2.set(Value::Bool(true), s("c")).unwrap();
        assert_eq!(repr(&Value::Dict(d2)).unwrap(), "{1: 'c'}");
    }

    #[test]
    fn dict_order_after_deletes() {
        // S-01-21 probed sequence
        let d = PyDict::new();
        d.set(s("b"), i(1)).unwrap();
        d.set(s("a"), i(2)).unwrap();
        assert_eq!(repr(&Value::Dict(d.clone())).unwrap(), "{'b': 1, 'a': 2}");
        d.set(s("b"), i(3)).unwrap(); // keeps position
        assert_eq!(repr(&Value::Dict(d.clone())).unwrap(), "{'b': 3, 'a': 2}");
        d.pop(&s("b"));
        d.set(s("b"), i(9)).unwrap(); // moved to end
        assert_eq!(repr(&Value::Dict(d)).unwrap(), "{'a': 2, 'b': 9}");
    }

    #[test]
    fn str_multiplication_and_concat() {
        assert_eq!(
            repr(&binop(&s("ab"), BinOp::Mul, &i(3)).unwrap()).unwrap(),
            "'ababab'"
        );
        assert_eq!(
            repr(&binop(&s("ab"), BinOp::Mul, &i(0)).unwrap()).unwrap(),
            "''"
        );
        assert_eq!(
            repr(&binop(&i(-1), BinOp::Mul, &s("x")).unwrap()).unwrap(),
            "''"
        );
        assert_eq!(
            binop(&s("a"), BinOp::Add, &i(1)).unwrap_err().to_string(),
            "TypeError: can only concatenate str (not \"int\") to str"
        );
    }

    #[test]
    fn hash_contract() {
        // hash(1) == hash(1.0) == hash(True) == 1 (S-01-35)
        assert_eq!(hash(&i(1)).unwrap(), 1);
        assert_eq!(hash(&f(1.0)).unwrap(), 1);
        assert_eq!(hash(&Value::Bool(true)).unwrap(), 1);
        assert_eq!(hash(&i(0)).unwrap(), 0);
        assert_eq!(hash(&f(0.0)).unwrap(), 0);
        assert_eq!(hash(&f(-0.0)).unwrap(), 0);
        assert_eq!(hash(&Value::Bool(false)).unwrap(), 0);
        // hash(-1) == -2
        assert_eq!(hash(&i(-1)).unwrap(), -2);
        // hash(2**100) == 2**100 % (2**61 - 1) (S-01-36, probed)
        let p100 = Int::from_big(num_bigint::BigInt::from(2u8).pow(100));
        assert_eq!(hash(&Value::Int(p100)).unwrap(), 549755813888);
        // hash(-(10**100)) probed
        let n100 = Int::from_big(-num_bigint::BigInt::from(10u8).pow(100));
        assert_eq!(hash(&Value::Int(n100)).unwrap(), -910685213754167845);
        // hash(2**61 - 1) == 0
        let m = Int::from_big(num_bigint::BigInt::from((1u64 << 61) - 1));
        assert_eq!(hash(&Value::Int(m)).unwrap(), 0);
        // float integral hashing
        assert_eq!(hash(&f(2.0)).unwrap(), 2);
        assert_eq!(hash(&f(1.5)).unwrap(), 1152921504606846977);
        assert_eq!(hash(&f(f64::INFINITY)).unwrap(), 314159);
        assert_eq!(hash(&f(f64::NEG_INFINITY)).unwrap(), -314159);
        // tuple hash probed bytes
        let t = Value::Tuple(Gc::new(Tuple(vec![i(1), i(2)])));
        assert_eq!(hash(&t).unwrap(), -3550055125485641917);
        // unhashable texts
        assert_eq!(
            hash(&Value::List(crate::value::PyList::new()))
                .unwrap_err()
                .to_string(),
            "TypeError: unhashable type: 'list'"
        );
        // str hash pinned seed-0 (S-01-38: value unobservable; pinned for
        // reproducibility) — spot check our siphash vector
        assert_eq!(hash(&s("abc")).unwrap(), -4594863902769663758);
    }

    #[test]
    fn int_float_conversion_errors() {
        assert_eq!(
            float_to_int(f64::NAN).unwrap_err().to_string(),
            "ValueError: cannot convert float NaN to integer"
        );
        assert_eq!(
            float_to_int(f64::INFINITY).unwrap_err().to_string(),
            "OverflowError: cannot convert float infinity to integer"
        );
        assert_eq!(float_to_int(3.7).unwrap(), Int::Smi(3));
        assert_eq!(float_to_int(-3.7).unwrap(), Int::Smi(-3));
        assert_eq!(float_to_int(-0.0).unwrap(), Int::Smi(0));
        // int(1e300) exact digits (probed)
        let v = float_to_int(1e300).unwrap();
        assert_eq!(v.decimal_digits(), 301);
        assert!(v
            .to_string_raw()
            .starts_with("10000000000000000525047602552"));
    }
}
