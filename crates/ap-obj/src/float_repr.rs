//! CPython-exact shortest round-trip float repr (S-01-41, C-15..C-17).
//!
//! Single source of truth for float rendering: `ap-ir`'s fold needs the same
//! bytes the runtime will print, so the function lives here and ap-ir should
//! (in a later cleanup) re-export rather than duplicate it.
//!
//! Digit selection: ryu's `Buffer::format_finite` (d2s, `small_powers_of_10`
//! shortest-repr with round-half-even tie handling). CPython's David Gay
//! `repr` and ryu both pick the fewest-significant-digits representation that
//! round-trips, breaking an exact midpoint tie to the EVEN last digit.
//! Rust's `{v:?}` (core::fmt float Display/Debug) does NOT: it breaks the
//! same tie UP (half-away-from-zero), so every exact-decimal midpoint value
//! (x = odd/4, e.g. -15614122725348.3125) rendered the ODD candidate's last
//! digit where CPython renders the EVEN one (F0402-2; gh #405, bit pattern
//! 0xc319bdb127cf7715 -> -1811360748133829.3 vs reference .2). ryu is
//! already in the dependency graph (serde_json) and is MIT/Apache-2.0.
//!
//! Exponent-form thresholds differ per language convention, so this module
//! re-lays-out the digits CPython's `PyOS_double_to_string` rules:
//!
//! - fixed notation for `1e-4 <= |x| < 1e16` (and their rounded digit strings
//!   that still land in the window after re-exponentiating);
//! - exponential `Xe±NN` (>= 2 exponent digits) otherwise;
//! - integral non-exponent values get a trailing `.0`;
//! - exponent-form mantissa drops a trailing `.0`;
//! - specials: `inf` / `-inf` / `nan`; `-0.0` keeps its sign.
//!
//! Unlike Rust's `{:?}`, ryu keeps PLAIN decimal notation far outside the
//! CPython fixed window (`format_finite(3.5e-5)` == "0.000035", where
//! `{3.5e-5:?}` == "3.5e-5"), so the digit-decomposition here is computed
//! arithmetically from (digits, exponent) instead of read off the string
//! shape: the decimal exponent of the value is `e + (ndigits - 1)` where
//! `d.ddd e` is ryu's scientific rendering, and the layout decision uses
//! that exponent exactly as CPython's `format_float_shortest` does (the
//! `1e16` threshold is decided on the round-tripped value's decimal
//! exponent, which is why `repr(10000000000000001.0)` -> `1e+16`: the
//! shortest digits are `1e16`).

