from functools import singledispatch
@singledispatch
def f(x):
    return 'default'
@f.register(str)
def _(x):
    return 'str:' + x
print(f('abc'), f(1), f(1.5))
print(sorted(str(k) for k in f.registry))
