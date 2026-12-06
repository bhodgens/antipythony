# Probe 7: None-value exactness — d[k] is None (not the default),
# k in d is True, d.get(k) is None.
# Expected output under CPython 3.14.7 (truth table):
#   d[k] is None: True True
#   k in d: True True
#   d.get(k) is None: True True
#   loop sum of is-None flags: 2

def main():
    d = {"n1": None, "n2": None, "v": 7}
    r1 = d["n1"] is None
    r2 = d["n2"] is None
    print("d[k] is None:", r1, r2)

    m1 = "n1" in d
    m2 = "n2" in d
    print("k in d:", m1, m2)

    g1 = d.get("n1") is None
    g2 = d.get("n2") is None
    print("d.get(k) is None:", g1, g2)

    # in-loop: iterate over the None-valued keys and count flags
    flags = 0
    for k in ["n1", "n2"]:
        if d[k] is None and k in d and d.get(k) is None:
            flags += 1
    print("loop sum of is-None flags:", flags)


main()
