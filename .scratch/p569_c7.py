class E(dict):
    def __missing__(self, key):
        raise KeyError(key)
d = {}
d[E()] = 1
