from functools import lru_cache
class Spam:
    @lru_cache(maxsize=None)  # type: ignore
    def method(self, x):
        return x * 2
s = Spam()
print(s.method(3), s.method(3))
print(Spam.method.cache_info().hits)
