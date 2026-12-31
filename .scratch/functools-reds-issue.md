## Verified differential probe (24 cases, 21 GREEN / 3 RED)

Probe: `.scratch/probe-functools.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7). Findings: `.scratch/stdlib-functools-findings.md`. Same probe class as gh #650/#655.

## The 3 REDs
- fu05 lru_cache unhashable arg: TypeError message text diverges from CPython's wording.
- fu13 singledispatch registry keys: the registry keys view lacks the `.keys()`-method surface CPython exposes.
- fu23 singledispatch registry contents: the registry mapping is missing registered types.

## Cause class
vendored functools face band: lru_cache error-message face + singledispatch registry mapping surface (crates/ap-run functools faces + vendored_stdlib/functools.py).

## Gates
fmt-clean probe files; byte-exact classification; oracle /opt/homebrew/bin/python3.14.
