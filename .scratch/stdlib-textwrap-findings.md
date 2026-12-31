# stdlib-textwrap findings — textwrap + str-width band, oracle 3.14.7 vs antipythony

Probe: `.scratch/probe-ext/probe-textwrap.py` (20 cases). **GREEN 18 / RED 2.**

## GREEN (18)

tw01-tw11 textwrap fully green: wrap (basic/long-words/hyphens/whitespace-collapse/indents/
max_lines/placeholder/shorten), width guards, dedent (incl. partial common prefix), indent
(predicate form), TextWrapper class attrs. st01-st07 str pad protocol green: ljust/rjust/
center (odd-fill distribution), zfill (sign-aware), unicode-width padding (café, αβγ, 日本語,
emoji U+1F600, combining U+0301 — apx matches CPython's code-point semantics byte-exact),
multi-char fill TypeError.

## RED (2)

### st08 — ValueError precedence in str format spec (sign vs '=' alignment)

- `f"{'-5':=+7}"` on a str: oracle raises `ValueError: Sign not allowed in string format
  specifier`; apx raises `ValueError: '=' alignment not allowed in string format specifier`.
- CPython empirical order (first-hand, 3.14.7): `format('-5', '=+7')` → sign error;
  `format('-5', '=7')` → '=' error; `format('a', '+7')` → sign error. So the sign check fires
  BEFORE the '=' alignment check when both are present.
- Cause site: `crates/ap-run/src/format.rs:474-479` checks `align == Some('=')` first and
  `format.rs:491-496` checks `p.sign` second — order reversed vs CPython for the combined
  case. The comment at `format.rs:471-473` asserts the opposite order ("'=' alignment first,
  ... then sign") which holds only for the single-defect cases.
- stdout was identical (`    ab| ab    |   ab  |` printed before the raise); only the stderr
  message text and caret span differ.

### st09 — rich importable in apx, `rich.__version__` AttributeError in oracle (environment skew, not a product bug)

- oracle: `import rich` SUCCEEDS (rich installed for 3.14 via site-packages), then
  `rich.__version__` raises AttributeError (rich no longer exports `__version__` in current
  releases) → rc=1, stdout empty.
- apx: `import rich` fails with ImportError (`rich-not-importable` printed) → rc=0.
- Classification: probe-environment divergence, NOT an antipythony stdlib bug — the two
  runtimes resolve `rich` from different module spaces. Recorded for completeness; the
  `__rich__` protocol surface itself was NOT reachable in apx (no rich), so no rich-protocol
  cases could be run (per task constraints: no vendoring). The rich-adjacent str-width cases
  that rich actually depends on are GREEN (st01-st08 minus the st08 error-order nit).

## rich-protocol note

rich cannot be imported by the apx runtime (no site-packages resolution), so `__rich__`/
`__rich_console__` protocol probing is SKIP per task rules. The byte-level str width/center/
ljust/rjust behavior that rich's Cell rendering relies on is fully GREEN except the st08
format-spec error-precedence nit above.
