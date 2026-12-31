from functools import partial
def f(a, b):
    return a + b
p = partial(f, 1)
try:
    p()
except TypeError as e:
    print('TypeError:', str(e)[:80])
