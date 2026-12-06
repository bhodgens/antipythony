# Probe 2: dict .get() loop — implicit None default and explicit default.
# Expected output under CPython 3.14.7 (truth table):
#   get default-None total: 30 None
#   get explicit-default total: 30
#   get default-None with miss: 0 ['x', 'y', 'ghost']
# NOTE (shape adjust): explicit-default total is 30, not 10+20+2*15=60/90 —
# d.get(k, 15) only applies the default when k is MISSING; both keys are
# present, so the sum is 10+20=30.

def main():
    d = {"a": 10, "b": 20}
    keys = ["a", "b"]
    hit = 0
    for k in keys:
        v = d.get(k)
        if v is not None:
            hit += v
    print("get default-None total:", hit, d.get("nope"))

    hit = 0
    for k in keys:
        hit += d.get(k, 15)
    print("get explicit-default total:", hit)

    # missing keys mid-loop: .get must not raise, loop completes
    hit = 0
    misses = []
    for k in ["x", "y", "ghost"]:
        v = d.get(k)
        if v is None:
            misses.append(k)
    print("get default-None with miss:", hit, misses)


main()
