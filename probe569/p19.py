# CPython: str(cls) when ONLY __repr__ defined on metaclass
class MetaR(type):
    def __repr__(cls):
        return "RR"
class C(metaclass=MetaR):
    pass
print("str-when-only-repr:", str(C))
# instance with __repr__ only
class I:
    def __repr__(self):
        return "IR"
print("inst-str-when-only-repr:", str(I()))
