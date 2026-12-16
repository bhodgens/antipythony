import os, sys, json
mods = ["hmac","opcode","string","warnings","zlib","weakref","json","secrets","pickle"]
out = {}
for m in mods:
    mod = __import__(m)
    out[m] = {n: type(getattr(mod, n)).__name__ for n in dir(mod)}
print(json.dumps(out, sort_keys=True))
