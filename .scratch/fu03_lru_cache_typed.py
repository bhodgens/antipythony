from functools import lru_cache
@lru_cache(maxsize=None, typed=True)
def f(x):
    return x
f(1); f(1.0)
print(f.cache_info().misses)  # typed: 1 and 1.0 are distinct
@lru_cache(maxsize=None, typed=False)
def g(x):
    return x
g(1); g(1.0)
print(g.cache_info().misses)  # untyped: same
