from collections import defaultdict
d = defaultdict(list)
class E:
    __hash__ = None
d[E()] = 1
