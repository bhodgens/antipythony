# plain type() creation (not a user metaclass) with a descriptor
class P7:
    def __set_name__(self, owner, name):
        print("P7 fires")
D = type("D", (), {"y": P7()})
print("D keys:", list(D.__dict__.keys()))
