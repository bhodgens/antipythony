# minimal repro: user metaclass __new__ calling super().__new__ — hooks skipped
class P12:
    def __set_name__(self, owner, name):
        print("P12 fires")
class M10(type):
    def __new__(metacls, cls, bases, classdict, **kwds):
        return super().__new__(metacls, cls, bases, classdict, **kwds)
K = M10("K", (), {"y": P12()})
print("K keys:", list(K.__dict__.keys()))
