from collections import Counter
c = Counter('abc')
c.update('bcd')
print(c)
c.update({'a': -2})
print(c)
c.update([1, 2])
print(c)
