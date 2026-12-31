import functools
names = {'lru_cache','cache','partial','partialmethod','reduce','wraps','singledispatch','total_ordering','cmp_to_key','cached_property'}
print(sorted(names - set(dir(functools))))
print(functools.reduce is not None)
