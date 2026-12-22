import enum
# __set_name__ dispatch on _proto_member during functional creation
class Proto:
    def __set_name__(self, owner, name):
        print("SET_NAME called:", name)
class Meta(type):
    pass
def make():
    ns = {}
    # simulate class creation with type() directly
    return type("Q", (), {"x": Proto()})
q = make()
print("q.x type:", type(q.__dict__["x"]))
