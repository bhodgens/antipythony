# sweep2-probe results — differential probe-sweep (2026-12-18)

Reference: `/opt/homebrew/bin/python3.14` (CPython 3.14.7, Homebrew).
Product: `antipythony` built fresh from origin/main `ce85c1ef` (release),
run through the fenced executor (8 GB RSS / 120s wall).
Batteries: `probe_<mod>.py` in this dir; each row is `T <name> -> <repr>`,
byte-compared stdout+rc against the oracle by `sweep2-driver.py`.

## Summary (13 batteries)

| battery | verdict | rows | divergent rows |
|---|---|---|---|
| shlex | DIVERGE | 48 | 3 (unbalanced-quote errors, trailing-backslash) |
| shlex_nonascii | DIVERGE | 1 | process abort (rc=134, lone-surrogate panic) |
| stat | DIVERGE | 35 | 1 (filemode whiteout S_IFWHT) |
| linecache | DIVERGE | 21 | 4 (lineno 0/negative, updatecache return, empty file) |
| difflib | DIVERGE | 36 | 3 (generator repr qualname) |
| dataclasses | DIVERGE | 48 | 18 (init error qualname, __doc__, hash, slots, InitVar, dup-field checks, make_dataclass, mutable-default) |
| cookiejar | DIVERGE | 39 | 5 (escape_path KeyError, MozillaCookieJar round-trip, add_cookie_header dict duck-typing) |
| gettext | DIVERGE | 30 | 2 (OSError repr in corrupt .mo path) |
| inspect | DIVERGE | 49 | 16 (VAR_POSITIONAL reorder, class signature, descriptor predicates, frame introspection, generator state, bind) |
| types | DIVERGE | 50 | 20 (SimpleNamespace eq, new_class qualname, immorta-type ctors, NoneType/UnionType/GenericAlias faces, mappingproxy setattr) |
| zoneinfo | DIVERGE | 25 | 21 (ZoneInfo ctor broken: `_tzpath.find_tzfile` absent; ModuleNotFoundError-class face gap) |
| ast | DIVERGE | 62 | 9 (SyntaxError wording, walrus, iter_fields, TypeIgnore, unparse-fstring, include_attributes, missing-required) |
| gettext_face | MATCH | 26 | — |
| wave_face | MATCH | 3 | — |

## New-surface findings (filed separately in the module issues)

- **zoneinfo**: our `ZoneInfo(...)` raises
  `AttributeError: module 'zoneinfo._tzpath' has no attribute 'find_tzfile'`
  for EVERY construction path — the vendored `_zoneinfo.py` depends on a
  native `find_tzfile` face the runtime never serves. 21/25 rows diverge.
  Also `zoneinfo.ZoneInfo.__module__` answers `'zoneinfo._zoneinfo'` where
  the oracle answers `'zoneinfo'`.
- **wave**: absent face. `import wave` answers ModuleNotFoundError
  `wave` on main while the oracle imports it. (MATCH row only because both
  sides print the same face-probe shape after the except branch — see
  probe_wave_face.py; the ModuleNotFoundError itself is the divergence we
  filed as absent-vendored-face.)
- **_io fd leak** (found while isolating a zoneinfo available_timezones
  hang): `open()+close()` in a loop exhausts the 256-fd table after 253
  cycles (EMFILE, fds never released, survives gc.collect()). `os.open()+
  os.close()` reuses fd 3 indefinitely. Oracle: unbounded. This Hangs
  `zoneinfo.available_timezones()` (walks ~950 files).
- **shlex non-ascii abort**: `shlex.split()` on any input containing a
  non-ASCII char PANICS the runtime (rc=134):
  `crates/ap-obj/src/value.rs:299: B2/F1: PyString carries a lone surrogate
  (WTF-8); as_str() would create an invalid str`. The vendored shlex token
  reader runs the string through a native face that `as_str()`s it. Oracle
  returns `['héllo']`.

## Files

- `sweep2-driver.py` — differential runner (byte-compare stdout+rc)
- `probe_<mod>.py` — one battery per module (row-per-probe format)
- `sweep2-results/<mod>.{ref,ap}.{out,err}` — raw artifacts per battery
- `fence-run.sh` — local copy of the skill fence script (chmod +x)

## Issue mapping (filed)

- #499 shlex, #500 zoneinfo, #501 types, #502 inspect, #503 dataclasses,
  #504 ast, #505 linecache, #506 cookiejar, #507 stat, #508 generator-repr +
  OSError-repr faces (difflib/gettext), #509 _io fd leak + shlex non-ascii
  abort (new-surface crash/hang battery).
- Batteries pushed on branch `probe-sweep2-batteries` so the repro paths
  above resolve against a real tree.
