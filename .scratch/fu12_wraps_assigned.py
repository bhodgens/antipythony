from functools import WRAPPER_ASSIGNMENTS, wraps
print(WRAPPER_ASSIGNMENTS)
def deco(f):
    def w():
        return 1
    w.__name__ = 'plain'  # no wraps
    return w
@deco
def f():
    pass
print(f.__name__)
