d = {1: "a", "k": "b"}
try:
    d[999]
except KeyError as e:
    print("KE", repr(e.args))
try:
    d.get([1, 2])
except TypeError as e:
    print("TG", str(e))
try:
    [1, 2] in d
except TypeError as e:
    print("TC", str(e))
try:
    d[[1]]
except TypeError as e:
    print("TS", str(e))
try:
    del d[999]
except KeyError as e:
    print("TD", repr(e.args))
print(d.get(1, "D"), d.get("nope"), d.get("k"))
print(1 in d, "zz" in d)
