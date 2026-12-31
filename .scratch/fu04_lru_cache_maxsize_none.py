from functools import lru_cache
@lru_cache(maxsize=None)
def f(x):
    return x
print(f.cache_info().maxsize)
f(1); f(2)
print(f.cache_info().currsize, f(1), f.cache_info().hits)
