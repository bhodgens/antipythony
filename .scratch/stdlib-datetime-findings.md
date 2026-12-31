# stdlib datetime probe findings — oracle (3.14.7) vs antipythony

- Binary: `/Users/caimlas/git/antipythony/target-r20/release/antipythony`, rebuilt from
  current `main` @ `5b063e4a9` (ancestry-verified: `a29d62a9a` is an ancestor of main tip;
  `env -u CARGO_TARGET_DIR cargo build --release -p ap-cli --bin antipythony`).
- Oracle: `/opt/homebrew/bin/python3.14` (Python 3.14.7).
- Harness: `.scratch/probe-datetime.py` (pattern: `.scratch/probe-collections.py`), fence-run via
  `~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh`, APX_CE_* scrubbed
  before every product run. Byte-exact stdout+stderr+rc classification only.
- Case files: `.scratch/dt01_date_isoformat.py` … `.scratch/dt24_timezone_arith_convert.py` (24).
- NOTE: datetime runs through the vendored `_pydatetime.py`; several REDs are gaps in the
  NATIVE `time` module the vendored code calls into, not in `_pydatetime.py` itself.

## Verdict table

| # | case | verdict | diff |
|---|------|---------|------|
| 1 | dt01_date_isoformat | GREEN | |
| 2 | dt02_date_today_weekday | GREEN | |
| 3 | dt03_date_fromisoformat | RED | ValueError message text |
| 4 | dt04_date_replace_compare | GREEN | |
| 5 | dt05_date_arith | GREEN | |
| 6 | dt06_time_isoformat | GREEN | |
| 7 | dt07_time_replace_tz | GREEN | |
| 8 | dt08_time_fromisoformat | RED | ValueError message text |
| 9 | dt09_datetime_now_utcnow | GREEN | |
| 10 | dt10_datetime_fromtimestamp | RED | OverflowError vs ValueError class |
| 11 | dt11_datetime_fromisoformat | GREEN | |
| 12 | dt12_strptime_basic | RED | `import _strptime` ModuleNotFoundError |
| 13 | dt13_strptime_zeropad_nopad | RED | same _strptime root (+ DeprecationWarning face) |
| 14 | dt14_strptime_literal_percent | RED | same _strptime root (tb shape differs) |
| 15 | dt15_strftime_codes | RED | `%U`/`%W` unsupported (literal passthrough) |
| 16 | dt16_strftime_zone | GREEN | |
| 17 | dt17_datetime_replace | GREEN | |
| 18 | dt18_datetime_timestamp | GREEN | |
| 19 | dt19_datetime_timedelta_arith | GREEN | |
| 20 | dt20_timedelta_total_seconds | GREEN | |
| 21 | dt21_timedelta_arith_normalize | GREEN | |
| 22 | dt22_timedelta_divmod | GREEN | |
| 23 | dt23_timezone_basics | GREEN | |
| 24 | dt24_timezone_arith_convert | RED | `localtm.tm_gmtoff` AttributeError |

**TOTAL: 24 cases | GREEN 16 | RED 8** (12/13/14 share one root cause → 6 distinct causes)

## RED details (minimal repro + cause file)

### dt03_date_fromisoformat — month range error message text
- repro: `date.fromisoformat('2024-13-01')`
- oracle: `ValueError: month must be in 1..12, not 13`; apx: `ValueError: Invalid isoformat
  string: '2024-13-01'`. (Zero-pad/no-pad error bytes DO match — only the
  out-of-range-component path diverges.)
- cause: CPython's C `_parse_isoformat_date` runs components through the same
  range-checked constructor the public ctor uses, so the range error wins. The vendored
  `vendored_stdlib/_pydatetime.py:1049-1055` wraps `_parse_isoformat_date` in a bare
  `except Exception: raise ValueError(f'Invalid isoformat string: …')`, and the vendored
  `_parse_isoformat_date` (line 358) never range-checks month/day, so the wrapped message
  always wins in-product. Cause file: `vendored_stdlib/_pydatetime.py:358`
  (`_parse_isoformat_date` missing the per-component range-check arms that let
  `date.__new__` raise its canonical message); alternatively the blanket
  `except Exception` at `_pydatetime.py:1054` must re-raise `ValueError`s carrying
  component-range text.

### dt08_time_fromisoformat — hour range error message text
- repro: `time.fromisoformat('25:00')`
- oracle: `ValueError: hour must be in 0..23, not 25`; apx: `ValueError: Invalid isoformat
  string: '25:00'`. Same shape as dt03.
