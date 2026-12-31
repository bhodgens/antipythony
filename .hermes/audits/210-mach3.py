import math
# Candidates for the reference's 4.2e-08 (42 ns):
print("42ns:", repr(42 / 1e9))
print("42.0:", repr(42.0 / 1e9) == repr(4.2e-08))
# (ts_nsec=42 already ns; CPython darwin branch in 3.14:
#  res = (ts_nsec * numer / denom + 999)/1000 ns? -> 2749//1000 = 2 ns. No.
#  Most plausible: RAW clocks return res in ns directly, no timebase scale:
#  res_ns = (42 + 999) / 1000 = 1 (int div) = 1ns -> 1e-9. Not matching.
#  OR CPython skips the (n+999)/1000 entirely for RAW: 42 ns as-is.
