d = {}
class E(dict):
    def __missing__(self, key):
        raise KeyError(key)
try:
    pass
except Exception:
    pass
