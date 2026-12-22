class Proto4:
    def __set_name__(self, owner, name):
        print("SN4 fires")
class M3(type):
    pass
N = M3("N", (), {"y": Proto4()})
print("done")
