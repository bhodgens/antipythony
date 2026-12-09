//! simd_split.rs — NEON kernels for the `str.split`/`str.rsplit` whitespace
//! body (perf-P06 SIMD leaf, gh#196 P06 split rows).
//!
//! The fp-split-ascii fast lane's 0-arg (`sep=None`) arm scans byte-at-a-time
//! with `ws_byte` (the generic arm's exact ASCII whitespace set
//! {0x09..=0x0D, 0x20}). This module classifies 16 bytes at a time with NEON
//! (`vsubq`/`vcleq`/`vceqq` + `vminvq`/`vmaxvq` first/last-hit select) and
//! returns the same byte indices the scalar loops produce.
//!
//! Contract (the simd_encode.rs pattern): the kernels own NO semantics —
//! they are pure position finders over `&[u8]`. maxsplit bookkeeping, the
//! empty-separator ValueError, str-subclass coercion, and every error stay
//! in the caller (`builtins_modules.rs` pystr split/rsplit arm); the pieces
//! mint exactly where they did before. Non-ASCII payloads never reach here
//! (the ASCII receiver guard), so byte indices map 1:1 to code points.
//!
//! Each driver REPLICATES the exact exit index of the corresponding scalar
//! loop it replaces, so the caller swaps the loop for one call:
//!
//! - `find_ws(s, from)`      == `while i < n && !ws(s[i]) { i += 1 }`
//! - `find_non_ws(s, from)`  == `while i < n && ws(s[i]) { i += 1 }`
//! - `rfind_ws(s, end)`      == `while e > 0 && !ws(s[e-1]) { e -= 1 }`
//! - `rfind_non_ws(s, end)`  == `while e > 0 && ws(s[e-1]) { e -= 1 }`
//!
//! ("none found" falls out as `s.len()` / `0` exactly like the loops.)
//!
//! Given-separator split/rsplit is NOT re-scanned here: `find_at` /
//! `memchr::memmem::rfind` already run the memchr crate's NEON two-way
//! search — the byte-at-a-time loop left in the split body was the
//! whitespace classifier this module replaces.
//!
//! Each driver starts with an 8-byte scalar warm-up (real text has short
//! runs — single spaces — where NEON setup would cost more than the scan)
//! and falls back to a scalar tail below 16 bytes, so tiny inputs pay
//! nothing. Non-aarch64 builds get the same signatures as plain byte loops.
//!
//! The byte set is `ws_byte` in builtins_modules.rs — {09-0D, 20} — which
//! deliberately replicates the generic arm's `char::is_whitespace` for
//! c < 128 (NOT CPython's split set, which also has 1C-1F; that pre-existing
//! divergence is documented in split_ascii_fastpath_differential.rs and the
//! two engine lanes must not diverge from EACH OTHER).

/// Scalar bytes before a driver escalates to NEON: short runs (single
/// spaces between words — the dominant shape) finish inside the warm-up.
const WS_WARMUP: usize = 8;

#[inline]
pub fn is_ws_byte(b: u8) -> bool {
    (0x09..=0x0D).contains(&b) || b == 0x20
}

// ------------------------------------------------------------- aarch64 NEON

/// SAFETY: `ptr..ptr+16` must be readable (every caller proves
/// `ptr + 16 <= s.as_ptr() + s.len()` before calling).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn ws_classify(ptr: *const u8) -> core::arch::aarch64::uint8x16_t {
    use core::arch::aarch64::*;
    let b = vld1q_u8(ptr);
    let d = vsubq_u8(b, vdupq_n_u8(0x09));
    let in_range = vcleq_u8(d, vdupq_n_u8(4));
    let is_sp = vceqq_u8(b, vdupq_n_u8(0x20));
    vorrq_u8(in_range, is_sp)
}

/// Lane index constants 0..=15 for the first/last-hit select.
#[cfg(target_arch = "aarch64")]
static IOTA16: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// Byte index of the first whitespace byte at or after `from` (`s.len()`
/// when none) — the exact exit index of the scalar skip-ws-forward loop.
#[cfg(target_arch = "aarch64")]
pub fn find_ws(s: &[u8], from: usize) -> usize {
    use core::arch::aarch64::*;
    let n = s.len();
    let mut i = from.min(n);
    let warm_end = (i + WS_WARMUP).min(n);
    while i < warm_end && !is_ws_byte(s[i]) {
        i += 1;
    }
    if i < warm_end || i >= n {
        return i;
    }
    while i + 16 <= n {
        // SAFETY: i + 16 <= n holds for every iteration of this loop, so
        // the 16-byte classify read stays inside `s`; the intrinsics below
        // are pure register arithmetic (vminvq/vmaxvq are the neon target
        // feature, enabled aarch64-wide on every Apple target).
        let m = unsafe { ws_classify(s.as_ptr().add(i)) };
        if unsafe { vmaxvq_u8(m) } != 0 {
            // first ws lane: min over (idx where ws, 0xFF where not)
            let sel = unsafe { vbslq_u8(m, vld1q_u8(IOTA16.as_ptr()), vdupq_n_u8(0xFF)) };
            return i + unsafe { vminvq_u8(sel) } as usize;
        }
        i += 16;
    }
    while i < n && !is_ws_byte(s[i]) {
        i += 1;
    }
    i
}

