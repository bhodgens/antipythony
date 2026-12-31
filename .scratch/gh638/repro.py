# gh #638 repro: dict key lookup must dispatch user __eq__ (and __hash__).
class C:
    def __init__(self, k):
        self.k = k
    def __hash__(self):
        return hash(self.k)
    def __eq__(self, other):
        EQ_CALLS.append(other.k if isinstance(other, C) else other)
        return isinstance(other, C) and self.k == other.k

EQ_CALLS = []
d = {}
c1 = C("x")
c2 = C("x")
d[c1] = 42
print("hash equal:", hash(c1) == hash(c2))
print("eq standalone:", c1 == c2)
EQ_CALLS.clear()
print("getitem:", d[c2])
print("eq calls during getitem:", len(EQ_CALLS))
EQ_CALLS.clear()
print("contains:", c2 in d)
print("eq calls during contains:", len(EQ_CALLS))
EQ_CALLS.clear()
print("get:", d.get(c2))
print("pop:", d.pop(c2))
print("len after pop:", len(d))
