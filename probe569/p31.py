import enum
# does the class-body path with enum work (p1b proved yes)? The functional path
# goes through EnumType.__call__ -> _create_ -> EnumType.__new__(metacls, cls, bases, classdict)
# Probe: call type(metaclass) directly with a dict of proto members
class Snitch:
    def __set_name__(self, owner, name):
        print("SNITCH:", name)
class M5(type):
    def __new__(metacls, cls, bases, classdict, **kwds):
        classdict["w"] = Snitch()
        return super().__new__(metacls, cls, bases, classdict, **kwds)
Q = M5("Q", (), {"a": 1})
print("Q keys:", list(Q.__dict__.keys()))
