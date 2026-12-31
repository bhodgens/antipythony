from functools import partial
def f(a, b, c=10):
    return a + b + c
p = partial(f, 1)
print(p(2), p(2, 3))
print(p.args, p.keywords, p.func is f)
q = partial(f, b=5)
print(q(1), q(1, c=100))
