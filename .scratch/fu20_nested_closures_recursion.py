from functools import lru_cache
@lru_cache(maxsize=None)
def fact(n):
    return 1 if n <= 1 else n * fact(n-1)
print(fact(10))
print(fact.cache_info().hits, fact.cache_info().currsize)
print(fact.__name__)