/// Byte index of the first non-whitespace byte at or after `from`
/// (`s.len()` when none) — the exact exit index of the scalar
/// skip-non-ws-forward loop.
#[cfg(target_arch = "aarch64")]
pub fn find_non_ws(s: &[u8], from: usize) -> usize {
    use core::arch::aarch64::*;
    let n = s.len();
    let mut i = from.min(n);
    let warm_end = (i + WS_WARMUP).min(n);
    while i < warm_end && is_ws_byte(s[i]) {
        i += 1;
    }
    if i < warm_end || i >= n {
        return i;
    }
    while i + 16 <= n {
        // SAFETY: as in find_ws — i + 16 <= n, register-only intrinsics.
        let m = unsafe { ws_classify(s.as_ptr().add(i)) };
        if unsafe { vmaxvq_u8(m) } != u8::MAX {
            // first non-ws lane: min over (0xFF where ws, idx where not)
            let sel = unsafe { vbslq_u8(m, vdupq_n_u8(0xFF), vld1q_u8(IOTA16.as_ptr())) };
            return i + unsafe { vminvq_u8(sel) } as usize;
        }
        i += 16;
    }
    while i < n && is_ws_byte(s[i]) {
        i += 1;
    }
    i
}

/// Byte index just past the LAST whitespace byte before `end` (0 when
/// none) — the exact exit index of the scalar skip-non-ws-backward loop.
#[cfg(target_arch = "aarch64")]
pub fn rfind_ws(s: &[u8], end: usize) -> usize {
    use core::arch::aarch64::*;
    let n = s.len();
    let mut e = end.min(n);
    let warm_lo = e.saturating_sub(WS_WARMUP);
    while e > warm_lo && !is_ws_byte(s[e - 1]) {
        e -= 1;
    }
    if e > warm_lo || e == 0 {
        return e;
    }
    while e >= 16 {
        // SAFETY: base + 16 == e <= n, so the classify read stays inside
        // `s`; register-only intrinsics as in find_ws.
        let base = e - 16;
        let m = unsafe { ws_classify(s.as_ptr().add(base)) };
        if unsafe { vmaxvq_u8(m) } != 0 {
            // last ws lane: max over (idx where ws, 0 where not)
            let sel = unsafe { vbslq_u8(m, vld1q_u8(IOTA16.as_ptr()), vdupq_n_u8(0)) };
            return base + unsafe { vmaxvq_u8(sel) } as usize + 1;
        }
        e = base;
    }
    while e > 0 && !is_ws_byte(s[e - 1]) {
        e -= 1;
    }
    e
}

/// Byte index just past the LAST non-whitespace byte before `end` (0 when
/// none) — the exact exit index of the scalar skip-ws-backward loop.
#[cfg(target_arch = "aarch64")]
pub fn rfind_non_ws(s: &[u8], end: usize) -> usize {
    use core::arch::aarch64::*;
    let n = s.len();
    let mut e = end.min(n);
    let warm_lo = e.saturating_sub(WS_WARMUP);
    while e > warm_lo && is_ws_byte(s[e - 1]) {
        e -= 1;
    }
    if e > warm_lo || e == 0 {
        return e;
    }
    while e >= 16 {
        // SAFETY: base + 16 == e <= n, so the classify read stays inside
        // `s`; register-only intrinsics as in find_ws.
        let base = e - 16;
        let m = unsafe { ws_classify(s.as_ptr().add(base)) };
        if unsafe { vminvq_u8(m) } != u8::MAX {
            // last non-ws lane: max over (0 where ws, idx where not)
            let sel = unsafe { vbslq_u8(m, vdupq_n_u8(0), vld1q_u8(IOTA16.as_ptr())) };
            return base + unsafe { vmaxvq_u8(sel) } as usize + 1;
        }
        e = base;
    }
    while e > 0 && is_ws_byte(s[e - 1]) {
        e -= 1;
    }
    e
}

// --------------------------------------------------------- non-NEON builds

/// Scalar fallback: identical semantics, byte-at-a-time.
#[cfg(not(target_arch = "aarch64"))]
pub fn find_ws(s: &[u8], from: usize) -> usize {
    let n = s.len();
    let mut i = from.min(n);
    while i < n && !is_ws_byte(s[i]) {
        i += 1;
    }
    i
}

/// Scalar fallback: identical semantics, byte-at-a-time.
#[cfg(not(target_arch = "aarch64"))]
pub fn find_non_ws(s: &[u8], from: usize) -> usize {
    let n = s.len();
    let mut i = from.min(n);
    while i < n && is_ws_byte(s[i]) {
        i += 1;
    }
    i
}

/// Scalar fallback: identical semantics, byte-at-a-time.
#[cfg(not(target_arch = "aarch64"))]
pub fn rfind_ws(s: &[u8], end: usize) -> usize {
    let mut e = end.min(s.len());
    while e > 0 && !is_ws_byte(s[e - 1]) {
        e -= 1;
    }
    e
}

