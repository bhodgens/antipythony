from itertools import chain
print(list(chain.from_iterable([[1,2],[3],(4,5)])))
print(list(chain.from_iterable([])))
print(list(chain.from_iterable('abc')))
