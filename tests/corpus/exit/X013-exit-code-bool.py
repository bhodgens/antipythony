# T-18 exit corpus X013
# Cites: C-29, C-01
# Pins: bool IS int: True -> 1, False -> 0 (PyLong_Check accepts bool).
import sys
try:
    sys.exit(True)
except SystemExit:
    pass
print('kept running after caught True')
raise SystemExit(False)
