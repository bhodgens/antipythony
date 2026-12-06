# T-18 exit corpus X011
# Cites: C-29, C-01
# Pins: SystemExit(a, b) — .code is the whole args tuple: prints '(1, 2)'
# to STDERR, exits 1.
raise SystemExit(1, 2)
