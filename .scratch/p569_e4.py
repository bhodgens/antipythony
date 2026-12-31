import enum
class C(enum.Enum):
    A = 1
class D(enum.Enum):
    B = 1
print("diff cls same val !=:", C.A != D.B)
