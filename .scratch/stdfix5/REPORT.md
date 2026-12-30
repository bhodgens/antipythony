# stdfix5 — gh #671/#672 re + datetime RED fixes (branch fix/stdfix5-re-datetime)

Base: main @ ae8290064. Binary: `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/stdfix5` release
`antipythony` (rebuilt fmt-clean at commit content). Probes: retargeted copies at
`.scratch/stdfix5/probe-{re,datetime}.py` (APX → this binary), fence-run per case,
APX_CE_* scrubbed.

NOTE (census correction): the findings' binary was main @ 5b063e4a9; by ae8290064 the
re17 invalid-escape SyntaxWarning face had already landed upstream of this branch
(re17 verified GREEN pre-branch). re18 + re24 were still RED and are fixed here.

## Issues filed
- gh #671 — re differential: 3 REDs (invalid-escape SyntaxWarning, re.UNICODE flag
  repr, Match.groups/groupdict default arg).
- gh #672 — datetime differential: 8 REDs (missing `_strptime.py` vendor, ISO range
  errors swallowed, gmtime(inf) saturates, %U/%W, struct_time tm_gmtoff/tm_zone).

## Probe verdicts (before → after)

| Probe | Baseline (findings) | Final (this branch) | Flips |
|---|---|---|---|
| probe-re (24) | 21 G / 3 R | **24 G / 0 R** | re18, re24 (re17 already green on ae8290064) |
| probe-datetime (24) | 16 G / 8 R | **23 G / 1 R** | dt03, dt08, dt10, dt11*, dt12, dt13, dt14, dt15, dt24 |

dt14 RED decomposition: the strptime behavior (the probe's original cause —
`import _strptime` ModuleNotFoundError) is FIXED; the residual RED is purely the
traceback caret band (oracle renders `~~~^~~~` under the `_strptime()` call frame,
apx renders none) + frame-path bytes — the documented tb_caret artifact class, out
of scope (same class as json js08). dt11 was GREEN at baseline (5b063e4a9) but my
first ISO re-raise was too broad and made it RED; caught by the probe and fixed
with the `_IsoRangeError` sentinel (net: dt11 GREEN, exactly as baseline).

## Per-RED fixes

### datetime (gh #672)
- **dt12/dt13/dt14 strptime — `_strptime.py` vendored wholesale** from the CPython
  3.14.7 install (`/opt/homebrew/.../python3.14/_strptime.py`, 822 lines, sha256
  `3283216b…`), status PRISTINE, declared in `vendored_stdlib/DEVIATIONS.toml`.
  All three cases byte-exact INCLUDING dt13's DeprecationWarning face (the vendored
  module's own `warnings.warn` route reproduces it through the existing warnings
  chain with zero native changes).
- **dt03/dt08/dt11 ISO range errors** — `vendored_stdlib/_pydatetime.py`:
  `_parse_isoformat_date` gained year/month/day range-check arms raising the new
  `_IsoRangeError(ValueError)` sentinel (message text byte-exact vs the C ctor);
  `date.fromisoformat` re-ran the ctor call OUTSIDE the parse wrapper so ctor range
  ValueErrors propagate; `time.fromisoformat` same split; `datetime.fromisoformat`
  re-raises only `_IsoRangeError` (int-literal garbage still converts to the
  `Invalid isoformat string` wrapper — dt11 stays green).
- **dt10 gmtime(inf) OverflowError** — two bands: (a) native `time.gmtime/localtime`
  float args now range-check BEFORE the Rust `as i64` cast (which silently
  saturates): `OverflowError: timestamp out of range for platform time_t`
  (builtins_modules.rs, gmtime/localtime arms); (b) `datetime._fromtimestamp`
  pre-checks inf → OverflowError / nan → `ValueError: Invalid value NaN (not a
  number)` (probed 3.14.7) before `modf` would mint NaN microseconds.
- **dt15 strftime `%U`/`%W`** — new arms in `strftime_fmt_b`
  (builtins_modules.rs): POSIX week-of-year, Sunday-based `%U` =
  `(yday + 6 - (wday+1)%7)/7`, Monday-based `%W` = `(yday + 6 - wday)/7`
  (internal wday Mon=0..Sun=6), 00-53 zero-padded. Verified against oracle on
  6 boundary dates (2023-01-01 Sunday, 2024-12-30, 2025-01-01, …).
- **dt24 struct_time tm_gmtoff/tm_zone** — `make_struct_time` now delegates to
  `make_struct_time_tz(fields, gmtoff, zone)`: gmtime carries the CPython
  HAVE_TZINFO defaults (0, "UTC"); localtime reads the live offset + tz
  abbreviation via `localtime_r(3)` + the tzname band (new `live_local_zone`,
  same normalization as `tz_band_values`). The naive `astimezone()` band now
  byte-exact (dt24: `2024-07-15 18:00:00+00:00` line matches oracle MST -7 face).

### re (gh #671)
- **re18 re.UNICODE repr face** — the named regex flags IGNORECASE/LOCALE/
  MULTILINE/DOTALL/UNICODE/VERBOSE/ASCII are now Opaque markers with repr
  `re.<NAME>` + the `<int_value>` face (the existing NOFLAG pattern);
  `flag_bits` already decodes `<int_value>`, so `re.compile(pat, re.IGNORECASE)`
  and friends keep working (re12–re15 stay GREEN). Short aliases (I/M/S/X/U/A)
  stay plain ints for arithmetic safety. `Pattern.flags` prints `32 re.UNICODE`.
- **re24 groups/groupdict default arg** — the `groups`/`groupdict` Match op arms
  (builtins_modules.rs) take the optional positional default; unmatched groups
  (span == usize::MAX → None) answer the default, CPython semantics.
- **re17** — no code (already landed upstream of this branch; verified GREEN).

## Gates (all on the FINAL fmt-clean binary, APX_CE_* scrubbed, serialized)
- probe-re 24 G / 0 R; probe-datetime 23 G / 1 R (dt14 = tb_caret artifact, named).
- gh650_enum_differential 15/0; gh655_dataclasses_differential 20/0;
  t5_npband_differential 10/0; t5_strdtype_differential 11/0.
- `cargo fmt --all --check` clean (fmt applied + rebuilt + probes re-verified).
- `cargo run -p xtask -- stdlib-provenance --check`: OK (606 files, 165 deviated
  declared) — `_strptime.py` pristine row + `_pydatetime.py` re-declared (4d1a53ea).

## Remaining REDs (priced)
- **dt14 caret band** — strptime VALUEERROR behavior byte-exact; only the
  traceback `~~~^~~~` underline under the `_strptime()` frame differs (tb_caret
  frame-fidelity class, same as json js08). Priced fix = the tb_caret renderer
  band, out of this leaf's scope.
