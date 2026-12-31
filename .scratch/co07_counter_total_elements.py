from collections import Counter
c = Counter('aabbcc')
print(c.total())
print(list(c.elements()))
print(Counter().total())
