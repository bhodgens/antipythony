class MetaRepr(type):
    def __repr__(cls):
        return "MR"
class C(metaclass=MetaRepr):
    pass
print("repr:", repr(C))
class MetaStr2(type):
    def __str__(cls):
        return "MS"
class C2(metaclass=MetaStr2):
    pass
print("str:", str(C2))
class MetaStr3(type):
    def __str__(cls):
        return "MS3"
    def __repr__(cls):
        return "MR3"
class C3(metaclass=MetaStr3):
    pass
print("str3:", str(C3))
print("repr3:", repr(C3))
