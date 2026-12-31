## Verified differential probe (24 cases, 18 GREEN / 6 RED; co10 = memory-address repr artifact, 5 behavioral REDs)

Probe: `.scratch/probe-collections.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7, binary rebuilt this session from main @ a29d62a9a). Findings: `.scratch/stdlib-collections-findings.md`. Same probe class as gh #650/#655/#658/#659.

## The REDs
- defaultdict.setdefault bypasses `__missing__` (missing arm).
- deque `+=` missing arm.
- deque `d[i]=v` (index assignment) missing arm.
- OrderedDict `==` fails on ALL dict-subclass instances (ordering compare face).
- empty-deque popitem message shadowing.
- (co10: repr address bytes - oracle itself non-deterministic.)

## Cause class
collections native-face band in crates/ap-run (grep collections in builtins_modules.rs + iter.rs): missing dunder/method arms per the findings file's file:line rows.
