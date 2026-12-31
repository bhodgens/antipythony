from itertools import count
c = count()
print(iter(c) is c)
from itertools import repeat
try:
    next(repeat('x'))  # ok, infinite
except StopIteration:
    pass
r = repeat('x', 1)
next(r)
try:
    next(r)
except StopIteration as e:
    print('StopIteration', repr(e.value) if hasattr(e, 'value') else 'no value')
