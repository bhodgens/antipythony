from collections import namedtuple
P = namedtuple('P', 'x y', defaults=[5])
print(P(1))
print(P._make([3, 4]))
try:
    P._make([1])
except TypeError as e:
    print('TypeError:', e)
