## Verified differential probe (20 cases, 19 GREEN / 1 RED)

Probe: `.scratch/probe-strmethods.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7, binary rebuilt this session from main @ a9753ce9f). Findings: `.scratch/stdlib-strmethods-findings.md`.

## The RED
- st15 is-methods band: `str.isdigit`/`isdecimal` reject non-ASCII Nd digits (unicode digit classes not consulted).

## Cause
the is* band's unicode-class tables (crates/ap-run str-methods band).
