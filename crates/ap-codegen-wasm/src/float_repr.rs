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
//! Algorithm: ryu's `Buffer::format_finite` (d2s) gives the shortest
//! round-trip digits with CPython's half-even midpoint tie selection
//! (F0402-2, gh #405: Rust's `{v:?}` breaks the same tie UP, rendering the
//! odd candidate where CPython/David Gay/ryu render the even one). The
//! exponent-form thresholds are re-laid-out to CPython's rules. Unlike
//! Rust's `{:?}`, ryu keeps plain decimal notation far outside the CPython
//! fixed window, so the fixed/exponent decision is computed arithmetically
//! from (digits, decpt) — see ap-obj/src/float_repr.rs for the derivation.
//! - fixed notation for `1e-4 <= |x| < 1e16`;
//! - exponential `Xe±NN` (>= 2 exponent digits) otherwise;
//! - integral non-exponent values get a trailing `.0`;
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
    let mut buf = ryu::Buffer::new();
    let rust = buf.format_finite(v);
    let (mant, exp) = match rust.split_once('e') {
        Some((m, e)) => (
            m,
            Some(e.parse::<i32>().expect("ryu exponent is a valid i32")),
        ),
        None => (rust, None),
    };
    let neg = mant.starts_with('-');
    let body = if neg { &mant[1..] } else { mant };
    let (digits, decpt) = match exp {
        Some(e) => {
            let d: String = body.chars().filter(|c| *c != '.').collect();
            let pt = body.find('.').unwrap_or(body.len()) as i32;
            (d, pt + e)
        }
        None => {
            let pt = body.find('.').unwrap_or(body.len()) as i32;
            let d: String = body.chars().filter(|c| *c != '.').collect();
            (d, pt)
        }
    };
    // Strip leading zeros from the digit string (ryu's plain form can open
    // with "0."), then recompute n AFTER the strip so exp10 = decpt - 1 is
    // the exponent of the first SIGNIFICANT digit (see
    // ap-obj/src/float_repr.rs for the derivation).
    let lead = digits.len() - digits.trim_start_matches('0').len();
    let digits = digits[lead..].to_string();
    let decpt = decpt - lead as i32;
    let n = digits.len() as i32;
    let exp10 = decpt - 1;
    let sign = if neg { "-" } else { "" };
    if !(-4..16).contains(&exp10) {
        // exponent form: d[.ddd]e±NN (>= 2 exponent digits)
        let mut out = String::with_capacity(sign.len() + n as usize + 6);
        out.push_str(sign);
        out.push_str(&digits[..1]);
        if n > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        let mag = if exp10 < 0 { -exp10 } else { exp10 };
        out.push(if exp10 < 0 { '-' } else { '+' });
        if mag < 10 {
            out.push('0');
        }
        out.push_str(&mag.to_string());
        out
    } else if decpt <= 0 {
        // 0.00ddd
        let mut out = String::with_capacity(sign.len() + 2 + (-decpt).max(0) as usize + n as usize);
        out.push_str(sign);
        out.push_str("0.");
        for _ in 0..(-decpt) {
            out.push('0');
        }
        out.push_str(&digits);
        out
    } else if decpt >= n {
        // ddd000.0: integral within the fixed window
        let mut out = String::with_capacity(sign.len() + decpt as usize + 2);
        out.push_str(sign);
        out.push_str(&digits);
        for _ in 0..(decpt - n) {
            out.push('0');
        }
        out.push_str(".0");
        out
    } else {
        // dd.ddd
        let mut out = String::with_capacity(sign.len() + n as usize + 1);
        out.push_str(sign);
        out.push_str(&digits[..decpt as usize]);
        out.push('.');
        out.push_str(&digits[decpt as usize..]);
        out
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

    /// F0402-2 (gh #405): midpoint ties resolve to the EVEN last digit,
    /// matching ap-obj and CPython (bytes probed against python3.14 3.14.7).
    #[test]
    fn midpoint_ties_go_even() {
        assert_eq!(r(f64::from_bits(0xc319bdb127cf7715)), "-1811360748133829.2");
        assert_eq!(r(-15_614_122_725_348.313), "-15614122725348.312");
        // even-exact midpoints stay exact (no tie): 0.25 -> 0.25
        assert_eq!(r(0.25), "0.25");
    }
}
