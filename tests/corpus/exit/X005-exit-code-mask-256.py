# T-18 exit corpus X005
# Cites: C-29, C-01
# Pins: int exit codes within C long truncate & 0xFF at the OS boundary
# (256 -> 0, probed on 3.14.7).
raise SystemExit(256)
