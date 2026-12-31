# stdfix5 landed - re/datetime REDs fixed: 10 flipped GREEN (re 24/24,
datetime 23/24) (2026-12-30, main @ dbcdd7645)

Landed dbcdd7645 (the leaf worked on its branch in the main tree;
verified fmt-clean + clean status first-hand; gh650 15/0 + gh655 20/20
re-verified on the landed tip; push verified).

## The 10 flips (all byte-exact differential A/B vs 3.14.7)
- re gh #671: re18 named-regex-flag repr faces (Opaque `re.<NAME>` +
  <int_value>; aliases kept plain ints), re24 Match.groups/groupdict
  optional-default threading. **re probe 24/24 GREEN.**
- datetime gh #672: **_strptime.py vendored PRISTINE** from the 3.14.7
  install + DEVIATIONS row (flips all 3 strptime cases; the round's
  headline), ISO range errors unswallowed (_IsoRangeError sentinel +
  ctor-call-outside-wrapper split), gmtime/localtime OverflowError band
  + _fromtimestamp inf/nan pre-checks, strftime %U/%W POSIX week-of-year
  arms, struct_time tm_gmtoff/tm_zone via localtime_r + tzname.
  **datetime probe 23/24 GREEN.**

## Remaining (priced, not landed)
dt14 only: strptime ValueError behavior is byte-exact; the residual is
the traceback caret band (the tb_caret frame-fidelity class, same as
json js08 - priced).

## Gates
gh650 15/0, gh655 20/0, npband 10/0, strdtype 11/0 (serialized,
scrubbed); fmt clean; **stdlib-provenance --check OK (606 files)** - the
mandatory step executed this round.
