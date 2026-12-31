from itertools import count
print(list(zip(count(), 'abcdef')))
c = count(5, 3)
print(next(c), next(c), next(c))
print(next(count(2.5, 0.5)))
