# stdlib re probe findings — oracle (3.14.7) vs antipythony

- Binary: `/Users/caimlas/git/antipythony/target-r20/release/antipythony`, rebuilt from
  current `main` @ `5b063e4a9` (ancestry-verified: `a29d62a9a` is an ancestor of main tip;
  `env -u CARGO_TARGET_DIR cargo build --release -p ap-cli --bin antipythony`).
- Oracle: `/opt/homebrew/bin/python3.14` (Python 3.14.7).
- Harness: `.scratch/probe-re.py` (pattern: `.scratch/probe-collections.py`), fence-run via
  `~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh`, APX_CE_* scrubbed
  before every product run. Byte-exact stdout+stderr+rc classification only.
- Case files: `.scratch/re01_literal_match_search.py` … `.scratch/re24_match_object_surface.py` (24).

## Verdict table

| # | case | verdict | diff |
|---|------|---------|------|
| 1 | re01_literal_match_search | GREEN | |
| 2 | re02_match_none_group_fail | GREEN | |
| 3 | re03_charclass | GREEN | |
| 4 | re04_anchors | GREEN | |
| 5 | re05_groups_basic | GREEN | |
| 6 | re06_named_groups | GREEN | |
| 7 | re07_backrefs | GREEN | |
| 8 | re08_alternation | GREEN | |
| 9 | re09_quantifiers_greedy_lazy | GREEN | |
| 10 | re10_lookahead | GREEN | |
| 11 | re11_lookbehind | GREEN | |
| 12 | re12_flags_i | GREEN | |
| 13 | re13_flags_m | GREEN | |
| 14 | re14_flags_s | GREEN | |
| 15 | re15_flags_x | GREEN | |
| 16 | re16_escaped_metachars | GREEN | |
| 17 | re17_dot_meta | RED | stderr: missing SyntaxWarning |
| 18 | re18_compile_reuse | RED | stdout: `Pattern.flags` prints 32 not `re.UNICODE` |
| 19 | re19_split | GREEN | |
| 20 | re20_sub | GREEN | |
| 21 | re21_subn_count | GREEN | |
| 22 | re22_sub_named_repl | GREEN | |
| 23 | re23_finditer_spans | GREEN | |
| 24 | re24_match_object_surface | RED | stdout: `groups()/groupdict()` ignore default |

**TOTAL: 24 cases | GREEN 21 | RED 3**

## RED details (minimal repro + cause file)

### re17_dot_meta — missing SyntaxWarning for invalid escape sequence
- repro: `print(re.findall('a\.c', 'abc a.c'))` in a non-raw str literal.
- oracle stderr: `re17_dot_meta.py:3: SyntaxWarning: "\." is an invalid escape sequence. …`
  (rc still 0). apx stderr: empty — warning never emitted.
- cause file: `crates/ap-parse/src/lowering.rs` — the literal-lowering warn collection that
  feeds `dispatch_warns` (`crates/ap-run/src/interp.rs:33120`) only carries the literal
  `is`/`is not` warning kinds; there is NO invalid-escape-sequence SyntaxWarning arm for
  plain (non-raw) string literals (`\.` passes through silently). Missing arm:
  per-C2310-style escape scan → `wi` record with kind=escape.

### re18_compile_reuse — `Pattern.flags` answers the raw int, not the repr with flag names
- repro: `import re; print(re.compile(r'\d+').flags, re.UNICODE)` →
  oracle `32 re.UNICODE`, apx `32 32`.
- CPython: `Pattern.flags` is an int attribute but its module-level NAME is aliased — the
  printed token differs because CPython's repr of the flags *value* through the module
  constant resolves `re.UNICODE` as a unique flag object whose repr is `re.UNICODE`
  (regex-flag repr face). apx mints flags as plain ints (`ns_const(&ns, "UNICODE", i(32))`,
  `crates/ap-run/src/builtins_modules.rs:2124`), so both sides print `32`.
- cause file: `crates/ap-run/src/builtins_modules.rs:2124` — `re.UNICODE` (and siblings)
  are stored as bare ints instead of flag objects with a `re.UNICODE` repr face; the
  Pattern `flags` attr arm (`builtins_modules.rs:35615`) then has no flag-object to hand
  back. Missing arm: named-flag constant objects (int subclass with repr `re.<NAME>`).

### re24_match_object_surface — `Match.groups()` / `Match.groupdict()` ignore the default arg
- repro: `m = re.match(r'(?P<a>\d+)-(?P<b>\d+)?', '12-'); print(m.groups('D')); print(m.groupdict('D'))`
  → oracle `('12', 'D')` / `{'a': '12', 'b': 'D'}`, apx `('12', None)` / `{'a': '12', 'b': None}`.
- cause file: `crates/ap-run/src/builtins_modules.rs:5243` ("groups" op) and
  `builtins_modules.rs:5252` ("groupdict" op) — both loops call
  `crate::sre::group_value(mb, …)` with NO default parameter; unmatched groups answer
  `None` unconditionally. Missing arm: optional `default` arg threaded into the
  `span == usize::MAX` branch (same file, `group_value`). Note `match_groups_all`
  (`crates/ap-run/src/sre.rs:3168`) has the multi-key shape but also no default param.
