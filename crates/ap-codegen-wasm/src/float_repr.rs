//! CPython-exact float repr for the wasm backend (bh-wasm D9, 2026-11-29).
//!
//! Port of `ap-obj::float_repr::py_float_repr` (the native runtime's single
//! source of truth) into the codegen crate: the wasm emitter needs the repr
//! at COMPILE time (constant floats render through interned repr strings —
//! see lower.rs's print path), and adding an ap-obj dependency edge into the
//! emitter crate was rejected (emitter stays representation-only).
//!
//! Byte-exactness contract: the crate-level test table below pins the same
//! CPython-probed values as ap-obj's cpython_spot_table (python3.14) — the
//! two implementations must never diverge; if the native one changes, this
//! table goes RED.
//!
//! Algorithm: Rust's `{:?}` for f64 gives the shortest round-trip digits
//! (Grisu/Ryu, same digit selection as CPython's David Gay repr); the
//! exponent-form thresholds are re-laid-out to CPython's rules:
//! - fixed notation for `1e-4 <= |x| < 1e16`;
//! - exponential `Xe±NN` (>= 2 exponent digits) otherwise;
//! - integral non-exponent values get a trailing `.0`;
//! - exponent-form mantissa drops a trailing `.0`;
//! - specials: `inf` / `-inf` / `nan`; `-0.0` keeps its sign.

/// Python `repr(float)` / `str(float)` (identical in 3.x), byte-exact vs
/// CPython 3.14 for every finite and special value.
pub fn py_float_repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let rust = format!("{v:?}"); // shortest round-trip digits
    let (mant, exp) = match rust.split_once('e') {
        Some((m, e)) => (m.to_string(), Some(e.parse::<i32>().unwrap())),
        None => (rust, None),
    };
    // Decimal exponent under Python's layout convention: exponent form iff
    // e < -4 or e >= 16 (computed on the ROUND-TRIPPED value's exponent —
    // repr(10000000000000001.0) -> "1e+16").
    let exp10 = match exp {
        Some(e) => e,
        None => {
            let int_part = mant.split('.').next().unwrap_or("0");
            let digits = int_part.strip_prefix('-').unwrap_or(int_part);
            if digits == "0" {
                let frac = mant.split('.').nth(1).unwrap_or("");
                -((frac.len() - frac.trim_start_matches('0').len()) as i32) - 1
            } else {
                (digits.len() as i32) - 1
            }
        }
    };
    if !(-4..16).contains(&exp10) {
        let m = mant.strip_suffix(".0").unwrap_or(&mant);
        let (sign, mag) = if exp10 < 0 {
            ("-", -exp10)
        } else {
            ("+", exp10)
        };
        format!("{m}e{sign}{mag:02}")
    } else if mant.contains('.') {
        mant
    } else {
        format!("{mant}.0")
    }
}

#[cfg(test)]
mod tests {
    use super::py_float_repr as r;

    #[test]
    fn cpython_spot_table() {
        // Mirrors ap-obj::float_repr tests::cpyphoon_spot_table (typo-free
        // name here); all bytes probed against python3.14.
        assert_eq!(r(0.1), "0.1");
        assert_eq!(r(1e16), "1e+16");
        assert_eq!(r(1e15), "1000000000000000.0");
        assert_eq!(r(1e-7), "1e-07");
        assert_eq!(r(1.5e308), "1.5e+308");
        assert_eq!(r(f64::INFINITY), "inf");
        assert_eq!(r(f64::NEG_INFINITY), "-inf");
        assert_eq!(r(f64::NAN), "nan");
        assert_eq!(r(-0.0), "-0.0");
        assert_eq!(r(5e-324), "5e-324");
        assert_eq!(r(1.0 / 3.0), "0.3333333333333333");
        assert_eq!(r(10.0 / 3.0), "3.3333333333333335");
        assert_eq!(r(1.0), "1.0");
        assert_eq!(r(0.30000000000000004), "0.30000000000000004");
        assert_eq!(r(1e-4), "0.0001");
        assert_eq!(r(3.5e-5), "3.5e-05");
        assert_eq!(r(12345678.0), "12345678.0");
        assert_eq!(r(9999999999999998.0), "9999999999999998.0");
        assert_eq!(r(10000000000000001.0), "1e+16");
        assert_eq!(r(1.7976931348623157e308), "1.7976931348623157e+308");
        assert_eq!(r(2.2250738585072014e-308), "2.2250738585072014e-308");
        assert_eq!(r(1e-320), "1e-320");
        assert_eq!(r(1.23e45), "1.23e+45");
        assert_eq!(r(6.02e23), "6.02e+23");
        assert_eq!(r(0.15625), "0.15625");
        assert_eq!(r(0.1 + 0.7), "0.7999999999999999");
        assert_eq!(r(2.0f64.sqrt()), "1.4142135623730951");
        assert_eq!(r(123_456_789.123_456_79_f64), "123456789.12345679");
        assert_eq!(r(1e20), "1e+20");
        assert_eq!(r(2.5e-10), "2.5e-10");
        // the d9 probe set
        assert_eq!(r(1.5), "1.5");
        assert_eq!(r(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(r(2.0), "2.0");
        assert_eq!(r(-3.25), "-3.25");
    }
}