/// Python `repr(float)` / `str(float)` (identical in 3.x), byte-exact vs
/// CPython 3.14 for every finite and special value (C-15).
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
    // Shortest round-trip digits with CPython's half-even tie selection
    // (F0402-2 fix, gh #405): format_finite is plain-decimal for a wide
    // exponent range and scientific (`d.dddde<exp>`) beyond it; both shapes
    // decompose into (digits, decpt) below.
    let mut buf = ryu::Buffer::new();
    let rust = buf.format_finite(v);
    let (mant, exp) = match rust.split_once('e') {
        Some((m, e)) => (m, Some(e.parse::<i32>().unwrap())),
        None => (rust, None),
    };
    // Significant digits without sign/point; decpt = position of the point
    // relative to the digit string start (digits value = D * 10^(decpt - n)).
    let neg = mant.starts_with('-');
    let body = if neg { &mant[1..] } else { mant };
    let (digits, decpt) = match exp {
        Some(e) => {
            let d: String = body.chars().filter(|c| *c != '.').collect();
            let pt = body.find('.').unwrap_or(body.len()) as i32;
            // body is d.ddd: value = D * 10^(pt - 1 - nd + e) where
            // nd = d.len(); decpt (digits * 10^(decpt - nd)) = pt + e.
            (d, pt + e)
        }
        None => {
            let pt = body.find('.').unwrap_or(body.len()) as i32;
            let d: String = body.chars().filter(|c| *c != '.').collect();
            (d, pt)
        }
    };
    // exp10 = decimal exponent of the leading digit under Python's layout
    // convention: exponent form iff exp10 < -4 or exp10 >= 16 (computed on
    // the round-tripped value's exponent — repr(10000000000000001.0) ->
    // "1e+16" because the shortest digits are 1e16).
    // Strip leading zeros from the digit string (ryu's plain form can open
    // with "0.": "0.000035" -> digits "0000035", which are not significant)
    // and with them their decpt slots; then recompute n AFTER the strip so
    // exp10 = decpt - 1 is the exponent of the first SIGNIFICANT digit.
    let lead = digits.len() - digits.trim_start_matches('0').len();
    let digits = digits[lead..].to_string();
    let decpt = decpt - lead as i32;
    let n = digits.len() as i32;
    let exp10 = decpt - 1;
    let sign = if neg { "-" } else { "" };
    if !(-4..16).contains(&exp10) {
        // exponent form: d[.ddd]e±NN (>= 2 exponent digits), no trailing ".0"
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
        // 0.00ddd (covers 1e-4 <= |x| < 1e-3 and their rounded shapes)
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
        // dd.ddd inside the window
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
        // All bytes below probed against /opt/homebrew/bin/python3.14 3.14.7
        assert_eq!(r(0.1), "0.1");
        assert_eq!(r(1e16), "1e+16");
        assert_eq!(r(1e15), "1000000000000000.0");
        assert_eq!(r(1e-7), "1e-07");
        assert_eq!(r(1.5e308), "1.5e+308");
        assert_eq!(r(f64::INFINITY), "inf");
        assert_eq!(r(f64::NEG_INFINITY), "-inf");
        assert_eq!(r(f64::NAN), "nan");
        assert_eq!(r(-0.0), "-0.0");
        assert_eq!(r(5e-324), "5e-324"); // smallest subnormal
        assert_eq!(r(1.0 / 3.0), "0.3333333333333333");
        assert_eq!(r(10.0 / 3.0), "3.3333333333333335");
        assert_eq!(r(1.0), "1.0");
        assert_eq!(r(0.30000000000000004), "0.30000000000000004");
        assert_eq!(r(1e-4), "0.0001");
        assert_eq!(r(3.5e-5), "3.5e-05");
        assert_eq!(r(12345678.0), "12345678.0");
        assert_eq!(r(9999999999999998.0), "9999999999999998.0");
        assert_eq!(r(10000000000000001.0), "1e+16"); // shortest digits → 1e16
        assert_eq!(r(1.7976931348623157e308), "1.7976931348623157e+308");
        assert_eq!(r(2.2250738585072014e-308), "2.2250738585072014e-308");
        assert_eq!(r(1e-320), "1e-320"); // subnormal
        assert_eq!(r(1.23e45), "1.23e+45");
        assert_eq!(r(6.02e23), "6.02e+23");
        assert_eq!(r(0.15625), "0.15625");
        assert_eq!(r(0.1 + 0.7), "0.7999999999999999");
        assert_eq!(r(2.0f64.sqrt()), "1.4142135623730951");
        assert_eq!(r(123_456_789.123_456_79_f64), "123456789.12345679");
        assert_eq!(r(1e20), "1e+20");
        assert_eq!(r(2.5e-10), "2.5e-10");
    }

    /// F0402-2 (gh #405): midpoint ties resolve to the EVEN last digit
    /// (David Gay / ryu half-even), not half-up. Bytes probed against
    /// python3.14 3.14.7; the 0xc319bdb127cf7715 pattern is the proptest
    /// minimal failing input from run 49693796328 (ubuntu).
    #[test]
    fn midpoint_ties_go_even() {
        assert_eq!(r(f64::from_bits(0xc319bdb127cf7715)), "-1811360748133829.2");
        assert_eq!(r(-15_614_122_725_348.313), "-15614122725348.312");
        assert_eq!(r(1590520222528360.3), "1590520222528360.2");
        assert_eq!(r(1324046928941114.3), "1324046928941114.2");
        assert_eq!(r(214457119126934.13), "214457119126934.12");
        // even-exact midpoints stay exact (no tie): 0.25 -> 0.25
        assert_eq!(r(0.25), "0.25");
    }
}
