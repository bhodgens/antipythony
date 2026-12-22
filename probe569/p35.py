# p33 (plain type) worked; p34 (user metaclass WITHOUT own __new__) failed.
# Try user metaclass with own __new__ that does NOT mutate classdict:
class P9:
    def __set_name__(self, owner, name):
        print("P9 fires")
class M7(type):
    def __new__(metacls, cls, bases, classdict, **kwds):
        return super().__new__(metacls, cls, bases, classdict, **kwds)
F = M7("F", (), {"y": P9()})
print("F keys:", list(F.__dict__.keys()))
