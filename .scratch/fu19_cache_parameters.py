from functools import lru_cache
@lru_cache(maxsize=16, typed=True)
def f():
    return 1
print(f.cache_parameters())
