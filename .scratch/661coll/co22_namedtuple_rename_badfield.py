from collections import namedtuple
Q = namedtuple('Q', 'x x y', rename=True)
print(Q._fields)
try:
    namedtuple('R', '1 2')
except ValueError as e:
    print('ValueError:', e)
