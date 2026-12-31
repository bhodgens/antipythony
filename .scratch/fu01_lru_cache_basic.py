from functools import lru_cache
calls = 0
@lru_cache(maxsize=128)
def f(x):
    global calls; calls += 1
    return x * 2
print(f(2), f(2), f(3), calls)
print(f.cache_info())
