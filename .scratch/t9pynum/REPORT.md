# T9 PyNum differential gate (gh #604) — REPORT

Date: 2026-12-22 (MST)
Oracle: `/opt/homebrew/bin/python3.14` = **Python 3.14.7** (absolute path every run)
Arm B: `/Users/caimlas/git/antipythony/target-r20/release/antipythony`
  mtime 2026-12-22 23:06:40 -0700, 56140992 bytes (prebuilt tip 50aee682; NO cargo run in this leaf)
Fence: `env CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t-recon bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh <binary> run <script.py>`
  All antipythony runs fenced; peak RSS across all runs: 14304 KB (nowhere near the 8 GB kill).

## VERDICT: RED (walls) — 4 divergence classes out of 26 corpus cases

## Package pin (exact, for the issue comment)
- PyPI name `pynum` — **pynum==0.0.1**, the ONLY version ever published.
  - Wheel: `pynum-0.0.1-py3-none-any.whl`, sha256
    `68a5542ac1927ba746ba2295d30f3b727a9dd8de85b1fd0dbde58e06e7f8f8b1`
    (downloaded via `pip download --no-deps pynum==0.0.1` into /Volumes/tmp/t9pynum/dl/)
  - Content: `pynum/__init__.py` (1 line: `from pynum.fact import *`) +
    `pynum/fact.py` (12 lines: class `factorial` with `find_fact(n)` loop).
    Pure Python, 13 lines total, requires_python >=3.6.
- Owner-note: the issue's gate definition (big-int ops, precision division,
  transcendentals, numbers-ABC, copy/pickle) is exercised BY THE CORPUS below
  (stdlib+interpreter depth); the pinned package contributes the factorial class.
  NOTE: PyPI "pynum" is a name-squatter toy; mpmath 1.4.1 / bigfloat 0.4.0 are the
  real arbitrary-precision libs but are NOT named "pynum" — flagging in case the
  owner meant one of those (would need a re-pin).

## Corpus
- 26 fixed cases (case01..case26), one runner: `run_corpus.py` (in this dir, staged at
  /Volumes/tmp/t9pynum/run_corpus.py). Each case prints `OK <name> :: <exact string>`.
- Coverage: big-int arithmetic/pow/divmod/bitops (01-05, 05 = pinned pynum.factorial),
  decimal precision: 50-digit mul, HALF_EVEN vs HALF_UP rounding, 50-digit ln/exp,
  sqrt (06-10), float math constants/transcendentals (11-12), decimal formatting (13),
  sys.set_int_max_str_digits (14), numbers ABC isinstance/registration/hierarchy
  (15-18), __add__/__radd__/__pow__ dispatch (19), copy/deepcopy of Decimal + custom
  numeric (20-21), pickle round-trip big-int + Decimal (22), str<->int surfaces +
  base reprs + Decimal % formatting (23-26).
- Every case imports `pynum` (staged from /Volumes/tmp/t9pynum/site) — pin exercised both arms.

## Per-case verdicts (oracle bytes -> antipythony bytes)

| case | verdict | note |
|---|---|---|
| case01 big-int add/mul | IDENTICAL | |
| case02 pow(7,200) | IDENTICAL | |
| case03 floordiv/mod/divmod 10^60 | IDENTICAL | |
| case04 bitops 512-bit | IDENTICAL | |
| case05 pynum.factorial(30) | IDENTICAL | |
| case06 decimal mul prec50 | IDENTICAL | |
| case07 div HALF_EVEN 28 | IDENTICAL | |
| case08 div HALF_UP 28 | IDENTICAL | |
| case09 decimal ln/exp prec50 | IDENTICAL | |
| case10 decimal sqrt prec50 | IDENTICAL | |
| case11 math constants %.17g | **DIVERGE (wall4)** | see below |
| case12 math exp/log %.17g | **DIVERGE (wall4)** | see below |
| case13 decimal sqrt formats | IDENTICAL | |
| case14 int_max_str_digits | **DIVERGE (wall1)** | see below |
| case15 ABC builtins | IDENTICAL | |
| case16 ABC registration | IDENTICAL | |
| case17 ABC hierarchy | IDENTICAL | |
| case18 ABC duck typing | IDENTICAL | |
| case19 operator dispatch | IDENTICAL | |
| case20 copy/deepcopy | IDENTICAL | |
| case21 deepcopy custom | IDENTICAL | |
| case22 pickle round-trip | **DIVERGE (wall2)** | see below |
| case23 str<->int round-trip | IDENTICAL | |
| case24 72-digit str->int->mul | IDENTICAL | |
| case25 hex/oct/bin 2^71 | IDENTICAL | |
| case26 Decimal % formatting | **DIVERGE (wall3)** | see below |

Byte totals: oracle `TOTAL 26` (26 OK, 0 FAIL, rc=0); antipythony `TOTAL 27`
(23 OK, 4 FAIL, rc=0). Arm A stdout sha256
`4e8deda5fae47f3b6d2f5096b21c68dfc489a0ba34a1ab2c901b76d0f29a5866` (oracle.out);
Arm B stdout sha256
`c03f7797e0f6612e15d286d64dba899eaae4c0bafb15746ff0bb1194a6f41470` (antipythony.stdout).
Both saved in this directory. Full unified diff: `arm.diff`. Raw fenced run log: `antipythony.fenced`.

