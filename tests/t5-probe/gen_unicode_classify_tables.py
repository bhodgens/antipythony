#!/usr/bin/env python3
"""Regenerate crates/ap-ce/src/unicode_classify.rs against the reference
CPython 3.14.7 (the byte-exact source of truth for the _PyUnicode_Is*
classifier flag sets).

Per-char str.isalpha / isdecimal / isdigit / isnumeric on a length-1 str
is exactly the Py_UNICODE_ISALPHA / ISDECIMAL / ISDIGIT / ISNUMERIC flag
computation CPython's _PyUnicode_Is{Alpha,DecimalDigit,Digit,Numeric}
perform against unicodetype_db — so enumerating the whole code space
against the reference interpreter reproduces the flag sets exactly.

Run:  python3 tests/t5-probe/gen_unicode_classify_tables.py
"""
import json
import os

REF_RANGES = "/tmp/unicode_cls_ranges.json"
OUT = os.path.join(
    os.path.dirname(__file__), "..", "..", "crates", "ap-ce", "src", "unicode_classify.rs"
)

HEADER = """//! CPython-exact character classification tables for the
//! _PyUnicode_Is* private classifiers (S1-unicode-private-classify bucket,
//! torch R8 capture). GENERATED — do not hand-edit.
//!
//! Source of truth: CPython 3.14.7's per-char str.isalpha / isdecimal /
//! isdigit / isnumeric answers, which ARE the Py_UNICODE_ISALPHA /
//! ISDECIMAL / ISDIGIT / ISNUMERIC flags _PyUnicode_Is{Alpha,DecimalDigit,
//! Digit,Numeric} consult in unicodeobject.h. Rust std's char::
//! is_alphabetic/is_numeric DIVERGE from CPython (Roman numeral U+216B:
//! Rust alphabetic=true vs CPython false; CJK U+4E00: CPython numeric=true
//! vs Rust false) — hence generated range tables, not the std methods.
//!
//! Regenerate: tests/t5-probe/gen_unicode_classify_tables.py (writes this
//! file's tables against the reference CPython).

"""


def ranges_for(name: str) -> list[tuple[int, int]]:
    """Enumerate the full code-point space against the reference CPython."""
    ranges: list[tuple[int, int]] = []
    cur_start = None
    for cp in range(0x110000):
        ch = chr(cp)
        v = getattr(ch, name)()
        if v:
            if cur_start is not None and ranges and ranges[-1][1] == cp - 1:
                ranges[-1] = (ranges[-1][0], cp)
            else:
                if cur_start is not None:
                    pass
                ranges.append((cp, cp))
            cur_start = cp
        else:
            cur_start = None
    return ranges


def main() -> None:
    props = {
        "ALPHA": ranges_for("isalpha"),
        "DECIMAL": ranges_for("isdecimal"),
        "DIGIT": ranges_for("isdigit"),
        "NUMERIC": ranges_for("isnumeric"),
    }
    json.dump({k.lower(): v for k, v in props.items()}, open(REF_RANGES, "w"))

    def emit(name: str) -> str:
        out = [f"pub(crate) static {name}_RANGES: &[(u32, u32)] = &["]
        for a, b in props[name]:
            out.append(f"    (0x{a:X}, 0x{b:X}),")
        out.append("];")
        return "\n".join(out)

    body = "\n\n".join(emit(n) for n in props)
    body += """

/// Binary search: is `ch` inside the sorted, non-overlapping range table?
fn in_ranges(table: &[(u32, u32)], ch: u32) -> bool {
    table
        .binary_search_by(|&(lo, hi)| {
            if ch < lo {
                std::cmp::Ordering::Greater
            } else if ch > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// _PyUnicode_IsAlpha(ch) — the exact Py_UNICODE_ISALPHA flag set.
pub fn is_alpha(ch: u32) -> bool {
    in_ranges(ALPHA_RANGES, ch)
}

/// _PyUnicode_IsDecimalDigit(ch) — the exact Py_UNICODE_ISDECIMAL flag set.
pub fn is_decimal_digit(ch: u32) -> bool {
    in_ranges(DECIMAL_RANGES, ch)
}

/// _PyUnicode_IsDigit(ch) — the exact Py_UNICODE_ISDIGIT flag set.
pub fn is_digit(ch: u32) -> bool {
    in_ranges(DIGIT_RANGES, ch)
}

/// _PyUnicode_IsNumeric(ch) — the exact Py_UNICODE_ISNUMERIC flag set.
pub fn is_numeric(ch: u32) -> bool {
    in_ranges(NUMERIC_RANGES, ch)
}
"""
    with open(OUT, "w") as f:
        f.write(HEADER + body)
    print(f"wrote {OUT}: " + ", ".join(f"{k}={len(v)}" for k, v in props.items()))


if __name__ == "__main__":
    main()
