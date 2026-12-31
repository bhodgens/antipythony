import enum
class C(enum.Enum):
    A = 1
print(C.A == 1, C.A != 1)
