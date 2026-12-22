# Does the class statement work but type() call fail? p29 worked (class stmt with desc), p33 (type()) worked,
# p34 (M7 user metaclass, no own __new__) failed. But class stmt with user metaclass?
class P10:
    def __set_name__(self, owner, name):
        print("P10 fires")
class M8(type):
    pass
class G(metaclass=M8):
    y = P10()
print("G keys:", list(G.__dict__.keys()))
