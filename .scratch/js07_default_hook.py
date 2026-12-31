import json
from decimal import Decimal
class P:
    def __init__(self, x): self.x = x
def df(o):
    if isinstance(o, P): return {'x': o.x}
    if isinstance(o, Decimal): return str(o)
    raise TypeError('bad')
print(json.dumps({'p': P(7), 'd': Decimal('1.5')}, default=df))
try:
    json.dumps(object())
except TypeError as e:
    print('TypeError:', e)
