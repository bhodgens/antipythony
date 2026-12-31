# Stdlib differential findings: json (gh #655 cause-class format)

- Oracle: /opt/homebrew/bin/python3.14 = Python 3.14.7
- Product: target-r20/release/antipythony rebuilt from main @ a29d62a9a (env -u CARGO_TARGET_DIR cargo build --release -p ap-cli --bin antipythony)
- Probe: .scratch/probe-json.py (24 byte-exact cases: stdout+stderr+rc, fence-run.sh, APX_CE_* scrubbed)
- Verdict rule: byte-exact GREEN only.

## Verdict table

| Case | Verdict | Divergence |
|---|---|---|
| js01_roundtrip_nested | GREEN | — |
| js02_roundtrip_unicode | GREEN | — |
| js03_roundtrip_escapes | GREEN | — |
| js04_indent | GREEN | — |
| js05_sort_keys | RED | `sort_keys` with int keys: insertion order kept, oracle sorts numerically (`{"2","10"}`) |
| js06_separators | GREEN | — |
| js07_default_hook | RED | `default=` kwarg ignored on dumps → TypeError instead of hook output |
| js08_object_hook | RED | `object_hook=` never applied (oracle crashes applying it to a nested dict; apx returns unhooked) |
| js09_parse_float_int | RED | `parse_int=` ignored → int stays int (`{'n': 10…0}` vs `{'n': '10…0'}`) |
| js10_ensure_ascii | GREEN | — |
| js11_floats_inf_nan | RED | `loads('[-Infinity]')` → JSONDecodeError (Infinity/NaN alone parse fine) |
| js12_arrays_edge | GREEN | — |
| js13_int_keys_coerced | GREEN | — |
| js14_decoder_direct | GREEN | — |
| js15_encoder_direct | RED | `iterencode` yields single chars, oracle yields C-encoder chunk fragments |
| js16_decode_errors_pos | RED | caught error's `e.__class__.__name__` = `BaseException` (class identity face) |
| js17_scalar_values | GREEN | — |
| js18_big_small_ints | GREEN | — |
| js19_duplicate_keys | GREEN | — |
| js20_dump_to_file_like | GREEN | — |
| js21_dumpfile_sort_indent | GREEN | — |
| js22_deep_nesting | GREEN | — |
| js23_string_edge_chars | RED | missing `SyntaxWarning: "\/" is an invalid escape sequence` on stderr |
| js24_json_module_surface | RED | `json.JSONDecodeError.__mro__[1]` = `object`, oracle `ValueError` |

**TOTAL: 24 cases | GREEN 15 | RED 9**

## RED detail + suspected causes (file:line + missing arm)

### js05_sort_keys — non-str sort_keys comparator never compares values
- Repro (minimal): `json.dumps({10:'x', 2:'y'}, sort_keys=True)` → oracle `{"2": "y", "10": "x"}`, apx insertion order.
- Cause: `crates/ap-run/src/builtins_modules.rs:13736-13739` — the sort_by arm compares `Str` keys byte-wise but the fallback is `x.type_name().cmp(y.type_name())`; for two Int keys both type names are `"int"` → `Equal` → stable sort keeps insertion order.
- Missing arm: numeric compare for `(Int, Int)` (and float) keys before the type-name fallback; CPython does `<` on the key values and raises TypeError only for genuinely incomparable mixes.

### js07_default_hook — dumps `default=` kwarg unread
- Repro (minimal): `json.dumps(object(), default=lambda o: 'x')` → oracle `'x'`, apx TypeError `Object of type object is not JSON serializable`.
- Cause:
  - `crates/ap-run/src/builtins_modules.rs:~13500` (json_dumps kwargs block, 13645-13656 shown region) — reads ensure_ascii/sort_keys/indent/separators but never `kw(kwargs, "default")`.
  - `crates/ap-run/src/builtins_modules.rs:13832-13841` — dump_value's `other` arm consults only `JSON_DEFAULT_HOOK` (the `cls=`-installed instance); a user `default=` callable is unreachable.
- Missing arm: read `default=` into the dumps state and route the `other` arm through it before raising (the cls= plumbing at 12339-12358 shows the intended shape).

### js08_object_hook — `object_hook=` kwarg unread
- Repro (minimal): `json.loads('{"a": {"c": 2}}', object_hook=f)` → oracle calls f on the inner dict first; apx never calls f.
- Cause: `crates/ap-run/src/builtins_modules.rs:13523-13531` — json_loads reads `parse_float` and `object_pairs_hook` into JsonParser; there is **no `object_hook` read** and no field in `JsonParser` (struct at builtins_modules.rs:12463).
- Missing arm: `object_hook` kwarg → JsonParser field → post-return-of-each-object call (or post-parse recursive application), ordered inner-most-first like CPython.

