# T-18 exit corpus X017
# Cites: C-29, C-01
# Pins: an atexit callback touching a > 2^63 int must run clean — empty
# stderr, exit 0 (gh #195: no conversion error in the exit-time drain).
import atexit
x = 2**70
atexit.register(print, 'atexit', x)
