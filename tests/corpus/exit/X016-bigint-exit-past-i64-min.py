# T-18 exit corpus X016
# Cites: C-29, C-01
# Pins: -2**63-1 overflows C long -> silent 255.
raise SystemExit(-2**63 - 1)
