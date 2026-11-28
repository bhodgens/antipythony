# Cites: S-01-17, S-03-05..08; GitHub issue #9 (byte-divergence)
# Pins: str-subclass construction — repr/str render the WRAPPED string
# (str.__repr__/__str__), eq/hash/len/in/subscript answer from the payload,
# dict keys by str-subclass instances, custom __new__ chains.
class include(str):
    pass
i = include("comments")
print(repr(i), str(i), i == "comments", len(i))
class S(str):
    pass
s = S("abc")
print(repr(s), len(s), s.upper(), s == "abc", s[0], "a" in s)
print(S("x").join(["1", "2"]))
d = {S("k"): 1}
print(d.get("k"), d.get(S("k")), "k" in d)
print(hash(S("k")) == hash("k"))
class T(str):
    def __new__(cls, v):
        return super().__new__(cls, v + "!")
t = T("a")
print(repr(t), t == "a!")
