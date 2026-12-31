d = {}
class E:
    def __hash__(self):
        return 1
d[E()] = 1
