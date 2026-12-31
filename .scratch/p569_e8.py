import enum
class C(enum.Enum):
    A = 1
print(type(C.A), C.A.__class__, isinstance(C.A, int))
class I(enum.IntEnum):
    X = 7
print(type(I.X), I.X.__class__, isinstance(I.X, int))
