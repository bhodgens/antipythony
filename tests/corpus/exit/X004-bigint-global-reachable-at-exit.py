# T-18 exit corpus X004
# Cites: C-29, C-01
# Pins: a > 2^63 int reachable in module globals at interpreter exit must
# produce EMPTY stderr and exit 0 — the module-exit path must not convert
# module-global ints through a C ssize_t (gh #195 headline symptom).
x = 2**70
y = x * x
print('done', x != y)
