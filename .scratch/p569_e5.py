import enum
class C(enum.Enum):
    A = 1
class D(enum.Enum):
    B = 1
print("member-member ==:", C.A == C.A, C.A == D.B, C.A != C.A, C.A != D.B)
print("mixed eq/neq:", C.A == 1, C.A != 1, C.A == 2, C.A != 2)
