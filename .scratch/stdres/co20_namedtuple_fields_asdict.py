from collections import namedtuple
P = namedtuple('P', ['x', 'y'])
p = P(1, 2)
print(p.x, p.y)
print(P._fields)
print(p._asdict())
print(p._replace(y=9))
