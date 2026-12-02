# Cites: S-01-6 (Python '/' is always true division), C-31 (tier modes invisible)
# Stresses: issue #177 — int/int '/' on the tier-1 route must return the
# CPython-exact FLOAT (7/2 == 3.5), never the sdiv-truncated Int (3).
# `q` is the tier-1 (adaptive) seam leg; its MONO(IntI64,IntI64) binop site
# pre-fix admitted OP_DIV into a typed region -> driver() printed "int 3"
# where CPython/tree printed "float 3.5".
def q(a, b):
    return a / b

def driver(n):
    acc = 0.0
    i = 0
    while i < n:
        v = q(7, 2)
        acc = acc + v
        i = i + 1
    return acc, v

for _ in range(40):
    r = driver(200)
print(type(r[1]).__name__, r[1], r[0])
print(type(q(8, 2)).__name__, q(8, 2))
print(q(-7, 2), q(7, -2), q(1, 3))
try:
    q(1, 0)
except ZeroDivisionError as e:
    print("ZD:", e)
