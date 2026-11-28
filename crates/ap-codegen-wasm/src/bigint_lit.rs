//! Leaf wasm-bigint (issue #31): BIGINT LITERAL emission — a digit string
//! -> real $bigint (limbs over T_LIMB_ARRAY), no i64 wrap. Consumed by
//! lower.rs LitBigInt arms (both plain and gen paths).
//!
//! The integer part is a pure (Rust-side) digit->limb fold, so no linear
//! memory is needed: value = value*10 + digit over the limb vector
//! (u32-LE, big_norm invariant: zero = empty limbs, sign 0).
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

/// Digits (ASCII, no sign — the parser keeps literals non-negative; a
/// leading '-' is a UnaryOp::Minus) -> u32-LE limbs.
///
/// Called at EMIT time (host side): constants must be materialized into the
/// module's runtime init, not computed per-run — this fn is only invoked
/// from lower.rs literal arms which run during module emission.
pub fn digits_to_limbs(digits: &str) -> Vec<u32> {
    // most-significant-first progressive left-to-right multiply-by-10:
    // limbs little-endian; walk digits once, carry-propagate a u64.
    let mut limbs: Vec<u32> = Vec::new();
    for d in digits.bytes() {
        let digit = (d as u64) - ('0' as u64);
        debug_assert!(digit <= 9, "non-digit in bigint literal");
        // limbs = limbs * 10 + digit
        let mut carry = digit;
        for l in limbs.iter_mut() {
            let v = (*l as u64) * 10 + carry;
            *l = (v & 0xFFFF_FFFF) as u32;
            carry = v >> 32;
        }
        if carry > 0 {
            limbs.push(carry as u32);
        }
    }
    // trim: the emitter's big_norm handles trailing zeros, but an all-zero
    // literal ("0") must give the canonical EMPTY limb vector
    while limbs.last() == Some(&0) {
        limbs.pop();
    }
    limbs
}

#[cfg(test)]
mod tests {
    use super::digits_to_limbs;

    fn val(limbs: &[u32]) -> u128 {
        let mut v: u128 = 0;
        for l in limbs.iter().rev() {
            v = (v << 32) | (*l as u128);
        }
        v
    }

    #[test]
    fn small() {
        assert!(digits_to_limbs("0").is_empty());
        assert_eq!(digits_to_limbs("7"), vec![7]);
        assert_eq!(val(&digits_to_limbs("4294967296")), 4294967296u128);
    }

    #[test]
    fn i64_range() {
        assert_eq!(
            val(&digits_to_limbs("9223372036854775807")),
            9223372036854775807u128
        );
        assert_eq!(
            val(&digits_to_limbs("9223372036854775808")),
            9223372036854775808u128
        );
    }

    #[test]
    fn twenty_three_digits() {
        let v: u128 = 12345678901234567890123;
        assert_eq!(val(&digits_to_limbs("12345678901234567890123")), v);
    }

    #[test]
    fn beyond_i128() {
        // 2**127 + 3 — digits whose VALUE overflows i128 still fold exactly
        // (the digit loop carries in u64, so nothing truncates). Limbs of
        // 2**127 + 3 as u32-LE: 3, then zero limbs, then bit 95 and bit 127
        // set in the two top limbs.
        let limbs = digits_to_limbs("170141183460469231731687303715884105731");
        assert_eq!(limbs.len(), 4);
        assert_eq!(limbs[0], 3);
        assert_eq!(limbs[1], 0);
        assert_eq!(limbs[2], 0);
        assert_eq!(limbs[3], 0x8000_0000);
    }
}
