# the runtime gates __set_name__ on UserInstance — test a _proto_member-like USER-CLASS descriptor
class PM:
    def __init__(self, value):
        self.value = value
    def __set_name__(self, owner, name):
        print("PM SN:", name)
class M4(type):
    pass
N = M4("N", (), {"z": PM(1)})
print("keys:", list(N.__dict__.keys()))
