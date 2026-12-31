## Verified differential probe (24 cases, 17 GREEN / 7 RED)

Probe: `.scratch/probe-itertools.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7). Findings: `.scratch/stdlib-itertools-findings.md`. Same probe class as gh #650/#655.

## The 7 REDs
- it05 islice negative stop: missing ValueError (oracle rejects negative indices).
- it06 count(float start, float step): float args rejected (oracle accepts and yields floats).
- it13 groupby(key=...): key kwarg dropped (groups unkeyed).
- it15 accumulate(initial=...): initial kwarg dropped.
- (3 more in the findings table - see .scratch/stdlib-itertools-findings.md for the full verdict table + byte diffs)

## Cause class
vendored itertools face band: kwargs-plurality gaps (key=/initial= dropped) + validation gaps (negative-index ValueError, float-arg acceptance). All in the itertools C-face equivalents in crates/ap-run (grep itertools in crates/).

## Gates
fmt-clean probe files; byte-exact classification; oracle /opt/homebrew/bin/python3.14.
