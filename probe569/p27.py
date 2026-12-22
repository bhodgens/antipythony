# is __set_name__ called at all during type() creation when the class dict is mutated from inside __set_name__?
class Proto3:
    def __set_name__(self, owner, name):
        print("SN3:", name)
        delattr(owner, name)
        setattr(owner, name + "_m", self)
        print("post keys:", [k for k in owner.__dict__.keys()])
class M2(type):
    pass
N = M2("N", (), {"y": Proto3()})
print("final keys:", list(N.__dict__.keys()))
print("y_m:", type(N.__dict__.get("y_m")).__name__)
