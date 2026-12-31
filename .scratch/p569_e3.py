import enum
class C(enum.Enum):
    A = 1
class D(enum.Enum):
    B = 1
print("same cls diff val:", C.A == 2, C.A != 2)
print("diff cls same val:", C.A == D.B)
