# direct test of _proto_member.__set_name__ mechanics
import enum
class Proto2:
    def __set_name__(self, owner, name):
        print("SET_NAME:", name, owner)
        # try delattr on the owner
        try:
            delattr(owner, name)
            print("delattr ok")
        except Exception as e:
            print("delattr ERR:", type(e).__name__, e)
        # try setting attribute on the class
        try:
            setattr(owner, "marker", 42)
            print("setattr ok:", owner.marker)
        except Exception as e:
            print("setattr ERR:", type(e).__name__, e)
class M(type):
    pass
N = M("N", (), {"y": Proto2()})
print("N dict keys:", list(N.__dict__.keys()))
print("marker:", getattr(N, "marker", "MISSING"))
