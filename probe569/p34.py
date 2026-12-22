# where does __set_name__ go missing: is it the metaclass __new__ user-function route?
class P8:
    def __set_name__(self, owner, name):
        print("P8 fires")
class M6(type):
    pass
# route 1: metaclass WITHOUT user __new__ (M6 has no __new__ of its own -> type.__new__)
E = M6("E", (), {"y": P8()})
print("E keys:", list(E.__dict__.keys()))
# route 2: user metaclass __new__ (p31 covered, failed)
