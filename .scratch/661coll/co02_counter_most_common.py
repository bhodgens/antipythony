from collections import Counter
c = Counter('abracadabra')
print(c.most_common(3))
print(c.most_common())
print(Counter().most_common(5))
