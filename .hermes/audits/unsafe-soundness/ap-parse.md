# Unsafe verdicts: ap-parse

One site: `crates/ap-parse/src/surrogates.rs:65` — a
`std::str::from_utf8_unchecked` after a manual UTF-8 encode, pushing into a
`String` that deliberately carries WTF-8 lone-surrogate sequences
(module doc file:1–17).

### crates/ap-parse/src/surrogates.rs:65 [block]
claim:
  // SAFETY: buf[..n] is a well-formed UTF-8 sequence by construction
  // (including the WTF-8 surrogate form, which is byte-well-formed).
  (function doc file:35–41: "Rust's str invariant is byte-well-formedness,
  so this is sound; chars() iteration over such bytes is the documented
  WTF-8 hazard we gate with has_surrogates.")
check:
  Exhaustive case analysis of the encoder (file:43–62). `cp: u32`, branches:
  - cp < 0x80: 1 byte, value 0x00–0x7F — valid UTF-8 (ASCII).
  - cp < 0x800: 2 bytes; lead `0xC0 | (cp >> 6)` with cp in [0x80, 0x7FF]
    gives lead byte 0xC2–0xDF (no overlong/0xC0-0xC1), cont
    `0x80 | (cp & 0x3F)` — valid 2-byte UTF-8.
  - cp < 0x10000: 3 bytes; lead `0xE0 | (cp >> 12)` with cp in
    [0x800, 0xFFFF] gives lead byte 0xE0–0xEF; conts `0x80 | (… & 0x3F)` —
    valid 3-byte UTF-8. The lone-surrogate sub-range D800–DFFF encodes to
    ED A0 80 .. ED BF BF: byte-well-formed UTF-8 (it is NOT overlong, NOT
    0xFF, passes core::str::validate — Rust's own `str::from_utf8` accepts
    these bytes; only the code-point table rejects D800–DFFF as scalars).
  - else (cp in [0x10000, 0xFFFFFFFF]): 4 bytes; lead `0xF0 | (cp >> 18)`
    gives 0xF0–0xF4 (0xF5+ would need cp > u32::MAX, impossible); conts
    `0x80 | (… & 0x3F)` — valid 4-byte UTF-8. The top-of-range value
    0xFFFFFFFF is well-formed (though not a scalar; the claim only asserts
    byte-well-formedness, which holds).
  All branches write exactly `n` bytes of `buf` before `&buf[..n]` is used;
  `buf` is a stack local, no reference escapes the block.
  Caller range check (who can pass which cp): internal callers are
  `decode_content` (file:125) — octal ≤ 0o777, \x ≤ 0xFF, \u ≤ 0xFFFF,
  \U ≤ 0xFFFFFFFF, all through `hex_escape` (file:241, digits validated by
  ruff, non-hex → 0) — and `from_code_points` (file:69) which accepts any
  u32; both covered by the 4-branch analysis above. The `str` invariant
  required by `String::push_str`/`from_utf8_unchecked` is exactly
  `str::from_utf8` byte-well-formedness (core::str::validate is
  byte-structural, not scalar-table), so every emitted sequence satisfies
  it. The hazard (chars() yields U+FFFD for surrogates; byte-slicing
  mid-sequence) is real but semantic, documented in file:36–41, and gated
  by `has_surrogates` (file:23–33) per the module design.
  Note: this file is standalone (its `push_cp` is ap-parse's own copy;
  ap-obj has a separate `wtf8::push_cp` — not the site audited here).
verdict: SOUND
fix:

## Summary
- sites: 1
- SOUND: 1, NEEDS-PROOF: 0, UNSOUND: 0
- placeholders (non-SOUND needing follow-up): none
