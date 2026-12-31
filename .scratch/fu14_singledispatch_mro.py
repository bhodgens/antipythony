from functools import singledispatch
@singledispatch
def f(obj):
    return 'base'
class A:
    pass
class B(A):
    pass
@f.register(A)
def _(obj):
    return 'A'
print(f(A()), f(B()), f(object()))
print(bool(f.dispatch(B) is f.dispatch(A)))
