from functools import wraps
def deco(f):
    @wraps(f)
    def w(*a, **k):
        return f(*a, **k)
    return w
@deco
def greet(name='world'):
    '''doc here'''
    return name
print(greet.__name__, greet.__module__, greet.__qualname__)
print(greet.__doc__)
print(greet.__wrapped__ is not None)
print(greet())
