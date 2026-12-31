import enum
class I(enum.IntEnum):
    X = 7
print(I.X == 7, I.X != 7, I.X == 8, I.X != 8)
class C(enum.Enum):
    A = 1
    B = 2
print(C.A == 1, C.A != 1, C.A == 2, C.A != 2)
print(C.A == I.X, C.A != I.X)
import signal
print(signal.SIGTERM == 15, signal.SIGTERM != 15)
