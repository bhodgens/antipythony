d = {"a": 1, "b": 2}
d["c"] = 3
v = d["b"]
n = len(d)
keys = sorted(d.keys())
found = "a" in d
missing = "z" not in d
del d["a"]
print(d, v, n, keys, found, missing)
