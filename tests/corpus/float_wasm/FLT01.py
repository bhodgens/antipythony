# Cites: S-01-* (float repr), S-06-* (stdout byte gate)
# FLT01: runtime (non-constant) float repr — the D9 residual.
# Every printed value is computed at RUNTIME (function calls / module
# variables), so py_str's float arm routes through aprt.float_repr
# rather than the compile-time interned-repr constant path.
def add(a, b):
    return a + b

def mul(a, b):
    return a * b

a = 1.5
print(a)
b = add(0.1, 0.2)
print(b)
c = 2.0
print(c)
d = -3.25
print(d)
e = 1e20
print(e)
f = 1e16
print(f)
g = 1e-5
print(g)
h = add(-0.0, -0.0)
print(h)
big = 1e308
infv = add(big, big)
print(infv)
nanv = add(infv, -infv)
print(nanv)
q = mul(3.0, 0.5)
print(q)
r = add(0.1, 0.7)
print(r)
u = add(0.15625, 0.0)
print(u)
w = add(mul(1.0, 3.0), 0.5)
print(w)