/// Scalar fallback: identical semantics, byte-at-a-time.
#[cfg(not(target_arch = "aarch64"))]
pub fn rfind_non_ws(s: &[u8], end: usize) -> usize {
    let mut e = end.min(s.len());
    while e > 0 && is_ws_byte(s[e - 1]) {
        e -= 1;
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference model: the original scalar loops, verbatim.
    fn ref_find_ws(s: &[u8], from: usize) -> usize {
        let n = s.len();
        let mut i = from.min(n);
        while i < n && !is_ws_byte(s[i]) {
            i += 1;
        }
        i
    }
    fn ref_find_non_ws(s: &[u8], from: usize) -> usize {
        let n = s.len();
        let mut i = from.min(n);
        while i < n && is_ws_byte(s[i]) {
            i += 1;
        }
        i
    }
    fn ref_rfind_ws(s: &[u8], end: usize) -> usize {
        let mut e = end.min(s.len());
        while e > 0 && !is_ws_byte(s[e - 1]) {
            e -= 1;
        }
        e
    }
    fn ref_rfind_non_ws(s: &[u8], end: usize) -> usize {
        let mut e = end.min(s.len());
        while e > 0 && is_ws_byte(s[e - 1]) {
            e -= 1;
        }
        e
    }

    /// Deterministic pseudo-random bytes over the printable ASCII range
    /// (matches the bench payload family: 94/95 non-ws).
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u8 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) % 95) as u8 + 32
        }
    }

    #[test]
    fn drivers_match_reference_all_lengths() {
        // Every length 0..=200 crossed with shifted start/end positions
        // exercises warm-up exits, NEON block interiors, and scalar tails.
        let mut rng = Lcg(0x5EED);
        for len in 0..=200usize {
            let s: Vec<u8> = (0..len).map(|_| rng.next()).collect();
            let starts = [
                0,
                1,
                7,
                8,
                9,
                15,
                16,
                17,
                31,
                32,
                33,
                len / 2,
                len.saturating_sub(1),
                len,
            ];
            for from in starts {
                assert_eq!(
                    find_ws(&s, from),
                    ref_find_ws(&s, from),
                    "find_ws len={len} from={from}"
                );
                assert_eq!(
                    find_non_ws(&s, from),
                    ref_find_non_ws(&s, from),
                    "find_non_ws len={len} from={from}"
                );
                assert_eq!(
                    rfind_ws(&s, from),
                    ref_rfind_ws(&s, from),
                    "rfind_ws len={len} end={from}"
                );
                assert_eq!(
                    rfind_non_ws(&s, from),
                    ref_rfind_non_ws(&s, from),
                    "rfind_non_ws len={len} end={from}"
                );
            }
        }
    }

    #[test]
    fn drivers_pathological_runs() {
        // All-ws, all-non-ws, and run shapes that straddle the 16-byte
        // block edges at every offset.
        let ws = b" \t\n\x0B\x0C\r";
        for pad in 0..40usize {
            let all_ws: Vec<u8> = ws.iter().cycle().take(pad).copied().collect();
            // all-ws: the FIRST byte is ws -> find_ws exits at 0; there is
            // no non-ws anywhere -> find_non_ws runs to len; rfind_non_ws
            // finds nothing -> 0.
            assert_eq!(find_ws(&all_ws, 0), 0);
            assert_eq!(find_non_ws(&all_ws, 0), all_ws.len());
            assert_eq!(rfind_non_ws(&all_ws, all_ws.len()), 0);
            assert_eq!(find_ws(&all_ws, 0), ref_find_ws(&all_ws, 0));
            assert_eq!(
                rfind_ws(&all_ws, all_ws.len()),
                ref_rfind_ws(&all_ws, all_ws.len())
            );
            assert_eq!(
                rfind_non_ws(&all_ws, all_ws.len()),
                ref_rfind_non_ws(&all_ws, all_ws.len())
            );

            let solid: Vec<u8> = vec![b'a'; pad];
            assert_eq!(find_ws(&solid, 0), pad);
            assert_eq!(find_non_ws(&solid, 0), 0);
            assert_eq!(rfind_ws(&solid, pad), 0);
            assert_eq!(rfind_non_ws(&solid, pad), ref_rfind_non_ws(&solid, pad));

            // one byte of ws inside a long solid run, at every alignment
            for pos in 0..pad {
                let mut v = vec![b'a'; pad];
                v[pos] = b' ';
                assert_eq!(find_ws(&v, 0), pos, "single ws len={pad} pos={pos}");
                assert_eq!(
                    rfind_ws(&v, pad),
                    pos + 1,
                    "r single ws len={pad} pos={pos}"
                );
                assert_eq!(find_non_ws(&v, 0), if pos == 0 { 1 } else { 0 });
                assert_eq!(
                    rfind_non_ws(&v, pad),
                    ref_rfind_non_ws(&v, pad),
                    "rnw single ws len={pad} pos={pos}"
                );
            }
        }
    }
}