Non-case header divergence (informational): antipythony loads the vendored
pure-Python `_pydecimal` (`has-_decimal .../vendored_stdlib/_pydecimal.py`) vs
Homebrew CPython's also-pure decimal.py (`.../lib/python3.14/decimal.py`) —
both arms used the pure-Python face, so decimal results above are face-fair.
Antipythony also prints `python 3.14.7` (claims 3.14.7 compatibility).

## Walls (minimal repro + exact bytes + single next wall each)

### wall1 — `sys.set_int_max_str_digits(0)` rejected
- Repro: `repro_wall1.py` (this dir).
- Oracle: `set700 ok` / `set640 ok` / `set0 ok` / `set100 ValueError: maxdigits must be >= 640 or 0 for unlimited`
- Antipythony: `set700 ok` / `set640 ok` / `set0 ValueError: maxdigits must be 0 or larger than 640` / `set100 ValueError: maxdigits must be 0 or larger than 640`
- Two bugs in one API: (a) `0` (unlimited) is rejected — error text itself says "must be 0 or larger than 640" yet 0 raises; (b) sub-640 values raise the WRONG message (should be ">= 640 or 0"). Corpus case14 masked this because it caught ValueError either way.
- Next wall (single): make `sys.set_int_max_str_digits(0)` accepted + fix the rejection message to CPython's exact wording `maxdigits must be >= 640 or 0 for unlimited`.

### wall2 — pickle round-trip broken for large ints and Decimal
- Repro: `repro_wall2.py` (this dir).
- Oracle: `int ok True 000042` / `dec ok 2.718281828459045 decimal` / `small ok True`
- Antipythony:
  `int ok False 154247` (loads WITHOUT error but returns a WRONG VALUE — 10**90+42 corrupts to something ending 154247)
  `dec FAIL PicklingError Can't pickle type object` (Decimal pickling fails at dumps)
  `small ok True`
- Next wall (single): int pickle round-trip correctness for ints > 2^64 (protocol-2 BINBYTES payload path) — wrong-value restore is Class S semantic, and Decimal pickling ("Can't pickle type object") blocks on the same reducer path.

### wall3 — `"%f"/"%e" % Decimal` yields zeros
- Repro: `repro_wall3.py` (this dir).
- Oracle: `0.1250000000|1.250000e-01` (str/repr/-str/0.5/1/3-line all match AP)
- Antipythony: `0.0000000000|0.000000e+00` (str(d), repr, str(-d), exact divs ALL match; only %f/%e of a Decimal zero out)
- Next wall (single): `PyFloat` conversion of Decimal in the %-format float path (`float(Decimal)` accepts-and-converts is missing — likely __float__ or the format parser's float coercion).

### wall4 — `%.17g` float formatting loses the exact 17-digit round-trip digits
- Repro: `repro_wall4.py` (this dir).
- Oracle: `3.1415926535897931|2.7182818284590451|6.2831853071795862` / `2.7182818284590451|2.3025850929940459` / repr `3.141592653589793` / `%.20g` `3.141592653589793116`
- Antipythony: `3.141592653589793|2.718281828459045|6.283185307179586` / `2.718281828459045|2.302585092994046` / repr matches / `%.20g` `3.141592653589793` (20g ALSO truncated)
- The %g formatter rounds to 17 SIGNIFICANT DIGITS of the decimal string instead of printing the exact binary value rounded correctly (David Gay / Grisu shortest-exact at precision>16). %.20g truncating to 16 digits localizes it to the %g precision path, not the shortest-repr path.
- Next wall (single): %g with precision >= 17 must emit the correctly-rounded decimal expansion of the exact double (use the same exact-conversion backend that already produces correct shortest repr).

## GREEN evidence checklist (NOT met — recorded for the future GREEN comment)
- [ ] both arms' bytes: oracle.out + antipythony.stdout (present here; will be byte-identical at GREEN)
- [ ] pin: pynum==0.0.1 wheel sha256 68a5542ac1927ba746ba2295d30f3b727a9dd8de85b1fd0dbde58e06e7f8f8b1
- [ ] oracle version line: `Python 3.14.7` printed inside both outputs
- [ ] arm binary: target-r20/release/antipythony @ tip 50aee682 (mtime 2026-12-22 23:06:40 -0700)

## Files in this scratch dir
- REPORT.md (this file), run_corpus.py, repro_wall1..4.py
- oracle.out (Arm A bytes), antipythony.stdout (Arm B bytes), arm.diff (unified diff),
  antipythony.fenced (raw fenced run: RC=0 PEAK_RSS_KB=14304)
- Staging (outside repo): /Volumes/tmp/t9pynum/{dl,site,cases-absent,oracle.out,...}

## Method notes / discipline
- No cargo commands run; binary mtime verified before trust. Every antipythony
  invocation through the fenced executor. Oracle named by absolute path in every run.
- Commit nothing; no tracked files touched outside .scratch/t9pynum/.
- Corpus harness edits during bring-up (3 rounds): removed cmath import (missing in
  AP, replaced case13 with decimal formatting), fixed my own Vector.__add__ reflexive
  operator bug (NotImplemented pattern — corpus bug, not an AP bug).
