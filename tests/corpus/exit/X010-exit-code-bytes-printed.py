# T-18 exit corpus X010
# Cites: C-29, C-01
# Pins: a bytes exit code prints str(code) (b'bye') to STDERR, exits 1.
raise SystemExit(b'bye')
