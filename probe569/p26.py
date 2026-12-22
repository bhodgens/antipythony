class M(type):
    pass
def cb(ns):
    ns["k"] = 1
N = M("N", (), {"a": 1})
print("pre:", list(N.__dict__.keys()))
# what does delattr of an existing name do?
try:
    delattr(N, "a")
    print("delattr ok; keys:", list(N.__dict__.keys()))
except Exception as e:
    print("delattr ERR:", type(e).__name__, e)
setattr(N, "b", 2)
print("after setattr b:", list(N.__dict__.keys()))
