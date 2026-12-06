# T-18 exit corpus X014
# Cites: C-29, C-01
# Pins: 2**63-1 FITS C long (i64) -> & 0xFF = 255; the boundary is at 2^63,
# not at ssize_t.
raise SystemExit(2**63 - 1)