- cause file: `vendored_stdlib/_pydatetime.py` time-side ISO parse
  (`_parse_hh_mm_ss_ff`, ~line 1620) — parses components but lets the blanket
  `except Exception: raise ValueError(f'Invalid isoformat string: …')` at ~line 1632
  swallow the ctor range error. Missing arm: re-raise in-range-component ValueErrors
  unchanged.

### dt10_datetime_fromtimestamp — inf must raise OverflowError, apx raises ValueError
- repro: `datetime.fromtimestamp(float('inf'), tz=timezone.utc)`
- oracle: `OverflowError`; apx: `ValueError`.
- cause chain: `_fromtimestamp` (`_pydatetime.py:1825`) calls `_time.gmtime(t)`; the native
  arm `crates/ap-run/src/builtins_modules.rs:19934` does `Some(Value::Float(f)) => f.round()
  as i64` — Rust float→int `as` SATURATES (inf → i64::MAX) instead of erroring, and the
  garbage fields then hit the date ctor which raises ValueError. Missing arm: the
  CPython `OverflowError: timestamp out of range for platform time_t` range check on the
  float→time_t conversion (`_pydatetime.py:1841` converter call path). Same face verified
  directly: `time.gmtime(float('inf'))` → oracle OverflowError, apx silent-garbage.

### dt12/dt13/dt14 strptime — `import _strptime` fails (missing vendored module)
- repro: `datetime.strptime('2024-07-15', '%Y-%m-%d')`
- oracle: `2024-07-15 00:00:00`; apx rc=1
  `ModuleNotFoundError: No module named '_strptime'` from
  `vendored_stdlib/_pydatetime.py:2186`.
- cause file: **`vendored_stdlib/_strptime.py` is ABSENT from the vendored stdlib** (no
  such file in `vendored_stdlib/`). The `time.strptime` native fallback
  (`builtins_modules.rs:19982` `strptime_parse`) exists but the pure-Python
  `datetime.strptime` path imports the real module name. Missing deliverable: vendored
  `_strptime.py` (module-presence gap, not an arm gap). Secondary faces once present:
  dt13's oracle emits a DeprecationWarning (`_strptime.py` year-less `%d` warning,
  gh python#70647) that the product must reproduce, and dt14's traceback caret band
  (`tb_caret.rs` note: SyntaxWarning-emission/whole-chain banding caveats) must match.

### dt15_strftime_codes — `%U` / `%W` pass through literally
- repro: `datetime(2024, 7, 15).strftime('%U %W')` → oracle `28 29`, apx `%U %W`.
- cause file: `crates/ap-run/src/builtins_modules.rs:20688` (`strftime_fmt_b`) — the
  directive match has NO `b'U'` / `b'W'` arms, so they fall to the
  `Some(other) =>` literal-passthrough branch (emits `%U` verbatim). Missing arms:
  week-of-year computations (Sunday-based `%U`, Monday-based `%W`, 00-53, per POSIX via
  CPython `Modules/timemodule.c`).
- note: `%a %A %b %B %j %f %z %Y %m %d %H %M %S %%` are all GREEN (dt16 confirms `%z`).

### dt24_timezone_arith_convert — naive `astimezone(tz)` dies on `tm_gmtoff`
- repro: `datetime(2024, 7, 15, 12, 0).astimezone(timezone.utc)` (naive self)
- oracle: `2024-07-15 18:00:00+00:00`; apx: rc=1 `AttributeError: 'object' object has no
  attribute 'tm_gmtoff'` from `vendored_stdlib/_pydatetime.py:2088`
  (`gmtoff = localtm.tm_gmtoff` in `_local_timezone`).
- cause file: `crates/ap-run/src/builtins_modules.rs:19829` (`make_struct_time`) — the
  native struct_time carries ONLY the 9 classic `tm_*` fields; CPython's
  `time.localtime()` result (platform `HAVE_TZINFO` structseq) additionally carries
  `tm_gmtoff` and `tm_zone`. Missing arms: set `tm_gmtoff` = UTC offset seconds for the
  local tz and `tm_zone` = tz abbreviation on the struct_time minted by the `localtime`
  op (`builtins_modules.rs:19944`). (`_local_timezone`'s `localtm[:6]` subscript works —
  methods.rs:1596 `<values>` face — only the attribute reads die.)
