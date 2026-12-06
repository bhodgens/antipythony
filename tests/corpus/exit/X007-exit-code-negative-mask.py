# T-18 exit corpus X007
# Cites: C-29, C-01
# Pins: -256 & 0xFF = 0 (two's-complement truncation of a C-long-fitting
# negative code).
raise SystemExit(-256)
