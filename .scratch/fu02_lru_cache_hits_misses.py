from functools import lru_cache
@lru_cache(maxsize=2)
def f(x):
    return x
f(1); f(2); f(1)  # hit
print(f.cache_info().hits, f.cache_info().misses)
f(3)  # evicts 2 (LRU)
f(2)
print(f.cache_info().hits, f.cache_info().misses, f.cache_info().currsize)
