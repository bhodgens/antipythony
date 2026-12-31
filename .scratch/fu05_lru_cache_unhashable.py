from functools import lru_cache
@lru_cache(maxsize=None)
def f(x):
    return x
try:
    f([])
except TypeError as e:
    print('TypeError:', str(e)[:60])
print(f.cache_info().misses)