### js09_parse_float_int — `parse_int=` hook missing entirely
- Repro (minimal): `json.loads('{"n": 123}', parse_int=str)` → oracle `{'n': '123'}`, apx `{'n': 123}`.
- Cause: `grep parse_int crates/ap-run/src/builtins_modules.rs` → zero hits. JsonParser (struct at 12463, fields parse_float/object_pairs_hook/key_memo/nursery) has no parse_int field; the integer scan arm calls the plain int ctor.
- Missing arm: `parse_int` kwarg + struct field + hook call in the integer-literal arm of the parser.

### js11_floats_inf_nan — `-Infinity` literal fails on the engaged parse path
- Repro (minimal): `json.loads('[-Infinity]')` → oracle `[-inf]`, apx JSONDecodeError char 2. `[Infinity]` and `[NaN]` pass.
- Cause: `crates/ap-run/src/builtins_modules.rs:12822-12831` — the classic parser has the B6 arms (NaN/Infinity/-Infinity), but the parse path engaged for this doc rejects `-Infinity` at the `-` (the nursery fast parser selected by the gate at 13545 — no hooks in this doc — lacks the `-Infinity` arm that the classic parser has at 12827-12831).
- Missing arm: mirror the `-Infinity` literal arm into the nursery fast-path parser (or gate nursery off when the doc contains `-I` lookahead).

### js15_encoder_direct — iterencode yields char fragments, not C-encoder chunks
- Repro (minimal): `list(json.JSONEncoder().iterencode({"k": [1, 2]}))` → oracle `['{', '"k"', ': ', '[1', ', 2', ']', '}']`, apx `['{', '"', 'k', '"', ':', ' ', '[', '1', ...]`.
- Cause: `crates/ap-run/src/builtins_modules.rs:12283` — `"encode" | "iterencode"` share one arm that calls json_dumps and (for iterencode) falls into a generic per-char iteration of the resulting string. CPython's C iterencode yields fragments at markup/scalar boundaries.
- Missing arm: a real iterencode implementation over dump_value that buffers per-token (C-encoder chunking: markup + complete scalars), or a `floatstr`/`_make_iterencode`-shaped pure-Python fragmenter.

### js16_decode_errors_pos — caught exception instance reports `__class__` = BaseException
- Repro (minimal): `try: json.loads('nope')\nexcept json.JSONDecodeError as e: print(e.__class__.__name__)` → oracle `JSONDecodeError`, apx `BaseException` (while `type(e).__name__` correctly prints `JSONDecodeError`).
- Cause: `crates/ap-run/src/exc_hier.rs:74` — maps `"JSONDecodeError" => Some("ValueError")` for the class hierarchy, but the raised instance's `__class__` attribute face (exception instance construction in `crates/ap-run/src/interp.rs` — `ExceptionValue::new("JSONDecodeError", …)`) resolves `__class__` to BaseException for non-core exception classes instead of the interned JSONDecodeError type.
- Missing arm: the instance `__class__` lookup must return the same interned type object that `json.JSONDecodeError` binds (builtins_modules.rs:12125) — the s008 identity pin holds for `type(e)` but not the `e.__class__` attr face.

### js23_string_edge_chars — missing invalid-escape SyntaxWarning
- Repro (minimal): a file containing `print(json.dumps('\/'))` → oracle emits `SyntaxWarning: "\/" is an invalid escape sequence…` to stderr; apx stderr empty (stdout is byte-identical).
- Cause: the source tokenizer/compiler never emits SyntaxWarning for invalid escape sequences in string literals; `crates/ap-run/src/tb_caret.rs:36` notes SyntaxWarning emission is not implemented on the diagnostic path, and the string-literal scanner has no warn arm either.
- Missing arm: in the string-literal lexer, on a backslash followed by a char not in the valid escape set, emit SyntaxWarning (once per site, stderr, `filename:lineno: SyntaxWarning: …` + source-care line) and keep the char verbatim.

### js24_json_module_surface — JSONDecodeError type object has no exc_hier parent
- Repro (minimal): `json.JSONDecodeError.__mro__[1]` → oracle `ValueError`, apx `object`; `__mro__` is `(JSONDecodeError, object)` in apx vs the full 5-link chain in oracle.
- Cause: `crates/ap-run/src/builtins_modules.rs:12125` — `interned_type_pub("JSONDecodeError")` mints a bare type object with bases `(object,)`; the exc_hier mapping at `crates/ap-run/src/exc_hier.rs:74` (`JSONDecodeError => ValueError`) is consulted for raise/catch semantics but not for the interned type object's `__mro__`/`__bases__` faces (classes.rs:7065 `__mro__` arm).
- Missing arm: wire interned exception type objects through exc_hier so `__bases__`/`__mro__` report ValueError → Exception → BaseException → object.

## GREEN notes
Roundtrips (nested/unicode/escapes), indent, separators, ensure_ascii, U+2028/2029, scalars, big ints, duplicate keys, dump/load to file-likes, deep nesting, decoder-direct, arrays edges, int-key coercion — all byte-exact vs 3.14.7. parse_float and object_pairs_hook hooks work (js09's parse_float leg passed).
