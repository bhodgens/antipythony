# stdlib differential probe findings: str methods (gh #655 cause-class format)

Probe: `.scratch/probe-strmethods.py` — 20 byte-exact cases (stdout+stderr+rc),
oracle `/opt/homebrew/bin/python3.14` (3.14.7) vs antipythony
`target-r20/release/antipythony` built from main @ a9753ce9f (origin tip verified
>= a9753ce9f before probing). Fence-run via
`~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh`,
APX_CE_* scrubbed before every run. Raw transcript: `.scratch/probe-strmethods.out`.

## Verdict table

| case | verdict | divergence |
|---|---|---|
| st01_case_ops (upper/lower/title/capitalize/casefold/swapcase) | GREEN | — |
| st02_case_unicode (straße/İstanbul/ﬁ ligature title rules) | GREEN | — |
| st03_strip (chars arg, both sides) | GREEN | — |
| st04_split (maxsplit, separators, empties) | GREEN | — |
| st05_rsplit | GREEN | — |
| st06_splitlines (keepends, \r \r\n) | GREEN | — |
| st07_join_replace (count, empty-pattern) | GREEN | — |
| st08_find_rfind (start/end windows, empty needle) | GREEN | — |
| st09_index_rindex (ValueError texts) | GREEN | — |
| st10_count_startsend (tuple args) | GREEN | — |
| st11_align_zfill (center/ljust/rjust/zfill) | GREEN | — |
| st12_format_basic ({}/{n}/{:5}/{:.2f}/{{}} escapes) | GREEN | — |
| st13_fstring_basic (f'{x=}', nested format specs) | GREEN | — |
| st14_encode_decode (utf-8/16 errors, replace, backslashreplace) | GREEN | — |
| st15_is_methods (isalpha/isdigit/isspace/isalnum/² ① band) | **RED** | stdout byte 71 |
| st16_slice_edges (negatives/step/oob IndexError text) | GREEN | — |
| st17_iter_misc (len/in/sorted/list/tuple/min/max on str) | GREEN | — |
| st18_partition_methods | GREEN | — |
| st19_format_map_dyn (+ sign, #o/#x/#b, :, %) | GREEN | — |
| st20_edge_nul_unicode (NUL byte, CJK, RTL upper) | GREEN | — |

**TOTAL: 20 cases — GREEN 19, RED 1.**

## RED detail

### st15_is_methods — `str.isdigit` / `isdecimal` reject non-ASCII Nd digits

Byte diff (stdout, byte 71):
```
oracle: ...'Title'.istitle()\nTrue True\n     <- '²'.isdigit(), '①'.isdigit() both True
apx:    ...'Title'.istitle()\nFalse False\n
```
rc and stderr identical; the divergence is exactly the two isdigit calls.

Minimal repro (verified both sides):
```python
print('²'.isdigit())     # oracle True, apx False
print('٣'.isdigit())     # Arabic-Indic digit, oracle True, apx False
print('٣'.isdecimal())   # oracle True, apx False
print('²'.isnumeric())   # True both (isnumeric face is correct)
```

**Suspected cause file:** `crates/ap-run/src/builtins_modules.rs:37450`

```rust
"isdigit" => !cps.is_empty() && cps.iter().all(|&c| (0x30..=0x39).contains(&c)),
```
Missing arm: the CPython `str.isdigit` contract is
`Nd` category + the Unicode <no-break> exponent digits (² ³ ¹);
`str.isdecimal` is `Nd` exactly. Both are implemented as ASCII-0x30..=0x39
only. Contrast with the sibling `isnumeric` face at
`crates/ap-run/src/builtins_modules.rs:39424-39444` which uses Rust
`char::is_numeric()` and is oracle-exact on the same inputs (its `isdecimal`
arm at :39431-39434 ALSO gates on `is_ascii_digit()` and diverges the same
way — same fix site). Fix shape: route isdigit through the Unicode Nd table
(`c.is_numeric() && c.is_alphanumeric()` is too wide; needs
the Nd + superscript set), and drop the `is_ascii_digit()` conjunct from
`isdecimal`.
