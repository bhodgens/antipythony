# T-18 exit corpus X018
# Cites: C-29, C-01
# Pins: a CAUGHT SystemExit (bigint code) must not set the process status:
# program continues and exits 0.
try:
    raise SystemExit(2**70)
except SystemExit:
    print('caught big exit')
