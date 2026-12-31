# stdlib-urllib findings — urllib.parse band (httpx-adjacent), oracle 3.14.7 vs antipythony

Probe: `.scratch/probe-ext/probe-urllib.py` (20 cases). **GREEN 19 / RED 1.**

## GREEN (19)

up01-up05 quote (safe param, utf-8/bytes input, non-ascii-safe, latin-1 encoding,
quote_plus, quote_from_bytes + TypeError); up06-up09 unquote (invalid escapes %GG/%C3/%%/%,
errors=replace/ignore, latin-1), unquote_plus; up10-up11 parse_qsl/parse_qs (repeats,
separator=';', keep_blank_values, %2B/+ decoding); up12-up14 urlsplit (user:pass@host:port,
mailto, //host, [::1]:8080) + urlunsplit roundtrip; up15-up16 urljoin (rel/abs/root/../''
edges, query+fragment); up17 urlparse vs urlsplit (`;` in query); up18-up19 urlencode (dict
and pair-list, doseq, TypeError dialect); up20 splitquery/splittag.

The percent-encode matrix that httpx URL building relies on is byte-exact across the board.

## RED (1)

### up08 — UnicodeDecodeError traceback FRAME ATTRIBUTION differs (errors='strict' path)

- Behavior is IDENTICAL: both raise `UnicodeDecodeError: 'utf-8' codec can't decode byte
  0x80 in position 0: invalid start byte` with rc=1, identical stdout.
- Divergence is the traceback shape: oracle attributes the raise to
  `parse.py:714, in _generate_unquoted_parts` → `yield _unquote_impl(...).decode(encoding, errors)`
  (inside the generator's yield); apx attributes it to `vendored_stdlib/urllib/parse.py:710,
  in _generate_unquoted_parts` → the `for ascii_match in _asciire.finditer(string)` line, with
  a different caret span.
- Cause site: `vendored_stdlib/urllib/parse.py:710` vs CPython 3.14's
  `urllib/parse.py:714` — the vendored fork's `_generate_unquoted_parts` decodes at a
  different statement than upstream (upstream decodes per-part inside the yield expression;
  the vendored body's decode path lands on the finditer loop line). Line-level traceback
  parity requires moving the `.decode(encoding, errors)` call to the same expression as
  upstream (vendored parse.py ~703-714).
- Low severity: exception type/message/rc identical; only the frame line number + caret in
  the traceback differ.
