import enum
class C(enum.Enum):
    A = 1
    B = 2
print(C.A == 1, C.A != 1, C.A == 2, C.A != 2)

from unittest.mock import MagicMock
m = MagicMock()
m.foo(1)
m.foo.assert_called_with(1)
print('mock ok')

d = {}
class E:
    def __missing__(self, key):
        raise KeyError(key)
try:
    d[E()] = 1
except KeyError:
    import traceback
    traceback.print_exc()
