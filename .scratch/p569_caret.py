class E:
    pass
try:
    d = {}
    d[E()] = 1
except TypeError as e:
    print("caught:", e)
