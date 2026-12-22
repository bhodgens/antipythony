# User metaclass WITHOUT user __new__ but with __init__? Or lookup_with_owner sees type.__new__ as Function?
# Test: does M6 have __new__ in its dict/mro as a USER function?
class P11:
    def __set_name__(self, owner, name):
        print("P11 fires")
class M9(type):
    def custom(self):
        pass
H = M9("H", (), {"y": P11()})
print("H keys:", list(H.__dict__.keys()))
